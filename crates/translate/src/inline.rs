//! Rich text as translators see it: words, with the markup between them
//! as numbered codes.
//!
//! A text block's HTML is cut into words and tags. Tags that open and close
//! around words (`<b>`..`</b>`) become one paired code, tags that stand alone
//! (`<br>`, `<img>`) become a single code, and `&amp;`-style entities become
//! the character they stand for. A translator may move or drop a code but
//! can't write a new tag: when a translation comes back, every code is
//! looked up in the text it was made from, so only markup the course already
//! had can return.

use std::collections::HashMap;

/// One piece of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Seg {
    Text(String),
    /// An opening tag whose closing tag follows, with the id they share.
    Open { id: u32, name: String, raw: String },
    Close { id: u32, raw: String },
    /// A tag on its own, or one that never closes (or closes without opening).
    Lone { id: u32, name: String, raw: String },
}

/// Tags that never have a closing tag.
const VOID: &[&str] = &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"];

/// Cut `html` into pieces. Never fails: what isn't a tag is text.
pub(crate) fn parse_html(html: &str) -> Vec<Seg> {
    // First pass: tokens, with tags not yet paired.
    enum Tok {
        Text(String),
        Open(String, String),
        Close(String, String),
        Lone(String, String),
    }
    let mut toks: Vec<Tok> = Vec::new();
    let mut text = String::new();
    let b = html.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'<' {
            if let Some((end, tok)) = tag_at(html, i) {
                if !text.is_empty() {
                    toks.push(Tok::Text(std::mem::take(&mut text)));
                }
                let raw = html[i..end].to_owned();
                toks.push(match tok {
                    TagKind::Open(n) => Tok::Open(n, raw),
                    TagKind::Close(n) => Tok::Close(n, raw),
                    TagKind::Lone(n) => Tok::Lone(n, raw),
                });
                i = end;
                continue;
            }
        } else if c == b'&' {
            if let Some((end, decoded)) = entity_at(html, i) {
                match decoded {
                    Some(ch) => text.push(ch),
                    None => {
                        if !text.is_empty() {
                            toks.push(Tok::Text(std::mem::take(&mut text)));
                        }
                        toks.push(Tok::Lone("entity".into(), html[i..end].to_owned()));
                    }
                }
                i = end;
                continue;
            }
        }
        let ch = html[i..].chars().next().unwrap_or('\u{fffd}');
        text.push(ch);
        i += ch.len_utf8();
    }
    if !text.is_empty() {
        toks.push(Tok::Text(text));
    }

    // Second pass: an end tag closes the nearest open tag of its name; tags
    // that cross are left as standalone codes so the result stays nested.
    let mut paired: Vec<Option<usize>> = vec![None; toks.len()]; // open index -> close index
    let mut closes: Vec<bool> = vec![false; toks.len()];
    let mut stack: Vec<usize> = Vec::new();
    for (n, t) in toks.iter().enumerate() {
        match t {
            Tok::Open(..) => stack.push(n),
            Tok::Close(name, _) => {
                if let Some(at) = stack.iter().rposition(|&o| matches!(&toks[o], Tok::Open(on, _) if on == name)) {
                    let open = stack[at];
                    // Anything opened since this tag was never closed in time.
                    stack.truncate(at);
                    paired[open] = Some(n);
                    closes[n] = true;
                }
            }
            _ => {}
        }
    }
    let mut ids: HashMap<usize, u32> = HashMap::new();
    let mut next = 0u32;
    let mut out = Vec::with_capacity(toks.len());
    for (n, t) in toks.iter().enumerate() {
        match t {
            Tok::Text(s) => out.push(Seg::Text(s.clone())),
            Tok::Open(name, raw) => {
                next += 1;
                if let Some(c) = paired[n] {
                    ids.insert(c, next);
                    out.push(Seg::Open { id: next, name: name.clone(), raw: raw.clone() });
                } else {
                    out.push(Seg::Lone { id: next, name: name.clone(), raw: raw.clone() });
                }
            }
            Tok::Close(name, raw) => {
                if closes[n] {
                    // The open before it always came first, so its id is set.
                    out.push(Seg::Close { id: ids[&n], raw: raw.clone() });
                } else {
                    next += 1;
                    out.push(Seg::Lone { id: next, name: name.clone(), raw: raw.clone() });
                }
            }
            Tok::Lone(name, raw) => {
                next += 1;
                out.push(Seg::Lone { id: next, name: name.clone(), raw: raw.clone() });
            }
        }
    }
    out
}

enum TagKind {
    Open(String),
    Close(String),
    Lone(String),
}

/// The tag, comment or similar that starts at `i` (a `<`): where it ends and
/// what it is. `None` when it is not one (a bare `<`, or one never closed).
fn tag_at(html: &str, i: usize) -> Option<(usize, TagKind)> {
    let rest = &html[i..];
    if let Some(r) = rest.strip_prefix("<!--") {
        let end = i + 4 + r.find("-->")? + 3;
        return Some((end, TagKind::Lone("comment".into())));
    }
    let b = rest.as_bytes();
    let closing = b.get(1) == Some(&b'/');
    let start = 1 + usize::from(closing);
    if !b.get(start).is_some_and(u8::is_ascii_alphabetic) {
        // `<!doctype>`, `<?php ... ?>` and the like are kept as they are.
        if matches!(b.get(1), Some(b'!' | b'?')) {
            let end = i + rest.find('>')? + 1;
            return Some((end, TagKind::Lone("declaration".into())));
        }
        return None;
    }
    // Find the closing `>`, skipping over quoted attribute values.
    let mut quote: Option<u8> = None;
    let mut end = None;
    for (n, &c) in b.iter().enumerate().skip(start) {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None => match c {
                b'"' | b'\'' => quote = Some(c),
                b'>' => {
                    end = Some(n + 1);
                    break;
                }
                _ => {}
            },
        }
    }
    let end = end?;
    let name: String = rest[start..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>().to_ascii_lowercase();
    let selfclosed = rest[..end].ends_with("/>");
    let kind = if closing {
        TagKind::Close(name)
    } else if selfclosed || VOID.contains(&name.as_str()) {
        TagKind::Lone(name)
    } else {
        TagKind::Open(name)
    };
    Some((i + end, kind))
}

