//! Storyline text into the HTML a SCORMCraft text block takes.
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

use std::rc::Rc;

use roxmltree::Node;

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
    /// Line height as a multiple of the font size, when a style fixes it.
    pub line: Option<f64>,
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
    /// The paragraph style's line height, as a multiple of its font size.
    line: Option<f64>,
    /// It names one of the master's text styles (`StyleKey`).
    named: bool,
    /// Space before and after it, in px.
    before: Option<f64>,
    after: Option<f64>,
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
/// The formatted copy is used when its words are the object's current ones,
/// unless the authored runs name a text style: Storyline draws those in the
/// style, whatever the formatted copy says. Otherwise the authored runs are
/// used, with the formatted copy's style as the look for whatever they leave
/// unsaid.
pub fn convert(src: &Sources, default_align: Option<Align>, link: &dyn Fn(&str) -> Option<String>, max_html: usize) -> Option<Text> {
    let has_runs = |p: &Option<Vec<Para>>| p.as_ref().is_some_and(|p| p.iter().any(|p| !p.runs.is_empty()));
    let words = |p: &[Para]| p.iter().map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>()).collect::<Vec<_>>().join(" ");
    let same = |a: &str, b: &str| a.split_whitespace().eq(b.split_whitespace());
    let (raw, fmt) = (paragraphs(src.raw, link), paragraphs(src.fmt, link));
    let named = raw.as_deref().is_some_and(|p| p.iter().any(|p| p.named && !p.runs.is_empty()));
    let fmt_current = !named && has_runs(&fmt) && (src.plain.trim().is_empty() || fmt.as_deref().is_some_and(|p| same(&words(p), src.plain)));
    let (mut paras, base) = if fmt_current {
        (fmt?, None)
    } else if has_runs(&raw) {
        (raw?, fmt)
    } else {
        return None;
    };
    // A paragraph that names no alignment has the object's: a centred
    // heading over a left-aligned list stays centred.
    for p in &mut paras {
        p.align = p.align.or(default_align);
    }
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

fn num_of(n: Node, k: &str) -> Option<f64> {
    n.attribute(k)?.parse().ok()
}

/// The look an object's formatted copy gives, for text that has no runs.
pub fn base_look(fmt: &str) -> Look {
    paragraphs(fmt, &|_| None).map(|p| dominant(&p, None)).unwrap_or_default()
}

