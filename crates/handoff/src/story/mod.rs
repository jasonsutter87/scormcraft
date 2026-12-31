//! A Storyline project (`.story`): a zip of XML parts and media files.
//!
//! Articulate doesn't publish the format. What is written here is the shape
//! of the files `scormcraft-story` reads, with a theme, a master and a player
//! of our own that say as little as they can. The file claims Storyline 3.15,
//! the oldest one we have seen files of, so a newer one treats it as a file
//! to bring up to date.
//!
//! Parts are tied together by GUIDs. A part's relationship id, and a media
//! file's name, is `R` and the first eight bytes of its GUID in base 62 (see
//! [`short`]): every file we have looked at keeps to that, so ours do.

mod parts;
mod slide;
mod trigger;
mod words;

use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::rc::Rc;

use scormcraft_core::schema::{ScalarValue, VariableType};
use scormcraft_core::Id;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::flat::{Deck, Kind};
use crate::notes::Notes;
use crate::picture::{self, File};
use crate::xml::esc;
use crate::guid::{short, Guids, NONE};

/// A UTF-8 mark and the declaration Storyline puts on every part.
const HEAD: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?>";

/// A file of the media library.
struct Media {
    guid: String,
    file: Rc<File>,
}

/// What the parts of the project call each other.
struct Project<'a> {
    deck: &'a Deck,
    guids: Guids,
    media: Vec<Media>,
    by_file: HashMap<*const File, usize>,
    /// The GUID of each slide, scene and layer, and of each variable with its kind.
    slides: HashMap<Id, String>,
    first_of_scene: HashMap<Id, Id>,
    layers: HashMap<Id, String>,
    vars: HashMap<Id, (String, VariableType)>,
    /// The blank layout's, which every slide is based on.
    layout: String,
    notes: Notes,
    /// A slide came to more than a file may hold, and was not finished.
    too_much: bool,
}

impl Project<'_> {
    /// Whether a slide of `bytes` is more than a file may hold.
    fn is_over(&mut self, bytes: usize) -> bool {
        self.too_much |= bytes > crate::MAX_SLIDE_XML;
        self.too_much
    }

    fn media(&mut self, file: &Rc<File>) -> usize {
        if let Some(i) = self.by_file.get(&Rc::as_ptr(file)) {
            return *i;
        }
        let guid = self.guids.next();
        self.media.push(Media { guid, file: file.clone() });
        self.by_file.insert(Rc::as_ptr(file), self.media.len() - 1);
        self.media.len() - 1
    }
}

/// The name of part `n` of its kind: `slide.xml`, `slide2.xml` … `slidea.xml`.
fn numbered(stem: &str, n: usize) -> String {
    if n == 0 { format!("{stem}.xml") } else { format!("{stem}{:x}.xml", n + 1) }
}

