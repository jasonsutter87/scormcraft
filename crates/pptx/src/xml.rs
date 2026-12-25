//! Small helpers over `roxmltree`, matching elements and attributes by
//! local name so the namespace prefixes a tool picked don't matter.

use roxmltree::{Document, Node, ParsingOptions};

/// The namespace of `r:id`, `r:embed` and `r:link`.
const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Decode part bytes as text, dropping a UTF-8 byte order mark.
pub fn decode(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.trim_start_matches('\u{feff}').to_owned()
}

/// Parse with a node-count cap, so entity-expansion bombs hit it.
pub fn parse(text: &str) -> Result<Document<'_>, roxmltree::Error> {
    if !scormcraft_core::xml_guard::xml_depth_within(text, scormcraft_core::xml_guard::MAX_XML_DEPTH) {
        return Err(roxmltree::Error::NodesLimitReached);
    }
    Document::parse_with_options(text, ParsingOptions { allow_dtd: true, nodes_limit: 500_000, ..ParsingOptions::default() })
}

/// What a part costs to decode and parse, whether it is sound or not.
pub fn reading(text: &str) -> usize {
    text.len() / 64
}

/// What a parsed part costs to read through, in elements.
pub fn cost(doc: &Document, text: &str) -> usize {
    doc.root().descendants().len().saturating_add(scormcraft_core::xml_guard::xml_extra(text))
}

pub fn is(n: Node, wanted: &str) -> bool {
    scormcraft_core::deadline::check();
    n.is_element() && n.tag_name().name() == wanted
}

pub fn child<'a, 'b>(n: Node<'a, 'b>, wanted: &str) -> Option<Node<'a, 'b>> {
    n.children().find(|c| is(*c, wanted))
}

pub fn children<'a, 'b>(n: Node<'a, 'b>, wanted: &'a str) -> impl Iterator<Item = Node<'a, 'b>> {
    n.children().filter(move |c| is(*c, wanted))
}

pub fn descendants<'a, 'b>(n: Node<'a, 'b>, wanted: &'a str) -> impl Iterator<Item = Node<'a, 'b>> {
    n.descendants().filter(move |c| is(*c, wanted))
}

/// The first descendant, at any depth, named `wanted`.
pub fn find<'a, 'b>(n: Node<'a, 'b>, wanted: &str) -> Option<Node<'a, 'b>> {
    n.descendants().find(|c| c != &n && is(*c, wanted))
}

/// A plain (un-prefixed) attribute. `roxmltree` would also match a
/// namespaced one of the same local name (`r:id` for `id`).
pub fn attr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    scormcraft_core::deadline::check();
    n.attributes().find(|a| a.namespace().is_none() && a.name() == name).map(|a| a.value())
}

/// A relationship-id attribute (`r:id`, `r:embed`, `r:link`).
pub fn rattr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attribute((REL_NS, name))
}

pub fn num(n: Node, name: &str) -> Option<f64> {
    attr(n, name)?.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// An OOXML boolean: `1` or `true`.
pub fn flag(n: Node, name: &str) -> Option<bool> {
    attr(n, name).map(|v| matches!(v, "1" | "true" | "on"))
}

/// All text under `n`, with no trimming.
pub fn text_of(n: Node) -> String {
    n.descendants().inspect(|_| scormcraft_core::deadline::check()).filter(|d| d.is_text()).filter_map(|d| d.text()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_by_local_name() {
        let src = decode(b"\xef\xbb\xbf<a:r xmlns:a='u' xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' r:id='rId1' id='7'><a:c>hi </a:c><c>there</c></a:r>");
        let doc = parse(&src).unwrap();
        let root = doc.root_element();
        assert_eq!(children(root, "c").count(), 2);
        assert_eq!(rattr(root, "id"), Some("rId1"));
        assert_eq!(attr(root, "id"), Some("7"));
        assert_eq!(num(root, "id"), Some(7.0));
        assert_eq!(text_of(root), "hi there");
        assert!(find(root, "c").is_some() && find(root, "r").is_none());
    }
}