fn paragraphs(xml: &str, link: &dyn Fn(&str) -> Option<String>) -> Option<Vec<Para>> {
    if !xml.trim_start().starts_with('<') {
        return None;
    }
    let doc = crate::xml::parse(xml.trim_start_matches('\u{feff}')).ok()?;
    let content = child(doc.root_element(), "Content")?;
    let mut out = Vec::new();
    for block in children(content, "Block") {
        let style = child(block, "Style");
        // A paragraph style (`StyleKey="H1"`) is the master's; what a run
        // leaves unsaid is that style's.
        let named = style.and_then(|s| attr(s, "StyleKey")).and_then(|k| from_scheme(|sc| sc.styles.get(k).cloned()));
        let mut para = Para {
            align: style.and_then(|s| attr(s, "Justification")).and_then(Align::parse).or(named.as_ref().and_then(|n| n.align)),
            line: named.as_ref().and_then(|n| n.line),
            named: named.is_some(),
            before: style.and_then(|s| num_of(s, "SpacingBefore")).filter(|v| *v > 0.0 && *v < 500.0).map(|v| round1(v * PX_PER_PT)),
            after: style.and_then(|s| num_of(s, "SpacingAfter")).filter(|v| *v > 0.0 && *v < 500.0).map(|v| round1(v * PX_PER_PT)),
            list: style.and_then(|s| child(s, "ListStyle")).and_then(|l| match attr(l, "ListType")? {
                "None" => None,
                // "ListNumberedAsArabic", "...AsLowerRoman" ...: a numbered
                // list, shown with plain numbers.
                t if t.contains("Number") => Some(ListKind::Number),
                t if t.contains("Bullet") => Some(ListKind::Bullet),
                _ => None,
            }),
            runs: Vec::new(),
        };
        for span in children(block, "Span") {
            let text = span.attribute("Text").unwrap_or_default().replace("\r\n", "\n").replace('\r', "\n");
            if text.is_empty() {
                continue;
            }
            let mut r = run(span, text, link);
            if let Some(n) = &named {
                r.color = r.color.or(n.color.clone());
                r.family = r.family.or(n.family.clone());
                r.size_px = r.size_px.or(n.size_px);
                let says = |k: &str| child(span, "Style").and_then(|s| s.attribute(k)).is_some();
                if !says("FontIsBold") {
                    r.bold = n.bold;
                }
                if !says("FontIsItalic") {
                    r.italic = n.italic;
                }
                r.styled = true;
            }
            para.runs.push(r);
        }
        // Exact line spacing set on the paragraph itself, in points.
        if style.and_then(|s| attr(s, "LineSpacingRule")) == Some("Exactly") {
            let size = para.runs.iter().find_map(|r| r.size_px).or_else(|| named.as_ref().and_then(|n| n.size_px));
            if let (Some(pt), Some(size)) = (style.and_then(|s| num_of(s, "LineSpacing")), size) {
                para.line = Some(((pt * PX_PER_PT / size) * 100.0).round() / 100.0).filter(|l| (0.5..=5.0).contains(l));
            }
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
    r.color = attr(style, "ForegroundColor").and_then(color_linked);
    r.size_px = attr(style, "FontSize").and_then(|s| s.parse::<f64>().ok()).filter(|p| (1.0..=500.0).contains(p)).map(|p| round1(p * PX_PER_PT));
    r.family = attr(style, "FontFamily").and_then(family);
    r.link = attr(style, "LinkId").and_then(link);
    r
}

/// Most colours and text styles read from one master; Storyline writes a dozen or two of each.
const MAX_SCHEME_COLORS: usize = 200;
const MAX_SCHEME_STYLES: usize = 500;

/// A slide master's colour scheme and theme fonts: what `dk2`, `accent1`
/// and `+minor` mean on the slides built on it.
#[derive(Debug, Clone, Default)]
pub struct Scheme {
    /// `#rrggbb` by scheme name (`dk1`, `accent1`, ...).
    pub colors: std::collections::HashMap<String, String>,
    pub major: Option<String>,
    pub minor: Option<String>,
    /// Named text styles (`Heading 1` is also `H1`), as a paragraph's
    /// `StyleKey` names them.
    pub styles: std::rc::Rc<std::collections::HashMap<String, Look>>,
    /// The master the scheme belongs to, by path in the package.
    pub master: String,
    /// The scheme is the course theme's: its colours are written as the
    /// theme's (`var(--pd-accent1)`), so they follow the theme when it changes.
    pub link: bool,
}

impl Scheme {
    /// The `clrLst` and `fonts` of a `master` element.
    pub fn of_master(master: Node) -> Option<Scheme> {
        let list = child(master, "clrLst")?;
        let colors = list
            .children()
            .filter(|n| n.is_element())
            .take(MAX_SCHEME_COLORS)
            .filter_map(|n| {
                let val = child(n, "srgbClr")?.attribute("val")?;
                (val.len() == 6 && val.bytes().all(|b| b.is_ascii_hexdigit())).then(|| (n.tag_name().name().to_owned(), format!("#{}", val.to_ascii_lowercase())))
            })
            .collect();
        let fonts = child(master, "fonts");
        let font = |k| fonts.and_then(|f| f.attribute(k)).and_then(family);
        let mut scheme = Scheme { colors, major: font("major"), minor: font("minor"), styles: Default::default(), master: String::new(), link: false };
        let styles: Vec<(String, Option<String>, Look)> = child(master, "textStyles")
            .map(|l| children(l, "textStyle").take(MAX_SCHEME_STYLES).filter_map(|s| scheme.style(s)).collect())
            .unwrap_or_default();
        // Names first, so a custom style never loses to a built-in's level.
        let mut named = std::collections::HashMap::new();
        for (name, _, look) in &styles {
            named.insert(name.clone(), look.clone());
        }
        for (_, level, look) in styles {
            if let Some(level) = level {
                named.entry(level).or_insert(look);
            }
        }
        scheme.styles = named.into();
        Some(scheme)
    }

    /// A `textStyle`: its name, its level if it is a built-in style, and its look.
    fn style(&self, s: Node) -> Option<(String, Option<String>, Look)> {
        let name = attr(s, "name")?.to_owned();
        let level = s.attribute("typ").filter(|t| t.contains("BuiltIn")).and_then(|_| attr(s, "lev")).map(str::to_owned);
        let b = child(s, "bStyle")?;
        let base = child(b, "baseSpStl");
        let family = base.and_then(|n| attr(n, "fFam")).and_then(|f| match f {
            f if f.starts_with("+mj") || f.starts_with("+major") => self.major.clone(),
            f if f.starts_with('+') => self.minor.clone(),
            f => family(f),
        });
        let color = base.and_then(|n| child(n, "foreCol")).and_then(|c| {
            let k = c.children().find(|k| k.is_element())?;
            let val = k.attribute("val")?;
            match k.tag_name().name() {
                "srgbClr" => color(&format!("#{val}")),
                "schemeClr" => self.colors.get(val).cloned().or_else(|| color(val)),
                _ => None,
            }
        });
        let on = |k: &str| base.and_then(|n| n.attribute(k)).is_some_and(|v| v.eq_ignore_ascii_case("true"));
        let look = Look {
            family,
            size_px: base.and_then(|n| attr(n, "fSize")).and_then(|v| v.parse::<f64>().ok()).filter(|p| (1.0..=500.0).contains(p)).map(|p| round1(p * PX_PER_PT)),
            color,
            bold: on("bold"),
            italic: on("italic"),
            align: attr(b, "just").and_then(Align::parse),
            // "Exactly 38pt" on 38pt type is a line height of 1.
            line: (b.attribute("lsRule") == Some("Exactly"))
                .then(|| Some(num_of(b, "lineSp")? / num_of(base?, "fSize")?))
                .flatten()
                .filter(|l| (0.5..=4.0).contains(l)),
        };
        Some((name, level, look))
    }
}

thread_local! {
    static SCHEME: std::cell::RefCell<Option<Rc<Scheme>>> = const { std::cell::RefCell::new(None) };
}

/// Run `f` with `scheme` as the one theme colours and fonts resolve against.
pub fn with_scheme<T>(scheme: Option<&Rc<Scheme>>, f: impl FnOnce() -> T) -> T {
    struct Restore(Option<Rc<Scheme>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SCHEME.with(|s| *s.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(SCHEME.with(|s| s.replace(scheme.cloned())));
    f()
}

fn from_scheme<T>(f: impl FnOnce(&Scheme) -> Option<T>) -> Option<T> {
    SCHEME.with(|s| s.borrow().as_deref().and_then(f))
}

/// The font a name asks for. A theme font (`+minor`, `+major`) is the
/// master's, when its scheme is known.
pub fn family(name: &str) -> Option<String> {
    if name.starts_with("+mj") || name.starts_with("+major") {
        return from_scheme(|s| s.major.clone());
    }
    if name.starts_with('+') {
        return from_scheme(|s| s.minor.clone());
    }
    let clean: String = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).collect();
    let clean = clean.trim();
    (!clean.is_empty()).then(|| clean.to_owned())
}

/// A colour as `#rrggbb`. Storyline writes `#RRGGBB`, optionally with a
/// `,nn` suffix, or the name of a theme colour (`dk1`, `accent2`): that is the
/// slide master's (see [`with_scheme`]), or Office's default when the master
/// is unknown.
pub fn color(spec: &str) -> Option<String> {
    let head = spec.split(',').next()?.trim();
    if let Some(hex) = head.strip_prefix('#') {
        return (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{}", hex.to_ascii_lowercase()));
    }
    if let Some(c) = from_scheme(|s| s.colors.get(canonical(head)).cloned()) {
        return Some(c);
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

/// A scheme colour's name as a master's colour list has it.
fn canonical(name: &str) -> &str {
    match name {
        "tx1" => "dk1",
        "bg1" => "lt1",
        "tx2" => "dk2",
        "bg2" => "lt2",
        other => other,
    }
}

/// The theme colour name a spec uses, as the course theme's palette names it
/// (`accent1`, `dk1`; `tx1` is `dk1`).
pub fn theme_key(spec: &str) -> Option<&'static str> {
    Some(match spec.split(',').next()?.trim() {
        "dk1" | "tx1" => "dk1",
        "lt1" | "bg1" => "lt1",
        "dk2" | "tx2" => "dk2",
        "lt2" | "bg2" => "lt2",
        "accent1" => "accent1",
        "accent2" => "accent2",
        "accent3" => "accent3",
        "accent4" => "accent4",
        "accent5" => "accent5",
        "accent6" => "accent6",
        "hlink" => "hlink",
        "folHlink" => "folhlink",
        _ => return None,
    })
}

/// `var(--pd-accent1)` for a theme colour while the scheme in force is the
/// course theme's; `None` otherwise, when the colour has to be written out.
pub fn color_var(spec: &str) -> Option<String> {
    let key = theme_key(spec)?;
    let name = canonical(spec.split(',').next()?.trim());
    from_scheme(|s| (s.link && s.colors.contains_key(name)).then(|| format!("var(--pd-{key})")))
}

/// A colour for a block or run: linked to the theme where it can be.
pub fn color_linked(spec: &str) -> Option<String> {
    color_var(spec).or_else(|| color(spec))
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
        line: top(&paras.iter().filter(|p| !p.runs.is_empty()).map(|p| (p.line.map(|l| (l * 100.0) as i64), 1)).collect::<Vec<_>>()).map(|l| l as f64 / 100.0),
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
    let mut style = Vec::new();
    if let Some(a) = p.align.filter(|a| *a != block_align) {
        style.push(format!("text-align:{}", a.css()));
    }
    if let Some(l) = p.line.filter(|l| Some(*l) != look.line) {
        style.push(format!("line-height:{l}em"));
    }
    // Storyline puts no space between paragraphs unless it says so; a
    // browser's `<p>` has a line of it above and below, which pushed the end
    // of imported text out of its box.
    style.push(format!("margin-top:{}px", p.before.unwrap_or(0.0)));
    style.push(format!("margin-bottom:{}px", p.after.unwrap_or(0.0)));
    format!("<p style=\"{}\">{inner}</p>", style.join(";"))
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
    use roxmltree::Document;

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
        assert_eq!(t.html, "<p style=\"margin-top:0px;margin-bottom:0px\">Hello world</p>");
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
            "<p style=\"margin-top:0px;margin-bottom:0px\">Long normal text <span style=\"font-weight:bold\">bold</span><u><span style=\"color:#ff0000;font-style:italic\"> red</span></u><span style=\"font-size:32px\"> big</span></p>"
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
        assert_eq!(t.html, "<p style=\"margin-top:0px;margin-bottom:0px\">Title text</p><p style=\"text-align:left;margin-top:0px;margin-bottom:0px\">x</p>");
    }

    #[test]
    fn a_paragraph_that_names_no_alignment_has_the_objects() {
        let body = r#"<Block><Span Text="Heading"/></Block>
            <Block><Style Justification="Left"/><Span Text="A long first step of the list"/></Block>
            <Block><Style Justification="Left"/><Span Text="A long second step of the list"/></Block>"#;
        let t = convert(&only(&doc(body)), Some(Align::Center), &|_| None, 5000).unwrap();
        assert_eq!(t.look.align, Some(Align::Left), "most of the words are left-aligned");
        assert!(t.html.starts_with("<p style=\"text-align:center;"), "{}", t.html);
    }

    #[test]
    fn lists_breaks_escapes_and_links() {
        let body = r#"<Block><Style><ListStyle ListType="Bullet"/></Style><Span Text="one &amp; two"/></Block>
            <Block><Style><ListStyle ListType="Bullet"/></Style><Span Text="a&#13;&#10;b &lt;i&gt;"/></Block>
            <Block><Style><ListStyle ListType="Number"/></Style><Span Text="first"/></Block>
            <Block><Style><ListStyle ListType="ListNumberedAsArabic" ListTypeFormat="Period"/></Style><Span Text="second"/></Block>
            <Block><Style><ListStyle ListType="None"/></Style><Span Text="plain"/></Block>
            <Block><Span Text="see here"><Style LinkId="L1"/></Span></Block>
            <Block><Span Text="and"><Style LinkId="L2"/></Span></Block>"#;
        let links = |id: &str| (id == "L1").then(|| "https://example.com/?a=1&b=\"2\"".to_owned());
        let t = convert(&only(&doc(body)), None, &links, 5000).unwrap();
        assert_eq!(
            t.html,
            "<ul><li>one &amp; two</li><li>a<br>b &lt;i&gt;</li></ul><ol><li>first</li><li>second</li></ol>\
             <p style=\"margin-top:0px;margin-bottom:0px\">plain</p><p style=\"margin-top:0px;margin-bottom:0px\"><a href=\"https://example.com/?a=1&amp;b=&quot;2&quot;\">see here</a></p><p style=\"margin-top:0px;margin-bottom:0px\">and</p>"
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
    fn exact_line_spacing_and_space_after_a_paragraph() {
        let t = html(
            r##"<Block><Style LineSpacingRule="Exactly" LineSpacing="16" SpacingAfter="12"/><Span Text="One"><Style FontSize="16"/></Span></Block>
                <Block><Style SpacingBefore="6"/><Span Text="Two"><Style FontSize="16"/></Span></Block>
                <Block><Span Text="Three"><Style FontSize="16"/></Span></Block>"##,
        );
        assert_eq!(t.look.line, Some(1.0), "the block's: the only spacing set");
        assert_eq!(t.html, "<p style=\"margin-top:0px;margin-bottom:16px\">One</p><p style=\"margin-top:8px;margin-bottom:0px\">Two</p><p style=\"margin-top:0px;margin-bottom:0px\">Three</p>");
    }

    #[test]
    fn long_text_is_cut_at_a_paragraph() {
        let para = format!("<Block><Span Text=\"{}\"/></Block>", "x".repeat(100));
        let t = convert(&only(&doc(&para.repeat(10))), None, &|_| None, 450).unwrap();
        assert!(t.cut);
        assert_eq!(t.html.matches("<p ").count(), 3, "each paragraph is about 140 bytes of the 450");
    }

    #[test]
    fn colours() {
        assert_eq!(color("#FFAA00").as_deref(), Some("#ffaa00"));
        assert_eq!(color("#000000,00").as_deref(), Some("#000000"));
        assert_eq!(color("lt1,00").as_deref(), Some("#ffffff"));
        assert_eq!(color("accent1").as_deref(), Some("#4472c4"));
        assert_eq!(color("mystery"), None);
        let doc = Document::parse(r#"<master><clrLst><dk2><srgbClr val="000033"/></dk2><accent1><srgbClr val="29B494"/></accent1></clrLst><fonts major="Montserrat Medium" minor="Montserrat"/></master>"#).unwrap();
        let scheme = Rc::new(Scheme::of_master(doc.root_element()).unwrap());
        with_scheme(Some(&scheme), || {
            assert_eq!(color("tx2").as_deref(), Some("#000033"));
            assert_eq!(color("accent1").as_deref(), Some("#29b494"));
            assert_eq!(color("accent2").as_deref(), Some("#ed7d31"), "a name the master doesn't set keeps Office's");
            assert_eq!(family("+minor").as_deref(), Some("Montserrat"));
            assert_eq!(family("+mj-lt").as_deref(), Some("Montserrat Medium"));
        });
        assert_eq!(color("accent1").as_deref(), Some("#4472c4"), "and only inside");

        // A paragraph named for the master's Heading 1 takes its look.
        let doc = Document::parse(r#"<master><clrLst><dk2><srgbClr val="000033"/></dk2></clrLst><fonts major="Montserrat Medium" minor="Montserrat"/><textStyles>
            <textStyle name="Heading 1" lev="H1" typ="ModifiedBuiltIn"><bStyle just="Left" lsRule="Exactly" lineSp="38"><baseSpStl fFam="Montserrat" fSize="38" bold="true"><foreCol><srgbClr val="FFFFFF"/></foreCol></baseSpStl></bStyle></textStyle>
            <textStyle name="H5" lev="P" typ="ModifiedCustom"><bStyle><baseSpStl fFam="+minor" fSize="16" bold="true"><foreCol><schemeClr val="dk2"/></foreCol></baseSpStl></bStyle></textStyle>
        </textStyles></master>"#).unwrap();
        let scheme = Rc::new(Scheme::of_master(doc.root_element()).unwrap());
        let raw = r#"<Document><Content><Block><Style StyleKey="H1"/><Span Text="Introduction to Safety"/></Block></Content></Document>"#;
        let stale = r##"<Document><Content><Block><Span Text="Old words"><Style FontFamily="Montserrat" FontSize="12" ForegroundColor="#171717"/></Span></Block></Content></Document>"##;
        let t = with_scheme(Some(&scheme), || convert(&Sources { raw, fmt: stale, plain: "Introduction to Safety" }, None, &|_| None, 10_000)).unwrap();
        assert_eq!((t.look.color.as_deref(), t.look.size_px, t.look.bold), (Some("#ffffff"), Some(50.7), true));
        assert_eq!(t.look.line, Some(1.0), "exactly 38pt on 38pt type");
        let raw = r#"<Document><Content><Block><Style StyleKey="H5"/><Span Text="Safety Training"><Style ForegroundColor="lt1,00"/></Span></Block></Content></Document>"#;
        let t = with_scheme(Some(&scheme), || convert(&Sources { raw, fmt: "", plain: "Safety Training" }, None, &|_| None, 10_000)).unwrap();
        assert_eq!((t.look.color.as_deref(), t.look.family.as_deref()), (Some("#ffffff"), Some("Montserrat")), "the run's own colour wins");
        assert_eq!(color("#12"), None);

        // A named style beats a formatted copy that has the same words.
        let raw = r#"<Document><Content><Block><Style StyleKey="H1"/><Span Text="Instructions Layout"/></Block></Content></Document>"#;
        let fmt = r##"<Document><Content><Block><Style StyleKey="H1"/><Span Text="Instructions Layout"><Style FontFamily="Open Sans" FontSize="12" FontIsBold="False" ForegroundColor="#000033"/></Span></Block></Content></Document>"##;
        let t = with_scheme(Some(&scheme), || convert(&Sources { raw, fmt, plain: "Instructions Layout" }, None, &|_| None, 10_000)).unwrap();
        assert_eq!((t.look.family.as_deref(), t.look.size_px, t.look.bold), (Some("Montserrat"), Some(50.7), true));
    }

    #[test]
    fn fonts_must_be_plain_names() {
        assert_eq!(family("Montserrat Medium").as_deref(), Some("Montserrat Medium"));
        assert_eq!(family("+minor"), None);
        assert_eq!(family("a;}b").as_deref(), Some("ab"));
        assert_eq!(family(";;"), None);
    }
}
