//! Rich text (a text block's HTML) as paragraphs of runs, each run with its
//! whole look, and how much room they take.
//!
//! Neither PowerPoint nor Storyline has style sheets inside a text box, so
//! what a run inherits is written on it. Widths are worked out from the
//! advances of a common sans-serif: the reader's machine sets the text again
//! in the real font, so near is enough.

use ego_tree::NodeRef;
use scormcraft_core::schema::{FontStyle, TextAlign, TextDecoration, TextStyle, TextTransform, Theme};
use scraper::{Html, Node};

use crate::color::{self, Rgba, BLACK};

#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// `\n` is a line break.
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// Above (1) or below (-1) the line.
    pub shift: i8,
    /// Stage pixels.
    pub size: f64,
    pub color: Rgba,
    pub font: String,
    pub spacing: f64,
    pub link: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    Bullet,
    Number,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Para {
    pub runs: Vec<Run>,
    pub align: TextAlign,
    pub list: Option<List>,
    /// How deep a list item is; 0 is the first level.
    pub level: u8,
    /// Line height as a multiple of the font size.
    pub line: f64,
    /// Space above, in stage pixels.
    pub before: f64,
}

impl Para {
    pub fn size(&self) -> f64 {
        self.runs.iter().map(|r| r.size).fold(0.0, f64::max).max(1.0)
    }
}

/// Longest text read, in characters.
const MAX_CHARS: usize = 50_000;
const MAX_DEPTH: usize = 60;

#[derive(Clone)]
struct Look {
    run: Run,
    align: TextAlign,
    line: f64,
    transform: TextTransform,
}

fn weight(style: &TextStyle) -> u16 {
    serde_json::to_value(style.font_weight).ok().and_then(|v| v.as_str()?.parse().ok()).unwrap_or(400)
}

/// The first family of a CSS list, with a theme font looked up.
pub fn font(family: &str, theme: &Theme) -> String {
    let f = match family.trim() {
        "var(--pd-font-heading)" => theme.fonts.heading.as_str(),
        "var(--pd-font-body)" => theme.fonts.body.as_str(),
        f => f,
    };
    let f = f.split(',').next().unwrap_or(f).trim().trim_matches(['"', '\'']);
    match f {
        "" | "sans-serif" | "system-ui" | "inherit" => "Arial".into(),
        "serif" => "Georgia".into(),
        "monospace" => "Courier New".into(),
        f => f.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).take(100).collect(),
    }
}

fn base(style: &TextStyle, theme: &Theme) -> Look {
    Look {
        run: Run {
            text: String::new(),
            bold: weight(style) >= 600,
            italic: style.font_style == FontStyle::Italic,
            underline: style.text_decoration == TextDecoration::Underline,
            strike: style.text_decoration == TextDecoration::LineThrough,
            shift: 0,
            size: style.font_size.clamp(1.0, 1000.0),
            color: color::resolve(&style.color, theme, BLACK),
            font: font(&style.font_family, theme),
            spacing: style.letter_spacing,
            link: None,
        },
        align: style.text_align,
        line: style.line_height.clamp(0.5, 5.0),
        transform: style.text_transform,
    }
}

/// Plain words in one look, a paragraph to a line.
pub fn plain(words: &str, style: &TextStyle, theme: &Theme) -> Vec<Para> {
    let look = base(style, theme);
    words
        .chars()
        .take(MAX_CHARS)
        .collect::<String>()
        .split('\n')
        .map(|l| Para { runs: vec![Run { text: cased(l, look.transform), ..look.run.clone() }], align: look.align, list: None, level: 0, line: look.line, before: 0.0 })
        .collect()
}

/// `html` in a block of `style`.
pub fn rich(html: &str, style: &TextStyle, theme: &Theme) -> Vec<Para> {
    if scormcraft_core::html_nests_too_deeply(html) {
        return Vec::new();
    }
    let html: String = html.chars().take(MAX_CHARS).collect();
    let look = base(style, theme);
    let mut w = Walker { out: Vec::new(), runs: Vec::new(), lists: Vec::new(), before: 0.0, theme };
    w.children(*Html::parse_fragment(&html).root_element(), &look, 0);
    w.end(&look);
    // Space above the first paragraph is dropped, as the player does.
    if let Some(p) = w.out.first_mut() {
        p.before = 0.0;
    }
    w.out
}

