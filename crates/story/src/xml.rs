//! Small helpers over `roxmltree`.
//!
//! Storyline files carry hundreds of elements the importer has no use for,
//! so everything here looks things up by name and ignores the rest.

use roxmltree::{Document, Node, ParsingOptions};

/// The text of an XML file as UTF-8, without a byte-order mark.
pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}').to_owned()
}

/// Most XML nodes one file may hold; a bigger one is refused rather than
/// built (this bounds memory per file, whatever its zipped size).
pub const MAX_XML_NODES: u32 = 200_000;

/// Parse a file with the node cap applied.
pub fn parse(text: &str) -> Result<Document<'_>, roxmltree::Error> {
    if !scormcraft_core::xml_guard::xml_depth_within(text, scormcraft_core::xml_guard::MAX_XML_DEPTH) {
        return Err(roxmltree::Error::NodesLimitReached);
    }
    Document::parse_with_options(text, ParsingOptions { nodes_limit: MAX_XML_NODES, ..ParsingOptions::default() })
}

fn is(n: Node, name: &str) -> bool {
    scormcraft_core::deadline::check();
    n.is_element() && n.tag_name().name() == name
}

/// First child element called `name`.
pub fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| is(*c, name))
}

/// Child elements called `name`.
pub fn children<'a, 'i>(n: Node<'a, 'i>, name: &'a str) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(move |c| is(*c, name))
}

/// Every element below `n` called `name`, in document order.
pub fn descendants<'a, 'i>(n: Node<'a, 'i>, name: &'a str) -> impl Iterator<Item = Node<'a, 'i>> {
    n.descendants().filter(move |c| is(*c, name))
}

/// A finite number attribute.
pub fn num(n: Node, name: &str) -> Option<f64> {
    n.attribute(name)?.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// A `true`/`false` attribute (any case); `None` when absent or other.
pub fn flag(n: Node, name: &str) -> Option<bool> {
    match n.attribute(name)?.trim().to_ascii_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// A non-empty attribute.
pub fn attr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    scormcraft_core::deadline::check();
    n.attribute(name).map(str::trim).filter(|s| !s.is_empty())
}

/// An attribute that names another element by guid. Storyline writes the
/// all-zero guid for "nothing".
pub fn guid<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    attr(n, name).filter(|g| g.bytes().any(|b| b != b'0' && b != b'-'))
}

/// An ISO 8601 duration such as `PT0.75S` or `PT1M30S`, in milliseconds.
pub fn duration_ms(s: &str) -> Option<f64> {
    let rest = s.trim().strip_prefix("PT")?;
    let mut total = 0.0;
    let mut number = String::new();
    for c in rest.chars() {
        match c {
            'H' | 'M' | 'S' => {
                let v: f64 = number.parse().ok()?;
                total += v * match c {
                    'H' => 3_600_000.0,
                    'M' => 60_000.0,
                    _ => 1000.0,
                };
                number.clear();
            }
            c if c.is_ascii_digit() || c == '.' => number.push(c),
            _ => return None,
        }
    }
    number.is_empty().then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(duration_ms("PT0.75S"), Some(750.0));
        assert_eq!(duration_ms("PT1S"), Some(1000.0));
        assert_eq!(duration_ms("PT1M30S"), Some(90_000.0));
        assert_eq!(duration_ms("PT0S"), Some(0.0));
        assert_eq!(duration_ms("1S"), None);
        assert_eq!(duration_ms("PT1X"), None);
        assert_eq!(duration_ms("PT5"), None);
    }

    #[test]
    fn attributes() {
        let doc = roxmltree::Document::parse(r#"<a n="1.5" f="True" g="00000000-0000-0000-0000-000000000000" h="ab-1" e=" "><b/><c/><b/></a>"#).unwrap();
        let a = doc.root_element();
        assert_eq!(num(a, "n"), Some(1.5));
        assert_eq!(num(a, "missing"), None);
        assert_eq!(flag(a, "f"), Some(true));
        assert_eq!(guid(a, "g"), None);
        assert_eq!(guid(a, "h"), Some("ab-1"));
        assert_eq!(attr(a, "e"), None);
        assert_eq!(children(a, "b").count(), 2);
        assert_eq!(descendants(a, "c").count(), 1);
        assert!(child(a, "c").is_some());
        assert_eq!(text(b"\xef\xbb\xbf<a/>"), "<a/>");
    }
}
