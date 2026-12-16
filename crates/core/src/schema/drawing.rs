//! How much an SVG drawing really draws. A drawing can show a part of itself
//! again (`<use>`, patterns, masks, markers, clips), and those parts can do the
//! same, so a few hundred letters can stand for millions of shapes.

use std::collections::HashMap;

struct Element<'a> {
    name: &'a str,
    /// Elements this one draws: its children, then what it refers to.
    draws: Vec<usize>,
    refs: Vec<&'a str>,
}

/// The names after each `#` in `s`.
fn names(s: &str) -> impl Iterator<Item = &str> {
    s.split('#').skip(1).map(|t| t.split(|c: char| c.is_whitespace() || matches!(c, ')' | '"' | '\'' | ';' | ',' | '{' | '>' | '&')).next().unwrap_or_default()).filter(|t| !t.is_empty())
}

/// The end of the tag that starts `s`, past its `>`, quotes respected.
fn tag_end(s: &str) -> usize {
    let mut quote = None;
    for (i, b) in s.bytes().enumerate() {
        match (quote, b) {
            (None, b'"' | b'\'') => quote = Some(b),
            (Some(q), b) if q == b => quote = None,
            (None, b'>') => return i + 1,
            _ => {}
        }
    }
    s.len()
}

/// The attributes inside a tag, names without their prefix.
fn attributes(mut s: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    while let Some(eq) = s.find('=') {
        let name = s[..eq].trim().rsplit([' ', '\t', '\n', '\r', ':', '/']).next().unwrap_or_default();
        let rest = s[eq + 1..].trim_start();
        let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            s = rest;
            continue;
        };
        let end = rest[1..].find(quote).map_or(rest.len(), |i| i + 1);
        out.push((name, &rest[1..end.max(1)]));
        s = rest.get(end + 1..).unwrap_or_default();
    }
    out
}