/// The words of `html`, a line to a paragraph.
pub fn words(html: &str) -> String {
    let paras = rich(html, &TextStyle::default(), &Theme::default());
    paras.iter().map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n").trim().to_owned()
}

struct Walker<'t> {
    out: Vec<Para>,
    runs: Vec<Run>,
    lists: Vec<List>,
    /// Space the next paragraph has above it.
    before: f64,
    theme: &'t Theme,
}

impl Walker<'_> {
    fn end(&mut self, look: &Look) {
        while let Some(last) = self.runs.last_mut() {
            let kept = last.text.trim_end_matches(' ').len();
            last.text.truncate(kept);
            if !last.text.is_empty() {
                break;
            }
            self.runs.pop();
        }
        if self.runs.is_empty() {
            return;
        }
        self.out.push(Para {
            runs: std::mem::take(&mut self.runs),
            align: look.align,
            list: self.lists.last().copied(),
            level: self.lists.len().saturating_sub(1).min(8) as u8,
            line: look.line,
            before: std::mem::take(&mut self.before),
        });
    }

    fn text(&mut self, t: &str, look: &Look, keep: bool) {
        let mut out = String::new();
        for c in t.chars() {
            if keep || !matches!(c, ' ' | '\n' | '\t' | '\r') {
                out.push(c);
            } else {
                let joined = if out.is_empty() { self.runs.last().is_none_or(|r| r.text.ends_with([' ', '\n'])) } else { out.ends_with(' ') };
                if !joined {
                    out.push(' ');
                }
            }
        }
        self.push(cased(&out, look.transform), look);
    }

    fn push(&mut self, text: String, look: &Look) {
        if text.is_empty() {
            return;
        }
        let next = Run { text, ..look.run.clone() };
        match self.runs.last_mut() {
            Some(r) if (Run { text: String::new(), ..r.clone() }) == (Run { text: String::new(), ..next.clone() }) => r.text.push_str(&next.text),
            _ => self.runs.push(next),
        }
    }

    fn children(&mut self, node: NodeRef<Node>, look: &Look, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for n in node.children() {
            match n.value() {
                Node::Text(t) => self.text(t, look, false),
                Node::Element(e) => {
                    let name = e.name();
                    if matches!(name, "script" | "style" | "template" | "title") {
                        continue;
                    }
                    let mut l = look.clone();
                    match name {
                        "br" => {
                            self.push("\n".into(), look);
                            continue;
                        }
                        "strong" | "b" => l.run.bold = true,
                        "em" | "i" => l.run.italic = true,
                        "u" => l.run.underline = true,
                        "s" => l.run.strike = true,
                        "sup" => l.run.shift = 1,
                        "sub" => l.run.shift = -1,
                        "small" => l.run.size *= 0.83,
                        "code" | "pre" => l.run.font = "Courier New".into(),
                        "a" => {
                            l.run.link = e.attr("href").filter(|h| h.starts_with("https://") || h.starts_with("mailto:")).map(str::to_owned);
                            l.run.underline = true;
                        }
                        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                            l.run.bold = true;
                            l.run.size *= [2.0, 1.5, 1.17, 1.0, 0.83, 0.67][usize::from(name.as_bytes()[1] - b'1')];
                        }
                        _ => {}
                    }
                    if let Some(s) = e.attr("style") {
                        self.style(s, &mut l);
                    }
                    let block = matches!(name, "p" | "div" | "ul" | "ol" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" | "pre" | "hr");
                    if !block {
                        self.children(n, &l, depth + 1);
                        continue;
                    }
                    self.end(look);
                    // A browser's own margins: one line above a paragraph or a list, none in a list of a list.
                    let gap = if matches!(name, "div" | "li" | "hr") || (matches!(name, "ul" | "ol") && !self.lists.is_empty()) { 0.0 } else { l.run.size };
                    self.before = self.before.max(gap);
                    match name {
                        "ul" | "ol" => {
                            self.lists.push(if name == "ul" { List::Bullet } else { List::Number });
                            self.children(n, &l, depth + 1);
                            self.end(&l);
                            self.lists.pop();
                        }
                        _ => {
                            self.children(n, &l, depth + 1);
                            self.end(&l);
                        }
                    }
                    self.before = self.before.max(gap);
                }
                _ => {}
            }
        }
    }

    fn style(&self, css: &str, l: &mut Look) {
        for d in css.split(';') {
            let Some((k, v)) = d.split_once(':') else { continue };
            let v = v.trim();
            let length = |of: f64| -> Option<f64> {
                let n = |suffix: &str| v.strip_suffix(suffix).and_then(|x| x.trim().parse::<f64>().ok());
                n("px").or_else(|| n("rem").map(|x| x * 16.0)).or_else(|| n("em").map(|x| x * of)).or_else(|| n("pt").map(|x| x * 4.0 / 3.0)).or_else(|| n("%").map(|x| x / 100.0 * of))
            };
            match k.trim() {
                "color" => {
                    if let Some(c) = color::parse(v, self.theme, l.run.color, 0) {
                        l.run.color = c;
                    }
                }
                "font-size" => {
                    if let Some(s) = length(l.run.size).filter(|s| (1.0..=1000.0).contains(s)) {
                        l.run.size = s;
                    }
                }
                "font-family" => l.run.font = font(v, self.theme),
                "font-weight" => l.run.bold = v == "bold" || v == "bolder" || v.parse::<f64>().is_ok_and(|w| w >= 600.0),
                "font-style" => l.run.italic = v == "italic" || v == "oblique",
                "text-decoration" | "text-decoration-line" => {
                    l.run.underline = v.contains("underline");
                    l.run.strike = v.contains("line-through");
                }
                "letter-spacing" => l.run.spacing = length(l.run.size).unwrap_or(0.0),
                "text-align" => {
                    l.align = match v {
                        "center" => TextAlign::Center,
                        "right" | "end" => TextAlign::Right,
                        "justify" => TextAlign::Justify,
                        _ => TextAlign::Left,
                    }
                }
                "line-height" => {
                    if let Some(h) = v.parse::<f64>().ok().or_else(|| length(l.run.size).map(|px| px / l.run.size)) {
                        l.line = h.clamp(0.5, 5.0);
                    }
                }
                _ => {}
            }
        }
    }
}

