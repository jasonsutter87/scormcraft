//! Articulate Rise 360 packages.
//!
//! Rise draws its pages with its own scripts, so the published HTML holds
//! nothing to convert. The content itself ships as `runtime-data.js`:
//! `__jsonp("runtime-data.js","<base64 of JSON>")`. This reads that JSON.
//!
//! Each lesson becomes a scene; its blocks become slides, a "continue"
//! divider closing the slide. Text, lists, images and video become the same
//! text and media blocks as an HTML page; a multiple-choice or multiple-
//! response knowledge check becomes a quiz slide. Any other block (accordion,
//! tabs, ...) keeps its text and media as plain content, and is named in the
//! notes; a block with nothing to keep is named as left out.

use std::collections::{BTreeMap, HashMap};

use base64::{engine::general_purpose::STANDARD, Engine};
use regex::Regex;
use scraper::Html;
use serde_json::Value;

use crate::notes::Notes;
use crate::archive::Package;
use crate::assets::AssetSink;
use crate::build::{self, Built, Ctx, Kind};
use crate::error::ImportError;
use crate::html::{self, Piece};
use crate::manifest::{Manifest, ScormVersion};
use crate::model::{self, Choice, MediaKind, Stem};

/// The most characters one split paragraph holds: what fits the slide's body area.
const MAX_PARA_CHARS: usize = html::MAX_TEXT_LINES * html::CHARS_PER_LINE;

/// The most bytes of `runtime-data.js` read (it holds the course JSON as base64).
const MAX_RUNTIME_BYTES: u64 = 16 * 1024 * 1024;

/// Titles longer than this stay in the body of the slide.
const MAX_TITLE_CHARS: usize = 80;

/// The Rise course data in the package, if it has any: its path and JSON.
pub(crate) fn detect(pkg: &Package, notes: &mut Notes) -> Option<(String, Value)> {
    let rx = Regex::new(r#"(?s)^\s*__jsonp\(\s*"[^"]*"\s*,\s*"([^"]*)""#).expect("static regex");
    for p in pkg.paths().filter(|p| p.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case("runtime-data.js"))) {
        let Some(bytes) = pkg.get(p) else { continue };
        if bytes.len() as u64 > MAX_RUNTIME_BYTES {
            notes.push(format!("{p} is too large to read and was skipped."));
            continue;
        }
        let text = String::from_utf8_lossy(bytes);
        let Some(c) = rx.captures(&text) else {
            continue;
        };
        let b64: String = c[1].chars().filter(|c| !c.is_whitespace()).collect();
        let data = STANDARD.decode(b64).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).filter(|d| d["course"]["lessons"].is_array());
        match data {
            Some(d) => return Some((p.to_owned(), d)),
            None => notes.push(format!("{p} looks like Rise 360 course data but could not be read.")),
        }
    }
    None
}

/// The file name of a Rise image inside `assets/`.
fn image_key(img: &Value) -> &str {
    ["src", "key"].iter().map(|k| s(img, k)).find(|k| !k.is_empty() && !k.starts_with("rise/")).unwrap_or_else(|| s(img, "crushedKey"))
}

fn s<'v>(v: &'v Value, key: &str) -> &'v str {
    scormcraft_core::deadline::check();
    v[key].as_str().unwrap_or("")
}

fn arr<'v>(v: &'v Value, key: &str) -> &'v [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}

