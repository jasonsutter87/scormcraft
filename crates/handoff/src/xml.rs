//! Text going into XML.

/// `s` for an element or an attribute, without the characters XML can't hold.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#xA;"),
            '\t' => out.push_str("&#x9;"),
            '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{fffe}' | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// A length with at most three decimals.
pub fn n(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    // Not "-0".
    if r == 0.0 { "0".into() } else { r.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_in_a_course_breaks_the_file() {
        assert_eq!(esc("a<b>&\"\n\u{1}\u{ffff}é"), "a&lt;b&gt;&amp;&quot;&#xA;é");
        assert_eq!((n(1.0), n(-0.00001), n(2.34567)), ("1".into(), "0".into(), "2.346".into()));
    }
}