fn cased(s: &str, t: TextTransform) -> String {
    match t {
        TextTransform::None => s.to_owned(),
        TextTransform::Uppercase => s.to_uppercase(),
        TextTransform::Lowercase => s.to_lowercase(),
        TextTransform::Capitalize => {
            let mut start = true;
            s.chars()
                .flat_map(|c| {
                    let up = start && c.is_alphabetic();
                    start = c.is_whitespace();
                    if up { c.to_uppercase().collect::<Vec<_>>() } else { vec![c] }
                })
                .collect()
        }
    }
}

/// Advances of the printable ASCII characters, in thousandths of the font size.
const ADVANCE: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584,
    584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278,
    278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500,
    500, 334, 260, 334, 584,
];

/// The width of one character, a little wide: a box a hair too big still
/// holds its words, one too small breaks a line that wasn't broken.
fn advance(c: char, r: &Run) -> f64 {
    let em = match c as u32 {
        n @ 32..=126 => f64::from(ADVANCE[n as usize - 32]) / 1000.0,
        0x300..=0x36f | 0x200b..=0x200f | 0xfe00..=0xfe0f => return 0.0,
        0x2e80.. => 1.0,
        _ => 0.58,
    };
    em * r.size * if r.bold { 1.1 } else { 1.05 } + r.spacing
}

/// Room a list item keeps on its left, in font sizes.
pub const INDENT: f64 = 1.5;