/// The text of some HTML, on one line.
fn plain(html: &str) -> String {
    scormcraft_core::deadline::check();
    if scormcraft_core::html_nests_too_deeply(html) {
        return String::new();
    }
    let text: String = Html::parse_fragment(html).root_element().text().collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Sentences of `text`, escaped, grouped into `<p>` blocks of at most [`MAX_PARA_CHARS`] characters.
fn paragraphs(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut n = 0;
    for sentence in text.split_inclusive(['.', '!', '?']) {
        let chars: Vec<char> = sentence.chars().collect();
        for part in chars.chunks(600) {
            let esc = model::escape(&part.iter().collect::<String>());
            // The second test keeps the escaped HTML under what a text block takes.
            if (n + part.len() > MAX_PARA_CHARS || cur.len() + esc.len() > 4000) && !cur.is_empty() {
                out.push(format!("<p>{}</p>", std::mem::take(&mut cur)));
                n = 0;
            }
            cur.push_str(&esc);
            n += part.len();
        }
    }
    if !cur.trim().is_empty() {
        out.push(format!("<p>{}</p>", cur.trim()));
    }
    out
}

pub(crate) fn build(pkg: &Package, path: &str, data: &Value, manifest: Option<Manifest>) -> Result<Built, ImportError> {
    let course = &data["course"];
    let manifest = manifest.unwrap_or(Manifest {
        version: ScormVersion::V12,
        schema_version: None,
        title: None,
        description: None,
        language: None,
        items: Vec::new(),
        resources: HashMap::new(),
        resource_order: Vec::new(),
        mastery: None,
        notes: Vec::new(),
    });
    let mut cx = Ctx {
        pkg,
        manifest: &manifest,
        locale: manifest.language.as_deref().map_or_else(|| "en".into(), model::locale_or_en),
        assets: AssetSink::default(),
        notes: manifest.notes.clone().into(),
        pools: Vec::new(),
        has_quiz: false,
        parsed: Vec::new(),
        parses: 0,
        work: 0,
        work_said: false,
    };
    if manifest.language.is_none() {
        cx.notes.push("Language not detected: set it in the course settings.");
    }
    let course_title = plain(s(course, "title"));
    let mut scenes = Vec::new();
    let mut total = 0;
    for lesson in arr(course, "lessons") {
        if scenes.len() >= build::MAX_SCENES || total >= build::MAX_IMPORT_SLIDES {
            cx.notes.push(format!("Import stopped at {} scenes and {total} slides; the remaining lessons were left out.", scenes.len()));
            break;
        }
        let lesson_title = plain(s(lesson, "title"));
        if s(lesson, "type") != "blocks" {
            if !arr(lesson, "items").is_empty() {
                cx.notes.push(format!("Rise lesson \"{}\" is a {} lesson, which is not supported, and was left out.", model::clip(&lesson_title, 60), s(lesson, "type")));
            }
            continue;
        }
        let mut b = Lesson { cx: &mut cx, from: path, title: lesson_title.clone(), slides: Vec::new(), cur: Vec::new(), cur_title: None, unmapped: BTreeMap::new(), n: 0, block_no: 0, room: build::MAX_IMPORT_SLIDES - total, cut: false };
        for block in arr(lesson, "items") {
            if b.full() {
                break;
            }
            b.block_no += 1;
            b.block(block);
        }
        b.flush();
        let Lesson { mut slides, unmapped, room, cut, .. } = b;
        if cut || slides.len() > room {
            cx.notes.push(format!("Rise lesson \"{}\" is too long to import whole: what comes after its first {} slides was left out.", model::clip(&lesson_title, 60), slides.len().min(room)));
        }
        slides.truncate(room);
        total += slides.len();
        for (kind, (count, kept)) in unmapped {
            let lesson = model::clip(&lesson_title, 60);
            cx.notes.push(match kept {
                true if kind.starts_with("interactive/") => format!("Rise block \"{kind}\" (x{count}) in \"{lesson}\" was kept as titled sections: all its text is there, without the interaction."),
                true => format!("Rise block \"{kind}\" (x{count}) in \"{lesson}\" has no native equivalent; its text and media were kept as plain content."),
                false => format!("Rise block \"{kind}\" (x{count}) in \"{lesson}\" has no native equivalent; it was left out."),
            });
        }
        build::push_scene(&mut cx.notes, &mut scenes, &lesson_title, slides);
    }
    if scenes.is_empty() {
        return Err(ImportError::Empty);
    }
    let look = Look::read(&mut cx, path, data);
    cx.notes.push(
        "Rise lessons scroll vertically; here each lesson is a set of fixed slides cut at the \"continue\" dividers, so the page rhythm differs. Navigation, \"continue\" gating, completion rules, block animations and per-block backgrounds are not reproduced.",
    );
    let description = Some(plain(s(course, "description")));
    let mut course = model::course(model::Draft { title: course_title.clone(), description, locale: cx.locale.clone(), scenes, pools: Vec::new(), pass_percent: None, has_quiz: cx.has_quiz });
    look.apply(&mut cx, &mut course, &course_title);
    Ok(Built { course, assets: cx.assets.into_assets(), notes: cx.notes })
}

/// The Rise course's look: colour, fonts, cover and logo.
struct Look {
    /// `#rrggbb`.
    color: String,
    rounded: bool,
    hide_cover: bool,
    /// Percent of the cover picture covered by the colour veil.
    alpha: f64,
    heading: String,
    body: String,
    /// Font registry entries of the two typefaces.
    fonts: serde_json::Map<String, Value>,
    cover: Option<String>,
    logo: Option<(String, f64, f64)>,
}

impl Look {
    fn read(cx: &mut Ctx, from: &str, data: &Value) -> Self {
        let course = &data["course"];
        let theme = &course["theme"];
        let hex = |c: &str| Some(c.trim()).filter(|c| c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|d| d.is_ascii_hexdigit())).map(str::to_ascii_lowercase);
        let color = hex(s(theme, "colorAccent")).or_else(|| hex(s(course, "color"))).unwrap_or_else(|| "#0066cc".into());
        let mut fonts = serde_json::Map::new();
        let dir = from.rsplit_once('/').map_or(String::new(), |(d, _)| format!("{d}/"));
        let mut face = |cx: &mut Ctx, name: &str| -> String {
            if name.is_empty() || name.chars().count() > 255 {
                return "Inter".to_owned();
            }
            let mut got = false;
            for f in arr(data, "fonts").iter().filter(|f| s(f, "name") == name) {
                let font_file = |p: &String| p.starts_with(&format!("{dir}lib/fonts/")) && p.rsplit_once('.').is_some_and(|(_, e)| ["woff", "woff2", "ttf", "otf"].iter().any(|x| e.eq_ignore_ascii_case(x)));
                let Some(url) = Package::resolve_ref(from, &format!("lib/fonts/{}", s(f, "key"))).filter(font_file).and_then(|p| cx.assets.intern(cx.pkg, &p)) else { continue };
                let weight = s(f, "weight").parse::<u16>().ok().filter(|w| (100..=900).contains(w) && w % 100 == 0).unwrap_or(400);
                let italic = s(f, "style") == "italic";
                let key: String = format!("{name}-{weight}{}", if italic { "-italic" } else { "" }).chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).take(80).collect();
                let entry = serde_json::json!({ "id": model::new_id("font"), "family": name, "source": "uploaded", "weights": [weight.to_string()], "italic": italic, "url": url, "fallback": "sans-serif" });
                fonts.insert(key, entry);
                got = true;
            }
            if !got {
                cx.notes.push(format!("Font {name} not available in the package, used Inter."));
            }
            if got { name.to_owned() } else { "Inter".to_owned() }
        };
        let heading = face(cx, s(course, "headingTypeface"));
        let body = if s(course, "bodyTypeface") == s(course, "headingTypeface") { heading.clone() } else { face(cx, s(course, "bodyTypeface")) };
        let mut lesson = Lesson { cx, from, title: String::new(), slides: Vec::new(), cur: Vec::new(), cur_title: None, unmapped: BTreeMap::new(), n: 0, block_no: 0, room: 0, cut: false };
        let hide_cover = theme["hideCoverPage"].as_bool().unwrap_or(false);
        let cover_img = &course["coverImage"]["media"]["image"];
        let cover = (!hide_cover && cover_img.is_object()).then(|| lesson.asset(image_key(cover_img), "Cover image", Kind::Image)).flatten();
        let logo_img = &course["media"]["image"];
        let logo = (!hide_cover && logo_img.is_object()).then(|| lesson.asset(image_key(logo_img), "Logo", Kind::Image)).flatten().map(|src| {
            let (w, h) = (logo_img["width"].as_f64().unwrap_or(140.0), logo_img["height"].as_f64().unwrap_or(105.0));
            let scale = (140.0 / w.max(1.0)).min(90.0 / h.max(1.0));
            (src, (w * scale).round().max(1.0), (h * scale).round().max(1.0))
        });
        let alpha = theme["coverImageAlpha"].as_f64().or_else(|| course["coverImage"]["alpha"].as_f64()).unwrap_or(50.0).clamp(0.0, 100.0);
        Look { color, rounded: s(theme, "blockCorners") != "SQUARE", hide_cover, alpha, heading, body, fonts, cover, logo }
    }

    /// Fonts, title colour, picture corners and button colours of blocks.
    fn style(&self, blocks: &mut [Value]) {
        for b in blocks {
            match b["type"].as_str() {
                Some("text") => {
                    let is_title = b["style"]["fontSize"].as_f64() == Some(model::TITLE_FONT);
                    b["style"]["fontFamily"] = if is_title { "var(--pd-font-heading)" } else { "var(--pd-font-body)" }.into();
                    if is_title {
                        b["style"]["color"] = self.color.clone().into();
                    }
                }
                // A tab not shown is pale with the accent as its text; the shown tab and Submit are solid.
                Some("button") => {
                    let pale = b["name"] == "tab";
                    b["fill"] = if pale { mix(&self.color, "#ffffff", 0.88) } else { self.color.clone() }.into();
                    if pale {
                        b["style"]["color"] = self.color.clone().into();
                    }
                }
                Some("image" | "video") if self.rounded => b["border"] = serde_json::json!({ "width": 0, "color": "#000000", "style": "solid", "radius": 12 }),
                _ => {}
            }
        }
    }

    /// Theme, fonts, cover slide and title/media styling on the built course.
    fn apply(self, cx: &mut Ctx, course: &mut Value, title: &str) {
        let (white, locale) = ("#ffffff", cx.locale.clone());
        course["theme"] = serde_json::json!({
            "id": "rise-import", "name": "Rise",
            "colors": { "primary": self.color, "accent": self.color, "secondary": mix(&self.color, "#000000", 0.35), "background": white, "surface": mix(&self.color, white, 0.93), "text": "#333333", "textLight": "#666666" },
            "fonts": { "heading": self.heading, "body": self.body },
        });
        course["fonts"] = Value::Object(self.fonts.clone());
        for scene in course["scenes"].as_array_mut().into_iter().flatten() {
            for slide in scene["slides"].as_array_mut().into_iter().flatten() {
                if let Some(blocks) = slide.get_mut("blocks").and_then(Value::as_array_mut) {
                    self.style(blocks);
                }
                for layer in slide.get_mut("layers").and_then(Value::as_array_mut).into_iter().flatten() {
                    if let Some(blocks) = layer.get_mut("blocks").and_then(Value::as_array_mut) {
                        self.style(blocks);
                    }
                }
            }
        }
        if self.hide_cover {
            return;
        }
        let mut blocks = Vec::new();
        let mut t = model::centered(model::title_block(&locale, title));
        t.base.position = scormcraft_core::schema::Position { x: model::MARGIN, y: 200.0 };
        t.base.size = scormcraft_core::schema::Size { width: model::CONTENT_W, height: 320.0 };
        if let scormcraft_core::schema::BlockKind::Text { style, .. } = &mut t.kind {
            style.font_size = 56.0;
            style.color = scormcraft_core::Color::hex(white);
            style.vertical_align = scormcraft_core::schema::VerticalAlign::Center;
            style.font_family = "var(--pd-font-heading)".into();
        }
        blocks.push(t);
        if let Some(b) = self.logo.as_ref().and_then(|(src, w, h)| model::image_block(&locale, src, "Logo", 40.0, *w, *h)) {
            let mut b = b;
            b.base.position.x = model::MARGIN / 2.0;
            b.base.fill = Some(scormcraft_core::Color::hex(white));
            blocks.push(b);
        }
        let mut layers = Vec::new();
        if let Some(src) = &self.cover {
            layers.push(serde_json::json!({ "kind": "image", "src": src, "fit": "cover" }));
        }
        layers.push(serde_json::json!({ "kind": "color", "value": self.color, "opacity": if self.cover.is_some() { self.alpha / 100.0 } else { 1.0 } }));
        let mut slide = model::content_slide(title, &blocks, None);
        slide["backgroundStack"] = serde_json::json!({ "layers": layers, "mode": "replace" });
        if let Some(first) = course["scenes"][0]["slides"].as_array_mut() {
            if first.len() >= scormcraft_core::limits::MAX_ITEMS {
                first.pop();
                cx.notes.push(format!("The first scene's last slide was left out to make room for the cover slide (at most {} slides a scene).", scormcraft_core::limits::MAX_ITEMS));
            }
            first.insert(0, slide);
        }
        if self.cover.is_none() {
            cx.notes.push("The course has no cover picture: the cover slide is the plain main colour.");
        }
    }
}