pub fn write(deck: &Deck, notes: Notes, seed: &str) -> Result<(Vec<u8>, Notes), crate::HandoffError> {
    let mut guids = Guids::new(seed);
    let layout = guids.next();
    let mut p = Project {
        deck,
        media: Vec::new(),
        by_file: HashMap::new(),
        slides: deck.slides().map(|s| (s.id.clone(), guids.next())).collect(),
        first_of_scene: deck.scenes.iter().filter_map(|s| Some((s.id.clone(), s.slides.first()?.id.clone()))).collect(),
        layers: deck.slides().flat_map(|s| &s.layers).map(|l| (l.id.clone(), guids.next())).collect(),
        vars: deck.variables.iter().map(|v| (v.id.clone(), (guids.next(), v.kind))).collect(),
        layout,
        guids,
        notes,
        too_much: false,
    };
    if deck.slides().flat_map(|s| s.objects.iter().chain(s.layers.iter().flat_map(|l| &l.objects))).any(|o| matches!(o.kind, Kind::Video(_) | Kind::WebVideo(_))) {
        p.notes.add("Videos became a labelled box: put the video in again in Storyline");
    }

    let mut out = Package { zip: ZipWriter::new(Cursor::new(Vec::new())), overrides: Vec::new(), written: 0 };
    let mut thumbs: Vec<(String, Vec<u8>)> = Vec::new();
    let mut slide_rels = Vec::new();
    for (n, s) in deck.slides().enumerate() {
        scormcraft_core::deadline::check_now();
        let part = numbered("slide", n);
        let made = slide::write(&mut p, s);
        if p.too_much {
            return Err(crate::HandoffError::TooMuch);
        }
        let thumb = parts::thumbnail(s.background);
        out.part(&format!("story/slides/{part}"), "application/slide+xml", &made.xml)?;
        let mut rels: Vec<(String, String, String)> = made
            .media
            .iter()
            .map(|&i| ("media".into(), format!("/story/media/R{}.{}", short(&p.media[i].guid), p.media[i].file.ext), p.guids.relation()))
            .collect();
        rels.push(("media".into(), format!("/story/media/R{}.jpg", short(&made.thumb)), p.guids.relation()));
        out.rels(&format!("story/slides/_rels/{part}.rels"), &rels)?;
        thumbs.push((made.thumb, thumb));
        slide_rels.push(("slide".to_owned(), format!("/story/slides/{part}"), format!("R{}", short(&p.slides[&s.id]))));
    }

    let library = library(&mut p);
    let master = p.guids.next();
    let blank = p.layout.clone();
    let master_id = format!("R{}", short(&master));
    let layout_id = format!("R{}", short(&blank));
    out.part("story/theme/theme.xml", "application/theme+xml", &parts::theme(&mut p.guids, &library, &master_id))?;
    out.rels("story/theme/_rels/theme.xml.rels", &[("slideMaster".into(), "/story/slideMasters/slideMaster.xml".into(), master_id)])?;
    let xml = parts::master(&mut p.guids, deck, &master, &layout_id);
    out.part("story/slideMasters/slideMaster.xml", "application/slideMaster+xml", &xml)?;
    out.rels("story/slideMasters/_rels/slideMaster.xml.rels", &[("slideLayout".into(), "/story/slideLayouts/slideLayout.xml".into(), layout_id)])?;
    let xml = parts::layout(&mut p.guids, &blank);
    out.part("story/slideLayouts/slideLayout.xml", "application/slideLayout+xml", &xml)?;

    let story = story(&mut p, &library, &master);
    out.part("story/story.xml", "", &story)?;
    let own = |kind: &str, target: &str, id: &str| (kind.to_owned(), format!("/story/{target}"), id.to_owned());
    slide_rels.push(own("theme", "theme/theme.xml", "rId6"));
    slide_rels.push(own("viewProps", "viewProps.xml", "rId3"));
    slide_rels.push(own("defaultStyles", "defaultStyles.xml", "rId4"));
    slide_rels.push(own("playerProps", "playerProps.xml", "rId5"));
    out.rels("story/_rels/story.xml.rels", &slide_rels)?;
    out.part("story/viewProps.xml", "application/viewProps+xml", &parts::view())?;
    out.part("story/defaultStyles.xml", "application/defaultStyles+xml", &parts::styles(&mut p.guids))?;
    let player = parts::player(&mut p.guids, deck);
    out.part("story/playerProps.xml", "application/playerProps+xml", &player)?;

    out.part("docProps/app.xml", "application/extended-properties+xml", &parts::app())?;
    out.part("docProps/featureManifest.xml", "applicaton/featureManifest+xml", &format!("{HEAD}<features />"))?;
    let scene_ids: HashMap<&Id, String> = deck.scenes.iter().map(|s| (&s.id, p.guids.of(&s.id))).collect();
    out.part("docProps/summary.xml", "application/summary+xml", &parts::summary(&mut p.guids, deck, &p.slides, &scene_ids, &thumbs))?;
    let core = format!("package/services/metadata/core-properties/{}.psmdcp", p.guids.next().replace('-', ""));
    out.file(&core, parts::core(deck).as_bytes())?;
    let front = parts::thumbnail(deck.slides().next().map_or(crate::color::WHITE, |s| s.background));
    out.file("docProps/thumbnail.jpg", &front)?;
    let (a, b, c) = (p.guids.relation(), p.guids.relation(), p.guids.relation());
    out.rels(
        "_rels/.rels",
        &[
            ("main".into(), "/story/story.xml".into(), a),
            ("metadata/summary".into(), "/docProps/summary.xml".into(), b),
            ("metadata/thumbnail".into(), "/docProps/thumbnail.jpg".into(), "rId1".into()),
            ("extended-properties".into(), "/docProps/app.xml".into(), "rId2".into()),
            // Storyline's own spelling.
            ("featureManfiest".into(), "/docProps/featureManifest.xml".into(), "rId7".into()),
            ("http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties".into(), format!("/{core}"), c),
        ],
    )?;
    for m in &p.media {
        out.file(&format!("story/media/R{}.{}", short(&m.guid), m.file.ext), &m.file.bytes)?;
    }
    for (g, jpg) in &thumbs {
        out.file(&format!("story/media/R{}.jpg", short(g)), jpg)?;
    }
    let bytes = out.finish(p.media.iter().map(|m| m.file.as_ref()))?;
    Ok((bytes, p.notes))
}

struct Package {
    zip: ZipWriter<Cursor<Vec<u8>>>,
    overrides: Vec<(String, String)>,
    /// Bytes of XML so far.
    written: usize,
}

