//! Static HTML pages (the typical SCO) become native slides.
//!
//! Headings, paragraphs, lists, tables and inline formatting turn into text
//! blocks; images, video and audio into media blocks. The markup is rebuilt
//! from a short allow-list of tags, so nothing from the page (scripts,
//! styles, event handlers) survives into a text block.
//!
//! A page that is more than static content (its own scripts, frames,
//! canvases, form controls) is *not* converted: [`convert`] says so and the
//! caller preserves the original page instead of guessing at its behaviour.

use std::rc::Rc;

use scraper::{ElementRef, Html, Node};
use serde_json::Value;

use crate::archive::Package;
use crate::build::Ctx;
use crate::model::{self, MediaKind};
use scormcraft_core::schema::Block;
use crate::xml;

/// Result of trying to convert one page.
pub(crate) enum Outcome {
    Slides(Vec<Value>),
    /// The page cannot be represented natively; the reason is for the notes.
    Preserve(String),
}

/// Characters per line of body text at the stage width, roughly.
pub(crate) const CHARS_PER_LINE: usize = 95;
pub(crate) const LINE_H: f64 = 33.0;
/// A text block is closed once it would grow past this height.
const MAX_TEXT_H: f64 = 440.0;
/// Lines of body text that fit one block (and so, with [`CHARS_PER_LINE`], the size of a text chunk).
pub(crate) const MAX_TEXT_LINES: usize = ((MAX_TEXT_H - GAP) / LINE_H) as usize;
/// Hard cap on one text block's HTML (the format allows 5000 characters).
const MAX_TEXT_HTML: usize = 4900;

const IMAGE_W: f64 = 640.0;
const IMAGE_H: f64 = 360.0;
const VIDEO_W: f64 = 720.0;
const VIDEO_H: f64 = 405.0;
const AUDIO_W: f64 = 560.0;
const AUDIO_H: f64 = 64.0;
pub(crate) const GAP: f64 = 16.0;

/// Calls and file names that mark a script as plain SCORM plumbing.
const SCORM_MARKERS: [&str; 10] = [
    "lmsinitialize",
    "lmsfinish",
    "lmscommit",
    "lmsgetvalue",
    "lmssetvalue",
    "api_1484_11",
    "apiwrapper",
    "scormfunctions",
    "pipwerks",
    "scorm",
];

pub(crate) enum Piece {
    Text { html: String, height: f64 },
    Image { src: String, alt: String },
    Media { kind: MediaKind, src: String },
}

/// A parsed page, kept so items that share a launch file parse it once.
pub(crate) struct Parsed {
    doc: Html,
    interactive: Option<String>,
}

/// Parsed pages kept at once; older ones are dropped first.
const PARSED_KEPT: usize = 4;

fn parsed(cx: &mut Ctx, path: &str) -> Result<Rc<Parsed>, String> {
    if let Some((_, p)) = cx.parsed.iter().find(|(k, _)| k == path) {
        return Ok(Rc::clone(p));
    }
    let Some(bytes) = cx.pkg.get(path) else {
        return Err(format!("{path} is missing from the package"));
    };
    let text = xml::decode(bytes);
    // The HTML parser's cost grows faster than the page does when elements
    // nest very deeply, so such a page is kept as it is, never parsed.
    if scormcraft_core::html_nests_too_deeply(&text) {
        return Err(format!("{path} nests its elements too deeply to convert"));
    }
    cx.parses += 1;
    let doc = Html::parse_document(&text);
    let interactive = interactive(&doc);
    let p = Rc::new(Parsed { doc, interactive });
    if cx.parsed.len() >= PARSED_KEPT {
        cx.parsed.remove(0);
    }
    cx.parsed.push((path.to_owned(), Rc::clone(&p)));
    Ok(p)
}

