//! A cheap, iterative check that XML text is not nested deeply, to run
//! before a recursive parser sees it. Parsers such as `roxmltree` build the
//! tree by recursion, so the depth of a file must be bounded first.

/// Elements may nest this deep in any imported XML file.
pub const MAX_XML_DEPTH: usize = 100;

/// The same for a drawing: programs nest groups a few dozen deep, and a
/// browser stops at 512 in a page.
const MAX_DRAWING_DEPTH: usize = 256;

/// Most attributes one tag may carry. A parser compares each with all before
/// it, so a tag with a hundred thousand takes minutes to read.
pub const MAX_TAG_ATTRIBUTES: usize = 128;
/// Most attributes one file may carry: each is kept, like an element.
pub const MAX_ATTRIBUTES: usize = 2_000_000;
/// Most namespaces in scope at one place, and most copies of them in a file:
/// an element that declares one copies all those around it.
const MAX_NAMESPACES: usize = 256;
const MAX_NAMESPACE_COPIES: usize = 4_000_000;
/// Most comparisons of them in a file: each one copied is compared with those
/// copied before it. A real file of 100,000 elements that all declare one, 20
/// in scope, makes 20 million.
const MAX_NAMESPACE_WORK: usize = 50_000_000;
/// Most bytes a drawing's entities may add where they are used. Programs
/// declare short names of namespaces and use each a few times.
const MAX_ENTITY_BYTES: usize = 1_000_000;

/// Whether `text` nests elements no deeper than `max`, carries no more
/// attributes and namespaces than the limits above, and declares no DTD
/// entities (a file that does is refused, as if too deep). Scans once, uses no
/// recursion, and skips comments, CDATA, processing instructions and
/// declarations where `roxmltree` does. Malformed text is not judged here (the
/// parser does that); only what came before the problem counts.
pub fn xml_depth_within(text: &str, max: usize) -> bool {
    scan(text, max, false).is_some()
}

/// The same limits for a drawing, which may nest deeper and
/// declare entities, as long as those hold no elements or other entities and
/// don't make it much longer.
pub fn drawing_within(text: &str) -> bool {
    scan(text, MAX_DRAWING_DEPTH, true).is_some()
}

/// What a file that passes costs to keep parsed on top of its elements, in
/// elements: its attributes, its copies of namespaces and the time those take.
pub fn xml_extra(text: &str) -> usize {
    scan(text, usize::MAX, true).unwrap_or(usize::MAX)
}

fn scan(text: &str, max: usize, entities: bool) -> Option<usize> {
    let b = text.as_bytes();
    let mut i = 0;
    // For each open element, the namespaces in scope inside it.
    let mut open: Vec<usize> = Vec::new();
    let (mut attributes, mut copies, mut compared) = (0usize, 0usize, 0usize);
    let mut longest = 0;
    while let Some(off) = b[i..].iter().position(|&c| c == b'<') {
        i += off;
        let rest = &b[i..];
        let end = if rest.starts_with(b"<!--") {
            after(rest, 4, b"-->")
        } else if rest.starts_with(b"<![CDATA[") {
            after(rest, 9, b"]]>")
        } else if rest.starts_with(b"<?") {
            after(rest, 2, b"?>")
        } else if rest.starts_with(b"<!") {
            declaration(rest, entities, &mut longest)?
        } else {
            let tag = tag(rest)?;
            if let Some(Tag { end, closing: false, own, empty, namespaces }) = tag {
                attributes += own;
                let mut scope = open.last().copied().unwrap_or(0);
                if namespaces > 0 {
                    scope += namespaces;
                    copies += scope;
                    compared += scope * scope / 2;
                }
                if attributes > MAX_ATTRIBUTES || scope > MAX_NAMESPACES || copies > MAX_NAMESPACE_COPIES || compared > MAX_NAMESPACE_WORK {
                    return None;
                }
                if !empty {
                    open.push(scope);
                    if open.len() > max {
                        return None;
                    }
                }
                Some(end)
            } else {
                open.pop();
                tag.map(|t| t.end)
            }
        };
        match end {
            Some(e) => i += e,
            None => break,
        }
    }
    if longest > 0 && b.iter().filter(|&&c| c == b'&').count().saturating_mul(longest) > MAX_ENTITY_BYTES {
        return None;
    }
    Some(attributes + copies / 32 + compared / 16)
}