/// `a` moved `t` of the way towards `b`, as `#rrggbb`.
fn mix(a: &str, b: &str, t: f64) -> String {
    let ch = |h: &str, i: usize| f64::from(u8::from_str_radix(&h[1 + 2 * i..3 + 2 * i], 16).unwrap_or(0));
    format!("#{}", (0..3).map(|i| format!("{:02x}", (ch(a, i) + (ch(b, i) - ch(a, i)) * t).round() as u8)).collect::<String>())
}

/// Blocks of one lesson, gathered into slides.
struct Lesson<'c, 'a> {
    cx: &'c mut Ctx<'a>,
    /// The data file, which media paths are relative to.
    from: &'c str,
    title: String,
    slides: Vec<Value>,
    cur: Vec<Piece>,
    cur_title: Option<String>,
    /// Rise block kind to how many were seen and whether anything was kept.
    unmapped: BTreeMap<String, (usize, bool)>,
    /// Content slides closed so far, for their names.
    n: usize,
    /// The block being read, counted from 1, for notes.
    block_no: usize,
    /// Slides this lesson may still make, of all the import may.
    room: usize,
    /// Something was left out for want of room.
    cut: bool,
}

impl Lesson<'_, '_> {
    /// Whether the lesson has made all the slides it may; notes that more was left.
    fn full(&mut self) -> bool {
        let full = self.slides.len() >= self.room;
        self.cut |= full;
        full
    }

    /// Whether the slides being built may take another piece.
    fn takes_more(&mut self) -> bool {
        let more = self.cur.len() < html::MAX_PIECES;
        self.cut |= !more;
        more
    }

    /// Close the slide being built.
    fn flush(&mut self) {
        if self.cur.is_empty() && self.cur_title.is_none() {
            return;
        }
        self.n += 1;
        let name = self.cur_title.take().unwrap_or_else(|| if self.n == 1 { self.title.clone() } else { format!("{} {}", self.title, self.n) });
        let pieces = std::mem::take(&mut self.cur);
        if self.full() {
            return;
        }
        let (slides, full) = html::layout(&self.cx.locale, &name, pieces, self.room - self.slides.len());
        self.cut |= full;
        self.slides.extend(slides);
    }

    fn text(&mut self, html: &str) -> bool {
        if html.trim().is_empty() || !self.takes_more() {
            return false;
        }
        let (mut pieces, too_long) = html::fragment(self.cx, self.from, html);
        if too_long {
            // shortcut: a text too long for one block is rebuilt from its plain text (links and inline formatting are lost); its pictures stay.
            let parts = paragraphs(&plain(html));
            self.note_split(parts.len());
            pieces.retain(|p| !matches!(p, Piece::Text { .. }));
            pieces.extend(parts.iter().flat_map(|p| html::fragment(self.cx, self.from, p).0));
        }
        let got = !pieces.is_empty();
        self.cur.extend(pieces);
        got
    }

    fn note_split(&mut self, parts: usize) {
        self.cx.notes.push(format!("Rise lesson \"{}\", block {}: a long text was split into {parts} text blocks.", model::clip(&self.title, 60), self.block_no));
    }