/// Elements drawn and elements written. The first is `u64::MAX` when a part
/// shows itself, or when the count can't be told.
pub fn drawn(markup: &str) -> (u64, u64) {
    let written = markup.matches('<').count() as u64;
    let lower = || markup.to_ascii_lowercase();
    if !markup.contains(['#', '&']) && !markup.contains("data:") {
        return (written, written);
    }
    // A drawing inside the drawing, and names that only appear once the file is read.
    if lower().contains("data:image/svg") {
        return (u64::MAX, written);
    }
    let mut elements: Vec<Element> = Vec::new();
    let mut ids: HashMap<&str, usize> = HashMap::new();
    let mut open: Vec<usize> = Vec::new();
    let mut styled: Vec<&str> = Vec::new();
    let mut rest = markup;
    while let Some(i) = rest.find('<') {
        if open.last().is_some_and(|&e| elements[e].name == "style") {
            styled.extend(names(&rest[..i]));
        }
        rest = &rest[i..];
        let past = |end: &str| rest.find(end).map_or(rest.len(), |i| i + end.len());
        if rest.starts_with("<!--") {
            rest = &rest[past("-->")..];
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            let end = past("]]>");
            styled.extend(names(&rest[..end]));
            rest = &rest[end..];
            continue;
        }
        if rest.starts_with("<?") {
            rest = &rest[past("?>")..];
            continue;
        }
        if rest.starts_with("<!") {
            let subset = rest.find('[').is_some_and(|b| b < rest.find('>').unwrap_or(0));
            let end = if subset { past("]>").max(1) } else { past(">") };
            // Old Illustrator files name addresses this way; a name for
            // markup, or for another name, could hide anything.
            if rest[..end].split("<!ENTITY").skip(1).any(|e| e.contains(['&', '#', '%']) || e.trim_end_matches("]>").contains('<')) {
                return (u64::MAX, written);
            }
            rest = &rest[end..];
            continue;
        }
        let end = tag_end(rest);
        let tag = rest[1..end].trim_end_matches('>');
        rest = &rest[end..];
        if tag.starts_with('/') {
            open.pop();
            continue;
        }
        let (tag, closed) = tag.strip_suffix('/').map_or((tag, false), |t| (t, true));
        let cut = tag.find(char::is_whitespace).unwrap_or(tag.len());
        let name = tag[..cut].rsplit(':').next().unwrap_or_default();
        let at = elements.len();
        let mut e = Element { name, draws: Vec::new(), refs: Vec::new() };
        for (key, value) in attributes(&tag[cut..]) {
            if key == "id" {
                ids.entry(value).or_insert(at);
            } else if name != "a" {
                // `&#35;` is a `#` too, and CSS can write one as `\23`.
                if value.contains("&#") || (value.contains("url") && value.contains('\\')) {
                    return (u64::MAX, written);
                }
                e.refs.extend(names(value));
            }
        }
        elements.push(e);
        if let Some(&parent) = open.last() {
            elements[parent].draws.push(at);
        }
        if !closed {
            open.push(at);
        }
    }
    // Gradients and filters are used, not drawn again.
    for i in 0..elements.len() {
        let targets: Vec<usize> = elements[i].refs.iter().filter_map(|r| ids.get(r).copied()).filter(|&t| !matches!(elements[t].name, "linearGradient" | "radialGradient" | "filter")).collect();
        elements[i].draws.extend(targets);
    }
    // Each element costs itself and what it draws, worked out from the ends.
    let mut users: Vec<Vec<usize>> = vec![Vec::new(); elements.len()];
    let mut pending: Vec<usize> = Vec::with_capacity(elements.len());
    for (i, e) in elements.iter().enumerate() {
        pending.push(e.draws.len());
        e.draws.iter().for_each(|&d| users[d].push(i));
    }
    let mut cost = vec![1u64; elements.len()];
    let mut ready: Vec<usize> = (0..elements.len()).filter(|&i| pending[i] == 0).collect();
    let mut done = 0;
    while let Some(i) = ready.pop() {
        done += 1;
        for &u in &users[i] {
            cost[u] = cost[u].saturating_add(cost[i]);
            pending[u] -= 1;
            if pending[u] == 0 {
                ready.push(u);
            }
        }
    }
    if done < elements.len() {
        return (u64::MAX, written);
    }
    // The root holds the rest. A pattern, mask or marker given by a style
    // could be on any element, its own kind included.
    let mut total = cost.first().copied().unwrap_or(0);
    styled.sort_unstable();
    styled.dedup();
    for t in styled.iter().filter_map(|r| ids.get(r)).filter(|&&t| matches!(elements[t].name, "pattern" | "mask" | "marker")) {
        total = total.saturating_mul(cost[*t].saturating_add(1));
    }
    (total, written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nested(levels: u32) -> String {
        let mut s = String::from("<svg xmlns=\"http://www.w3.org/2000/svg\"><g id=\"l0\"><rect/></g>");
        for l in 1..=levels {
            s += &format!("<g id=\"l{l}\">{}</g>", format!("<use href=\"#l{}\"/>", l - 1).repeat(10));
        }
        s + "</svg>"
    }

    #[test]
    fn parts_shown_again_are_counted_each_time() {
        assert!(drawn(&nested(1)).0 < 100);
        assert!(drawn(&nested(6)).0 > 1_000_000);
        assert_eq!(drawn("<svg><g id='a'><use href='#a'/></g></svg>").0, u64::MAX, "a loop");
        let plain = "<svg><rect fill=\"#ff0000\"/><path d=\"M0 0\"/></svg>";
        assert_eq!(drawn(plain), (3, 4));
    }

    #[test]
    fn ordinary_drawings_are_not_mistaken_for_heavy_ones() {
        let art = "<?xml version=\"1.0\"?><!DOCTYPE svg [<!ENTITY ns_svg \"http://www.w3.org/2000/svg\">]><svg xmlns=\"&ns_svg;\"><style>.a{fill:url(#g)}.b{clip-path:url(#c)}</style>\
            <defs><linearGradient id=\"g\"><stop/><stop/></linearGradient><clipPath id=\"c\"><rect/></clipPath><symbol id=\"i\"><path/><path/></symbol></defs>\
            <a href=\"#i\"><use xlink:href=\"#i\"/></a><rect class=\"a\" clip-path=\"url(#c)\"/></svg>";
        assert!(drawn(art).0 < 40, "{:?}", drawn(art));
    }

    #[test]
    fn other_ways_to_repeat_a_part_count_too() {
        let tiles = "<svg><pattern id='p'><use href='#q'/></pattern><g id='q'><rect/><rect/></g><rect fill='url(#p)'/></svg>";
        assert!(drawn(tiles).0 > drawn(&tiles.replace("url(#p)", "red")).0);
        for hidden in [
            "<!DOCTYPE svg [<!ENTITY a \"<g/><g/>\">]><svg>&a;</svg>",
            "<svg><use href='&#35;a'/><g id='a'/></svg>",
            "<svg><image href='data:image/svg+xml,%3Csvg/%3E'/></svg>",
        ] {
            assert_eq!(drawn(hidden).0, u64::MAX, "{hidden}");
        }
        for odd in ["<", "<a", "<a b=", "<a b='", "</", "<!", "<![CDATA[#", "<é #=\"#\"", "<a b=\"#é"] {
            drawn(odd);
        }
    }
}