struct Tag {
    end: usize,
    closing: bool,
    empty: bool,
    own: usize,
    namespaces: usize,
}

/// The tag `rest` starts with; `Some(None)` when it never ends, `None` when
/// it carries too many attributes.
fn tag(rest: &[u8]) -> Option<Option<Tag>> {
    let (mut quote, mut name) = (0u8, None);
    let (mut own, mut namespaces) = (0, 0);
    for (j, &c) in rest.iter().enumerate().skip(1) {
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
            continue;
        }
        match c {
            b'"' | b'\'' => (quote, name) = (c, None),
            b'>' => return Some(Some(Tag { end: j + 1, closing: rest[1] == b'/', empty: rest[j - 1] == b'/', own, namespaces })),
            b'=' => {
                own += 1;
                namespaces += usize::from(name.take().is_some_and(|n: usize| rest[n..].starts_with(b"xmlns")));
                if own > MAX_TAG_ATTRIBUTES {
                    return None;
                }
            }
            // Space may stand between a name and its `=`.
            c if c.is_ascii_whitespace() => {}
            _ if name.is_none() || rest[j - 1].is_ascii_whitespace() => name = Some(j),
            _ => {}
        }
    }
    Some(None)
}

/// Where the declaration `rest` starts with ends, read as `roxmltree` reads
/// it: `Some(None)` when it never does, `None` when it is refused. Entities
/// let a small file expand into a tree deeper than its text shows; no
/// importer needs them, and a drawing's may hold no elements and no references:
/// one that names another grows by its every use. `longest` grows to the
/// longest declared.
fn declaration(rest: &[u8], entities: bool, longest: &mut usize) -> Option<Option<usize>> {
    // Up to the internal subset, where quotes count.
    let Some((c, mut j)) = unquoted(rest, 2, b"[>") else { return Some(None) };
    if c == b'>' {
        return Some(Some(j));
    }
    loop {
        while rest.get(j).is_some_and(u8::is_ascii_whitespace) {
            j += 1;
        }
        let at = &rest[j..];
        let end = if at.starts_with(b"]") {
            return Some(at.iter().position(|&c| c == b'>').map(|e| j + e + 1));
        } else if at.starts_with(b"<!--") {
            after(at, 4, b"-->")
        } else if at.starts_with(b"<?") {
            after(at, 2, b"?>")
        } else if at.starts_with(b"<!ENTITY") {
            if !entities {
                return None;
            }
            let end = unquoted(at, 8, b">").map(|(_, e)| e);
            if let Some(e) = end {
                if at[1..e].iter().any(|c| matches!(c, b'<' | b'&')) {
                    return None;
                }
                *longest = (*longest).max(e);
            }
            end
        } else {
            // Quotes don't count in the others; anything else is an error.
            after(at, 1, b">")
        };
        match end {
            Some(e) => j += e,
            None => return Some(None),
        }
    }
}

/// The first of `wanted` outside quotes from `from` on, and the place after it.
fn unquoted(hay: &[u8], from: usize, wanted: &[u8]) -> Option<(u8, usize)> {
    let mut quote = 0u8;
    for (j, &c) in hay.iter().enumerate().skip(from) {
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
        } else if c == b'"' || c == b'\'' {
            quote = c;
        } else if wanted.contains(&c) {
            return Some((c, j + 1));
        }
    }
    None
}