    /// Keep a file of the lesson's `assets/` folder, of the `want` kind; its placeholder.
    fn asset(&mut self, key: &str, what: &str, want: Kind) -> Option<String> {
        if key.trim().is_empty() {
            return None;
        }
        let dir = self.from.rsplit_once('/').map_or(String::new(), |(d, _)| format!("{d}/"));
        let found = Package::resolve_ref(self.from, &format!("assets/{key}"))
            .filter(|p| p.starts_with(&format!("{dir}assets/")) && build::classify_path(p) == want)
            .and_then(|p| self.cx.assets.intern(self.cx.pkg, &p));
        if found.is_none() {
            self.cx.notes.push(format!("{what} \"{}\" is not in the package and was left out.", model::clip(key, 80)));
        }
        found
    }

    /// An item's picture, video or audio.
    fn media(&mut self, media: &Value) -> bool {
        let mut got = false;
        if !self.takes_more() {
            return false;
        }
        if let Some(img) = media.get("image") {
            let key = image_key(img);
            // Rise's stock picture (sourcedFrom DEFAULT) is a placeholder: nothing to carry over, no note.
            let src = (!key.is_empty() && s(img, "sourcedFrom") != "DEFAULT").then(|| self.asset(key, "Image", Kind::Image)).flatten();
            if let Some(src) = src {
                self.cur.push(Piece::Image { src, alt: String::new() });
                got = true;
            }
        }
        for (field, kind, want) in [("video", MediaKind::Video, Kind::Video), ("audio", MediaKind::Audio, Kind::Audio)] {
            let Some(m) = media.get(field) else { continue };
            if let Some(src) = self.asset(s(m, "key"), "Media file", want) {
                self.cur.push(Piece::Media { kind, src });
                got = true;
            }
        }
        got
    }

    /// One entry of a block. `promote`: its heading may become the slide's title.
    fn item(&mut self, it: &Value, promote: bool) -> bool {
        // Interactive items (accordion, tabs...) read title, text, then picture.
        let media_last = !promote && it["description"].is_string();
        let mut got = false;
        if let Some(h) = ["heading", "title"].iter().map(|k| (*k, s(it, k))).find(|(_, h)| !plain(h).is_empty()) {
            let text = plain(h.1);
            if promote && self.cur.is_empty() && self.cur_title.is_none() && text.chars().count() <= MAX_TITLE_CHARS {
                self.cur_title = Some(text);
                got = true;
            } else if h.0 == "title" {
                got |= self.text(&format!("<p><strong>{}</strong></p>", model::escape(&text)));
            } else {
                got |= self.text(h.1);
            }
        }
        if it["media"].is_object() && !media_last {
            got |= self.media(&it["media"]);
        }
        for key in ["paragraph", "quote", "description", "caption", "author"] {
            got |= self.text(s(it, key));
        }
        if it["media"].is_object() && media_last {
            got |= self.media(&it["media"]);
        }
        got
    }

    fn block(&mut self, b: &Value) {
        let (ty, variant) = (s(b, "type"), s(b, "variant"));
        let items = arr(b, "items");
        match (ty, variant) {
            ("divider", "continue") => return self.flush(),
            ("divider", _) => return,
            ("knowledgeCheck", _) => return items.iter().for_each(|it| self.knowledge(it)),
            _ => {}
        }
        let got = if ty == "list" {
            let tag = if variant.contains("number") { "ol" } else { "ul" };
            // Each group holds as many lines as one text block fits.
            let mut groups: Vec<(String, usize)> = Vec::new();
            for t in items.iter().map(|it| plain(s(it, "paragraph"))).filter(|t| !t.is_empty()) {
                let t = model::clip(&t, 600);
                let (li, lines) = (format!("<li>{}</li>", model::escape(&t)), t.chars().count().div_ceil(html::CHARS_PER_LINE));
                match groups.last_mut() {
                    Some((g, l)) if *l + lines <= html::MAX_TEXT_LINES => {
                        g.push_str(&li);
                        *l += lines;
                    }
                    _ => groups.push((li, lines)),
                }
            }
            if groups.len() > 1 {
                self.note_split(groups.len());
            }
            groups.iter().fold(false, |got, (g, _)| self.text(&format!("<{tag}>{g}</{tag}>")) | got)
        } else if self.tabs(b) {
            return;
        } else {
            let promote = ty == "text" && matches!(variant, "heading" | "subheading" | "heading paragraph");
            items.iter().enumerate().fold(false, |got, (i, it)| self.item(it, promote && i == 0) | got)
        };
        if !got || !matches!(ty, "text" | "multimedia" | "list" | "quote" | "image") {
            let e = self.unmapped.entry(format!("{ty}/{variant}")).or_default();
            e.0 += 1;
            e.1 |= got;
        }
    }

    /// An accordion or tabs block of 2 to 8 items becomes one slide: a button per item and a
    /// layer per item that its button shows. `false` (nothing changed) when it does not fit that
    /// shape; the caller then keeps the items as titled text.
    fn tabs(&mut self, b: &Value) -> bool {
        let (items, variant) = (arr(b, "items"), s(b, "variant"));
        if s(b, "type") != "interactive" || !matches!(variant, "accordion" | "tabs") || !(2..=8).contains(&items.len()) {
            return false;
        }
        let (prior, notes) = (std::mem::take(&mut self.cur), self.cx.notes.mark());
        let mut tabs = Vec::new();
        for it in items {
            let label = plain(s(it, "title"));
            self.item(it, false);
            let pieces = std::mem::take(&mut self.cur);
            let blocks = (!label.is_empty()).then(|| html::place(&self.cx.locale, pieces, model::TAB_CONTENT_Y)).flatten();
            match blocks {
                Some(blocks) => tabs.push(model::Tab { label, blocks }),
                None => break,
            }
        }
        // The slide's title: the heading just before the block, when nothing else is waiting.
        let name = if prior.is_empty() { self.cur_title.clone() } else { None };
        let title = name.clone().unwrap_or_else(|| self.title.clone());
        let built = (tabs.len() == items.len()).then(|| model::tabs_slide(&self.cx.locale, &title, &title, tabs)).flatten();
        self.cur = prior;
        let lesson = model::clip(&self.title, 60);
        let Some(slide) = built else {
            self.cx.notes.back_to(notes);
            self.cx.notes.push(format!("Rise block \"interactive/{variant}\" in \"{lesson}\" has too much text or labels too long for buttons and layers; it was kept as titled sections."));
            return false;
        };
        if name.is_some() {
            self.cur_title = None;
        }
        self.flush();
        self.slides.push(slide);
        self.cx.notes.push(format!("Rise block \"interactive/{variant}\" in \"{lesson}\" became a slide with a button and a layer per item."));
        true
    }

