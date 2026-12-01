//! Sanitising rich text before it is inserted into the page.
//!
//! Text blocks store HTML per locale. Whatever the source (studio, import,
//! a hand-edited file), it is cleaned here at render time: a fixed set of
//! formatting tags, https links that open safely, and inline styles cut
//! down to a few typography properties whose values are re-validated.

use std::borrow::Cow;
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
    SANITIZER.clean(html).to_string()
}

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

/// Plain text with all markup removed, e.g. for alt text or labels.
/// `html` with each `%Name%` replaced by `values[Name]`, escaped: a course
/// shows a variable in its text this way, as Storyline does. A dotted name
/// the course has no variable for falls back to `*.<last part>`, so
/// `%Quiz1.ScorePoints%` is the score whatever the quiz is called. Anything
/// else (`100%`, a name nobody set) stays as written.
pub fn with_values(html: &str, values: &std::collections::BTreeMap<String, String>) -> String {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"%([A-Za-z][A-Za-z0-9_.]{0,63})%").expect("valid"));
    if values.is_empty() || !html.contains('%') {
        return html.to_owned();
    }
    NAME.replace_all(html, |c: &regex::Captures| {
        let name = &c[1];
        let found = values.get(name).or_else(|| name.rsplit_once('.').and_then(|(_, last)| values.get(&format!("*.{last}"))));
        match found {
            // Escaped for any place a name can sit, an attribute too (a
            // link's address): a value never ends the attribute it is in.
            Some(v) => v.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;"),
            None => c[0].to_owned(),
        }
    })
    .into_owned()
}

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

/// The span that holds text not typed yet.
const HIDDEN_OPEN: &str = "<span style=\"opacity:0\">";

/// The characters of a run of text, an entity (`&amp;`) as one.
fn chars(run: &str) -> impl Iterator<Item = &str> + '_ {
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
        let html = sanitize(r#"<p><a href="https://x.example/%V%">hi</a></p>"#);
        let out = with_values(&html, &evil);
        assert!(!out.contains("\" onmouseover"), "{out}");
        assert!(out.contains("&quot; onmouseover=&quot;"), "{out}");
    }
}
