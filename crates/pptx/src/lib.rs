//! PowerPoint importer: turns a `.pptx` deck into a SCORMCraft course.
//!
//! [`import`] reads the zip, resolves each slide through its layout and
//! master, and converts what it can into native blocks. Pictures, audio and
//! video are returned as [`ImportAsset`]s with placeholder paths, exactly as
//! the SCORM importer does: the caller uploads them and then calls
//! [`resolve`] with their real locations.
//!
//! What maps:
//!
//! - Slides in order, named by their title (the title placeholder, else the
//!   largest text), at a stage 1280px wide with the deck's aspect ratio.
//!   Lengths are scaled by one factor, `1280 / slide width`, so a
//!   widescreen deck lands 1:1 (914400 EMU is 96px) and a 4:3 deck is
//!   enlarged to the same width; fonts scale with it.
//! - Text boxes and placeholders as text blocks (paragraphs, lists, bold,
//!   italic, underline, size, colour, alignment, links), with position,
//!   size and rotation; size, bullets and colour come through the layout
//!   and master.
//! - Preset shapes, lines and connectors as shape blocks with fill, outline
//!   and shadow; theme colours resolved with their transforms.
//! - Pictures as image blocks, cropped when the deck crops them; audio and
//!   video as media blocks. Groups as groups. Tables as lines of text.
//! - Background colour, gradient or picture; speaker notes; transitions
//!   (fade, push, wipe, cover, ...); entrance animations; links to URLs and
//!   other slides as click triggers.
//! - Title and author from the document properties.
//!
//! Everything else is skipped and reported in [`Imported::notes`].

mod archive;
mod assets;
mod chart;
mod color;
mod deck;
mod error;
mod geom;
mod notes;
mod paint;
mod rels;
mod shapes;
mod slide;
mod text;
mod timing;
mod xml;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;

use roxmltree::Document;

use scormcraft_core::limits::MAX_ITEMS;
use scormcraft_core::schema::Course;
use scormcraft_core::Id;
use serde_json::{json, Value};

pub use error::ImportError;
pub use scormcraft_scorm::{resolve, ImportAsset, PLACEHOLDER_PREFIX};

use archive::Package;
use deck::Deck;
use notes::Notes;
use rels::Rels;

/// Upper bound on the zip's own size; larger uploads are refused unread.
pub const MAX_INPUT_BYTES: usize = 1024 * 1024 * 1024;

/// The part every PowerPoint deck has, and how decks are recognised.
const PRESENTATION: &str = "ppt/presentation.xml";
/// Slide size when `p:sldSz` is missing: 13.33in x 7.5in.
const DEFAULT_SLIDE: (f64, f64) = (12_192_000.0, 6_858_000.0);

/// Most elements of layouts and masters kept for the whole import.
const MAX_SHARED: usize = 1_000_000;

/// A finished import.
#[derive(Debug)]
pub struct Imported {
    pub course: Course,
    /// Deck files the course refers to, awaiting upload (see [`resolve`]).
    pub assets: Vec<ImportAsset>,
    /// Things the importer changed, dropped or could not carry over.
    pub notes: Vec<String>,
    /// Slides in the deck, which can exceed the slides imported.
    pub slides: usize,
}

/// Is this a PowerPoint deck: a zip holding `ppt/presentation.xml`?
pub fn is_pptx(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
        && zip::ZipArchive::new(Cursor::new(bytes)).is_ok_and(|mut z| z.by_name(PRESENTATION).is_ok())
}

/// Import a deck given as `.pptx` bytes.
pub fn import(bytes: &[u8]) -> Result<Imported, ImportError> {
    import_limited(bytes, u64::MAX)
}