/// `room` is how many slides the import may still make; a page that needs
/// more is cut there.
pub(crate) fn convert(cx: &mut Ctx, title: &str, path: &str, room: usize) -> Outcome {
    let parsed = match parsed(cx, path) {
        Ok(p) => p,
        Err(why) => return Outcome::Preserve(why),
    };
    let doc = &parsed.doc;
    if let Some(why) = &parsed.interactive {
        return Outcome::Preserve(why.clone());
    }
    let body = doc.root_element().children().filter_map(ElementRef::wrap).find(|e| e.value().name() == "body").unwrap_or_else(|| doc.root_element());
    let page_title = if title.trim().is_empty() { page_title(doc, body) } else { title.trim().to_owned() };

    let mut w = Walk { cx, path, title: &page_title, html: String::new(), chars: 0, blocks: 0, open: 0, nest: 0, pieces: Vec::new(), notes: Vec::new(), too_long: false };
    w.walk(body);
    w.flush();
    let Walk { pieces, notes, too_long, cx, .. } = w;
    cx.notes.extend(notes);
    if too_long {
        return Outcome::Preserve(format!("{path} has a block of text too long to lay out"));
    }
    if pieces.is_empty() {
        return Outcome::Preserve(format!("{path} has no static content"));
    }
    let cut = pieces.len() >= MAX_PIECES;
    let (slides, full) = layout(&cx.locale, &page_title, pieces, room);
    if cut || full {
        cx.notes.push(format!("{path} is very long, so only its first {} slides were imported.", slides.len()));
    }
    Outcome::Slides(slides)
}

fn page_title(doc: &Html, body: ElementRef) -> String {
    let from_tag = |name: &str| doc.root_element().descendants().filter_map(ElementRef::wrap).find(|e| e.value().name() == name).map(|e| squash(&e.text().collect::<String>()));
    from_tag("title").filter(|t| !t.is_empty()).or_else(|| from_tag("h1")).filter(|t| !t.is_empty()).unwrap_or_else(|| {
        let _ = body;
        String::new()
    })
}

