//! Plain-text cleaning for text that comes from outside: a reviewer's
//! comment or name, however it arrives (a hosted review link, or a comments
//! file). One function, so every way in agrees.

/// Plain text only: control characters (except newline and tab) and
/// characters that reorder or hide text are removed, line ends are `\n`, and
/// the ends are trimmed. Markup is not touched: it stays text.
pub fn clean_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\n' | '\t' => out.push(c),
            c if c.is_control() => {}
            c if is_invisible(c) => {}
            c => out.push(c),
        }
    }
    out.trim().to_owned()
}

/// A person's name as others are to see it: [`clean_text`], on one line.
pub fn clean_name(s: &str) -> String {
    clean_text(s).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Format (Cf) characters, explicit bidi controls, Unicode tag characters
/// and a few blank-looking fillers: all can reorder or hide text.
fn is_invisible(c: char) -> bool {
    matches!(c as u32,
        0x00AD | 0x034F | 0x0600..=0x0605 | 0x061C | 0x06DD | 0x070F | 0x0890..=0x0891 | 0x08E2 | 0x115F | 0x1160 | 0x17B4 | 0x17B5
        | 0x180B..=0x180F | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0x3164 | 0xFEFF | 0xFFA0 | 0xFFF9..=0xFFFB
        | 0x110BD | 0x110CD | 0x13430..=0x1343F | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0000..=0xE007F)
}

/// A one-pass estimate of how deeply an HTML page's elements nest, for use
/// before handing it to the parser, whose cost grows faster than the page
/// when elements nest deeply. Tracks open elements on a stack the way the
/// parser does: an end tag closes the nearest open element of that name and
/// everything inside it, and an end tag with no open match is ignored.
/// Elements that may omit their end tag are not tracked. True past
/// [`MAX_HTML_PARSE_NEST`] open elements, or for a page with an absurd number
/// of tags or of attributes in one tag (the parser compares each attribute
/// with all before it).
pub fn html_nests_too_deeply(html: &str) -> bool {
    const IMPLIED_END: &[&str] = &[
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr", "p", "li", "dt", "dd", "tr", "td",
        "th", "thead", "tbody", "tfoot", "option", "optgroup", "html", "head", "body", "script", "style",
    ];
    let b = html.as_bytes();
    let (mut i, mut tags, mut all) = (0, 0usize, 0usize);
    let mut stack: Vec<String> = Vec::new();
    while let Some(off) = b[i..].iter().position(|&c| c == b'<') {
        i += off + 1;
        let closing = b.get(i) == Some(&b'/');
        let start = i + usize::from(closing);
        // A tag name starts with an ASCII letter and runs, as in the parser, up to
        // whitespace, `/` or `>`; anything else after `<` (`<!`, `<?`, `</3`) is not
        // an element.
        if !b.get(start).is_some_and(u8::is_ascii_alphabetic) {
            i = start;
            continue;
        }
        let end = b[start..]
            .iter()
            .position(|c| matches!(c, b'\t' | b'\n' | b'\x0c' | b'\r' | b' ' | b'/' | b'>'))
            .map_or(b.len(), |n| start + n);
        let name = html[start..end].to_ascii_lowercase();
        let (attributes, after) = attributes(b, end);
        if attributes > MAX_HTML_PARSE_ATTRIBUTES {
            return true;
        }
        i = after;
        all += 1;
        if all > MAX_HTML_PARSE_ELEMENTS {
            return true;
        }
        if IMPLIED_END.contains(&name.as_str()) {
            continue;
        }
        tags += 1;
        if tags > MAX_HTML_PARSE_TAGS {
            return true;
        }
        if closing {
            if let Some(pos) = stack.iter().rposition(|n| *n == name) {
                stack.truncate(pos);
            }
        } else {
            stack.push(name);
            if stack.len() > MAX_HTML_PARSE_NEST {
                return true;
            }
        }
    }
    false
}

/// How many attributes a tag has, from `i`, the end of its name, and where it
/// ends: after its `>`, or the end of the text. A quote only opens a value
/// after `=`, as in the parser.
fn attributes(b: &[u8], mut i: usize) -> (usize, usize) {
    let space = |c: u8| matches!(c, b'\t' | b'\n' | b'\x0c' | b'\r' | b' ');
    let skip = |mut i: usize, f: &dyn Fn(u8) -> bool| {
        while i < b.len() && f(b[i]) {
            i += 1;
        }
        i
    };
    let mut n = 0;
    loop {
        i = skip(i, &|c| space(c) || c == b'/');
        match b.get(i) {
            None => return (n, i),
            Some(b'>') => return (n, i + 1),
            Some(_) => n += 1,
        }
        // The name, which may begin with `=`, and what may follow: `= value`.
        i = skip(i + 1, &|c| !space(c) && !matches!(c, b'/' | b'>' | b'='));
        let eq = skip(i, &space);
        if b.get(eq) != Some(&b'=') {
            continue;
        }
        i = skip(eq + 1, &space);
        match b.get(i) {
            Some(&q @ (b'"' | b'\'')) => i = (skip(i + 1, &|c| c != q) + 1).min(b.len()),
            _ => i = skip(i, &|c| !space(c) && c != b'>'),
        }
    }
}

/// Attributes in one tag past which a page is not parsed.
pub const MAX_HTML_PARSE_ATTRIBUTES: usize = 1_000;
/// Tags of any kind past which a page is not parsed.
pub const MAX_HTML_PARSE_ELEMENTS: usize = 300_000;
/// Open elements past which a page is not parsed.
pub const MAX_HTML_PARSE_NEST: usize = 256;
/// Tags (open or close, other than void/implied-end ones) past which a page is not parsed.
pub const MAX_HTML_PARSE_TAGS: usize = 200_000;

#[cfg(test)]
mod tests {
    use super::clean_text;

    #[test]
    fn controls_and_bidi_are_removed() {
        assert_eq!(clean_text("  a\u{0}b\u{202E}c\r\nd\u{7}  "), "abc\nd");
        assert_eq!(clean_text("x\u{2066}y\u{2069}z\u{200B}"), "xyz");
        assert_eq!(clean_text("tab\tkept\rline"), "tab\tkept\nline");
        assert_eq!(clean_text("<b>markup</b> stays text"), "<b>markup</b> stays text");
    }

    #[test]
    fn format_characters_and_tags_are_removed() {
        assert_eq!(clean_text("a\u{61C}b\u{E0041}\u{E007F}c\u{206A}d\u{FFF9}e\u{AD}f"), "abcdef");
        assert_eq!(clean_text("caf\u{E9} \u{1F600}"), "caf\u{E9} \u{1F600}");
    }

    #[test]
    fn stray_end_tags_do_not_hide_depth() {
        use super::html_nests_too_deeply as deep;
        assert!(deep(&"<div></zz>".repeat(2_000)));
        assert!(deep(&"<div>".repeat(300)));
        assert!(!deep(&"<div><p>x</p></div>".repeat(50_000)));
        assert!(!deep("<div><span>a</span></div><p>b<br>c"));
        assert!(deep(&"<b></zz>".repeat(300)));
    }

    #[test]
    fn end_tag_names_are_read_like_the_parser() {
        use super::html_nests_too_deeply as deep;
        // `</span_>` closes nothing for the parser, so it must not close `<span>` here.
        assert!(deep(&"<span></span_></zz>".repeat(300)));
        assert!(deep(&"<div></div.x>".repeat(300)));
        assert!(deep(&"<div></div\u{e9}>".repeat(300)));
        assert!(deep(&"<x_y>".repeat(300)));
        // Whitespace, `/` and attributes end the name as usual.
        assert!(!deep(&"<div class=a><span>x</span ></div\n>".repeat(5_000)));
        assert!(!deep(&"<br/><img src=a /><!-- c --><!doctype html><?xml x?></3>".repeat(5_000)));
    }

    #[test]
    fn attributes_are_counted_as_the_parser_reads_them() {
        use super::attributes;
        let n = |tag: &str| attributes(tag.as_bytes(), 0);
        assert_eq!(n(">x"), (0, 1));
        assert_eq!(n(r#" a b = "x > y" c='z' d=e/f checked/>x"#), (5, 36));
        assert_eq!(n(r#" alt="a b c d" src=x>"#).0, 2, "spaces in a value are not attributes");
        assert_eq!(n(r#" " a b c>"#).0, 4, "a quote with no = before it is a name");
        assert_eq!(n(" a=\"never closed").0, 1);
        let many: String = (0..2_000).map(|i| format!(" a{i}")).collect();
        assert!(super::html_nests_too_deeply(&format!("<p{many}>x</p>")));
        let path = format!(r#"<p data-d="{}">x</p>"#, "M 1 2 ".repeat(5_000));
        assert!(!super::html_nests_too_deeply(&path));
    }
}