    /// A multiple-choice or multiple-response question becomes a quiz slide;
    /// any other kind keeps its prompt and answers as text.
    fn knowledge(&mut self, it: &Value) {
        if self.full() {
            return;
        }
        let prompt = plain(s(it, "title"));
        let answers = arr(it, "answers");
        let choices: Vec<Choice> = answers
            .iter()
            .map(|a| Choice { text: plain(s(a, "title")), correct: a["correct"].as_bool().unwrap_or(false), feedback: Some(plain(s(a, "feedback"))).filter(|f| !f.is_empty()) })
            .collect();
        let correct = choices.iter().filter(|c| c.correct).count();
        if matches!(s(it, "type"), "MULTIPLE_CHOICE" | "MULTIPLE_RESPONSE") && (2..=50).contains(&choices.len()) && choices.iter().all(|c| !c.text.is_empty()) && correct >= 1 && !prompt.is_empty() {
            let locale = self.cx.locale.clone();
            let texts: Vec<String> = choices.iter().map(|c| c.text.clone()).collect();
            let q = model::multiple_choice(&Stem { locale: &locale, prompt: &prompt, correct_feedback: None, incorrect_feedback: None }, choices, correct > 1 || s(it, "type") == "MULTIPLE_RESPONSE");
            let name = if self.cur.is_empty() { self.cur_title.take() } else { None };
            self.flush();
            let slide_name = name.clone().unwrap_or_else(|| model::clip(&prompt, 80));
            let slide = model::placed_quiz_slide(&locale, &slide_name, name.as_deref(), &prompt, &texts, &q).unwrap_or_else(|| {
                self.cx.notes.push(format!("Rise lesson \"{}\": the question \"{}\" is too long to be asked on the slide; it is in the question panel.", model::clip(&self.title, 60), model::clip(&prompt, 60)));
                model::quiz_slide(&slide_name, &q)
            });
            self.slides.push(slide);
            self.cx.has_quiz = true;
            return;
        }
        let list: String = choices.iter().map(|c| format!("<li>{}</li>", model::escape(&c.text))).collect();
        let kept = self.text(&format!("<p>{}</p><ul>{list}</ul>", model::escape(&prompt)));
        let e = self.unmapped.entry(format!("knowledgeCheck/{}", s(it, "type"))).or_default();
        e.0 += 1;
        e.1 |= kept;
    }
}

#[cfg(test)]
mod tests {
    use scormcraft_core::schema::{BlockKind, SlideKind, TriggerAction, TriggerEvent};
    use serde_json::json;

    use super::*;
    use crate::archive::testing::zip_of;

    fn runtime(data: &Value) -> Vec<u8> {
        format!("__jsonp(\"runtime-data.js\",\"{}\")", STANDARD.encode(serde_json::to_vec(data).unwrap())).into_bytes()
    }

    fn block(ty: &str, variant: &str, items: Value) -> Value {
        json!({ "id": "b", "type": ty, "family": ty, "variant": variant, "items": items })
    }

    #[test]
    fn a_rise_package_becomes_slides_a_quiz_and_media() {
        let blocks = vec![
            block(
                "text",
                "heading paragraph",
                json!([{ "heading": "<div><p><strong>Intro</strong></p></div>", "paragraph": "<div><p style=\"color:red\">Hello <em>there</em></p><script>x()</script></div>" }]),
            ),
            block("multimedia", "video", json!([{ "media": { "video": { "key": "my%20clip.mp4" } }, "caption": "<p>Watch</p>" }])),
            block("list", "numbered", json!([{ "paragraph": "<p>one</p>" }, { "paragraph": "<p>two</p>" }])),
            block("divider", "continue", json!([{ "type": "completeBlock" }])),
            block("interactive", "accordion", json!([{ "title": "Open", "description": "<p>Inside</p>" }])),
            block(
                "knowledgeCheck",
                "multiple choice",
                json!([{ "type": "MULTIPLE_CHOICE", "title": "<p>Which?</p>", "answers": [
                { "title": "A", "correct": false, "feedback": "no" }, { "title": "B", "correct": true, "feedback": "" }] }]),
            ),
            block("gallery", "carousel", json!([{ "nothing": 1 }])),
        ];
        let data = json!({ "labelSet": { "iso639Code": "it" }, "course": { "title": "Corso", "description": "<p>Desc</p>",
            "lessons": [{ "type": "blocks", "title": "Lezione", "items": blocks }, { "type": "section", "title": "Sec", "items": [] }] } });
        let z = zip_of(&[
            ("scormcontent/runtime-data.js", &runtime(&data)),
            ("scormcontent/assets/my clip.mp4", b"video"),
            ("imsmanifest.xml", b"<manifest><organizations><organization><title>T</title></organization></organizations></manifest>"),
        ]);
        let got = crate::import(&z).unwrap();
        assert_eq!(got.course.metadata.language.as_str(), "en");
        assert!(got.notes.iter().any(|n| n.contains("Language not detected")));
        assert_eq!(got.assets.len(), 1);
        assert_eq!(got.assets[0].mime_type, "video/mp4");
        let slides: Vec<_> = got.course.slides().collect();
        assert_eq!(slides.iter().filter(|s| s.kind != SlideKind::Content).count(), 1, "one quiz slide");
        assert_eq!(slides[1].base.name, "Intro");
        assert!(slides[1].base.blocks.iter().any(|b| matches!(b.kind, BlockKind::Video { .. })));
        let json = serde_json::to_string(&got.course).unwrap();
        assert!(json.contains("<li>two</li>") && json.contains("Inside") && !json.contains("<script") && !json.contains("color:red"), "{json}");
        let notes = got.notes.join("\n");
        assert!(notes.contains("interactive/accordion") && notes.contains("gallery/carousel") && notes.contains("it was left out"), "{notes}");
    }

