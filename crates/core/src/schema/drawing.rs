//! How much an SVG drawing really draws. A drawing can show a part of itself
//! again (`<use>`, patterns, masks, markers, clips), and those parts can do the
//! same, so a few hundred letters can stand for millions of shapes.
//!
//! The file is read with an XML reader, so names mean what they mean to a
//! browser. What can't be read, or hides a name, counts as endless.

use std::collections::HashMap;

use roxmltree::{Document, Node, ParsingOptions};

/// What each element past those written costs, in the units of
/// [`crate::limits::MAX_SLIDE_WEIGHT`].
const ELEMENT: u64 = 60;
/// Elements one use of a filter counts as: it works on every pixel it covers.
const FILTER: u64 = 500;
/// Most elements read in one file.
const MAX_NODES: u32 = 1_000_000;

/// What a drawing costs on top of its length; `u64::MAX` when it shows itself,
/// or can't be read.
pub fn weight(markup: &str) -> u64 {
    if !markup.contains(['#', '&', '\\']) {
        let lower = markup.to_ascii_lowercase();
        if !lower.contains("data:") && !lower.contains("filter") {
            return 0;
        }
    }
    let written = markup.matches('<').count() as u64;
    match read(markup) {
        Some(n) if n < u64::MAX => n.saturating_sub(written).saturating_mul(ELEMENT),
        _ => u64::MAX,
    }
}

/// What one element refers to, and how.
#[derive(Clone, Copy, PartialEq)]
enum By {
    /// Once: `href`, a mask, a clip.
    Once,
    /// Once for each shape inside it: fill and stroke pass on to them.
    Each,
    /// Once for each corner of each shape inside it.
    Corner,
    Filter,
}

fn by(property: &str) -> By {
    match property {
        "fill" | "stroke" => By::Each,
        "filter" | "backdrop-filter" => By::Filter,
        p if p.starts_with("marker") => By::Corner,
        // A CSS variable may be used for anything.
        p if p.starts_with("--") => By::Corner,
        _ => By::Once,
    }
}

/// The file's elements drawn; `None` when that can't be told.
fn read(markup: &str) -> Option<u64> {
    if !crate::xml_guard::drawing_within(markup) {
        return None;
    }
    let mut text = std::borrow::Cow::Borrowed(markup);
    // Browsers forgive a prefix nobody declared; some programs leave them.
    for _ in 0..8 {
        match Document::parse_with_options(&text, ParsingOptions { allow_dtd: true, nodes_limit: MAX_NODES, ..Default::default() }) {
            Ok(doc) => return count(&doc),
            Err(roxmltree::Error::UnknownNamespace(prefix, _)) if prefix.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')) => {
                let at = text.find("<svg")? + 4;
                text = format!("{} xmlns:{prefix}=\"urn:x\"{}", &text[..at], &text[at..]).into();
            }
            Err(_) => return None,
        }
    }
    None
}

