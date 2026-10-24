//! Storyline text into the HTML a Podium text block takes.
//!
//! An object's text is an embedded XML document: `Block`s (paragraphs)
//! holding `Span`s (runs) with a `Style` each. `fmtText` is the resolved
//! form, with every run's font, size and colour spelled out; `text` is the
//! authored form, which leaves out what the theme supplies. The first one
//! that has runs is used.
//!
//! The result keeps to what the renderer's sanitiser lets through (a fixed
//! set of tags and a few inline style properties). The dominant font, size,
//! colour and weight go to the block's own text style, so runs only carry
//! what differs from it.

use roxmltree::{Document, Node};

use crate::xml::{attr, child, children, descendants};

/// Storyline sizes are points on a 96 dpi stage.
const PX_PER_PT: f64 = 96.0 / 72.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
}

impl Align {
    fn parse(s: &str) -> Option<Align> {
        match s.trim().to_ascii_lowercase().as_str() {
            "left" | "l" => Some(Align::Left),
            "center" | "centre" | "c" => Some(Align::Center),
            "right" | "r" => Some(Align::Right),
            "justify" | "j" => Some(Align::Justify),
            _ => None,
        }
    }

    pub fn css(self) -> &'static str {
        match self {
            Align::Left => "left",
            Align::Center => "center",
            Align::Right => "right",
            Align::Justify => "justify",
        }
    }
}

/// The look most of a block's text shares.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    pub family: Option<String>,
    pub size_px: Option<f64>,
    pub color: Option<String>,
    pub bold: bool,
    pub italic: bool,
    pub align: Option<Align>,
}

#[derive(Debug, Clone)]
pub struct Text {
    pub html: String,
    pub plain: String,
    pub look: Look,
    /// Paragraphs were dropped to fit the block's text limit.
    pub cut: bool,
}

#[derive(Debug, Clone, Default)]
struct Run {
    text: String,
    /// The run carries a `Style` of its own.
    styled: bool,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    sup: bool,
    sub: bool,
    color: Option<String>,
    size_px: Option<f64>,
    family: Option<String>,
    link: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Bullet,
    Number,
}

#[derive(Debug, Default)]
struct Para {
    runs: Vec<Run>,
    align: Option<Align>,
    list: Option<ListKind>,
}

/// What an object's text elements hold.
pub struct Sources<'a> {
    /// `text`: the authored runs, which leave out what the object's style supplies.
    pub raw: &'a str,
    /// `fmtText`: the same with every style spelled out. Objects made from a
    /// template can keep a stale copy with the template's words in it.
    pub fmt: &'a str,
    /// `plain`: the object's current words, unformatted.
    pub plain: &'a str,
}

/// Turn the text of an object into HTML. `default_align` is the object's own
/// alignment, used for paragraphs that name none. `link` turns a hyperlink
/// id into the https URL it opens.
///
/// The formatted copy is used when its words are the object's current ones.
/// Otherwise the authored runs are, with the formatted copy's style as the
/// look for whatever they leave unsaid.
pub fn convert(src: &Sources, default_align: Option<Align>, link: &dyn Fn(&str) -> Option<String>, max_html: usize) -> Option<Text> {
    let has_runs = |p: &Option<Vec<Para>>| p.as_ref().is_some_and(|p| p.iter().any(|p| !p.runs.is_empty()));
    let words = |p: &[Para]| p.iter().map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>()).collect::<Vec<_>>().join(" ");
    let same = |a: &str, b: &str| a.split_whitespace().eq(b.split_whitespace());
    let (raw, fmt) = (paragraphs(src.raw, link), paragraphs(src.fmt, link));
    let fmt_current = has_runs(&fmt) && (src.plain.trim().is_empty() || fmt.as_deref().is_some_and(|p| same(&words(p), src.plain)));
    let (paras, base) = if fmt_current {
        (fmt?, None)
    } else if has_runs(&raw) {
        (raw?, fmt)
    } else {
        return None;
    };
    let mut look = dominant(&paras, default_align);
    if let Some(base) = base.as_deref().map(|b| dominant(b, default_align)) {
        let styled = paras.iter().flat_map(|p| &p.runs).any(|r| r.styled);
        look.family = look.family.or(base.family);
        look.size_px = look.size_px.or(base.size_px);
        look.color = look.color.or(base.color);
        look.align = look.align.or(base.align);
        if !styled {
            look.bold = base.bold;
            look.italic = base.italic;
        }
    }
    let plain = paras.iter().map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n");
    if plain.trim().is_empty() {
        return None;
    }
    let (html, cut) = html_of(&paras, &look, max_html);
    Some(Text { html, plain: plain.trim_end().to_owned(), look, cut })
}