/// The entity at `i` (an `&`): where it ends, and the character when it is
/// one of the few the editor writes. `None` when it isn't an entity.
fn entity_at(html: &str, i: usize) -> Option<(usize, Option<char>)> {
    let rest = &html[i + 1..];
    let semi = rest.bytes().take(32).position(|b| b == b';')?;
    let name = &rest[..semi];
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'#') {
        return None;
    }
    let ch = match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{a0}'),
        _ => match name.strip_prefix('#') {
            Some(n) => {
                let code = match n.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => n.parse().ok(),
                };
                Some(code.and_then(char::from_u32)?)
            }
            // A named entity such as `&eacute;`: kept as a code.
            None => None,
        },
    };
    Some((i + 1 + semi + 1, ch))
}

/// Text for HTML: what `parse_html` read as a character, written back.
pub(crate) fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            c => out.push(c),
        }
    }
    out
}

/// The HTML the pieces make.
#[cfg(test)]
pub(crate) fn to_html(segs: &[Seg]) -> String {
    let mut out = String::new();
    for s in segs {
        match s {
            Seg::Text(t) => out.push_str(&escape_html(t)),
            Seg::Open { raw, .. } | Seg::Close { raw, .. } | Seg::Lone { raw, .. } => out.push_str(raw),
        }
    }
    out
}

/// The tags of a text by code id: `(opening, closing)`, the second only for
/// a pair.
pub(crate) fn code_table(segs: &[Seg]) -> HashMap<u32, (&str, Option<&str>)> {
    let mut t: HashMap<u32, (&str, Option<&str>)> = HashMap::new();
    for s in segs {
        match s {
            Seg::Open { id, raw, .. } | Seg::Lone { id, raw, .. } => {
                t.insert(*id, (raw.as_str(), None));
            }
            Seg::Close { id, raw } => {
                if let Some(e) = t.get_mut(id) {
                    e.1 = Some(raw.as_str());
                }
            }
            Seg::Text(_) => {}
        }
    }
    t
}

/// A text to compare with another: spaces collapsed and trimmed, codes as
/// their number. Two texts are the same source when this is the same.
pub(crate) fn canon(segs: &[Seg]) -> String {
    let mut s = String::new();
    for seg in segs {
        match seg {
            Seg::Text(t) => s.push_str(t),
            Seg::Open { id, .. } => s.push_str(&format!("\u{1}{id}\u{2}")),
            Seg::Close { id, .. } => s.push_str(&format!("\u{1}/{id}\u{2}")),
            Seg::Lone { id, .. } => s.push_str(&format!("\u{1}{id}\u{2}")),
        }
    }
    squash(&s)
}

/// Runs of white space become one space, and the ends are trimmed.
pub(crate) fn squash(s: &str) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    // Space beside a code is layout a tool may add or drop.
    one.replace(" \u{1}", "\u{1}").replace("\u{2} ", "\u{2}")
}

/// A short name for a code, for the file's `ctype` and the like.
pub(crate) fn code_name(seg: &Seg) -> &str {
    match seg {
        Seg::Open { name, .. } | Seg::Lone { name, .. } => name,
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_markup() {
        for html in [
            "<p>Hello <strong>big</strong> world</p>",
            "<p>One<br>two</p>",
            r#"<p><a href="https://x.test/?a=1&amp;b=2" title="a > b">link</a></p>"#,
            "<p>caf&eacute; &amp; more&nbsp;here</p>",
            "<ul><li>a</li><li>b</li></ul>",
            "text only",
            "1 < 2 and 3 > 2",
        ] {
            let segs = parse_html(html);
            let back = to_html(&segs);
            // Entities that the editor writes come back as the same text.
            assert_eq!(parse_html(&back), segs, "{html}");
        }
        assert_eq!(to_html(&parse_html("<p>Hello <b>x</b></p>")), "<p>Hello <b>x</b></p>");
    }

    #[test]
    fn pairs_and_stray_tags() {
        let segs = parse_html("<p>a <b>b</p> c</b>");
        // `<b>` is closed by nothing in time and `</b>` closes nothing: both stand alone.
        let lone = segs.iter().filter(|s| matches!(s, Seg::Lone { .. })).count();
        assert_eq!(lone, 2);
        assert_eq!(to_html(&segs), "<p>a <b>b</p> c</b>");
    }

    #[test]
    fn canon_ignores_spacing() {
        assert_eq!(canon(&parse_html("<p>a   b\n</p>")), canon(&parse_html("<p>a b</p>")));
        assert_ne!(canon(&parse_html("<p>a</p>")), canon(&parse_html("a")));
    }
}