    #[test]
    fn the_rise_look_becomes_theme_fonts_and_a_cover() {
        let data = json!({ "fonts": [{ "name": "Oswald", "key": "Oswald-Bold.woff", "style": "normal", "weight": "700" }], "course": { "title": "Corso", "color": "#285f9f", "headingTypeface": "Oswald", "bodyTypeface": "Comic",
            "theme": { "colorAccent": "#285f9f", "blockCorners": "ROUNDED", "coverImageAlpha": 50 },
            "media": { "image": { "key": "rise/x/l.png", "crushedKey": "logo%201.png", "width": 93, "height": 70 } },
            "coverImage": { "media": { "image": { "key": "rise/x/c.jpg", "crushedKey": "cover.jpg" } } },
            "lessons": [{ "type": "blocks", "title": "L", "items": [block("text", "heading paragraph", json!([{ "heading": "<p>Hi</p>", "paragraph": "<p>x</p>" }]))] }] } });
        let got = import_of(&data, &[("scormcontent/lib/fonts/Oswald-Bold.woff", b"f"), ("scormcontent/assets/logo 1.png", b"l"), ("scormcontent/assets/cover.jpg", b"c")]);
        let json = serde_json::to_string(&got.course).unwrap();
        assert!(json.contains("#285f9f") && json.contains("\"heading\":\"Oswald\"") && json.contains("\"body\":\"Inter\""), "{json}");
        let notes = got.notes.join("\n");
        assert!(notes.contains("Comic not available") && notes.contains("vertically"), "{notes}");
        let slides: Vec<_> = got.course.slides().collect();
        assert_eq!(slides[0].base.name, "Corso", "cover first");
        assert!(slides[0].base.background_stack.is_some() && slides[1].base.name == "Hi");
        assert_eq!(got.assets.len(), 3, "font, logo, cover: nothing pending");
        assert!(got.assets.iter().all(|a| json.contains(&a.placeholder)));
    }

    #[test]
    fn one_block_makes_no_more_slides_than_an_import_may_have() {
        let question = json!({ "type": "MULTIPLE_CHOICE", "title": "<p>Which?</p>", "answers": [{ "title": "A", "correct": true }, { "title": "B" }] });
        let questions = block("knowledgeCheck", "multiple choice", json!(vec![question; 20_000]));
        let picture = block("text", "paragraph", json!([{ "paragraph": "<img src=assets/a.png>".repeat(50_000) }]));
        let paragraphs = block("text", "paragraph", json!(vec![json!({ "paragraph": "<p>One</p>" }); 50_000]));
        for (what, b) in [("questions", questions), ("pictures", picture), ("paragraphs", paragraphs)] {
            let start = std::time::Instant::now();
            let got = import_of(&one_lesson(vec![b]), &[("scormcontent/assets/a.png", b"p")]);
            // The cover slide is added to what was imported.
            assert!(got.course.slides().count() <= build::MAX_IMPORT_SLIDES + 1, "{what}");
            assert!(got.notes.iter().any(|n| n.contains("too long to import whole") || n.contains("first 500 slides")), "{what}: {:?}", got.notes);
            assert!(start.elapsed().as_secs() < 10, "{what} took {:?}", start.elapsed());
        }
    }

    fn one_lesson(blocks: Vec<Value>) -> Value {
        json!({ "course": { "title": "C", "lessons": [{ "type": "blocks", "title": "L", "items": blocks }] } })
    }

    fn import_of(data: &Value, extra: &[(&str, &[u8])]) -> crate::Imported {
        let rt = runtime(data);
        let mut files: Vec<(&str, &[u8])> =
            vec![("scormcontent/runtime-data.js", &rt), ("imsmanifest.xml", b"<manifest><organizations><organization><title>T</title></organization></organizations></manifest>")];
        files.extend_from_slice(extra);
        crate::import(&zip_of(&files)).unwrap()
    }