/// The look an object's formatted copy gives, for text that has no runs.
pub fn base_look(fmt: &str) -> Look {
    paragraphs(fmt, &|_| None).map(|p| dominant(&p, None)).unwrap_or_default()
}

fn paragraphs(xml: &str, link: &dyn Fn(&str) -> Option<String>) -> Option<Vec<Para>> {
    if !xml.trim_start().starts_with('<') {
        return None;
    }
    let doc = Document::parse(xml.trim_start_matches('\u{feff}')).ok()?;
    let content = child(doc.root_element(), "Content")?;
    let mut out = Vec::new();
    for block in children(content, "Block") {
        let style = child(block, "Style");
        let mut para = Para {
            align: style.and_then(|s| attr(s, "Justification")).and_then(Align::parse),
            list: style.and_then(|s| child(s, "ListStyle")).and_then(|l| match attr(l, "ListType")? {
                "Bullet" => Some(ListKind::Bullet),
                "Number" | "Numbered" => Some(ListKind::Number),
                _ => None,
            }),
            runs: Vec::new(),
        };
        for span in children(block, "Span") {
            let text = span.attribute("Text").unwrap_or_default().replace("\r\n", "\n").replace('\r', "\n");
            if text.is_empty() {
                continue;
            }
            para.runs.push(run(span, text, link));
        }
        out.push(para);
    }
    Some(out)
}

fn run(span: Node, text: String, link: &dyn Fn(&str) -> Option<String>) -> Run {
    let mut r = Run { text, ..Run::default() };
    let Some(style) = child(span, "Style") else { return r };
    r.styled = true;
    let on = |name: &str| style.attribute(name).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    r.bold = on("FontIsBold");
    r.italic = on("FontIsItalic");
    r.underline = on("FontIsUnderline");
    r.strike = on("FontIsStrikeout");
    match attr(style, "Elevation") {
        Some("Superscript") => r.sup = true,
        Some("Subscript") => r.sub = true,
        _ => {}
    }
    r.color = attr(style, "ForegroundColor").and_then(color);
    r.size_px = attr(style, "FontSize").and_then(|s| s.parse::<f64>().ok()).filter(|p| (1.0..=500.0).contains(p)).map(|p| round1(p * PX_PER_PT));
    r.family = attr(style, "FontFamily").and_then(family);
    r.link = attr(style, "LinkId").and_then(link);
    r
}

/// The font a name asks for, unless it is the theme's (`+minor`).
pub fn family(name: &str) -> Option<String> {
    let clean: String = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).collect();
    let clean = clean.trim();
    (!name.starts_with('+') && !clean.is_empty()).then(|| clean.to_owned())
}

