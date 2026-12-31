//! Sanitising rich text before it is inserted into the page.
//!
//! Text blocks store HTML per locale. Whatever the source (studio, import,
//! a hand-edited file), it is cleaned here at render time: a fixed set of
//! formatting tags, https links that open safely, and inline styles cut
//! down to a few typography properties whose values are re-validated.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use ammonia::Builder;
use scormcraft_core::is_allowed_css_color;
use regex::Regex;

const TAGS: &[&str] = &[
    "p", "br", "span", "div", "strong", "b", "em", "i", "u", "s", "sub", "sup", "small", "mark", "a", "ul", "ol",
    "li", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "code", "pre", "hr",
];

static SANITIZER: LazyLock<Builder<'static>> = LazyLock::new(|| {
    let mut b = Builder::empty();
    b.tags(TAGS.iter().copied().collect())
        .tag_attributes(HashMap::from([("a", HashSet::from(["href"]))]))
        .generic_attributes(HashSet::from(["style"]))
        .url_schemes(HashSet::from(["https", "mailto"]))
        .url_relative(ammonia::UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer"))
        .clean_content_tags(HashSet::from(["script", "style"]))
        .attribute_filter(|_, attr, value| match attr {
            "style" => {
                let s = clean_style(value);
                (!s.is_empty()).then_some(Cow::Owned(s))
            }
            _ => Some(Cow::Borrowed(value)),
        });
    b
});

/// Clean rich text for insertion as HTML.
pub fn sanitize(html: &str) -> String {
    // Absurdly nested markup is shown as plain text, never parsed.
    if scormcraft_core::html_nests_too_deeply(html) {
        return ammonia::clean_text(html);
    }
    // Copies of a component show the same text, and it is drawn again at every
    // tick of the clock, so texts cleaned lately are kept.
    thread_local! {
        static KEPT: Kept = Kept::default();
    }
    KEPT.with(|kept| kept.get_or(html, || SANITIZER.clean(html).to_string()))
}

/// What texts became, kept while there is room: working the same one out
/// again at every tick is most of what drawing it costs.
#[derive(Debug, Default)]
pub(crate) struct Kept(RefCell<(usize, HashMap<String, String>)>);

impl Kept {
    pub(crate) fn get_or(&self, html: &str, make: impl FnOnce() -> String) -> String {
        /// Shorter texts are as quick to make again, and bytes kept in all.
        const WORTH_KEEPING: usize = 64;
        const KEPT_BYTES: usize = 1_000_000;
        if html.len() < WORTH_KEEPING {
            return make();
        }
        if let Some(done) = self.0.borrow().1.get(html) {
            return done.clone();
        }
        let made = make();
        let bytes = html.len() + made.len();
        if bytes <= KEPT_BYTES / 10 {
            let (held, kept) = &mut *self.0.borrow_mut();
            if *held + bytes > KEPT_BYTES {
                kept.clear();
                *held = 0;
            }
            *held += bytes;
            kept.insert(html.to_owned(), made.clone());
        }
        made
    }
}