    #[test]
    fn every_interactive_item_keeps_its_title_text_and_order() {
        let long = |n: &str| format!("<p>{n} {}</p>", "testo ".repeat(200)); // too much for a layer
        let items = json!([
            { "title": "Primo", "description": long("uno"), "media": { "image": { "key": "x.jpg", "sourcedFrom": "DEFAULT" } } },
            { "title": "Secondo", "description": long("due") },
            { "title": "Terzo", "description": long("tre") }]);
        let got = import_of(&one_lesson(vec![block("interactive", "accordion", items)]), &[]);
        let names: Vec<_> = got.course.slides().map(|s| s.base.name.to_string()).collect();
        let json = serde_json::to_string(&got.course).unwrap();
        let at = |k: &str| json.find(k).unwrap_or_else(|| panic!("{k} missing: {json}"));
        let order = ["<strong>Primo</strong>", "uno testo", "<strong>Secondo</strong>", "due testo", "<strong>Terzo</strong>", "tre testo"].map(at);
        assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?}");
        assert!(!got.notes.iter().any(|n| n.contains("not in the package")), "{:?}", got.notes);
        assert!(got.notes.iter().any(|n| n.contains("titled sections")), "{:?}", got.notes);
        assert!(got.course.slides().all(|s| s.base.layers.is_empty()));
        assert_eq!(names[1], "L", "{names:?}");
    }

    fn tabs_block(variant: &str, n: usize) -> Value {
        let items: Vec<Value> = (1..=n).map(|i| json!({ "title": format!("Voce {i}"), "description": format!("<p>Testo {i}</p>") })).collect();
        block("interactive", variant, json!(items))
    }

    #[test]
    fn accordion_and_tabs_become_buttons_that_show_layers() {
        for (variant, n) in [("accordion", 3), ("tabs", 8)] {
            let blocks = vec![block("text", "heading", json!([{ "heading": "<h2>Sezione</h2>" }])), tabs_block(variant, n)];
            let got = import_of(&one_lesson(blocks), &[]);
            let slides: Vec<_> = got.course.slides().filter(|s| !s.base.layers.is_empty()).collect();
            assert_eq!(slides.len(), 1, "{variant}");
            let s = slides[0];
            assert_eq!(s.base.name, "Sezione");
            let buttons: Vec<_> = s.base.blocks.iter().filter(|b| matches!(b.kind, BlockKind::Button { .. })).collect();
            assert_eq!((buttons.len(), s.base.layers.len(), s.base.triggers.len()), (n, n, n + n * (n - 1)));
            assert!(s.base.layers.iter().enumerate().all(|(i, l)| l.visible == (i == 0) && l.hide_other_layers));
            let layer_ids: Vec<_> = s.base.layers.iter().map(|l| l.id.clone()).collect();
            // Each layer repeats the row (same places as the base buttons, own id), its own button solid.
            let mut all_ids = std::collections::HashSet::new();
            for (i, l) in s.base.layers.iter().enumerate() {
                let row: Vec<_> = l.blocks.iter().filter(|b| matches!(b.kind, BlockKind::Button { .. })).collect();
                assert_eq!(row.len(), n);
                for (j, b) in row.iter().enumerate() {
                    assert_eq!((b.base.position, b.base.size), (buttons[j].base.position, buttons[j].base.size));
                    assert!(all_ids.insert(b.id().clone()));
                    assert_eq!(b.base.name.as_deref() == Some("tab-active"), j == i);
                    if j != i {
                        let t = s.base.triggers.iter().find(|t| matches!(&t.event, TriggerEvent::Click { target_id } if target_id == b.id())).expect("trigger on layer button");
                        assert!(matches!(&t.actions[..], [TriggerAction::ShowLayer { layer_id }] if layer_id == &layer_ids[j]));
                    }
                }
            }
            for (i, b) in buttons.iter().enumerate() {
                let t = s.base.triggers.iter().find(|t| matches!(&t.event, TriggerEvent::Click { target_id } if target_id == b.id())).expect("trigger on base button");
                assert!(matches!(&t.actions[..], [TriggerAction::ShowLayer { layer_id }] if layer_id == &layer_ids[i]));
            }
            let json = serde_json::to_string(&s.base.layers).unwrap();
            assert!(json.contains(&format!("Testo {n}")) && json.contains("<strong>Voce 1</strong>"));
            assert!(got.notes.iter().any(|n| n.contains("a button and a layer per item")), "{:?}", got.notes);
            // Everything stays on the stage.
            for b in s.base.blocks.iter().chain(s.base.layers.iter().flat_map(|l| &l.blocks)) {
                let (p, z) = (b.base.position, b.base.size);
                assert!(p.x >= 0.0 && p.y >= 0.0 && p.x + z.width <= model::STAGE_W && p.y + z.height <= model::BODY_END + 40.0, "{p:?} {z:?}");
            }
        }
    }

    #[test]
    fn too_many_or_too_long_items_stay_titled_text() {
        let nine = import_of(&one_lesson(vec![tabs_block("accordion", 9)]), &[]);
        assert!(nine.course.slides().all(|s| s.base.layers.is_empty()));
        assert!(nine.notes.iter().any(|n| n.contains("titled sections")), "{:?}", nine.notes);
        let long_label = Value::Array(vec![json!({ "title": "Un titolo molto molto lungo che non entra in un pulsante di otto", "description": "<p>x</p>" }); 8]);
        let got = import_of(&one_lesson(vec![block("interactive", "tabs", long_label)]), &[]);
        assert!(got.course.slides().all(|s| s.base.layers.is_empty()));
        assert!(got.notes.iter().any(|n| n.contains("labels too long")), "{:?}", got.notes);
    }

    #[test]
    fn a_quiz_is_asked_on_its_slide_below_its_text() {
        let answers: Vec<Value> = (1..=4).map(|i| json!({ "title": format!("Risposta {i} {}", "lunga ".repeat(i * 4)), "correct": i == 2 })).collect();
        let mut kc = json!([{ "type": "MULTIPLE_CHOICE", "title": "<p>Quale?</p>", "answers": answers }]);
        let blocks = vec![block("text", "heading", json!([{ "heading": "<h2>Verifica</h2>" }])), block("knowledgeCheck", "mc", kc.clone())];
        kc[0]["type"] = "MULTIPLE_RESPONSE".into();
        let multi = vec![block("knowledgeCheck", "mc", kc)];
        for blocks in [blocks, multi] {
            let got = import_of(&one_lesson(blocks), &[]);
            let s = got.course.slides().find(|s| s.kind != SlideKind::Content).unwrap();
            let SlideKind::Quiz { question } = &s.kind else { panic!() };
            let place = question.base.placement.as_ref().expect("placed");
            assert_eq!(place.choices.len(), 4);
            let texts: Vec<_> = s.base.blocks.iter().filter(|b| matches!(b.kind, BlockKind::Text { .. })).collect();
            let text_end = texts.iter().map(|b| b.base.position.y + b.base.size.height).fold(0.0, f64::max);
            assert!(place.choices[0].position.y >= text_end, "answers start under the question text");
            for w in place.choices.windows(2) {
                assert!(w[0].position.y + w[0].size.height <= w[1].position.y, "no overlap");
            }
            for c in &place.choices {
                assert!(c.position.x >= 0.0 && c.position.x + c.size.width <= model::STAGE_W && c.position.y + c.size.height <= model::BODY_END);
            }
            let submit = s.base.blocks.iter().find_map(|b| match &b.kind { BlockKind::Button { action, .. } => action.as_ref(), _ => None });
            assert!(submit.is_some_and(|a| a.kind == scormcraft_core::schema::ButtonActionType::Submit));
        }
    }

    #[test]
    fn a_quiz_too_big_for_the_slide_stays_in_the_panel() {
        let answers: Vec<Value> = (1..=12).map(|i| json!({ "title": format!("Risposta {i}"), "correct": i == 1 })).collect();
        let got = import_of(&one_lesson(vec![block("knowledgeCheck", "mc", json!([{ "type": "MULTIPLE_CHOICE", "title": "Q?", "answers": answers }]))]), &[]);
        let s = got.course.slides().find(|s| s.kind != SlideKind::Content).unwrap();
        assert!(matches!(&s.kind, SlideKind::Quiz { question } if question.base.placement.is_none()) && s.base.blocks.is_empty());
        assert!(got.notes.iter().any(|n| n.contains("question panel")), "{:?}", got.notes);
    }

    #[test]
    fn long_lists_and_paragraphs_are_split_not_dropped() {
        let items: Vec<Value> = (0..300).map(|i| json!({ "paragraph": format!("<p>item number {i} with some padding text</p>") })).collect();
        let long = "Una frase abbastanza lunga. ".repeat(400);
        let got = import_of(&one_lesson(vec![block("list", "bullet", json!(items)), block("text", "paragraph", json!([{ "paragraph": format!("<p>{long}</p>") }]))]), &[]);
        let json = serde_json::to_string(&got.course).unwrap();
        assert!(json.contains("item number 299") && json.contains("Una frase"), "dropped");
        assert!(got.notes.iter().any(|n| n.contains("\"L\", block 1") && n.contains("split")), "{:?}", got.notes);
        assert!(got.notes.iter().any(|n| n.contains("block 2") && n.contains("split")), "{:?}", got.notes);
    }

    /// Every block of every slide ends inside the slide's body area.
    fn assert_fits(got: &crate::Imported) {
        for s in got.course.slides() {
            for b in s.base.blocks.iter().filter(|b| matches!(b.kind, BlockKind::Text { .. })) {
                assert!(b.base.position.y + b.base.size.height <= model::BODY_END + 0.5 || b.base.position.y < model::BODY_Y, "{} + {}", b.base.position.y, b.base.size.height);
            }
        }
    }

    #[test]
    fn split_texts_and_lists_fit_the_slide() {
        let items: Vec<Value> = (0..40).map(|i| json!({ "paragraph": format!("<p>{i} {}</p>", "long item ".repeat(30)) })).collect();
        let long = "Una frase abbastanza lunga. ".repeat(400);
        let with_link = format!("<p>{long} <a href=\"https://x.test/\">link</a></p>");
        let got = import_of(&one_lesson(vec![block("list", "bullet", json!(items)), block("text", "paragraph", json!([{ "paragraph": with_link }]))]), &[]);
        assert_fits(&got);
        assert!(!got.notes.iter().any(|n| n.contains("left out")), "{:?}", got.notes);
        assert!(serde_json::to_string(&got.course).unwrap().contains("39 long item"));
    }

    #[test]
    fn a_full_first_scene_still_gets_its_cover() {
        let blocks: Vec<Value> = (0..600).flat_map(|i| [block("text", "paragraph", json!([{ "paragraph": format!("<p>s{i}</p>") }])), block("divider", "continue", json!([{}]))]).collect();
        let mut data = one_lesson(blocks);
        data["course"]["fonts"] = json!([]);
        data["course"]["headingTypeface"] = json!("x".repeat(300));
        let got = import_of(&data, &[]);
        assert_eq!(got.course.scenes[0].slides.len(), 500);
        assert!(got.notes.iter().any(|n| n.contains("make room for the cover")), "{:?}", got.notes);
    }

    #[test]
    fn one_correct_answer_of_a_multiple_response_stays_multiple() {
        let q = block("knowledgeCheck", "mr", json!([{ "type": "MULTIPLE_RESPONSE", "title": "Which?", "answers": [{ "title": "A", "correct": true }, { "title": "B", "correct": false }] }]));
        let got = import_of(&one_lesson(vec![q]), &[]);
        assert!(serde_json::to_string(&got.course).unwrap().contains("\"allowMultiple\":true"));
    }

    #[test]
    fn fonts_stay_in_the_fonts_folder_and_a_hidden_cover_is_not_read() {
        let data = json!({ "fonts": [{ "name": "Evil", "key": "../../assets/secret.png" }, { "name": "Evil", "key": "x.js" }], "course": { "title": "C", "headingTypeface": "Evil", "bodyTypeface": "Evil",
            "theme": { "hideCoverPage": true }, "coverImage": { "media": { "image": { "crushedKey": "cover.jpg" } } },
            "lessons": [{ "type": "blocks", "title": "L", "items": [block("text", "paragraph", json!([{ "paragraph": "<p>x</p>" }]))] }] } });
        let got = import_of(&data, &[("scormcontent/assets/secret.png", b"s"), ("scormcontent/lib/fonts/x.js", b"j")]);
        assert!(got.assets.is_empty(), "{}", got.assets.len());
        assert!(!got.notes.iter().any(|n| n.contains("Cover image")), "{:?}", got.notes);
    }

    #[test]
    fn quiz_takes_pending_title_and_slides_are_numbered_without_gaps() {
        let q = |t: &str, answers: Value| block("knowledgeCheck", "mc", json!([{ "type": "MULTIPLE_CHOICE", "title": t, "answers": answers }]));
        let ok = json!([{ "title": "A", "correct": true }, { "title": "B", "correct": false }]);
        let blocks = vec![
            block("text", "heading", json!([{ "heading": "<h2>Quiz time</h2>" }])),
            q("Which?", ok.clone()),
            block("text", "paragraph", json!([{ "paragraph": "<p>a</p>" }])),
            block("divider", "continue", json!([{}])),
            block("text", "paragraph", json!([{ "paragraph": "<p>b</p>" }])),
            q("Empty answer?", json!([{ "title": "", "correct": true }, { "title": "B", "correct": false }])),
        ];
        let got = import_of(&one_lesson(blocks), &[]);
        let names: Vec<_> = got.course.slides().map(|s| s.base.name.to_string()).collect();
        assert_eq!(names.len(), 4, "{names:?}");
        assert!(names[0] == "C" && names[1].contains("Quiz time") && names[2] == "L" && names[3] == "L 2", "{names:?}");
    }

    #[test]
    fn assets_outside_the_folder_or_of_the_wrong_kind_are_refused() {
        let blocks = vec![
            block("text", "paragraph", json!([{ "paragraph": "<p>x</p>" }])),
            block("multimedia", "video", json!([{ "media": { "video": { "key": "../secret.mp4" } } }, { "media": { "video": { "key": "pic.png" } } }, { "media": { "video": { "key": "" } } }])),
        ];
        let got = import_of(&one_lesson(blocks), &[("scormcontent/secret.mp4", b"x"), ("scormcontent/assets/pic.png", b"x")]);
        assert!(got.assets.is_empty(), "{:?}", got.assets.len());
    }

    #[test]
    fn manifest_language_is_used_and_scenes_are_capped() {
        let lessons: Vec<Value> = (0..105).map(|i| json!({ "type": "blocks", "title": format!("L{i}"), "items": [block("text", "paragraph", json!([{ "paragraph": "<p>x</p>" }]))] })).collect();
        let data = json!({ "course": { "title": "C", "lessons": lessons } });
        let got = import_of(&data, &[]);
        assert_eq!(got.course.scenes.len(), 100);
        assert!(got.notes.iter().any(|n| n.contains("Import stopped")), "{:?}", got.notes);
    }

    #[test]
    fn a_rise_course_takes_the_language_asked_for() {
        let rt = runtime(&one_lesson(vec![block("text", "paragraph", json!([{ "paragraph": "<p>x</p>" }]))]));
        let z = zip_of(&[("scormcontent/runtime-data.js", &rt), ("imsmanifest.xml", b"<manifest><organizations><organization><title>T</title></organization></organizations></manifest>")]);
        let lang = |l, d| crate::import_with_language(&z, u64::MAX, l, d).unwrap().course.metadata.language.as_str().to_owned();
        assert_eq!((lang(None, None), lang(None, Some("es")), lang(Some("it"), Some("es"))), ("en".into(), "es".into(), "it".into()));
    }

    #[test]
    fn an_empty_rise_course_falls_back_to_the_manifest_path() {
        let rt = runtime(&json!({ "course": { "title": "C", "lessons": [] } }));
        let z = crate::build::tests::package(&[("a.html", b"<p>a</p>"), ("b.html", b"<p>b</p>"), ("scormcontent/runtime-data.js", &rt)]);
        assert!(crate::import(&z).unwrap().course.slides().count() > 0);
    }

    #[test]
    fn undecodable_rise_data_is_said_and_conversion_carries_on() {
        let z = crate::build::tests::package(&[("a.html", b"<p>a</p>"), ("b.html", b"<p>b</p>"), ("scormcontent/runtime-data.js", b"__jsonp(\"runtime-data.js\",\"!!\")")]);
        let got = crate::import(&z).unwrap();
        assert!(got.notes.iter().any(|n| n.contains("could not be read")), "{:?}", got.notes);
    }
}