/// A colour as `#rrggbb`. Storyline writes `#RRGGBB`, optionally with a
/// `,nn` suffix, or the name of a theme colour (`dk1`, `accent2`), which is
/// approximated since the theme's palette is not stored in readable form.
pub fn color(spec: &str) -> Option<String> {
    let head = spec.split(',').next()?.trim();
    if let Some(hex) = head.strip_prefix('#') {
        return (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{}", hex.to_ascii_lowercase()));
    }
    let hex = match head {
        "dk1" | "tx1" => "#000000",
        "lt1" | "bg1" => "#ffffff",
        "dk2" | "tx2" => "#44546a",
        "lt2" | "bg2" => "#e7e6e6",
        "accent1" => "#4472c4",
        "accent2" => "#ed7d31",
        "accent3" => "#a5a5a5",
        "accent4" => "#ffc000",
        "accent5" => "#5b9bd5",
        "accent6" => "#70ad47",
        "hlink" => "#0563c1",
        "folHlink" => "#954f72",
        _ => return None,
    };
    Some(hex.to_owned())
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// The look most characters share.
fn dominant(paras: &[Para], default_align: Option<Align>) -> Look {
    fn top<T: PartialEq + Clone>(votes: &[(Option<T>, usize)]) -> Option<T> {
        let mut tally: Vec<(T, usize)> = Vec::new();
        for (v, n) in votes {
            let Some(v) = v else { continue };
            match tally.iter_mut().find(|(t, _)| t == v) {
                Some(t) => t.1 += n,
                None => tally.push((v.clone(), *n)),
            }
        }
        tally.into_iter().max_by_key(|(_, n)| *n).map(|(v, _)| v)
    }
    let runs: Vec<(&Run, usize)> = paras.iter().flat_map(|p| &p.runs).map(|r| (r, r.text.chars().filter(|c| !c.is_whitespace()).count())).filter(|(_, n)| *n > 0).collect();
    let total: usize = runs.iter().map(|(_, n)| n).sum();
    let share = |f: &dyn Fn(&Run) -> bool| runs.iter().filter(|(r, _)| f(r)).map(|(_, n)| n).sum::<usize>() * 2 > total;
    let sizes: Vec<_> = runs.iter().map(|(r, n)| (r.size_px.map(|s| (s * 10.0) as i64), *n)).collect();
    let aligns: Vec<_> = paras.iter().filter(|p| !p.runs.is_empty()).map(|p| (p.align, p.runs.iter().map(|r| r.text.len()).sum())).collect();
    Look {
        family: top(&runs.iter().map(|(r, n)| (r.family.clone(), *n)).collect::<Vec<_>>()),
        size_px: top(&sizes).map(|s| s as f64 / 10.0),
        color: top(&runs.iter().map(|(r, n)| (r.color.clone(), *n)).collect::<Vec<_>>()),
        bold: total > 0 && share(&|r| r.bold),
        italic: total > 0 && share(&|r| r.italic),
        align: top(&aligns).or(default_align),
    }
}

fn html_of(paras: &[Para], look: &Look, max: usize) -> (String, bool) {
    let mut paras: Vec<&Para> = paras.iter().collect();
    while paras.last().is_some_and(|p| p.runs.iter().all(|r| r.text.trim().is_empty())) {
        paras.pop();
    }
    let block_align = look.align.unwrap_or(Align::Left);
    let mut out = String::new();
    let mut open: Option<ListKind> = None;
    let mut cut = false;
    for p in paras {
        let mut piece = String::new();
        if open != p.list {
            if let Some(k) = open {
                piece.push_str(close_list(k));
            }
            if let Some(k) = p.list {
                piece.push_str(open_list(k));
            }
        }
        piece.push_str(&paragraph(p, look, block_align));
        let closing = p.list.map_or(0, |k| close_list(k).len());
        if out.len() + piece.len() + closing > max {
            cut = true;
            break;
        }
        open = p.list;
        out.push_str(&piece);
    }
    if let Some(k) = open {
        out.push_str(close_list(k));
    }
    (out, cut)
}

fn open_list(k: ListKind) -> &'static str {
    match k {
        ListKind::Bullet => "<ul>",
        ListKind::Number => "<ol>",
    }
}

fn close_list(k: ListKind) -> &'static str {
    match k {
        ListKind::Bullet => "</ul>",
        ListKind::Number => "</ol>",
    }
}

fn paragraph(p: &Para, look: &Look, block_align: Align) -> String {
    let inner: String = p.runs.iter().map(|r| run_html(r, look)).collect();
    let inner = if inner.is_empty() { "<br>".to_owned() } else { inner };
    if p.list.is_some() {
        return format!("<li>{inner}</li>");
    }
    match p.align.filter(|a| *a != block_align) {
        Some(a) => format!("<p style=\"text-align:{}\">{inner}</p>", a.css()),
        None => format!("<p>{inner}</p>"),
    }
}