fn count(doc: &Document) -> Option<u64> {
    let nodes: Vec<Node> = doc.root_element().descendants().filter(Node::is_element).collect();
    if doc.root().children().any(|n| n.pi().is_some_and(|p| p.target.eq_ignore_ascii_case("xml-stylesheet"))) {
        return None;
    }
    let index: HashMap<_, usize> = nodes.iter().enumerate().map(|(i, n)| (n.id(), i)).collect();
    let mut ids: HashMap<&str, usize> = HashMap::new();
    let mut classes: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut kinds: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut refs: Vec<(usize, By, String)> = Vec::new();
    let mut sheets: Vec<String> = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        let name = n.tag_name().name();
        kinds.entry(name).or_default().push(i);
        if name.eq_ignore_ascii_case("style") {
            sheets.push(n.descendants().filter(|t| t.is_text()).filter_map(|t| t.text()).collect());
        }
        let moving = name.starts_with("animate") || name == "set";
        for a in n.attributes() {
            let value = a.value();
            if hides_a_drawing(value) {
                return None;
            }
            match (a.namespace(), a.name()) {
                (None, "id") => {
                    ids.entry(value).or_insert(i);
                }
                (None, "class") => value.split_whitespace().for_each(|c| classes.entry(c).or_default().push(i)),
                (_, "href") if !matches!(name, "a" | "mpath") && !moving => {
                    let target: String = value.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
                    if let Some(id) = target.trim().strip_prefix('#') {
                        refs.push((i, By::Once, unescaped(id)?));
                    }
                }
                (None, "style") => {
                    for (property, id) in declared(value)? {
                        refs.push((i, by(&property), id));
                    }
                }
                // A reference that changes over time.
                (None, "to" | "from" | "by" | "values") if moving => {
                    let what = n.attribute("attributeName").unwrap_or_default();
                    if what.ends_with("href") || !urls(value)?.is_empty() {
                        return None;
                    }
                }
                (None, property) => {
                    for id in shown(property, value)? {
                        refs.push((i, by(property), id));
                    }
                }
                _ => {}
            }
        }
    }
    // References a style sheet gives, by the elements it gives them to; those
    // it could give to any go to `anywhere`.
    let mut anywhere: Vec<(bool, String)> = Vec::new();
    for sheet in &sheets {
        if hides_a_drawing(sheet) {
            return None;
        }
        for (selectors, property, id) in rules(sheet)? {
            for s in selectors.split(',') {
                let s = s.trim();
                let last = s.rsplit(|c: char| c.is_whitespace() || matches!(c, '>' | '+' | '~')).next().unwrap_or_default();
                let simple = last.split([':', '[']).next().unwrap_or_default();
                let to: Option<Vec<usize>> = if s.starts_with('@') || s.contains(['(', '&', '*']) || simple.is_empty() {
                    None
                } else if let Some((_, class)) = simple.split_once('.') {
                    Some(classes.get(class.split(['.', '#']).next().unwrap_or_default()).cloned().unwrap_or_default())
                } else if let Some((_, name)) = simple.split_once('#') {
                    Some(nodes.iter().enumerate().filter(|(_, n)| n.attribute("id") == Some(name)).map(|(i, _)| i).collect())
                } else if matches!(simple, "from" | "to") || simple.ends_with('%') {
                    None
                } else {
                    Some(kinds.get(simple).cloned().unwrap_or_default())
                };
                match to {
                    Some(to) => {
                        if refs.len() + to.len() > MAX_NODES as usize {
                            return None;
                        }
                        refs.extend(to.into_iter().map(|i| (i, by(&property), id.clone())));
                    }
                    None => anywhere.push((by(&property) == By::Filter, id.clone())),
                }
            }
        }
    }
    // Colours from a gradient are looked up, not drawn again.
    let target = |id: &str| ids.get(id).copied().filter(|&t| !matches!(nodes[t].tag_name().name(), "linearGradient" | "radialGradient"));

    /// What an element draws: itself and `adds`, then all of it again for `times`.
    #[derive(Default)]
    struct Draws {
        extra: u64,
        adds: Vec<usize>,
        times: Vec<(usize, u64)>,
    }
    // Corners a marker could be drawn at, in each element and what is inside it.
    let mut corners: Vec<u64> = nodes.iter().map(|n| ["d", "points"].iter().filter_map(|a| n.attribute(*a)).map(|v| v.len() as u64 / 4).sum::<u64>() + 2).collect();
    let all_corners: u64 = corners.iter().sum();
    let parents: Vec<Option<usize>> = nodes.iter().map(|n| n.parent_element().and_then(|p| index.get(&p.id()).copied())).collect();
    let mut draws: Vec<Draws> = nodes.iter().map(|_| Draws::default()).collect();
    let mut uses: Vec<bool> = nodes.iter().map(|n| n.tag_name().name() == "use").collect();
    // Children come after their parents.
    for i in (0..nodes.len()).rev() {
        if let Some(p) = parents[i] {
            draws[p].adds.push(i);
            corners[p] = corners[p].saturating_add(corners[i]);
            uses[p] |= uses[i];
        }
    }
    // Sizes are only worth reading when nothing scales them.
    let scaled = nodes.iter().any(|n| ["transform", "style"].iter().filter_map(|a| n.attribute(*a)).any(|t| t.contains("scale") || t.contains("matrix"))) || !sheets.is_empty();
    let filters: HashMap<usize, u64> = nodes.iter().enumerate().filter(|(_, n)| n.tag_name().name() == "filter").map(|(i, n)| (i, filter_cost(*n, &doc.root_element(), scaled))).collect();
    let dearest = filters.values().copied().max().unwrap_or(0).max(FILTER);
    for (i, how, id) in &refs {
        if *how == By::Filter {
            draws[*i].extra += ids.get(id.as_str()).and_then(|t| filters.get(t)).copied().unwrap_or(FILTER);
        }
        let Some(t) = target(id) else { continue };
        match how {
            By::Once | By::Filter => draws[*i].adds.push(t),
            By::Each => draws[*i].times.push((t, 1)),
            // A `use` brings corners from elsewhere.
            By::Corner => draws[*i].times.push((t, if uses[*i] { all_corners } else { corners[*i] })),
        }
    }
    // Worked out from the ends, so a loop is what is left over.
    let mut users: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    let mut pending: Vec<usize> = Vec::with_capacity(nodes.len());
    for (i, d) in draws.iter().enumerate() {
        pending.push(d.adds.len() + d.times.len());
        d.adds.iter().chain(d.times.iter().map(|(t, _)| t)).for_each(|&t| users[t].push(i));
    }
    let mut cost = vec![0u64; nodes.len()];
    let mut ready: Vec<usize> = (0..nodes.len()).filter(|&i| pending[i] == 0).collect();
    let mut done = 0;
    while let Some(i) = ready.pop() {
        done += 1;
        let d = &draws[i];
        let once = d.adds.iter().fold(1 + d.extra, |n, &a| n.saturating_add(cost[a]));
        let again = d.times.iter().fold(1u64, |n, &(t, each)| n.saturating_add(cost[t].saturating_mul(each)));
        cost[i] = once.saturating_mul(again);
        for &u in &users[i] {
            pending[u] -= 1;
            if pending[u] == 0 {
                ready.push(u);
            }
        }
    }
    if done < nodes.len() {
        return None;
    }
    anywhere.sort_unstable();
    anywhere.dedup();
    let spread = anywhere.iter().filter(|(filter, _)| *filter).count() as u64;
    let whole = cost.first().copied().unwrap_or(0).saturating_mul(1 + spread * dearest);
    Some(anywhere.iter().filter_map(|(_, id)| target(id)).fold(whole, |n, t| n.saturating_mul(cost[t].saturating_add(1))))
}