fn squash(s: &str) -> String {
    scormcraft_core::deadline::check();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Why the page needs to be kept as is, if it does.
fn interactive(doc: &Html) -> Option<String> {
    for el in doc.root_element().descendants().filter_map(ElementRef::wrap) {
        scormcraft_core::deadline::check();
        let v = el.value();
        match v.name() {
            "iframe" | "frame" | "frameset" | "object" | "embed" | "applet" | "canvas" | "select" | "textarea" | "button" => {
                return Some(format!("the page uses <{}>", v.name()));
            }
            "input" if !v.attr("type").is_some_and(|t| t.eq_ignore_ascii_case("hidden")) => {
                return Some("the page has form controls".into());
            }
            "script" => {
                let code = if let Some(src) = v.attr("src") { src.to_lowercase() } else { el.text().collect::<String>().to_lowercase() };
                if !code.trim().is_empty() && !SCORM_MARKERS.iter().any(|m| code.contains(m)) {
                    return Some("the page runs its own scripts".into());
                }
            }
            _ => {}
        }
    }
    None
}

/// Most texts, pictures and media files read from one page or Rise slide. No
/// more than about 14 fit a slide, so this is many times any real page.
pub(crate) const MAX_PIECES: usize = 5_000;

/// Most notes one page adds: a page can name any number of missing files.
const MAX_PAGE_NOTES: usize = 100;

/// Pages nested deeper than this are cut off.
const MAX_HTML_NEST: usize = 64;

struct Walk<'c, 'a> {
    cx: &'c mut Ctx<'a>,
    path: &'c str,
    title: &'c str,
    html: String,
    chars: usize,
    blocks: usize,
    /// Depth inside lists and tables, where a text block must not be split.
    open: usize,
    /// Elements being walked right now; bounded so hostile nesting stays shallow.
    nest: usize,
    pieces: Vec<Piece>,
    notes: Vec<String>,
    too_long: bool,
}

impl Walk<'_, '_> {
    fn height(&self) -> f64 {
        ((self.chars / CHARS_PER_LINE + self.blocks) as f64 * LINE_H + GAP).max(48.0)
    }

    fn flush(&mut self) {
        let html = std::mem::take(&mut self.html);
        let height = self.height().min(model::BODY_END - model::BODY_Y);
        self.chars = 0;
        self.blocks = 0;
        if html.trim().is_empty() || html.trim() == "<br>" {
            return;
        }
        if html.len() > MAX_TEXT_HTML {
            self.too_long = true;
            return;
        }
        self.pieces.push(Piece::Text { html, height });
    }

    /// Called after a paragraph-level element: close the block if it is full.
    fn end_block(&mut self) {
        self.blocks += 1;
        if self.open == 0 && (self.height() > MAX_TEXT_H || self.html.len() > MAX_TEXT_HTML * 3 / 4) {
            self.flush();
        }
    }

    fn line_break(&mut self) {
        let ends_block = ["</p>", "</ul>", "</ol>", "</table>", "<br>"].iter().any(|t| self.html.ends_with(t));
        if !self.html.is_empty() && !ends_block {
            self.html.push_str("<br>");
        }
    }

    /// Run `f` on a fresh buffer and return what it wrote.
    fn capture(&mut self, f: impl FnOnce(&mut Self)) -> String {
        let saved = std::mem::take(&mut self.html);
        f(self);
        std::mem::replace(&mut self.html, saved)
    }

    fn walk(&mut self, el: ElementRef) {
        if self.nest >= MAX_HTML_NEST {
            return;
        }
        self.nest += 1;
        self.walk_level(el);
        self.nest -= 1;
    }

    fn walk_level(&mut self, el: ElementRef) {
        for child in el.children() {
            scormcraft_core::deadline::check();
            match child.value() {
                Node::Text(t) => self.text(t),
                Node::Element(_) => {
                    if let Some(e) = ElementRef::wrap(child) {
                        self.element(e);
                    }
                }
                _ => {}
            }
        }
    }

    fn text(&mut self, t: &str) {
        let s = squash(t);
        let gap_before = t.starts_with(char::is_whitespace) && !self.html.is_empty() && !self.html.ends_with(' ') && !self.html.ends_with('>');
        if s.is_empty() {
            if gap_before {
                self.html.push(' ');
            }
            return;
        }
        if gap_before {
            self.html.push(' ');
        }
        self.chars += s.chars().count();
        self.html.push_str(&model::escape(&s));
        if t.ends_with(char::is_whitespace) {
            self.html.push(' ');
        }
    }

    fn element(&mut self, el: ElementRef) {
        if self.pieces.len() >= MAX_PIECES {
            return;
        }
        let v = el.value();
        let hidden = v.attr("hidden").is_some()
            || v.attr("style").is_some_and(|s| {
                let s: String = s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
                s.contains("display:none") || s.contains("visibility:hidden")
            });
        let name = v.name();
        if hidden || matches!(name, "script" | "style" | "head" | "noscript" | "template" | "svg" | "title" | "meta" | "link" | "map" | "area") {
            return;
        }
        match name {
            "br" => self.html.push_str("<br>"),
            "p" => {
                self.line_break_if_inline();
                self.html.push_str("<p>");
                self.walk(el);
                self.html.push_str("</p>");
                self.end_block();
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let text = squash(&el.text().collect::<String>());
                if text.is_empty() || text.eq_ignore_ascii_case(self.title) {
                    return;
                }
                self.line_break_if_inline();
                let inner = self.capture(|w| w.walk(el));
                self.html.push_str(&format!("<p><strong>{}</strong></p>", strip_strong(&inner)));
                self.end_block();
            }
            "ul" | "ol" => {
                self.line_break_if_inline();
                self.open += 1;
                self.html.push_str(&format!("<{name}>"));
                self.walk(el);
                self.html.push_str(&format!("</{name}>"));
                self.open -= 1;
                self.end_block();
            }
            "li" => {
                self.html.push_str("<li>");
                self.walk(el);
                self.html.push_str("</li>");
                self.blocks += 1;
            }
            "table" => {
                self.line_break_if_inline();
                self.open += 1;
                self.html.push_str("<table>");
                self.walk(el);
                self.html.push_str("</table>");
                self.open -= 1;
                self.end_block();
            }
            "thead" | "tbody" | "tfoot" | "tr" | "td" | "th" => {
                let tag = if name == "tfoot" { "tbody" } else { name };
                self.html.push_str(&format!("<{tag}>"));
                self.walk(el);
                self.html.push_str(&format!("</{tag}>"));
                if name == "tr" {
                    self.blocks += 1;
                }
            }
            "strong" | "b" => self.wrap(el, "strong"),
            "em" | "i" => self.wrap(el, "em"),
            "u" => self.wrap(el, "u"),
            "sub" | "sup" => self.wrap(el, name),
            "a" => match v.attr("href").map(str::trim).filter(|h| is_safe_link(h)) {
                Some(href) => {
                    self.html.push_str(&format!("<a href=\"{}\">", model::escape(href).replace('"', "&quot;")));
                    self.walk(el);
                    self.html.push_str("</a>");
                }
                None => self.walk(el),
            },
            "img" => self.image(el),
            "video" | "audio" => self.media(el),
            "div" | "section" | "article" | "main" | "header" | "footer" | "aside" | "nav" | "center" | "blockquote" | "figure" | "figcaption" | "pre" | "dl" | "dt" | "dd" | "form" | "body" | "html" => {
                self.line_break();
                self.walk(el);
                self.line_break();
            }
            _ => self.walk(el),
        }
    }

    fn line_break_if_inline(&mut self) {
        // A `<p>` after loose inline text starts on its own line already.
        if self.html.ends_with("<br>") {
            self.html.truncate(self.html.len() - 4);
        }
    }

    fn wrap(&mut self, el: ElementRef, tag: &str) {
        self.html.push_str(&format!("<{tag}>"));
        self.walk(el);
        self.html.push_str(&format!("</{tag}>"));
    }

    fn note(&mut self, note: String) {
        if self.notes.len() < MAX_PAGE_NOTES {
            self.notes.push(note);
        }
    }

    fn resolve(&mut self, reference: &str, what: &str) -> Option<String> {
        let reference = reference.trim();
        match Package::resolve_ref(self.path, reference) {
            Some(p) => match self.cx.assets.intern(self.cx.pkg, &p) {
                Some(ph) => Some(ph),
                None => {
                    self.note(format!("{what} {reference} is not in the package and was left out."));
                    None
                }
            },
            None => {
                if !reference.is_empty() {
                    self.note(format!("{what} {} is not part of the package and was left out.", model::clip(reference, 80)));
                }
                None
            }
        }
    }

    fn image(&mut self, el: ElementRef) {
        let Some(src) = el.value().attr("src") else { return };
        if let Some(src) = self.resolve(src, "Image") {
            self.flush();
            self.pieces.push(Piece::Image { src, alt: el.value().attr("alt").unwrap_or("").to_owned() });
        }
    }

    fn media(&mut self, el: ElementRef) {
        let v = el.value();
        let src = v.attr("src").map(str::to_owned).or_else(|| {
            el.descendants().filter_map(ElementRef::wrap).find(|s| s.value().name() == "source" && s.value().attr("src").is_some()).and_then(|s| s.value().attr("src").map(str::to_owned))
        });
        let Some(src) = src else { return };
        if let Some(src) = self.resolve(&src, "Media file") {
            self.flush();
            let kind = if v.name() == "video" { MediaKind::Video } else { MediaKind::Audio };
            self.pieces.push(Piece::Media { kind, src });
        }
    }
}

/// Text pieces for a loose HTML fragment (a Rise text block), cleaned to the
/// same allow-list as a page; `from` is the file its references are relative to. Nesting that deep is left out, with a note.
/// The flag is set when a block of text was too long to keep (it is not in the pieces); the caller says so or splits it.
pub(crate) fn fragment(cx: &mut Ctx, from: &str, src: &str) -> (Vec<Piece>, bool) {
    if scormcraft_core::html_nests_too_deeply(src) {
        cx.notes.push("A text block nests its elements too deeply and was left out.");
        return (Vec::new(), false);
    }
    let doc = Html::parse_fragment(src);
    let mut w = Walk { cx, path: from, title: "", html: String::new(), chars: 0, blocks: 0, open: 0, nest: 0, pieces: Vec::new(), notes: Vec::new(), too_long: false };
    w.walk(doc.root_element());
    w.flush();
    let Walk { pieces, notes, too_long, cx, .. } = w;
    cx.notes.extend(notes);
    (pieces, too_long)
}

fn is_safe_link(href: &str) -> bool {
    let lower = href.to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")
}

/// Headings are already bold; avoid `<strong><strong>`.
fn strip_strong(s: &str) -> String {
    s.replace("<strong>", "").replace("</strong>", "")
}

fn piece_h(p: &Piece) -> f64 {
    match p {
        Piece::Text { height, .. } => *height,
        Piece::Image { .. } => IMAGE_H,
        Piece::Media { kind: MediaKind::Video, .. } => VIDEO_H,
        Piece::Media { kind: MediaKind::Audio, .. } => AUDIO_H,
    }
}

/// The block of one piece at `y`, `h` tall (media keep their own width).
fn piece_block(locale: &str, piece: Piece, y: f64, h: f64) -> Option<Block> {
    match piece {
        Piece::Text { html, .. } => Some(model::body_block(locale, &html, y, h)),
        Piece::Image { src, alt } => model::image_block(locale, &src, &alt, y, IMAGE_W * h / IMAGE_H, h),
        Piece::Media { kind, src } => {
            let (w, mh) = if matches!(kind, MediaKind::Video) { (VIDEO_W * h / VIDEO_H, h) } else { (AUDIO_W, AUDIO_H) };
            model::media_block(kind, &src, y, w, mh)
        }
    }
}

/// Lay pieces out in one column from `y`, on a single slide or layer; `None` if they do not fit.
/// A picture or video that would run off the stage is shrunk to what is left (down to 120 px).
pub(crate) fn place(locale: &str, pieces: Vec<Piece>, mut y: f64) -> Option<Vec<Block>> {
    let mut blocks = Vec::new();
    for piece in pieces {
        let mut h = piece_h(&piece);
        if matches!(piece, Piece::Image { .. } | Piece::Media { kind: MediaKind::Video, .. }) {
            h = h.min(model::BODY_END - y).max(120.0).min(piece_h(&piece));
        }
        if y + h > model::BODY_END {
            return None;
        }
        blocks.extend(piece_block(locale, piece, y, h));
        y += h + GAP;
    }
    Some(blocks)
}

/// At most `room` slides are made (and at least one); the flag says whether
/// pieces were left over.
pub(crate) fn layout(locale: &str, title: &str, pieces: Vec<Piece>, room: usize) -> (Vec<Value>, bool) {
    let mut slides = Vec::new();
    let mut blocks = Vec::new();
    let mut y = model::BODY_Y;
    let mut part = 1;
    let heading = |part: usize| {
        let t = if title.is_empty() { "Page".to_owned() } else { title.to_owned() };
        if part == 1 {
            t
        } else {
            format!("{t} ({part})")
        }
    };
    blocks.push(model::title_block(locale, &heading(1)));
    let heights: Vec<f64> = pieces.iter().map(piece_h).collect();
    for (i, piece) in pieces.into_iter().enumerate() {
        scormcraft_core::deadline::check();
        let h = heights[i];
        // A bold item title stays with what follows it, never alone at a slide's foot.
        let need = match (&piece, heights.get(i + 1)) {
            (Piece::Text { html, .. }, Some(next)) if html.starts_with("<p><strong>") => h + GAP + *next,
            _ => h,
        };
        if y + need > model::BODY_END && y > model::BODY_Y {
            slides.push(model::content_slide(&heading(part), &blocks, None));
            if slides.len() >= room {
                return (slides, true);
            }
            part += 1;
            blocks = vec![model::title_block(locale, &heading(part))];
            y = model::BODY_Y;
        }
        let block = piece_block(locale, piece, y, h);
        if let Some(b) = block {
            blocks.push(b);
            y += h + GAP;
        }
    }
    slides.push(model::content_slide(&heading(part), &blocks, None));
    (slides, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::testing::zip_of;
    use crate::manifest::Manifest;
    use scormcraft_core::schema::{BlockKind, SlideKind};

    fn run(files: &[(&str, &str)], page: &str, title: &str) -> (Outcome, Ctx<'static>) {
        let mut owned: Vec<(&str, &[u8])> = files.iter().map(|(n, c)| (*n, c.as_bytes())).collect();
        owned.push(("imsmanifest.xml", b"<manifest><organizations><organization><title>T</title></organization></organizations></manifest>"));
        let pkg: &'static Package = Box::leak(Box::new(Package::read(&zip_of(&owned)).unwrap()));
        let manifest: &'static Manifest = Box::leak(Box::new(crate::manifest::read(pkg).unwrap()));
        let mut cx = Ctx::for_tests(pkg, manifest);
        let out = convert(&mut cx, title, page, 1_000);
        (out, cx)
    }

    fn slides(o: Outcome) -> Vec<Value> {
        match o {
            Outcome::Slides(s) => s,
            Outcome::Preserve(why) => panic!("unexpected preserve: {why}"),
        }
    }

    #[test]
    fn static_page_becomes_text_and_image_blocks() {
        let page = r#"<html><head><title>T</title><script src="SCORM_API_wrapper.js"></script><script>doLMSInitialize()</script></head>
          <body onload="x()"><h1>Welcome</h1><h2>Why</h2><p>Hello <b>bold</b> <a href="javascript:alert(1)">bad</a> <a href="https://x.test/">ok</a></p>
          <ul><li>One</li><li>Two</li></ul><img src="img/a.png" alt="A"><img src="https://evil.test/x.png"><p onclick="x()">After</p></body></html>"#;
        let (out, cx) = run(&[("p/page.html", page), ("p/img/a.png", "png")], "p/page.html", "Welcome");
        let s = slides(out);
        assert_eq!(s.len(), 2, "text, image and a closing line overflow one slide");
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("javascript:") && !json.contains("onclick") && !json.contains("<script"), "{json}");
        assert!(json.contains("<strong>Why</strong>") && json.contains("<li>One</li>") && json.contains("https://x.test/"));
        assert!(!json.contains("<strong>Welcome"), "duplicate title heading is dropped from the body");
        assert!(json.contains("scorm-import/1/a.png"));
        assert!(cx.notes.iter().any(|n| n.contains("evil.test")));
        assert_eq!(cx.assets.len(), 1);
    }

    #[test]
    fn long_pages_split_across_slides_that_validate() {
        let paras: String = (0..40).map(|i| format!("<p>Paragraph {i} {}</p>", "word ".repeat(40))).collect();
        let (out, _) = run(&[("a.html", &format!("<body>{paras}</body>"))], "a.html", "Long");
        let s = slides(out);
        assert!(s.len() > 1);
        let course = crate::model::course(crate::model::Draft {
            title: "T".into(),
            description: None,
            locale: "en".into(),
            scenes: vec![crate::model::scene("S", s)],
            pools: vec![],
            pass_percent: None,
            has_quiz: false,
        });
        let c = scormcraft_core::schema::Course::from_value(course).unwrap_or_else(|e| panic!("{e}"));
        assert!(c.slides().all(|s| matches!(s.kind, SlideKind::Content)));
        assert!(c.slides().flat_map(|s| s.base.blocks.iter()).any(|b| matches!(b.kind, BlockKind::Text { .. })));
    }

    #[test]
    fn interactive_or_empty_pages_are_preserved() {
        for body in [
            "<script>document.write('x')</script><p>hi</p>",
            "<iframe src='x.html'></iframe>",
            "<p>q</p><input type='text'>",
            "<canvas></canvas><p>hi</p>",
            "<div></div>",
        ] {
            let (out, _) = run(&[("a.html", &format!("<body>{body}</body>"))], "a.html", "T");
            assert!(matches!(out, Outcome::Preserve(_)), "{body}");
        }
        let (out, _) = run(&[], "gone.html", "T");
        assert!(matches!(out, Outcome::Preserve(_)));
    }

    #[test]
    fn media_pieces_and_hidden_content() {
        let page = r#"<body><p style="display: none">secret</p><video><source src="m.mp4"></video><audio src="s.mp3"></audio></body>"#;
        let (out, _) = run(&[("a.html", page), ("m.mp4", "v"), ("s.mp3", "a")], "a.html", "T");
        let json = serde_json::to_string(&slides(out)).unwrap();
        assert!(!json.contains("secret"));
        assert!(json.contains("\"video\"") && json.contains("\"audio\""));
    }
}
