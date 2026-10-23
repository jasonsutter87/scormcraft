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
use podium_core::is_allowed_css_color;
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
                "font-size" | "letter-spacing" | "line-height" => LENGTH.is_match(value),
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
}
