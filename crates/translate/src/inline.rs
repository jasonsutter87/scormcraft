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

/// Cut `html` into pieces. Never fails: what isn't a tag is text. The time
/// taken grows with the length alone, whatever the text: it may come from a
/// file someone else made.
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
    let ends = Ends::of(html);
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'<' {
            if let Some((end, tok)) = tag_at(html, i, &ends) {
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
    let mut stack: Vec<(usize, &str)> = Vec::new();
    // How many of each name are on the stack, so an end tag that closes
    // nothing isn't looked for in all of it.
    let mut waiting: HashMap<&str, usize> = HashMap::new();
    for (n, t) in toks.iter().enumerate() {
        match t {
            Tok::Open(name, _) => {
                stack.push((n, name));
                *waiting.entry(name).or_default() += 1;
            }
            Tok::Close(name, _) if waiting.get(name.as_str()).is_some_and(|&w| w > 0) => {
                // Anything opened since that tag was never closed in time.
                while let Some((open, on)) = stack.pop() {
                    if let Some(w) = waiting.get_mut(on) {
                        *w -= 1;
                    }
                    if on == name {
                        paired[open] = Some(n);
                        closes[n] = true;
                        break;
                    }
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

/// Where tags end, worked out once for a whole text, so that text full of
/// tags that never end isn't read to its end for each.
struct Ends {
    /// For each place, just after the first `>` from there on that isn't in
    /// quotes; 0 when there is none.
    tag: Vec<usize>,
    /// Where the last `-->` starts, and the last `>`.
    comment: Option<usize>,
    any: Option<usize>,
}

impl Ends {
    fn of(html: &str) -> Self {
        let b = html.as_bytes();
        let mut tag = Vec::new();
        if b.contains(&b'<') {
            tag = vec![0; b.len() + 1];
            // The same, for a place inside double or single quotes.
            let (mut double, mut single) = (0, 0);
            for p in (0..b.len()).rev() {
                let after = tag[p + 1];
                tag[p] = match b[p] {
                    b'>' => p + 1,
                    b'"' => double,
                    b'\'' => single,
                    _ => after,
                };
                match b[p] {
                    b'"' => double = after,
                    b'\'' => single = after,
                    _ => {}
                }
            }
        }
        Self { tag, comment: html.rfind("-->"), any: html.rfind('>') }
    }
}

/// The tag, comment or similar that starts at `i` (a `<`): where it ends and
/// what it is. `None` when it is not one (a bare `<`, or one never closed).
fn tag_at(html: &str, i: usize, ends: &Ends) -> Option<(usize, TagKind)> {
    let rest = &html[i..];
    if let Some(r) = rest.strip_prefix("<!--") {
        ends.comment.filter(|&at| at >= i + 4)?;
        let end = i + 4 + r.find("-->")? + 3;
        return Some((end, TagKind::Lone("comment".into())));
    }
    let b = rest.as_bytes();
    let closing = b.get(1) == Some(&b'/');
    let start = 1 + usize::from(closing);
    if !b.get(start).is_some_and(u8::is_ascii_alphabetic) {
        // `<!doctype>`, `<?php ... ?>` and the like are kept as they are.
        if matches!(b.get(1), Some(b'!' | b'?')) {
            ends.any.filter(|&at| at > i)?;
            let end = i + rest.find('>')? + 1;
            return Some((end, TagKind::Lone("declaration".into())));
        }
        return None;
    }
    // Find the closing `>`, skipping over quoted attribute values.
    let end = ends.tag.get(i + start).copied().filter(|&e| e > 0)? - i;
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

/// `html`, a translation written as HTML, with only the tags `sources` have
/// (the text it was made from, and its translation until now).
/// The rest of it is text: it is written out anew, so a tag that this reader
/// takes for text can't be one to a browser. A tag they don't have is
/// an error: a file can't bring in links or styles of its own.
pub(crate) fn with_tags_of(html: &str, sources: &[&str]) -> Result<String, String> {
    let sources: Vec<Vec<Seg>> = sources.iter().map(|s| parse_html(s)).collect();
    let known: HashMap<String, &str> = sources.iter().flatten().filter_map(raw_tag).map(|raw| (same_tag(raw), raw)).collect();
    let mut out = String::with_capacity(html.len());
    for seg in &parse_html(html) {
        match (seg, raw_tag(seg)) {
            (Seg::Text(t), _) => out.push_str(&escape_html(t)),
            // `&eacute;` is a letter, whoever wrote it.
            (Seg::Lone { name, raw, .. }, _) if name == "entity" => out.push_str(raw),
            (_, Some(raw)) => match known.get(&same_tag(raw)) {
                Some(theirs) => out.push_str(theirs),
                None => {
                    let shown: String = raw.chars().take(60).collect();
                    return Err(format!("the translation uses {shown}, which the text does not have"));
                }
            },
            _ => {}
        }
    }
    Ok(out)
}

/// `html` that is one run of text inside its tags, as `(tags before, text, tags
/// after)`: `<p>Hello</p>` is, `<p>Hello <b>you</b></p>` isn't.
pub(crate) fn one_run(html: &str) -> Option<(String, String, String)> {
    let (mut before, mut text, mut after) = (String::new(), String::new(), String::new());
    for seg in &parse_html(html) {
        match (seg, raw_tag(seg)) {
            (Seg::Text(t), _) if after.is_empty() || t.trim().is_empty() => text.push_str(t),
            (Seg::Lone { name, raw, .. }, _) if name == "entity" && raw == "&nbsp;" && after.is_empty() => text.push('\u{a0}'),
            (Seg::Lone { .. }, _) => return None,
            (_, Some(raw)) if text.trim().is_empty() => before.push_str(raw),
            (_, Some(raw)) => after.push_str(raw),
            _ => return None,
        }
    }
    (!text.trim().is_empty()).then(|| (before, text.trim().to_owned(), after))
}

/// `text`, words with no tags in them, as the text inside `before` and `after`.
pub(crate) fn in_tags(before: &str, text: &str, after: &str) -> String {
    format!("{before}{}{after}", escape_html(text))
}

fn raw_tag(seg: &Seg) -> Option<&str> {
    match seg {
        Seg::Text(_) => None,
        Seg::Open { raw, .. } | Seg::Close { raw, .. } | Seg::Lone { raw, .. } => Some(raw),
    }
}

/// A tag to look up: `<BR />` is `<br>`. One with attributes has to be the
/// same to the letter.
fn same_tag(raw: &str) -> String {
    let inner = raw.trim_start_matches('<').trim_end_matches('>').trim_end_matches('/').trim_end();
    if inner.trim_start_matches('/').bytes().all(|b| b.is_ascii_alphanumeric()) {
        inner.to_ascii_lowercase()
    } else {
        raw.to_owned()
    }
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
    fn a_translation_has_only_the_tags_of_its_source() {
        let source = r#"<p>Hello <a href="https://x.test">there</a><br></p>"#;
        let ok = |html: &str| with_tags_of(html, &[source]).unwrap();
        assert_eq!(ok(r#"<p><a href="https://x.test">Hola</a> &eacute; &amp; 1 &lt; 2<BR /></P>"#), r#"<p><a href="https://x.test">Hola</a> &eacute; &amp; 1 &lt; 2<br></p>"#);
        assert_eq!(ok("Hola"), "Hola");
        for bad in [r#"<a href="https://evil.test">x</a>"#, r#"<p style="color:red">x</p>"#, "<b>x</b>", "<!-- x -->", r#"<A HREF="https://x.test">x</A>"#] {
            assert!(with_tags_of(bad, &[source]).is_err(), "{bad}");
        }
        // A tag to a browser, but text here because of the stray quote.
        assert_eq!(ok(r#"<a href=//evil.test '>x"#), "&lt;a href=//evil.test '&gt;x");
    }

    #[test]
    fn a_tag_ends_at_the_first_bracket_outside_quotes() {
        for (html, tags) in [
            (r#"<a t=">">x"#, 1),
            (r#"<a t='">'>x"#, 1),
            (r#"<a "<a ">"#, 1),
            (r#"<a "'"'>"#, 0),
            (r#"<a t="<b>"#, 1),
            ("<", 0),
            ("<a", 0),
            ("<!---->", 1),
            ("<!-->", 0),
            ("<!x><?y", 1),
        ] {
            let segs = parse_html(html);
            assert_eq!(segs.iter().filter(|s| !matches!(s, Seg::Text(_))).count(), tags, "{html}: {segs:?}");
            assert_eq!(parse_html(&to_html(&segs)), segs, "{html}");
        }
    }

    #[test]
    fn hostile_text_is_read_in_a_time_that_fits_its_length() {
        let n = 200_000;
        let start = std::time::Instant::now();
        for html in [
            format!("{}{}", "<b>".repeat(n), "</i>".repeat(n)),
            format!("{}{}", "<b>".repeat(n), "<i></i>".repeat(n)),
            "<a \"".repeat(n),
            format!("{}>", "<a \"'".repeat(n)),
            "<!--".repeat(n),
            "<!".repeat(n),
            "<?x".repeat(n),
            "</a '".repeat(n),
            "&".repeat(n),
        ] {
            canon(&parse_html(&html));
        }
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }

    #[test]
    fn canon_ignores_spacing() {
        assert_eq!(canon(&parse_html("<p>a   b\n</p>")), canon(&parse_html("<p>a b</p>")));
        assert_ne!(canon(&parse_html("<p>a</p>")), canon(&parse_html("a")));
    }
}