fn run_html(r: &Run, look: &Look) -> String {
    let mut s = escape(&r.text).replace('\n', "<br>");
    let mut css = Vec::new();
    if let Some(c) = r.color.as_ref().filter(|c| look.color.as_ref() != Some(c)) {
        css.push(format!("color:{c}"));
    }
    if let Some(px) = r.size_px.filter(|px| look.size_px.is_none_or(|d| (d - px).abs() > 0.05)) {
        css.push(format!("font-size:{px}px"));
    }
    if r.bold != look.bold {
        css.push(format!("font-weight:{}", if r.bold { "bold" } else { "normal" }));
    }
    if r.italic != look.italic {
        css.push(format!("font-style:{}", if r.italic { "italic" } else { "normal" }));
    }
    if !css.is_empty() {
        s = format!("<span style=\"{}\">{s}</span>", css.join(";"));
    }
    for (on, tag) in [(r.underline, "u"), (r.strike, "s"), (r.sup, "sup"), (r.sub, "sub")] {
        if on {
            s = format!("<{tag}>{s}</{tag}>");
        }
    }
    match &r.link {
        Some(url) => format!("<a href=\"{}\">{s}</a>", escape(url).replace('"', "&quot;")),
        None => s,
    }
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The plain text of the first `Span` run in an object's text, for labels.
pub fn plain_of(xml: &str) -> Option<String> {
    convert(&Sources { raw: xml, fmt: "", plain: "" }, None, &|_| None, usize::MAX).map(|t| t.plain)
}

/// All text below `n` that sits in `<plain>` elements, for objects whose
/// formatted text is empty.
pub fn plain_children(n: Node) -> String {
    descendants(n, "plain").filter_map(|p| p.text()).map(str::trim).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(body: &str) -> String {
        format!("<Document><Content>{body}</Content></Document>")
    }

    fn only(raw: &str) -> Sources<'_> {
        Sources { raw, fmt: "", plain: "" }
    }

    fn html(body: &str) -> Text {
        convert(&only(&doc(body)), None, &|_| None, 5000).unwrap()
    }

    #[test]
    fn a_plain_paragraph_keeps_its_dominant_look_off_the_runs() {
        let t = html(r##"<Block><Span Text="Hello "><Style FontFamily="Montserrat" FontSize="12" ForegroundColor="#171717" FontIsBold="False"/></Span>
            <Span Text="world"><Style FontFamily="Montserrat" FontSize="12" ForegroundColor="#171717" FontIsBold="False"/></Span></Block>"##);
        assert_eq!(t.html, "<p>Hello world</p>");
        assert_eq!(t.plain, "Hello world");
        assert_eq!(t.look.family.as_deref(), Some("Montserrat"));
        assert_eq!(t.look.size_px, Some(16.0));
        assert_eq!(t.look.color.as_deref(), Some("#171717"));
        assert!(!t.look.bold);
    }

    #[test]
    fn runs_that_differ_carry_their_formatting() {
        let t = html(
            r##"<Block><Style Justification="Center"/>
              <Span Text="Long normal text "><Style FontSize="12" ForegroundColor="#000000"/></Span>
              <Span Text="bold"><Style FontSize="12" FontIsBold="True" ForegroundColor="#000000"/></Span>
              <Span Text=" red"><Style FontSize="12" ForegroundColor="#ff0000" FontIsItalic="True" FontIsUnderline="True"/></Span>
              <Span Text=" big"><Style FontSize="24" ForegroundColor="#000000"/></Span></Block>"##,
        );
        assert_eq!(t.look.align, Some(Align::Center));
        assert_eq!(
            t.html,
            "<p>Long normal text <span style=\"font-weight:bold\">bold</span><u><span style=\"color:#ff0000;font-style:italic\"> red</span></u><span style=\"font-size:32px\"> big</span></p>"
        );
    }

    #[test]
    fn dominant_bold_makes_the_block_bold_and_alignment_follows_the_majority() {
        let t = html(
            r##"<Block><Style Justification="Right"/><Span Text="Title text"><Style FontIsBold="True"/></Span></Block>
                <Block><Style Justification="Left"/><Span Text="x"><Style FontIsBold="True"/></Span></Block>"##,
        );
        assert!(t.look.bold);
        assert_eq!(t.look.align, Some(Align::Right));
        assert_eq!(t.html, "<p>Title text</p><p style=\"text-align:left\">x</p>");
    }

    #[test]
    fn lists_breaks_escapes_and_links() {
        let body = r#"<Block><Style><ListStyle ListType="Bullet"/></Style><Span Text="one &amp; two"/></Block>
            <Block><Style><ListStyle ListType="Bullet"/></Style><Span Text="a&#13;&#10;b &lt;i&gt;"/></Block>
            <Block><Style><ListStyle ListType="Number"/></Style><Span Text="first"/></Block>
            <Block><Span Text="see here"><Style LinkId="L1"/></Span></Block>
            <Block><Span Text="and"><Style LinkId="L2"/></Span></Block>"#;
        let links = |id: &str| (id == "L1").then(|| "https://example.com/?a=1&b=\"2\"".to_owned());
        let t = convert(&only(&doc(body)), None, &links, 5000).unwrap();
        assert_eq!(
            t.html,
            "<ul><li>one &amp; two</li><li>a<br>b &lt;i&gt;</li></ul><ol><li>first</li></ol>\
             <p><a href=\"https://example.com/?a=1&amp;b=&quot;2&quot;\">see here</a></p><p>and</p>"
        );
    }

    #[test]
    fn empty_text_is_nothing() {
        assert!(convert(&only(&doc("<Block><Style/></Block>")), None, &|_| None, 5000).is_none());
        assert!(convert(&only("not xml"), None, &|_| None, 5000).is_none());
        assert!(convert(&only(""), None, &|_| None, 5000).is_none());
        assert_eq!(plain_of(&doc(r#"<Block><Span Text="a"/></Block><Block><Span Text="b"/></Block>"#)).as_deref(), Some("a\nb"));
    }

    #[test]
    fn the_formatted_copy_wins_when_it_has_the_current_words_else_it_only_lends_its_style() {
        let fmt = doc(r##"<Block><Style Justification="Center"/><Span Text="Words from the template"><Style FontFamily="Montserrat" FontSize="12" ForegroundColor="#171717"/></Span></Block>"##);
        let raw = doc(r#"<Block><Span Text="The real words"/></Block>"#);
        // Stale: the words differ, so the authored runs are used, in the formatted copy's style.
        let t = convert(&Sources { raw: &raw, fmt: &fmt, plain: "The real words" }, None, &|_| None, 5000).unwrap();
        assert_eq!(t.plain, "The real words");
        assert_eq!((t.look.family.as_deref(), t.look.size_px, t.look.color.as_deref(), t.look.align), (Some("Montserrat"), Some(16.0), Some("#171717"), Some(Align::Center)));
        // Current: the formatted copy is the text.
        let current = convert(&Sources { raw: &raw, fmt: &fmt, plain: "Words  from the   template" }, None, &|_| None, 5000).unwrap();
        assert_eq!(current.plain, "Words from the template");
        // Authored styling beats the stale copy's.
        let styled = doc(r##"<Block><Span Text="The real words"><Style FontSize="24" ForegroundColor="#ffffff"/></Span></Block>"##);
        let t = convert(&Sources { raw: &styled, fmt: &fmt, plain: "The real words" }, Some(Align::Right), &|_| None, 5000).unwrap();
        assert_eq!((t.look.size_px, t.look.color.as_deref(), t.look.family.as_deref()), (Some(32.0), Some("#ffffff"), Some("Montserrat")));
        assert_eq!(base_look(&fmt).size_px, Some(16.0));
    }

    #[test]
    fn long_text_is_cut_at_a_paragraph() {
        let para = format!("<Block><Span Text=\"{}\"/></Block>", "x".repeat(100));
        let t = convert(&only(&doc(&para.repeat(10))), None, &|_| None, 450).unwrap();
        assert!(t.cut);
        assert_eq!(t.html.matches("<p>").count(), 4);
    }

    #[test]
    fn colours() {
        assert_eq!(color("#FFAA00").as_deref(), Some("#ffaa00"));
        assert_eq!(color("#000000,00").as_deref(), Some("#000000"));
        assert_eq!(color("lt1,00").as_deref(), Some("#ffffff"));
        assert_eq!(color("accent1").as_deref(), Some("#4472c4"));
        assert_eq!(color("mystery"), None);
        assert_eq!(color("#12"), None);
    }

    #[test]
    fn fonts_must_be_plain_names() {
        assert_eq!(family("Montserrat Medium").as_deref(), Some("Montserrat Medium"));
        assert_eq!(family("+minor"), None);
        assert_eq!(family("a;}b").as_deref(), Some("ab"));
        assert_eq!(family(";;"), None);
    }
}