/// The size of `paras` set in at most `width` pixels.
pub fn measure(paras: &[Para], width: f64) -> (f64, f64) {
    let (mut widest, mut height) = (0.0f64, 0.0);
    for p in paras {
        let indent = if p.list.is_some() { INDENT * p.size() * f64::from(p.level + 1) } else { 0.0 };
        let room = (width - indent).max(1.0) + 0.5;
        let (mut lines, mut line, mut word) = (1usize, 0.0f64, 0.0f64);
        for r in &p.runs {
            for c in r.text.chars() {
                if c == '\n' {
                    widest = widest.max(line + indent);
                    lines += 1;
                    (line, word) = (0.0, 0.0);
                    continue;
                }
                let a = advance(c, r);
                word = if c == ' ' || c as u32 >= 0x2e80 { 0.0 } else { word + a };
                if line + a > room && c != ' ' {
                    // The word that doesn't fit starts the next line; one too long for a line is broken.
                    let moved = if word < line + a { word.max(a) } else { a };
                    widest = widest.max((line + a - moved).min(room) + indent);
                    lines += 1;
                    line = moved;
                    word = word.min(moved);
                } else {
                    line += a;
                }
            }
        }
        widest = widest.max(line + indent);
        height += p.before + lines as f64 * p.size() * p.line;
    }
    (widest, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(html: &str) -> Vec<Para> {
        rich(html, &TextStyle::default(), &Theme::default())
    }

    fn said(p: &Para) -> String {
        p.runs.iter().map(|r| r.text.as_str()).collect()
    }

    #[test]
    fn paragraphs_runs_and_looks() {
        let p = read("<p>Wear <b>gloves</b> now</p>\n<p style=\"text-align:center\"><span style=\"color:#ff0000;font-size:24px\">Red</span></p>");
        assert_eq!(p.iter().map(said).collect::<Vec<_>>(), ["Wear gloves now", "Red"]);
        assert_eq!(p[0].runs.iter().map(|r| r.bold).collect::<Vec<_>>(), [false, true, false]);
        assert_eq!((p[1].align, p[1].runs[0].size, p[1].runs[0].color.rgb), (TextAlign::Center, 24.0, [255, 0, 0]));
        assert_eq!((p[0].before, p[1].before), (0.0, 16.0));
    }

    #[test]
    fn lists_breaks_and_links() {
        let p = read("Before<ul><li>One</li><li>Two<ol><li>Deep</li></ol></li></ul>a<br>b <a href=\"https://x.test/\">go</a><a href=\"javascript:x\">no</a>");
        assert_eq!(p.iter().map(said).collect::<Vec<_>>(), ["Before", "One", "Two", "Deep", "a\nb gono"]);
        assert_eq!(p.iter().map(|p| (p.list, p.level)).collect::<Vec<_>>()[1..4], [(Some(List::Bullet), 0), (Some(List::Bullet), 0), (Some(List::Number), 1)]);
        assert_eq!(p[4].runs.iter().filter_map(|r| r.link.as_deref()).collect::<Vec<_>>(), ["https://x.test/"]);
    }

    #[test]
    fn scripts_are_not_words_and_theme_fonts_are_named() {
        assert_eq!(words("<script>alert(1)</script><p>Hi &amp; bye</p>"), "Hi & bye");
        let theme = Theme::default();
        assert_eq!(font("var(--pd-font-heading)", &theme), font(&theme.fonts.heading, &theme));
        assert_eq!(font("\"Open Sans\", serif", &theme), "Open Sans");
    }

    #[test]
    fn long_text_takes_more_lines_in_less_room() {
        let p = read("There are five short modules and each one plays through before Next unlocks.");
        let (w, one) = measure(&p, 10_000.0);
        assert_eq!(one, 24.0);
        let (narrow, many) = measure(&p, 200.0);
        assert!(w > 400.0 && narrow <= 201.0 && many >= 72.0, "{w} {narrow} {many}");
        assert!(measure(&read("<p>Unbreakablewordthatislong</p>"), 40.0).1 > 48.0);
    }

    #[test]
    fn capitals() {
        assert_eq!(cased("before you start", TextTransform::Capitalize), "Before You Start");
    }
}