/// Elements one use of this filter counts as, by the steps in it.
fn filter_cost(filter: Node, svg: &Node, scaled: bool) -> u64 {
    // The drawing's shorter side in its own units, to see how far a radius goes.
    let side = svg.attribute("viewBox").and_then(|v| {
        let n: Vec<f64> = v.split([' ', ',', '\n', '\t']).filter(|p| !p.is_empty()).filter_map(|p| p.parse().ok()).collect();
        (n.len() == 4).then(|| n[2].min(n[3]))
    });
    let numbers = |n: &Node, a: &str| -> Vec<f64> { n.attribute(a).unwrap_or_default().split([' ', ',']).filter(|p| !p.is_empty()).map(|p| p.parse().unwrap_or(f64::INFINITY)).collect() };
    let most = |v: Vec<f64>| v.into_iter().fold(0.0, f64::max);
    let steps = filter.descendants().filter(|n| n.is_element() && n.id() != filter.id()).map(|n| match n.tag_name().name() {
        // Looks at every pixel within its radius, for every pixel.
        "feMorphology" => {
            let near = !scaled
                && filter.attribute("primitiveUnits") != Some("objectBoundingBox")
                && !n.children().any(|c| c.is_element())
                && side.is_some_and(|s| most(numbers(&n, "radius")) <= s * 0.01);
            if near { 200 } else { 20_000 }
        }
        "feConvolveMatrix" => {
            let order = numbers(&n, "order");
            let area = order.first().copied().unwrap_or(3.0) * order.get(1).or(order.first()).copied().unwrap_or(3.0);
            200 + (area.clamp(0.0, 1_000.0) * 20.0) as u64
        }
        "feTurbulence" => 200 + (most(numbers(&n, "numOctaves")).clamp(1.0, 10.0) * 100.0) as u64,
        "feGaussianBlur" | "feDropShadow" | "feDiffuseLighting" | "feSpecularLighting" | "feDisplacementMap" => 150,
        name if name.starts_with("fe") => 50,
        _ => 0,
    });
    steps.sum::<u64>().max(FILTER)
}

/// A drawing, or a style sheet, written out inside this one.
fn hides_a_drawing(value: &str) -> bool {
    value.contains(':') && {
        let flat: String = value.chars().filter(|c| !c.is_whitespace()).map(|c| c.to_ascii_lowercase()).collect();
        flat.contains("data:image/svg") || flat.contains("data:text/css")
    }
}

