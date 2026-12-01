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
            '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}' => {}
            c => out.push(c),
        }
    }
    out.trim().to_owned()
}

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
}