/// Like [`import`], with the most bytes the file's entries may expand to set
/// by the caller. A server passes a small multiple of its upload limit; the
/// desktop app keeps the large default.
pub fn import_limited(bytes: &[u8], max_expanded: u64) -> Result<Imported, ImportError> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(ImportError::TooLarge);
    }
    let pkg = Package::read_limited(bytes, max_expanded)?;
    let main = Rels::load(&pkg, "")
        .first_of("officeDocument")
        .filter(|p| pkg.get(p).is_some())
        .unwrap_or_else(|| PRESENTATION.to_owned());
    let presentation = pkg
        .get(&main)
        .map(xml::decode)
        .ok_or_else(|| ImportError::NotPptx(format!("{PRESENTATION} is missing")))?;
    let pres_doc = xml::parse(&presentation)
        .map_err(|e| ImportError::NotPptx(format!("{main} is not readable: {e}")))?;
    let pres_rels = Rels::load(&pkg, &main);

    let (width, height) = xml::child(pres_doc.root_element(), "sldSz")
        .and_then(|s| Some((xml::num(s, "cx")?, xml::num(s, "cy")?)))
        .filter(|(w, h)| *w >= 1.0 && *h >= 1.0)
        .unwrap_or(DEFAULT_SLIDE);
    let stage_height = (geom::STAGE_WIDTH * height / width).round().clamp(240.0, 4320.0);

    let slide_paths: Vec<String> = xml::child(pres_doc.root_element(), "sldIdLst")
        .map(|l| xml::children(l, "sldId").filter_map(|s| xml::rattr(s, "id").and_then(|id| pres_rels.path(id))).collect())
        .unwrap_or_default();
    if slide_paths.is_empty() {
        return Err(ImportError::Empty);
    }

    let props = Properties::read(&pkg);
    let locale = props.language.clone().or_else(|| first_language(&pkg, &slide_paths[0])).map_or_else(|| "en".to_owned(), |l| locale_or_en(&l));
    let mut deck = Deck::new(&pkg, width, locale.clone());

    let mut notes = Notes::default();
    let total = slide_paths.len();
    // A slide listed twice is imported once: two slides can't share an id.
    let mut listed: HashSet<&String> = HashSet::new();
    let unique: Vec<&String> = slide_paths.iter().filter(|p| listed.insert(p)).collect();
    let kept: Vec<&String> = unique.iter().copied().take(MAX_ITEMS).collect();
    if unique.len() > kept.len() {
        notes.add(format!("Only the first {MAX_ITEMS} of {total} slides were imported."));
    }
    for p in &kept {
        let id = Id::with_prefix("slide");
        deck.slide_order.push(id.clone());
        deck.slide_ids.insert((*p).clone(), id);
    }

    let parts = shared_parts(&deck, &kept);
    let mut size = 0;
    let docs: HashMap<&str, Document> = parts
        .iter()
        .filter_map(|(path, part)| {
            let doc = xml::parse(&part.text).ok()?;
            size += xml::cost(&doc, &part.text);
            if size > MAX_SHARED {
                notes.add("Some slide layouts were left out: the deck's layouts and masters are very large.");
                return None;
            }
            Some((path.as_str(), doc))
        })
        .collect();
    // Many masters may name one theme: it is read once.
    let mut themes: HashMap<String, color::Theme> = HashMap::new();
    let mut theme_of = |part: &slide::Loaded| {
        let path = pkg.resolve_key(&part.rels.first_of("theme")?)?;
        if !themes.contains_key(path) {
            let text = xml::decode(pkg.get(path)?);
            let theme = color::Theme::parse(deck.spend(xml::reading(&text)).then_some(text.as_ref()));
            themes.insert(path.to_owned(), theme);
        }
        themes.get(path).cloned()
    };
    let shared = slide::Shared {
        presentation: &pres_doc,
        sheets: parts.iter().map(|(path, part)| (path.as_str(), slide::Sheet::new(part, docs.get(path.as_str())))).collect(),
        themes: parts
            .iter()
            .filter_map(|(path, part)| Some((path.as_str(), theme_of(part)?)))
            .collect(),
    };

    let mut slides: Vec<Value> = Vec::new();
    for (i, path) in kept.iter().enumerate() {
        if let Some(s) = slide::convert(&mut deck, i, path, &shared) {
            slides.push(s);
        }
        if deck.spent() {
            notes.add(format!("Slide {} and what follows it may be incomplete or left out: the deck is very large.", i + 1));
            break;
        }
    }
    if slides.is_empty() {
        return Err(ImportError::Empty);
    }
    // Slides that failed to read leave dangling links behind; the links
    // were resolved against the full list, so drop none silently.
    let title = props.title.clone().unwrap_or_else(|| "Imported PowerPoint".to_owned());
    let title = clip(&title, 1000);
    let mut meta = json!({
        "title": { (locale.clone()): title },
        "language": locale,
        "supportedLocales": [locale],
    });
    if let Some(a) = props.author.as_deref().map(|a| clip(a, 255)).filter(|a| !a.trim().is_empty()) {
        meta["author"] = json!(a);
    }
    let course = json!({
        "id": Id::new().to_string(),
        "metadata": meta,
        "stageSize": { "width": geom::STAGE_WIDTH as u32, "height": stage_height as u32 },
        "scenes": [{ "id": Id::with_prefix("scene").to_string(), "name": clip(&title, 255), "slides": slides }],
        "questionPools": [],
    });

    let Deck { assets, notes: deck_notes, .. } = deck;
    let mut all_notes = notes.into_vec();
    all_notes.extend(deck_notes.into_vec());
    match Course::from_value(course) {
        Ok(course) => Ok(Imported { course, assets: assets.into_assets(), notes: all_notes, slides: total }),
        Err(error) => {
            all_notes.push("The converted course failed validation.".into());
            Err(ImportError::Invalid { error, notes: all_notes })
        }
    }
}

