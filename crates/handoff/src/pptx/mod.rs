//! A PowerPoint deck (`.pptx`): Office Open XML, written by hand.
//!
//! A deck plays from slide to slide, so what a course does within one is
//! told another way: a layer is a hidden slide after its own, with a click
//! that goes there; the timeline is one run of animations that starts with
//! the slide; an object that starts hidden is there, hidden.

mod parts;
mod slide;
mod timing;

use std::collections::HashMap;
use std::io::{Cursor, Write};

use scormcraft_core::Id;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::flat::{Deck, FlatLayer, FlatSlide};
use crate::guid::Guids;
use crate::notes::Notes;
use crate::picture::File;

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The first slide's id; PowerPoint takes none lower.
const FIRST_ID: usize = 256;

/// One slide of the deck: a course's slide, or one of its layers over it.
struct Page<'a> {
    slide: &'a FlatSlide,
    layer: Option<&'a FlatLayer>,
}

struct Project<'a> {
    deck: &'a Deck,
    /// English metric units in a stage pixel.
    unit: f64,
    /// The page (counted from 0) of each slide and layer, and each scene's first.
    slides: HashMap<Id, usize>,
    layers: HashMap<Id, usize>,
    scenes: HashMap<Id, usize>,
    media: HashMap<*const File, String>,
    zip: ZipWriter<Cursor<Vec<u8>>>,
    kinds: Vec<(&'static str, &'static str)>,
    notes: Notes,
    /// Bytes of XML so far.
    written: usize,
}

/// A part's relationships.
#[derive(Default)]
struct Rels(Vec<(String, String, bool)>);

impl Rels {
    /// `kind` is the last word of the type, or all of it.
    fn add(&mut self, kind: &str, target: String, external: bool) -> String {
        let kind = if kind.contains(':') { kind.to_owned() } else { format!("{REL}/{kind}") };
        let i = self.0.iter().position(|r| (r.0.as_str(), r.1.as_str(), r.2) == (kind.as_str(), target.as_str(), external)).unwrap_or_else(|| {
            self.0.push((kind, target, external));
            self.0.len() - 1
        });
        format!("rId{}", i + 1)
    }

    fn xml(&self) -> String {
        let mut s = format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
        for (i, (kind, target, external)) in self.0.iter().enumerate() {
            let mode = if *external { " TargetMode=\"External\"" } else { "" };
            s.push_str(&format!("<Relationship Id=\"rId{}\" Type=\"{kind}\" Target=\"{}\"{mode}/>", i + 1, crate::xml::esc(target)));
        }
        s + "</Relationships>"
    }
}

impl Project<'_> {
    fn put(&mut self, path: &str, bytes: &[u8]) -> Result<(), crate::HandoffError> {
        let packed = [".jpg", ".png", ".gif", ".mp3", ".m4a", ".mp4", ".mov"].iter().any(|e| path.ends_with(e));
        let how = if packed { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
        self.zip.start_file(path, SimpleFileOptions::default().compression_method(how))?;
        if !packed {
            self.written += bytes.len();
            if self.written > crate::MAX_XML {
                return Err(crate::HandoffError::TooMuch);
            }
        }
        Ok(self.zip.write_all(bytes).map_err(zip::result::ZipError::from)?)
    }

    /// Where a media file is, from a slide; it is written the first time.
    fn file(&mut self, f: &std::rc::Rc<File>) -> Result<String, crate::HandoffError> {
        if let Some(p) = self.media.get(&std::rc::Rc::as_ptr(f)) {
            return Ok(p.clone());
        }
        let name = format!("media/media{}.{}", self.media.len() + 1, f.ext);
        if self.kinds.iter().all(|k| k.0 != f.ext) {
            self.kinds.push((f.ext, f.mime));
        }
        self.put(&format!("ppt/{name}"), &f.bytes)?;
        let path = format!("../{name}");
        self.media.insert(std::rc::Rc::as_ptr(f), path.clone());
        Ok(path)
    }

    /// Stage pixels as the file counts them.
    fn emu(&self, px: f64) -> i64 {
        (px * self.unit).round() as i64
    }
}