/// The place after the first `needle` at or after `from`.
fn after(hay: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    hay.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|e| from + e + needle.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nested(n: usize) -> String {
        format!("{}x{}", "<a>".repeat(n), "</a>".repeat(n))
    }

    #[test]
    fn counts_open_elements() {
        assert!(xml_depth_within(&nested(5), 5));
        assert!(!xml_depth_within(&nested(6), 5));
        assert!(xml_depth_within(&nested(100_000).replace("<a>", "<a/>"), 5), "self-closing tags do not nest");
    }

    #[test]
    fn ignores_comments_cdata_and_quoted_brackets() {
        let t = String::from(r#"<?xml version="1.0"?><!-- <a><a><a> --><r k="><a><a>"><![CDATA[<a><a><a>]]></r>"#);
        assert!(xml_depth_within(&t, 1));
        assert!(xml_depth_within(r#"<!DOCTYPE r [<!ELEMENT r ANY>]><r/>"#, 1), "a DTD without entities is fine");
    }

    #[test]
    fn entity_declarations_are_refused() {
        let t = r#"<?xml version="1.0"?><!DOCTYPE r [<!ENTITY e "<a><a><a>">]><r>&e;</r>"#;
        assert!(!xml_depth_within(t, 100));
    }

    #[test]
    fn nothing_hides_from_the_guard_in_a_comment_or_a_doctype() {
        let deep = nested(6);
        for hidden in [
            format!("<!--><a ' --><r>{deep}</r>"),
            format!("<!DOCTYPE r [<!-- ' -->]><r>{deep}</r>"),
            format!("<!DOCTYPE r [<?p ' ?>]><r>{deep}</r>"),
            format!("<!DOCTYPE r [<!ELEMENT r ' >]><r>{deep}</r>"),
            format!("<!DOCTYPE r SYSTEM \"[\" [ ] ><r>{deep}</r>"),
        ] {
            assert!(roxmltree::Document::parse_with_options(&hidden, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).is_ok(), "{hidden}");
            assert!(!xml_depth_within(&hidden, 5), "{hidden}");
            assert!(xml_depth_within(&hidden, 7), "{hidden}");
        }
        assert!(!xml_depth_within("<!DOCTYPE r [<!-- ' --><!ENTITY e 'x'>]><r/>", 5));
    }

    #[test]
    fn attributes_and_namespaces_are_bounded() {
        let attrs = |n: usize| (0..n).map(|i| format!(" a{i} = '>='")).collect::<String>();
        assert_eq!(scan(&format!("<r{}/>", attrs(MAX_TAG_ATTRIBUTES)), 5, false), Some(MAX_TAG_ATTRIBUTES));
        assert!(!xml_depth_within(&format!("<r{}/>", attrs(MAX_TAG_ATTRIBUTES + 1)), 5));
        assert!(!drawing_within(&format!("<svg{}", attrs(100_000))), "also when the tag never ends");
        assert!(!xml_depth_within(&format!("<r>{}</r>", format!("<a{}/>", attrs(100)).repeat(MAX_ATTRIBUTES / 100 + 1)), 5));
        // Each element that declares a namespace copies those around it.
        let around = (0..100).map(|i| format!(" xmlns:n{i}='u'")).collect::<String>();
        let file = |n: usize| format!("<r{around}>{}</r>", "<a xmlns:m = 'v'/>".repeat(n));
        assert!(xml_depth_within(&file(1_000), 5));
        assert!(!xml_depth_within(&file(60_000), 5));
        assert!(!xml_depth_within(&format!("<r{around}><r{around}><r{around}/></r></r>"), 5));
        // With many in scope, comparing them is what takes the time.
        let many = format!("<r{around}><r{}>{}</r></r>", around.replace(":n", ":m"), "<a xmlns:k='v'/>".repeat(5_000));
        assert!(!xml_depth_within(&many, 5));
    }

    #[test]
    fn a_drawing_may_declare_entities_without_elements() {
        let svg = |e: &str| format!("<!DOCTYPE svg [<!ENTITY ns \"{e}\">]><svg xmlns=\"&ns;\"/>");
        assert!(drawing_within(&svg("http://www.w3.org/2000/svg")));
        assert!(!drawing_within(&svg("<g/>")));
        // One that names others, or is used very often, makes a small file huge.
        assert!(!drawing_within(&svg("&lt;&other;")));
        let used = |len: usize, times: usize| format!("<!DOCTYPE svg [<!ENTITY e '{}'>]><svg><text>{}</text></svg>", "x".repeat(len), "&e;".repeat(times));
        assert!(drawing_within(&used(40, 5_000)));
        assert!(drawing_within(&used(400_000, 2)));
        assert!(!drawing_within(&used(1_000, 1_001)));
    }

    #[test]
    fn a_huge_nest_is_refused_without_recursion() {
        assert!(drawing_within(&format!("{}{}", "<g>".repeat(200), "</g>".repeat(200))));
        assert!(!drawing_within(&"<g>".repeat(300)));
        assert!(!xml_depth_within(&"<a>".repeat(5_000_000), MAX_XML_DEPTH));
    }
}