/// `%61` as the letter it stands for. `None` when it isn't text.
fn unescaped(id: &str) -> Option<String> {
    if !id.contains('%') {
        return Some(id.to_owned());
    }
    let b = id.as_bytes();
    let hex = |i: usize| b.get(i).and_then(|c| char::from(*c).to_digit(16));
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match (b[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// The ids `url(#…)` names in a CSS value. `None` when one may be hidden.
fn urls(value: &str) -> Option<Vec<String>> {
    let lower = value.to_ascii_lowercase();
    if !lower.contains("url") {
        return Some(Vec::new());
    }
    if value.contains('\\') {
        return None;
    }
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = lower[from..].find("url(").map(|i| i + from + 4) {
        let inside = value[i..].trim_start();
        let (inside, end) = match inside.chars().next().filter(|c| matches!(c, '"' | '\'')) {
            Some(q) => (&inside[1..], q),
            None => (inside, ')'),
        };
        let len = inside.find(end).unwrap_or(inside.len());
        if let Some(id) = inside[..len].trim().strip_prefix('#') {
            out.push(unescaped(id)?);
        }
        from = i;
    }
    Some(out)
}

/// The ids a property's value shows. A filter that names none (`blur(9px)`)
/// is there as an empty one.
fn shown(property: &str, value: &str) -> Option<Vec<String>> {
    let mut ids = urls(value)?;
    if by(property) == By::Filter && ids.is_empty() && value.contains('(') {
        ids.push(String::new());
    }
    Some(ids)
}

/// A style without its comments. `None` when a quote is left open: what
/// follows could then be read in two ways.
fn without_comments(css: &str) -> Option<String> {
    let b = css.as_bytes();
    let mut out = String::with_capacity(css.len());
    let (mut quote, mut i, mut from) = (None::<u8>, 0, 0);
    while i < b.len() {
        match (quote, b[i]) {
            (Some(_), b'\n' | b'\r') => return None,
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(b[i]),
            (None, b'(') if i >= 3 && b[i - 3..i].eq_ignore_ascii_case(b"url") => {
                // An address without quotes runs to its bracket, whatever is in it.
                if !css[i + 1..].trim_start().starts_with(['"', '\'']) {
                    let len = css[i..].find(')')?;
                    if css[i..i + len].contains(['"', '\'']) {
                        return None;
                    }
                    i += len;
                }
            }
            (None, b'/') if b.get(i + 1) == Some(&b'*') => {
                out.push_str(&css[from..i]);
                out.push(' ');
                i = css[i + 2..].find("*/").map_or(b.len(), |e| i + e + 4);
                from = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out.push_str(&css[from..]);
    quote.is_none().then_some(out)
}

/// The pieces of `s` between separators that are outside quotes and
/// brackets, each with the separator that ended it.
fn pieces<'a>(s: &'a str, separators: &[u8]) -> Vec<(&'a str, u8)> {
    let b = s.as_bytes();
    let (mut out, mut from, mut i) = (Vec::new(), 0, 0);
    let (mut quote, mut depth) = (None::<u8>, 0usize);
    while i < b.len() {
        match (quote, b[i]) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(b[i]),
            (None, b'(') => depth += 1,
            (None, b')') => depth = depth.saturating_sub(1),
            (None, c) if depth == 0 && separators.contains(&c) => {
                out.push((&s[from..i], c));
                from = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push((&s[from..], 0));
    out
}

/// Could this style show anything, or hide that it does?
fn plain(css: &str) -> bool {
    let lower = css.to_ascii_lowercase();
    !lower.contains("url") && !lower.contains("filter") && !(css.contains('\\') && css.contains('('))
}

/// The property and id of each reference in a list of declarations.
fn declared(css: &str) -> Option<Vec<(String, String)>> {
    if plain(css) {
        return Some(Vec::new());
    }
    if css.contains('\\') && css.contains('(') {
        return None;
    }
    let css = without_comments(css)?;
    let mut out = Vec::new();
    for (d, _) in pieces(&css, b";") {
        let (property, value) = d.split_once(':').unwrap_or(("", d));
        let property = property.trim().to_ascii_lowercase();
        out.extend(shown(&property, value)?.into_iter().map(|id| (property.clone(), id)));
    }
    Some(out)
}

/// The selectors, property and id of each reference in a style sheet.
fn rules(sheet: &str) -> Option<Vec<(String, String, String)>> {
    if plain(sheet) {
        return Some(Vec::new());
    }
    if sheet.contains('\\') && sheet.contains('(') {
        return None;
    }
    let sheet = without_comments(sheet)?;
    let mut out = Vec::new();
    let mut open: Vec<&str> = Vec::new();
    for (piece, end) in pieces(&sheet, b"{};") {
        if end == b'{' {
            open.push(piece.trim());
            continue;
        }
        for (property, id) in declared(piece)? {
            out.push((open.last().copied().unwrap_or("@").to_owned(), property, id));
        }
        if end == b'}' {
            open.pop();
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\">";

    /// Groups of ten that each show the one before, named and shown as given.
    fn nested(levels: u32, id: impl Fn(u32) -> String, show: impl Fn(u32) -> String) -> String {
        let mut s = format!("{SVG}<g {}><rect/></g>", id(0));
        for l in 1..=levels {
            s += &format!("<g {}>{}</g>", id(l), show(l - 1).repeat(10));
        }
        s + "</svg>"
    }

    #[test]
    fn parts_shown_again_are_counted_each_time() {
        let plain = |levels| nested(levels, |n| format!("id='a{n}'"), |n| format!("<use href='#a{n}'/>"));
        assert!(weight(&plain(1)) < 2_000);
        assert!(weight(&plain(5)) > crate::limits::MAX_SLIDE_WEIGHT);
        assert_eq!(weight(&format!("{SVG}<g id='a'><use href='#a'/></g></svg>")), u64::MAX, "a loop");
        assert_eq!(weight("<svg><rect/><path d=\"M0 0\"/></svg>"), 0);
        assert_eq!(weight(&format!("{SVG}<rect fill=\"#ff0000\"/></svg>")), 0);
    }

    #[test]
    fn a_name_is_read_as_a_browser_reads_it() {
        let shown = |n| format!("<use href='#a{n}'/>");
        for (what, s) in [
            ("a decoy", nested(5, |n| format!("xml:id='a{n}'/><g id='a{n}'"), shown)),
            ("a percent sign", nested(5, |n| format!("id='a{n}'"), |n| format!("<use href='#%61{n}'/>"))),
            ("a character's number", nested(5, |n| format!("id='&#97;{n}'"), shown)),
            ("an entity", nested(5, |n| format!("id='&x;{n}'"), shown).replace(SVG, &format!("<!DOCTYPE svg [<!ENTITY x \"a\">]>{SVG}"))),
            ("an entity of markup", format!("<!DOCTYPE svg [<!ENTITY u \"{}\">]>{}", "<use href='#a0'/>".repeat(10), nested(5, |n| format!("id='a{n}'"), |n| if n == 0 { "&u;".into() } else { shown(n) }))),
            ("a line break", nested(5, |n| format!("id='a{n}'"), |n| format!("<use href=' #a&#10;{n}'/>"))),
            ("a filter", nested(5, |n| format!("id='a{n}'"), |n| format!("<filter id='f{n}'><feImage href='#a{n}'/></filter><rect filter='url(#f{n})'/>")).replace("<filter id", "<filter class='x' id")),
            ("a style", nested(5, |n| format!("id='a{n}'"), |n| format!("<rect style='MASK: URL( \"#a{n}\" )'/>"))),
            ("a pattern passed on", nested(5, |n| format!("id='a{n}'"), |n| format!("<g fill='url(#a{n})'><rect/><rect/></g>"))),
        ] {
            assert!(weight(&s) > crate::limits::MAX_SLIDE_WEIGHT, "{what}: {}", weight(&s));
        }
        for hidden in [
            "<style>.b{mask:url(\\23 a)}</style><g id='a'/>",
            "<image href='data:image/svg+xml,%3Csvg/%3E'/>#",
            "<style>@import 'data: text/css,x';</style>#",
            "<use><set attributeName='href' to='#a'/></use><g id='a'/>",
            "<g id='a'><use href='#b'/>",
        ] {
            assert_eq!(weight(&format!("{SVG}{hidden}</svg>")), u64::MAX, "{hidden}");
        }
        for odd in ["<#", "<a#", "<a b=#", "&", "</#", "<!#", "<![CDATA[#", "<é #=\"#\"", "<a b=\"#é"] {
            assert_eq!(weight(odd), u64::MAX, "{odd}");
        }
    }

    #[test]
    fn style_sheets_give_their_references_to_the_elements_they_name() {
        // A chain of masks given by class, each holding ten of the one before.
        let mut css = String::new();
        let mut body = String::from("<mask id='m0'><rect/></mask>");
        for l in 1..=5 {
            css += &format!("/* }} */ g.k{l}, rect.k{l} {{ mask : url( '#m{}' ) }}\n", l - 1);
            body += &format!("<mask id='m{l}'>{}</mask>", format!("<rect class='x k{l}'/>").repeat(10));
        }
        assert!(weight(&format!("{SVG}<style>{css}</style>{body}<rect mask='url(#m5)'/></svg>")) > crate::limits::MAX_SLIDE_WEIGHT);
        assert!(weight(&format!("{SVG}<style>@media all {{ {css} }}</style>{body}<rect mask='url(#m5)'/></svg>")) > crate::limits::MAX_SLIDE_WEIGHT);
    }

    #[test]
    fn drawings_from_drawing_programs_are_light() {
        // Illustrator: entities in the doctype, classes, gradients, clips, masks, patterns.
        let dots = "<circle/>".repeat(20);
        let mut css = String::from(".cls-1{fill:url(#linear-gradient);font-family:\"Arial\"}");
        let mut body = String::from("<linearGradient id='linear-gradient'><stop/><stop/></linearGradient>");
        for n in 2..10 {
            css += &format!(".cls-{n}{{mask:url(#mask-{n});}}.cls-{n}0{{fill:url(#pattern-{n});}}.cls-{n}1{{clip-path:url(#clip-{n});}}");
            body += &format!("<mask id='mask-{n}'><rect class='cls-1'/></mask><pattern id='pattern-{n}'>{dots}</pattern><clipPath id='clip-{n}'><rect/></clipPath><g class='cls-{n}'><path class='cls-{n}0' d='M0 0'/><path class='cls-{n}1'/></g>");
        }
        let art = format!("<?xml version=\"1.0\"?><!DOCTYPE svg [<!ENTITY ns_svg \"http://www.w3.org/2000/svg\">]><svg xmlns=\"&ns_svg;\"><style>{css}</style>{body}</svg>");
        assert!(weight(&art) < 50_000, "{}", weight(&art));
        // Inkscape: labels that name the element, and prefixes of its own.
        let ink = format!("{SVG}<g id='rect3004' inkscape:label='#rect3004'><rect/></g><a href='#rect3004'/><marker id='m'><path/></marker><path d='M0 0 L10 10' marker-end='url(#m)'/></svg>");
        assert!(weight(&ink) < 2_000, "{}", weight(&ink));
        let shadows = format!("{SVG}<filter id='f'><feGaussianBlur/></filter>{}</svg>", "<rect filter='url(#f)'/>".repeat(10));
        assert!(weight(&shadows) < crate::limits::MAX_THUMBNAIL_WEIGHT, "{}", weight(&shadows));
        let many = format!("{SVG}<filter id='f'><feGaussianBlur/></filter>{}</svg>", "<rect filter='url(#f)'/>".repeat(200));
        assert!(weight(&many) > crate::limits::MAX_SLIDE_WEIGHT);
        // By what is in it: an outline drawn far from its shape takes seconds.
        let outline = |radius: &str, uses: usize| format!("{SVG}<filter id='f'><feMorphology radius='{radius}'/></filter>{}</svg>", "<rect filter='url(#f)'/>".repeat(uses)).replace("<svg ", "<svg viewBox='0 0 400 300' ");
        assert!(weight(&outline("300", 10)) > crate::limits::MAX_SLIDE_WEIGHT);
        assert!(weight(&outline("2", 10)) < crate::limits::MAX_SLIDE_WEIGHT);
        let design = "<feFlood/><feColorMatrix/><feOffset/><feGaussianBlur/><feComposite/><feColorMatrix/><feBlend/><feBlend/>";
        assert!(weight(&format!("{SVG}<filter id='f'>{design}</filter>{}</svg>", "<rect filter='url(#f)'/>".repeat(60))) < crate::limits::MAX_SLIDE_WEIGHT);
        // However a filter is given.
        for given in ["<rect filter='blur(9px)'/>", "<rect style='FILTER:blur(9px)'/>", "<rect class='b'/>"] {
            let many = format!("{SVG}<style>/* ' */.b{{filter:blur(9px)}}</style>{}</svg>", given.repeat(200));
            assert!(weight(&many) > crate::limits::MAX_SLIDE_WEIGHT, "{given}");
        }
        assert!(weight(&format!("{SVG}<style>*{{filter:blur(9px)}}</style>{}</svg>", "<rect/>".repeat(200))) > crate::limits::MAX_SLIDE_WEIGHT);
        // Colours and a font's name with an escape in it hide nothing.
        assert_eq!(weight(&format!("{SVG}<style>.a{{fill:#fff;font-family:'\\5FAE'}}</style><text class='a'/></svg>")), 0);
    }
}
