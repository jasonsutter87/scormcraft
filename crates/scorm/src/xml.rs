//! Small helpers over `roxmltree`, matching elements and attributes by
//! local name so the namespace prefixes a tool picked don't matter.

use roxmltree::{Document, Node, ParsingOptions};

/// Decode package bytes as text, dropping a UTF-8 byte order mark.
pub fn decode(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.trim_start_matches('\u{feff}').to_owned()
}

/// Parse with a node-count cap (entity-expansion bombs hit it) and DTDs
/// allowed, since some authoring tools emit a `<!DOCTYPE>`.
pub fn parse(text: &str) -> Result<Document<'_>, roxmltree::Error> {
    if !scormcraft_core::xml_guard::xml_depth_within(text, scormcraft_core::xml_guard::MAX_XML_DEPTH) {
        return Err(roxmltree::Error::NodesLimitReached);
    }
    Document::parse_with_options(text, ParsingOptions { allow_dtd: true, nodes_limit: 200_000, ..ParsingOptions::default() })
}

pub fn name<'a>(n: Node<'a, '_>) -> &'a str {
    n.tag_name().name()
}

pub fn is<'a>(n: Node<'a, '_>, wanted: &str) -> bool {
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

/// Attribute by local name, case-insensitively.
pub fn attr<'a>(n: Node<'a, '_>, wanted: &str) -> Option<&'a str> {
    scormcraft_core::deadline::check();
    n.attributes().find(|a| a.name().eq_ignore_ascii_case(wanted)).map(|a| a.value())
}

/// All text under `n`, trimmed.
pub fn text(n: Node) -> String {
    n.descendants().inspect(|_| scormcraft_core::deadline::check()).filter(|d| d.is_text()).filter_map(|d| d.text()).collect::<String>().trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_by_local_name() {
        let src = decode(b"\xef\xbb\xbf<a:r xmlns:a='u' x:Kind='k' xmlns:x='v'><a:c> hi </a:c><c>there</c></a:r>");
        let doc = parse(&src).unwrap();
        let root = doc.root_element();
        assert_eq!(children(root, "c").count(), 2);
        assert_eq!(attr(root, "kind"), Some("k"));
        assert_eq!(text(root), "hi there");
    }
}