/// The layouts and masters `slides` use, by path, each read once.
fn shared_parts(deck: &Deck, slides: &[&String]) -> BTreeMap<String, slide::Loaded> {
    let mut parts: BTreeMap<String, slide::Loaded> = BTreeMap::new();
    let mut add = |path: Option<String>| -> Option<String> {
        let key = deck.pkg.resolve_key(&path?)?.to_owned();
        if !parts.contains_key(&key) {
            let part = slide::load(deck.pkg, &key).filter(|p| deck.spend(p.rels.cost))?;
            parts.insert(key.clone(), part);
        }
        parts[&key].rels.first_of("slideMaster")
    };
    for path in slides {
        let rels = Rels::load(deck.pkg, path);
        if !deck.spend(rels.cost) {
            break;
        }
        let master = add(rels.first_of("slideLayout"));
        add(master);
    }
    parts
}

fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// A valid locale key for `raw` (`en_US` becomes `en-US`), or `en`.
fn locale_or_en(raw: &str) -> String {
    let fixed = raw.trim().replace('_', "-");
    scormcraft_core::LocaleKey::try_from(fixed.as_str()).map(|_| fixed).unwrap_or_else(|_| "en".into())
}

/// The language of the first run that declares one.
fn first_language(pkg: &Package, slide_path: &str) -> Option<String> {
    let text = xml::decode(pkg.get(slide_path)?);
    let doc = xml::parse(&text).ok()?;
    doc.descendants().filter(|n| n.is_element()).find_map(|n| xml::attr(n, "lang").filter(|l| !l.is_empty()).map(str::to_owned))
}

/// `docProps/core.xml`.
#[derive(Debug, Default)]
struct Properties {
    title: Option<String>,
    author: Option<String>,
    language: Option<String>,
}

impl Properties {
    fn read(pkg: &Package) -> Properties {
        let mut p = Properties::default();
        let Some(bytes) = pkg.get("docProps/core.xml") else { return p };
        let text = xml::decode(bytes);
        let Ok(doc) = xml::parse(&text) else { return p };
        let get = |name: &str| xml::find(doc.root_element(), name).map(|n| xml::text_of(n).trim().to_owned()).filter(|t| !t.is_empty());
        p.title = get("title");
        p.author = get("creator").or_else(|| get("lastModifiedBy"));
        p.language = get("language");
        p
    }
}

#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