pub fn write(deck: &Deck, notes: Notes, seed: &str) -> Result<(Vec<u8>, Notes), crate::HandoffError> {
    let mut guids = Guids::new(seed);
    let pages: Vec<Page> = deck
        .slides()
        .flat_map(|s| std::iter::once(Page { slide: s, layer: None }).chain(s.layers.iter().map(move |l| Page { slide: s, layer: Some(l) })))
        .collect();
    let at = |id: &Id| pages.iter().position(|p| p.layer.is_none() && &p.slide.id == id).unwrap_or(0);
    // A slide in PowerPoint is between 1 and 56 inches on each side.
    let (big, small) = (deck.width.max(deck.height), deck.width.min(deck.height));
    let unit = 9525.0f64.min(51_206_400.0 / big).max(914_400.0 / small);
    // Files are kept while they are written: they are told apart by where they are in memory.
    let mut poster = None;
    let mut p = Project {
        deck,
        unit,
        slides: deck.slides().map(|s| (s.id.clone(), at(&s.id))).collect(),
        layers: pages.iter().enumerate().filter_map(|(i, p)| Some((p.layer?.id.clone(), i))).collect(),
        scenes: deck.scenes.iter().filter_map(|s| Some((s.id.clone(), at(&s.slides.first()?.id)))).collect(),
        media: HashMap::new(),
        zip: ZipWriter::new(Cursor::new(Vec::new())),
        kinds: vec![("rels", "application/vnd.openxmlformats-package.relationships+xml"), ("xml", "application/xml"), ("jpg", "image/jpeg"), ("png", "image/png")],
        notes,
        written: 0,
    };
    if !p.layers.is_empty() {
        p.notes.add("Layers became hidden slides after their own, and what showed them goes there");
    }

    let noted = deck.slides().any(|s| !s.notes.trim().is_empty());
    let mut overrides = Vec::new();
    for (i, page) in pages.iter().enumerate() {
        scormcraft_core::deadline::check_now();
        let mut rels = Rels::default();
        rels.add("slideLayout", "../slideLayouts/slideLayout1.xml".into(), false);
        let xml = slide::write(&mut p, page, &mut rels, &mut poster)?;
        let n = i + 1;
        if page.layer.is_none() && !page.slide.notes.trim().is_empty() {
            rels.add("notesSlide", format!("../notesSlides/notesSlide{n}.xml"), false);
            p.put(&format!("ppt/notesSlides/notesSlide{n}.xml"), parts::notes_page(&page.slide.notes).as_bytes())?;
            let mut own = Rels::default();
            own.add("notesMaster", "../notesMasters/notesMaster1.xml".into(), false);
            own.add("slide", format!("../slides/slide{n}.xml"), false);
            p.put(&format!("ppt/notesSlides/_rels/notesSlide{n}.xml.rels"), own.xml().as_bytes())?;
            overrides.push((format!("ppt/notesSlides/notesSlide{n}.xml"), "presentationml.notesSlide"));
        }
        p.put(&format!("ppt/slides/slide{n}.xml"), xml.as_bytes())?;
        p.put(&format!("ppt/slides/_rels/slide{n}.xml.rels"), rels.xml().as_bytes())?;
        overrides.push((format!("ppt/slides/slide{n}.xml"), "presentationml.slide"));
    }

    let mut rels = Rels::default();
    rels.add("slideMaster", "slideMasters/slideMaster1.xml".into(), false);
    for n in 1..=pages.len() {
        rels.add("slide", format!("slides/slide{n}.xml"), false);
    }
    rels.add("theme", "theme/theme1.xml".into(), false);
    let notes_master = noted.then(|| rels.add("notesMaster", "notesMasters/notesMaster1.xml".into(), false));
    p.put("ppt/presentation.xml", parts::presentation(&p, &pages, notes_master.as_deref(), &mut guids).as_bytes())?;
    p.put("ppt/_rels/presentation.xml.rels", rels.xml().as_bytes())?;
    overrides.push(("ppt/presentation.xml".into(), "presentationml.presentation.main"));

    let one = |kind: &str, target: &str| {
        let mut r = Rels::default();
        r.add(kind, target.into(), false);
        r
    };
    p.put("ppt/theme/theme1.xml", parts::theme(deck).as_bytes())?;
    overrides.push(("ppt/theme/theme1.xml".into(), "theme"));
    p.put("ppt/slideMasters/slideMaster1.xml", parts::master().as_bytes())?;
    let mut own = one("slideLayout", "../slideLayouts/slideLayout1.xml");
    own.add("theme", "../theme/theme1.xml".into(), false);
    p.put("ppt/slideMasters/_rels/slideMaster1.xml.rels", own.xml().as_bytes())?;
    overrides.push(("ppt/slideMasters/slideMaster1.xml".into(), "presentationml.slideMaster"));
    p.put("ppt/slideLayouts/slideLayout1.xml", parts::layout().as_bytes())?;
    p.put("ppt/slideLayouts/_rels/slideLayout1.xml.rels", one("slideMaster", "../slideMasters/slideMaster1.xml").xml().as_bytes())?;
    overrides.push(("ppt/slideLayouts/slideLayout1.xml".into(), "presentationml.slideLayout"));
    if noted {
        p.put("ppt/theme/theme2.xml", parts::theme(deck).as_bytes())?;
        overrides.push(("ppt/theme/theme2.xml".into(), "theme"));
        p.put("ppt/notesMasters/notesMaster1.xml", parts::notes_master().as_bytes())?;
        p.put("ppt/notesMasters/_rels/notesMaster1.xml.rels", one("theme", "../theme/theme2.xml").xml().as_bytes())?;
        overrides.push(("ppt/notesMasters/notesMaster1.xml".into(), "presentationml.notesMaster"));
    }

    p.put("docProps/core.xml", parts::core(deck).as_bytes())?;
    p.put("docProps/app.xml", parts::app(&pages).as_bytes())?;
    let mut top = one("officeDocument", "ppt/presentation.xml");
    top.add("http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties", "docProps/core.xml".into(), false);
    top.add("extended-properties", "docProps/app.xml".into(), false);
    p.put("_rels/.rels", top.xml().as_bytes())?;
    let types = parts::types(&p.kinds, &overrides);
    p.put("[Content_Types].xml", types.as_bytes())?;
    Ok((p.zip.finish()?.into_inner(), p.notes))
}