impl Package {
    fn file(&mut self, path: &str, bytes: &[u8]) -> Result<(), crate::HandoffError> {
        // Media is packed already; packing it again only takes time.
        let packed = [".jpg", ".png", ".gif", ".mp3", ".m4a", ".mp4"].iter().any(|e| path.ends_with(e));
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

    fn part(&mut self, path: &str, mime: &str, xml: &str) -> Result<(), crate::HandoffError> {
        if !mime.is_empty() {
            self.overrides.push((format!("/{path}"), mime.to_owned()));
        }
        self.file(path, xml.as_bytes())
    }

    /// `(type, target, id)` for each.
    fn rels(&mut self, path: &str, rels: &[(String, String, String)]) -> Result<(), crate::HandoffError> {
        let mut s = String::from("\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
        for (kind, target, id) in rels {
            s.push_str(&format!("<Relationship Type=\"{kind}\" Target=\"{target}\" Id=\"{id}\" />"));
        }
        s.push_str("</Relationships>");
        self.file(path, s.as_bytes())
    }

    fn finish<'f>(mut self, media: impl Iterator<Item = &'f File>) -> Result<Vec<u8>, crate::HandoffError> {
        let mut kinds = vec![
            ("xml", "application/story+xml"),
            ("rels", "application/vnd.openxmlformats-package.relationships+xml"),
            ("jpg", "image/jpeg"),
            ("psmdcp", "application/vnd.openxmlformats-package.core-properties+xml"),
        ];
        for f in media {
            if kinds.iter().all(|(e, _)| *e != f.ext) {
                kinds.push((f.ext, if f.ext == "mp3" { "audio/mp3" } else { f.mime }));
            }
        }
        let mut s = String::from("\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">");
        for (ext, mime) in kinds {
            s.push_str(&format!("<Default Extension=\"{ext}\" ContentType=\"{mime}\" />"));
        }
        for (path, mime) in std::mem::take(&mut self.overrides) {
            s.push_str(&format!("<Override PartName=\"{path}\" ContentType=\"{mime}\" />"));
        }
        s.push_str("</Types>");
        self.file("[Content_Types].xml", s.as_bytes())?;
        Ok(self.zip.finish()?.into_inner())
    }
}

/// The entries of the media library: the project lists them, and the theme again.
fn library(p: &mut Project) -> String {
    let mut s = String::from("<mediaLst>");
    for m in &p.media {
        let (tag, kind) = match (m.file.kind, m.file.ext) {
            (picture::Kind::Sound, "wav") => ("audio", "Wav"),
            (picture::Kind::Sound, "m4a") => ("audio", "M4a"),
            (picture::Kind::Sound, _) => ("audio", "Mp3"),
            (_, "png") => ("media", "Png"),
            (_, "gif") => ("media", "Gif"),
            _ => ("media", "Jpeg"),
        };
        let (name, size) = (esc(&m.file.name), m.file.bytes.len());
        s.push_str(&format!(
            "<{tag} g=\"{}\" verG=\"{}\" type=\"{kind}\" displayName=\"{name}\" origFile=\"{name}\" source=\"{name}\" useCnt=\"0\" bytes=\"{size}\" modDT=\"{WHEN}\" addDT=\"{WHEN}\"",
            m.guid,
            p.guids.next()
        ));
        if tag == "audio" {
            s.push_str(&format!(" origBytes=\"{size}\" origModDT=\"{WHEN}\""));
        }
        s.push_str(" />");
    }
    s.push_str("</mediaLst>");
    s
}

/// The date everything in the file has: a course says the same thing whenever it is exported.
pub const WHEN: &str = "2026-01-01T00:00:00";

fn story(p: &mut Project, library: &str, master: &str) -> String {
    let deck = p.deck;
    let first_scene = deck.scenes.first().map_or(NONE.to_owned(), |s| p.guids.of(&s.id));
    let mut s = format!(
        "{HEAD}<story id=\"{}\" pG=\"{first_scene}\" defRadStyle=\"style1\" defChkStyle=\"style1\" renderingEngineType=\"Uniscribe\" defaultGenerateCC=\"false\"><varLst>\
         <var g=\"67a27ec4-484f-460f-9b89-f7ec24500ec6\" verG=\"{}\" name=\"Player.DisplayCaptions\" dataType=\"bool\" val=\"false\" type=\"builtIn\" propPath=\"_playerVars.displayCaptions\" isRandom=\"false\" randomMin=\"0\" randomMax=\"0\" />",
        p.guids.next(),
        p.guids.next()
    );
    for v in &deck.variables {
        let (kind, value) = match (&v.kind, &v.default_value) {
            (VariableType::Number, ScalarValue::Number(n)) => ("num", n.to_string()),
            (VariableType::Number, _) => ("num", "0".into()),
            (VariableType::Boolean, ScalarValue::Bool(b)) => ("bool", b.to_string()),
            (VariableType::Boolean, _) => ("bool", "false".into()),
            (VariableType::String, ScalarValue::String(t)) => ("text", t.clone()),
            (VariableType::String, _) => ("text", String::new()),
        };
        s.push_str(&format!(
            "<var g=\"{}\" verG=\"{}\" name=\"{}\" dataType=\"{kind}\" val=\"{}\" type=\"user\" isRandom=\"false\" randomMin=\"0\" randomMax=\"0\" />",
            p.vars[&v.id].0,
            p.guids.next(),
            esc(&v.name),
            esc(&value)
        ));
    }
    s.push_str(&format!("</varLst><mediaLst>{library}</mediaLst><sceneLst>"));
    for scene in &deck.scenes {
        s.push_str(&format!(
            "<scene g=\"{}\" verG=\"{}\" name=\"{}\" desc=\"\" primaryId=\"{NONE}\" sceneType=\"scene\" collapse=\"false\"><sldIdLst>",
            p.guids.of(&scene.id),
            p.guids.next(),
            esc(&scene.name)
        ));
        for x in &scene.slides {
            s.push_str(&format!("<sldId>R{}</sldId>", short(&p.slides[&x.id])));
        }
        s.push_str("</sldIdLst></scene>");
    }
    s.push_str(&format!("</sceneLst><toc g=\"{}\" verG=\"{}\" projectId=\"{}\"><entryLst>", p.guids.next(), p.guids.next(), p.guids.next()));
    for scene in &deck.scenes {
        s.push_str(&format!(
            "<tocSceneEntry g=\"{}\" verG=\"{}\" refG=\"{}\" corG=\"{}\" expanded=\"true\"><entryLst>",
            p.guids.next(),
            p.guids.next(),
            p.guids.of(&scene.id),
            p.guids.next()
        ));
        for x in scene.slides.iter().filter(|x| x.in_menu) {
            s.push_str(&format!(
                "<tocSlideEntry g=\"{}\" verG=\"{}\" refG=\"{}\" corG=\"{}\" expanded=\"true\"><entryLst /></tocSlideEntry>",
                p.guids.next(),
                p.guids.next(),
                p.slides[&x.id],
                p.guids.next()
            ));
        }
        s.push_str("</entryLst></tocSceneEntry>");
    }
    let (w, h, title) = (deck.width, deck.height, esc(&deck.title));
    let publish = parts::publish(&mut p.guids, &deck.title);
    s.push_str(&format!(
        "</entryLst><deleted /></toc><guideLst><vert /><horz /></guideLst><propLst><prop id=\"1\"><int val=\"80\" /></prop><prop id=\"3\">{}</prop>\
         <prop id=\"4\">{}</prop><prop id=\"5\">{title}</prop><prop id=\"7\"><bool val=\"true\" /></prop><prop id=\"12\"><int val=\"3600000\" /></prop>\
         <prop id=\"15\"><sz w=\"{w}\" h=\"{h}\" /></prop><prop id=\"18\">{}</prop><prop id=\"23\"></prop><prop id=\"24\">1.0.0.0</prop><prop id=\"101\"><sz w=\"{w}\" h=\"{h}\" /></prop></propLst>\
         <defmgs><item key=\"Content\" value=\"{master}\" /><item key=\"Feedback\" value=\"{master}\" /></defmgs><recLst selRecId=\"{NONE}\" />",
        esc(&publish),
        esc("<audiosettings><recording bits=\"16\" frequency=\"22050\"/><encoding bitrate=\"48\" frequency=\"22050\"/></audiosettings>"),
        esc(&deck.author),
    ));
    s.push_str(&format!(
        "<quizMgr g=\"{}\" verG=\"{}\" lmsResultSlideG=\"{NONE}\" trackMode=\"def\" numView=\"-1\" type=\"graded\" showResult=\"true\" finishAction=\"closeWnd\" finishUrl=\"http://\"><bankLst>\
         <scene g=\"{}\" verG=\"{}\" name=\"\" desc=\"Default Question Bank\" primaryId=\"{NONE}\" sceneType=\"scene\" collapse=\"false\" drawG=\"{NONE}\"><sldIdLst /><bankProps g=\"{}\" verG=\"{}\" rand=\"false\" include=\"-1\" /></scene>\
         </bankLst><quizLst /></quizMgr><curCtx g=\"{}\" verG=\"{}\"><curLst /></curCtx></story>",
        p.guids.next(),
        p.guids.next(),
        p.guids.next(),
        p.guids.next(),
        p.guids.next(),
        p.guids.next(),
        p.guids.next(),
        p.guids.next()
    ));
    s
}