/// A copy starts empty, and two are the same: what is kept can always be made again.
impl Clone for Kept {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for Kept {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// Most characters the values of variables add to one text.
const MAX_VALUES: usize = 10_000;

static LENGTH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{1,4}(?:\.\d{1,3})?(?:px|em|rem|%)$").unwrap());
static KEYWORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z-]{1,20}$").unwrap());

/// Keep only `property: value` pairs whose property is allowed and whose
/// value has the expected shape.
fn clean_style(style: &str) -> String {
    style
        .split(';')
        .filter_map(|decl| {
            let (prop, value) = decl.split_once(':')?;
            let (prop, value) = (prop.trim().to_ascii_lowercase(), value.trim());
            let ok = match prop.as_str() {
                "color" | "background-color" => is_allowed_css_color(value),
                "font-size" | "letter-spacing" | "line-height" | "margin-top" | "margin-bottom" => LENGTH.is_match(value),
                "font-weight" => matches!(value, "normal" | "bold" | "100" | "200" | "300" | "400" | "500" | "600" | "700" | "800" | "900"),
                "font-style" => matches!(value, "normal" | "italic"),
                "text-decoration" | "text-decoration-line" => {
                    value.split_whitespace().all(|v| matches!(v, "none" | "underline" | "line-through" | "overline"))
                }
                "text-align" => matches!(value, "left" | "center" | "right" | "justify"),
                "text-transform" => matches!(value, "none" | "uppercase" | "lowercase" | "capitalize"),
                "vertical-align" => KEYWORD.is_match(value),
                _ => false,
            };
            ok.then(|| format!("{prop}:{value}"))
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// Where the tags of `html` are, their attributes included.
fn tags(html: &str) -> Vec<std::ops::Range<usize>> {
    let (mut out, mut start, mut quote) = (Vec::new(), None, None);
    for (i, b) in html.bytes().enumerate() {
        match (start, quote) {
            (None, _) if b == b'<' => start = Some(i),
            (Some(_), None) if b == b'"' || b == b'\'' => quote = Some(b),
            (Some(_), Some(q)) if b == q => quote = None,
            (Some(s), None) if b == b'>' => {
                out.push(s..i);
                start = None;
            }
            _ => {}
        }
    }
    out.extend(start.map(|s| s..html.len()));
    out
}

/// `html` with each `%Name%` replaced by `values[Name]`, escaped: a course
/// shows a variable in its text this way, as Storyline does. A dotted name
/// the course has no variable for falls back to `*.<last part>`, so
/// `%Quiz1.ScorePoints%` is the score whatever the quiz is called. Anything
/// else (`100%`, a name nobody set) stays as written, as do names past
/// [`MAX_VALUES`] characters of values.
///
/// In a course that knows the learner's name, the address of a link takes no
/// values: a click would send the name to whoever the link leads to.
pub fn with_values(html: &str, values: &std::collections::BTreeMap<String, String>) -> String {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"%([A-Za-z][A-Za-z0-9_.]{0,63})%").expect("valid"));
    if values.is_empty() || !html.contains('%') {
        return html.to_owned();
    }
    let mut room = MAX_VALUES;
    let private = values.keys().any(|k| k.starts_with("Learner."));
    let tags = if private { tags(html) } else { Vec::new() };
    NAME.replace_all(html, |c: &regex::Captures| {
        let name = &c[1];
        let at = c.get(0).map_or(0, |m| m.start());
        if tags.iter().any(|t| t.contains(&at)) {
            return c[0].to_owned();
        }
        let found = values.get(name).or_else(|| name.rsplit_once('.').and_then(|(_, last)| values.get(&format!("*.{last}"))));
        match found {
            // Escaped for any place a name can sit, an attribute too (a
            // link's address): a value never ends the attribute it is in.
            Some(v) if v.len() > room => c[0].to_owned(),
            Some(v) => {
                let v = v.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;");
                room = room.saturating_sub(v.len());
                v
            }
            None => c[0].to_owned(),
        }
    })
    .into_owned()
}

/// Plain text with all markup removed, e.g. for alt text or labels.
pub fn plain(html: &str) -> String {
    let mut b = Builder::empty();
    b.tags(HashSet::new());
    let text = b.clean(html).to_string();
    // `&amp;` last: decoding it first would turn a literal "&lt;" in the
    // source ("&amp;lt;") into "<".
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", "\u{a0}")
        .replace("&amp;", "&")
}

/// Sanitized rich text with only the first `fraction` of its characters
/// showing, for the Typewriter effect. The rest is still laid out, but
/// transparent, so lines don't move as the text types, and screen readers
/// still read it all. Markup is kept as it is; an entity counts as one
/// character.
pub fn typed(html: &str, fraction: f64) -> String {
    let total = visible_chars(html);
    let mut left = (fraction.clamp(0.0, 1.0) * total as f64).ceil() as usize;
    if left >= total {
        return html.to_owned();
    }
    let mut out = String::with_capacity(html.len() + 64);
    let mut rest = html;
    while !rest.is_empty() {
        if rest.starts_with('<') {
            let end = rest.find('>').map_or(rest.len(), |i| i + 1);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let end = rest.find('<').unwrap_or(rest.len());
        let run = &rest[..end];
        rest = &rest[end..];
        // Split the run where typing has got to.
        let mut cut = run.len();
        let mut i = 0;
        for (n, c) in chars(run).enumerate() {
            if n == left {
                cut = i;
                break;
            }
            i += c.len();
        }
        let shown = run[..cut].len();
        left -= chars(&run[..shown]).count();
        out.push_str(&run[..cut]);
        if cut < run.len() {
            out.push_str(HIDDEN_OPEN);
            out.push_str(&run[cut..]);
            out.push_str("</span>");
        }
    }
    out
}

/// Where each paragraph, heading and bullet of rich text starts: the index
/// just after its tag's name. Blank lines are left out, and what is inside
/// one (a list in a bullet) belongs to it.
fn part_starts(html: &str) -> Vec<usize> {
    const PARTS: &[&str] = &["p", "li", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "pre"];
    let mut out = Vec::new();
    // The part being read: its tag, where its name ends, how deep in tags of
    // the same name, and where its content starts.
    let mut open: Option<(&str, usize, usize, usize)> = None;
    let mut at = 0;
    while let Some(i) = html[at..].find('<').map(|i| i + at) {
        let end = html[i..].find('>').map_or(html.len(), |e| i + e + 1);
        let closing = html[i + 1..].starts_with('/');
        let from = i + 1 + usize::from(closing);
        let len = html[from..end].find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(end - from);
        let name = &html[from..from + len];
        open = match open {
            None if !closing && PARTS.contains(&name) => Some((name, from + len, 1, end)),
            Some((n, s, d, c)) if n == name => match (closing, d) {
                (false, _) => Some((n, s, d + 1, c)),
                (true, 1) => {
                    let inside = &html[c..i];
                    if inside.contains("<img") || !plain(inside).trim().is_empty() {
                        out.push(s);
                    }
                    None
                }
                (true, _) => Some((n, s, d - 1, c)),
            },
            other => other,
        };
        at = end;
    }
    out
}

/// How many paragraphs and bullets an effect that plays by paragraph has to
/// go through.
pub fn part_count(html: &str) -> usize {
    part_starts(html).len()
}

/// Sanitized rich text with `style(i, n)` added to paragraph `i` of `n`.
/// Text with no paragraphs is one.
pub fn in_parts(html: &str, style: impl Fn(usize, usize) -> String) -> String {
    let starts = part_starts(html);
    if starts.is_empty() {
        return format!("<div style=\"{}\">{html}</div>", style(0, 1));
    }
    let mut out = String::with_capacity(html.len() + starts.len() * 48);
    let mut at = 0;
    for (i, &s) in starts.iter().enumerate() {
        out.push_str(&html[at..s]);
        at = s;
        let css = style(i, starts.len());
        if css.is_empty() {
            continue;
        }
        let tag = &html[s..html[s..].find('>').map_or(html.len(), |e| s + e)];
        const STYLE: &str = " style=\"";
        match tag.find(STYLE) {
            // Before its own: the two set different properties.
            Some(own) => {
                let cut = s + own + STYLE.len();
                out.push_str(&html[s..cut]);
                out.push_str(&css);
                at = cut;
            }
            None => out.push_str(&format!("{STYLE}{css}\"")),
        }
    }
    out.push_str(&html[at..]);
    out
}

/// Rich text as one flow. A text block lays its content out as a column (to
/// place it at the top, middle or bottom), where each loose piece of a
/// sentence would be a row of its own: "Wear <b>gloves</b> now" would take
/// three lines. Such a sentence is put in a box; paragraphs stay as they are.
pub fn in_one_flow(html: &str) -> Cow<'_, str> {
    const BLOCKS: &[&str] = &["p", "div", "ul", "ol", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "pre", "hr"];
    let (mut depth, mut pieces, mut loose) = (0usize, 0usize, false);
    let mut rest = html;
    while !rest.is_empty() {
        let Some(tag) = rest.strip_prefix('<') else {
            let end = rest.find('<').unwrap_or(rest.len());
            if depth == 0 && !rest[..end].trim().is_empty() {
                pieces += 1;
                loose = true;
            }
            rest = &rest[end..];
            continue;
        };
        let end = tag.find('>').unwrap_or(tag.len());
        let inside = &tag[..end];
        rest = tag.get(end + 1..).unwrap_or_default();
        if inside.starts_with('/') {
            depth = depth.saturating_sub(1);
            continue;
        }
        let name = inside.split([' ', '/']).next().unwrap_or_default();
        if depth == 0 {
            pieces += 1;
            loose |= !BLOCKS.contains(&name);
        }
        if !matches!(name, "br" | "hr") {
            depth += 1;
        }
    }
    if loose && pieces > 1 {
        Cow::Owned(format!("<div>{html}</div>"))
    } else {
        Cow::Borrowed(html)
    }
}

/// The span that holds text not typed yet.
const HIDDEN_OPEN: &str = "<span style=\"opacity:0\">";

/// The characters of a run of text, an entity (`&amp;`) as one.
pub(crate) fn chars(run: &str) -> impl Iterator<Item = &str> + '_ {
    let mut rest = run;
    std::iter::from_fn(move || {
        let c = rest.chars().next()?;
        let len = if c == '&' { rest.find(';').filter(|&i| i <= 10).map_or(1, |i| i + 1) } else { c.len_utf8() };
        let (head, tail) = rest.split_at(len);
        rest = tail;
        Some(head)
    })
}

/// How many characters of text `html` shows.
fn visible_chars(html: &str) -> usize {
    let mut n = 0;
    let mut rest = html;
    while !rest.is_empty() {
        if rest.starts_with('<') {
            rest = rest.find('>').map_or("", |i| &rest[i + 1..]);
            continue;
        }
        let end = rest.find('<').unwrap_or(rest.len());
        n += chars(&rest[..end]).count();
        rest = &rest[end..];
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_formatting() {
        let out = sanitize(r#"<p>Hi <strong>there</strong><br><a href="https://example.com">link</a></p>"#);
        assert_eq!(
            out,
            r#"<p>Hi <strong>there</strong><br><a href="https://example.com" rel="noopener noreferrer">link</a></p>"#
        );
    }

    #[test]
    fn removes_scripts_handlers_and_bad_urls() {
        let out = sanitize(
            r#"<p onclick="x()">a<script>alert(1)</script><img src=x onerror=alert(1)><a href="javascript:alert(1)">b</a><iframe src="https://e.com"></iframe></p>"#,
        );
        assert_eq!(out, "<p>a<a rel=\"noopener noreferrer\">b</a></p>");
    }

    #[test]
    fn filters_inline_styles() {
        let out = sanitize(r#"<span style="color: #ff0000; position: fixed; background: url(x); font-size: 20px; font-weight: bold">x</span>"#);
        assert_eq!(out, r#"<span style="color:#ff0000;font-size:20px;font-weight:bold">x</span>"#);
        let out = sanitize(r#"<span style="color: red; behavior: url(x)">x</span>"#);
        assert_eq!(out, "<span>x</span>");
    }

    #[test]
    fn plain_text() {
        assert_eq!(plain("<p>Tom &amp; <b>Jerry</b></p>"), "Tom & Jerry");
        // Escaped markup in the source stays literal text.
        assert_eq!(plain("1 &amp;lt; 2"), "1 &lt; 2");
    }

    #[test]
    fn typing_hides_the_rest_without_touching_markup() {
        let html = "<p>Hi <strong>there</strong> &amp; you</p>";
        assert_eq!(typed(html, 1.0), html);
        // 14 characters; half is 7: "Hi ther".
        assert_eq!(
            typed(html, 0.5),
            "<p>Hi <strong>ther<span style=\"opacity:0\">e</span></strong><span style=\"opacity:0\"> &amp; you</span></p>"
        );
        assert_eq!(typed(html, 0.0), "<p><span style=\"opacity:0\">Hi </span><strong><span style=\"opacity:0\">there</span></strong><span style=\"opacity:0\"> &amp; you</span></p>");
    }

    #[test]
    fn variables_show_in_text() {
        let values = std::collections::BTreeMap::from([("Name".to_owned(), "<Ann>".to_owned()), ("*.ScorePoints".to_owned(), "20".to_owned())]);
        assert_eq!(with_values("<p>Hi %Name%, %Quiz1.ScorePoints% / 30 · 100% %Nobody%</p>", &values), "<p>Hi &lt;Ann&gt;, 20 / 30 · 100% %Nobody%</p>");
        // A value inside an attribute stays inside it.
        let evil = std::collections::BTreeMap::from([("V".to_owned(), "\" onmouseover=\"alert(1)".to_owned())]);
        // A course that knows who is learning tells no link's site.
        let mut named = values.clone();
        named.insert("Learner.Name".to_owned(), "Ann".to_owned());
        let link = sanitize(r#"<p>%Learner.Name%<a href="https://x.example/?a=1>2&n=%Learner.Name%&v=%Name%">%Learner.Name%</a></p>"#);
        let out = with_values(&link, &named);
        assert!(out.starts_with("<p>Ann<a ") && out.contains("n=%Learner.Name%") && out.contains("v=%Name%") && out.ends_with(">Ann</a></p>"), "{out}");
        let html = sanitize(r#"<p><a href="https://x.example/%V%">hi</a></p>"#);
        let out = with_values(&html, &evil);
        assert!(!out.contains("\" onmouseover"), "{out}");
        assert!(out.contains("&quot; onmouseover=&quot;"), "{out}");
    }

    #[test]
    fn a_loose_sentence_stays_on_its_lines() {
        for same in ["Plain &amp; simple", "<p>One</p> <p>Two <b>bold</b></p>", "<strong>All bold</strong>", "<h2>Title</h2><ul><li>a</li></ul>", ""] {
            assert_eq!(in_one_flow(same), same);
        }
        for loose in ["Wear <b>gloves</b> now", "<b>Two</b><i>pieces</i>", "One<br>two", "Loose<p>Then a paragraph</p>"] {
            assert_eq!(in_one_flow(loose), format!("<div>{loose}</div>"));
        }
    }

    #[test]
    fn an_address_never_holds_a_bare_bracket() {
        // `typed` and the glossary's `mark` take the next `>` as a tag's end.
        let html = sanitize(r#"<p><a href="https://x.example/><img src=x onerror=alert(1)>">hello</a></p>"#);
        assert!(!html.contains("<img") && !html.contains("/>"), "{html}");
        assert!(!typed(&html, 0.1).contains("<img"));
    }

    #[test]
    fn paragraphs_and_bullets_are_styled_in_turn() {
        let html = r#"<h2>Title</h2><p><br></p><ul><li style="color:red">One<ul><li>inside</li></ul></li><li>Two</li></ul><p>End</p>"#;
        assert_eq!(part_count(html), 4);
        let out = in_parts(html, |i, n| if i == 0 { String::new() } else { format!("--p:{i}/{n};") });
        assert_eq!(
            out,
            r#"<h2>Title</h2><p><br></p><ul><li style="--p:1/4;color:red">One<ul><li>inside</li></ul></li><li style="--p:2/4;">Two</li></ul><p style="--p:3/4;">End</p>"#
        );
        assert_eq!(part_count("plain words"), 0);
        assert_eq!(in_parts("plain", |_, _| "a:b;".into()), r#"<div style="a:b;">plain</div>"#);
        assert_eq!(part_count("<p>cut off"), 0);
    }

    #[test]
    fn values_add_only_so_much_to_a_text() {
        let values = [("V".to_owned(), "'".repeat(5_000)), ("W".to_owned(), "ok".to_owned())].into();
        let out = with_values(&"%V%".repeat(1_666), &values);
        assert!(out.len() < 60_000 && out.ends_with("%V%"), "{}", out.len());
        assert_eq!(with_values(&"%W% ".repeat(1_000), &values), "ok ".repeat(1_000));
    }

    #[test]
    fn a_text_cleaned_before_comes_out_the_same() {
        let html = format!("<p onclick=\"x()\">{}</p><script>alert(1)</script>", "word ".repeat(40));
        let first = sanitize(&html);
        assert!(!first.contains("script") && !first.contains("onclick"));
        assert_eq!(sanitize(&html), first);
    }
}
