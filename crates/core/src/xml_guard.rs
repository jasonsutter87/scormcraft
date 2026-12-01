//! A cheap, iterative check that XML text is not nested deeply, to run
//! before a recursive parser sees it. Parsers such as `roxmltree` build the
//! tree by recursion, so the depth of a file must be bounded first.

/// Elements may nest this deep in any imported XML file.
pub const MAX_XML_DEPTH: usize = 100;

/// Whether `text` nests elements no deeper than `max` and declares no DTD
/// entities (a file that does is refused, as if too deep). Scans once, uses no
/// recursion, and skips comments, CDATA, processing instructions and
/// declarations. Malformed text is not judged here (the parser does that);
/// only the open-element depth reached before the problem counts.
pub fn xml_depth_within(text: &str, max: usize) -> bool {
    let b = text.as_bytes();
    let mut i = 0;
    let mut depth = 0usize;
    while i < b.len() {
        let Some(off) = b[i..].iter().position(|&c| c == b'<') else { return true };
        i += off;
        let rest = &b[i..];
        if rest.starts_with(b"<!--") {
            match find(rest, b"-->") {
                Some(e) => i += e + 3,
                None => return true,
            }
        } else if rest.starts_with(b"<![CDATA[") {
            match find(rest, b"]]>") {
                Some(e) => i += e + 3,
                None => return true,
            }
        } else if rest.starts_with(b"<?") {
            match find(rest, b"?>") {
                Some(e) => i += e + 2,
                None => return true,
            }
        } else if rest.starts_with(b"<!") {
            // A declaration; its internal subset may hold `>` in brackets or quotes.
            let (mut j, mut brackets, mut quote) = (2, 0usize, 0u8);
            loop {
                let Some(&c) = rest.get(j) else { return true };
                if quote != 0 {
                    if c == quote {
                        quote = 0;
                    }
                } else {
                    match c {
                        b'"' | b'\'' => quote = c,
                        b'[' => brackets += 1,
                        b']' => brackets = brackets.saturating_sub(1),
                        b'>' if brackets == 0 => break,
                        _ => {}
                    }
                }
                j += 1;
            }
            // Entity declarations let a small file expand into a tree deeper
            // than its text shows; no importer needs them.
            if rest[..j].windows(8).any(|w| w == b"<!ENTITY") {
                return false;
            }
            i += j + 1;
        } else {
            let closing = rest.get(1) == Some(&b'/');
            let (mut j, mut quote) = (1, 0u8);
            loop {
                let Some(&c) = rest.get(j) else { return true };
                if quote != 0 {
                    if c == quote {
                        quote = 0;
                    }
                } else if c == b'"' || c == b'\'' {
                    quote = c;
                } else if c == b'>' {
                    break;
                }
                j += 1;
            }
            if closing {
                depth = depth.saturating_sub(1);
            } else if rest[j - 1] != b'/' {
                depth += 1;
                if depth > max {
                    return false;
                }
            }
            i += j + 1;
        }
    }
    true
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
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
    fn a_huge_nest_is_refused_without_recursion() {
        assert!(!xml_depth_within(&"<a>".repeat(5_000_000), MAX_XML_DEPTH));
    }
}
