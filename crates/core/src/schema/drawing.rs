//! How much an SVG drawing really draws. A drawing can show a part of itself
//! again (`<use>`, patterns, masks, markers, clips), and those parts can do the
//! same, so a few hundred letters can stand for millions of shapes.
//!
//! The file is read with an XML reader, so names mean what they mean to a
//! browser. What can't be read, or hides a name, counts as endless.

use std::collections::HashMap;

use roxmltree::{Document, Node, ParsingOptions};

use super::drawing_area::Areas;

/// What each element past those written costs, in the units of
/// [`crate::limits::MAX_SLIDE_WEIGHT`].
const ELEMENT: u64 = 60;
/// Elements one use of a filter counts as when it isn't known what it does:
/// it works on every pixel it covers, so this is a wide blur of the whole
/// drawing. Filters are weighed by how long a browser takes over them without
/// a graphics card, at about 16 elements a millisecond: the heaviest drawing
/// allowed takes some seconds.
const FILTER: u64 = 2_200;
/// Elements a use of a mask counts as over the whole drawing, on top of what
/// is in the mask, and one of `opacity` or a blend: each is drawn apart first.
const MASK: u64 = 100;
const LAYER: u64 = 10;
/// How many dashes, how long a line (in widths and heights of the drawing),
/// how many letters, and how many colours of a gradient take as long as one
/// element, as timed in Chrome.
const DASHES: f64 = 50.0;
const LINES: f64 = 3.0;
const LETTERS: f64 = 50.0;
const COLOURS: usize = 100;
/// A line that crosses itself is dearer the longer it is: this many times
/// its length squared.
const CROSSINGS: f64 = 1.0 / 3_300.0;
/// A browser draws a line with more dashes than this whole.
const MAX_DASHES: f64 = 1_000_000.0;
/// A drawing with fewer elements than this, and no references, is light
/// however large or see-through they are, if it is not long either.
const FEW: usize = 2_000;
const SHORT: usize = 100_000;
/// Most elements read in one file.
const MAX_NODES: u32 = 1_000_000;

/// What a drawing costs on top of its length; `u64::MAX` when it shows itself,
/// or can't be read.
pub fn weight(markup: &str) -> u64 {
    if !markup.contains(['#', '&', '\\']) {
        let lower = markup.to_ascii_lowercase();
        if !lower.contains("data:") && !lower.contains("filter") && !lower.contains("dasharray") && markup.len() <= SHORT && markup.matches('<').count() <= FEW {
            return 0;
        }
    }
    read(markup).map_or(u64::MAX, |n| n.saturating_mul(ELEMENT))
}

/// What one element refers to, and how.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum By {
    /// Once: `href`, a clip.
    Once,
    /// Once, and the shape is drawn apart.
    Mask,
    /// The shape is drawn apart: `opacity`, a blend.
    Layer,
    /// Once for each shape inside it: fill and stroke pass on to them.
    Each,
    /// Once for each corner of each shape inside it.
    Corner,
    Filter,
    /// Not a reference: the dashes of a line, as written.
    Dash,
}

fn by(property: &str) -> By {
    match property {
        "fill" | "stroke" => By::Each,
        "filter" | "backdrop-filter" => By::Filter,
        "opacity" | "mix-blend-mode" => By::Layer,
        "stroke-dasharray" => By::Dash,
        p if p.starts_with("mask") || p.starts_with("-webkit-mask") => By::Mask,
        p if p.starts_with("marker") => By::Corner,
        // A CSS variable may be used for anything.
        p if p.starts_with("--") => By::Corner,
        _ => By::Once,
    }
}

/// The elements drawn past those written; `None` when that can't be told.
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
    let mut all_ids: HashMap<&str, Vec<usize>> = HashMap::new();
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
        let moving = moves(n);
        for a in n.attributes() {
            let value = a.value();
            if hides_a_drawing(value) {
                return None;
            }
            match (a.namespace(), a.name()) {
                (None, "id") => {
                    ids.entry(value).or_insert(i);
                    all_ids.entry(value).or_default().push(i);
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
                    // With another class, name or style it may become anything.
                    if what.ends_with("href") || matches!(what, "class" | "id" | "style") || !urls(value)?.is_empty() {
                        return None;
                    }
                    if by(what) == By::Dash {
                        refs.extend(value.split(';').map(|v| (i, By::Dash, v.to_owned())));
                    }
                    if matches!(by(what), By::Filter | By::Layer) {
                        refs.push((i, by(what), String::new()));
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
    let mut anywhere: Vec<(By, String)> = Vec::new();
    for sheet in &sheets {
        if hides_a_drawing(sheet) {
            return None;
        }
        for (selectors, property, id) in rules(sheet)? {
            for s in without_brackets(&selectors).split(',') {
                let s = s.trim();
                let last = s.rsplit(|c: char| c.is_whitespace() || matches!(c, '>' | '+' | '~')).next().unwrap_or_default();
                let simple = last.split(':').next().unwrap_or_default();
                let to: Option<Vec<usize>> = if s.starts_with('@') || s.contains(['(', '&', '*', '|', '[', ']', '"', '\'']) || simple.is_empty() {
                    None
                } else if let Some((_, class)) = simple.split_once('.') {
                    Some(classes.get(class.split(['.', '#']).next().unwrap_or_default()).cloned().unwrap_or_default())
                } else if let Some((_, name)) = simple.split_once('#') {
                    Some(all_ids.get(name).cloned().unwrap_or_default())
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
                    None => anywhere.push((by(&property), id.clone())),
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
    // What holds something whose size matters, or shows a part that could.
    let mut sized = uses.clone();
    refs.iter().filter(|(_, how, _)| matches!(how, By::Filter | By::Mask | By::Layer)).for_each(|(i, ..)| sized[*i] = true);
    for i in (0..nodes.len()).rev() {
        if let Some(p) = parents[i] {
            sized[p] |= sized[i];
        }
    }
    let again: Vec<usize> = refs.iter().filter(|(i, how, id)| *how == By::Once && nodes[*i].tag_name().name() == "use" && ids.get(id.as_str()).is_some_and(|t| sized[*t])).map(|r| r.0).collect();
    let areas = Areas::of(&nodes, &parents, &sheets, &again);
    // An animation may change a filter's step from anywhere in the drawing.
    let aimed = nodes.iter().any(|n| moves(n) && n.attributes().any(|a| a.name() == "href"));
    let filters: HashMap<usize, Vec<Step>> = nodes.iter().enumerate().filter(|(_, n)| n.tag_name().name() == "filter").map(|(i, n)| (i, steps(*n, aimed))).collect();
    let dearest = filters.values().map(|s| s.iter().map(|s| s.cost(1.0)).sum::<u64>()).max().unwrap_or(0).max(FILTER);
    // Each use looks at the filter's steps again.
    let mut read = 0usize;
    for (i, how, id) in &refs {
        if *how == By::Filter {
            let cost = match ids.get(id.as_str()).and_then(|t| Some((*t, filters.get(t)?))) {
                Some((t, steps)) => {
                    read += steps.len();
                    if read > MAX_NODES as usize {
                        return None;
                    }
                    let region = areas.region(*i, nodes[*i], nodes[t], "filterUnits");
                    let cost = |s: &Step| {
                        let reach = areas.reach(*i, s.reach);
                        s.cost(reach) as f64 * areas.share(region, if s.around { reach } else { 0.0 })
                    };
                    steps.iter().map(cost).sum::<f64>().ceil() as u64
                }
                None => FILTER,
            };
            draws[*i].extra = draws[*i].extra.saturating_add(cost.max(LEAST));
        }
        let Some(t) = target(id) else { continue };
        match how {
            By::Layer | By::Dash => {}
            By::Once | By::Mask | By::Filter => draws[*i].adds.push(t),
            By::Each => draws[*i].times.push((t, 1)),
            // A `use` brings corners from elsewhere.
            By::Corner => draws[*i].times.push((t, if uses[*i] { all_corners } else { corners[*i] })),
        }
    }
    // After the filters, which need what may be read of the sizes more.
    for (i, how, id) in &refs {
        let cost = match how {
            By::Mask => match target(id) {
                // A mask made of a gradient.
                None if id.is_empty() => MASK as f64,
                Some(t) => MASK as f64 * areas.share(areas.region(*i, nodes[*i], nodes[t], "maskUnits"), 0.0),
                None => continue,
            },
            By::Layer => LAYER as f64 * areas.share(areas.covered(*i, nodes[*i]), 0.0),
            _ => continue,
        };
        draws[*i].extra = draws[*i].extra.saturating_add(cost.ceil() as u64);
    }
    // Dashes pass on to what is inside, and an animation's are its parent's.
    let mut dashes: Vec<Option<Dash>> = vec![None; nodes.len()];
    let mut any_dash: Option<Dash> = None;
    for (how, value) in &anywhere {
        if *how == By::Dash {
            any_dash = Dash::closer(any_dash, Dash::read(value)?);
        }
    }
    for (i, how, value) in &refs {
        if *how == By::Dash {
            let of = if moves(&nodes[*i]) { parents[*i].unwrap_or(0) } else { *i };
            dashes[of] = Dash::closer(dashes[of], Dash::read(value)?);
            // An animation may change it from anywhere, and what a `use`
            // shows takes the dashes of the `use`.
            if aimed && moves(&nodes[*i]) || uses[of] {
                any_dash = Dash::closer(any_dash, dashes[of]);
            }
        }
    }
    let dashed = any_dash.is_some() || dashes.iter().any(Option::is_some);
    // What shapes cover and how long their lines are, long texts, and
    // gradients of many colours: parts of an element add up.
    if dashed || nodes.len() > FEW || doc.input_text().len() > SHORT {
        let colours = nodes.iter().filter(|n| n.tag_name().name() == "stop").count();
        let mut part = 0.0;
        for (i, n) in nodes.iter().enumerate() {
            dashes[i] = Dash::closer(dashes[i].or(any_dash), parents[i].and_then(|p| dashes[p]));
            match n.tag_name().name() {
                "path" | "rect" | "circle" | "ellipse" | "line" | "polygon" | "polyline" | "image" | "text" => {
                    let (covers, line) = areas.drawn(i, *n);
                    part += covers + line / LINES + line * line * CROSSINGS;
                    if let Some(dash) = dashes[i] {
                        let length = match n.attribute("pathLength") {
                            // As long as it says it is.
                            Some(l) => l.trim().parse::<f64>().ok()?.abs(),
                            None => areas.length(*n),
                        };
                        part += (length / dash.every * dash.parts).min(MAX_DASHES) / DASHES;
                    }
                }
                _ => {}
            }
            if matches!(n.tag_name().name(), "text" | "tspan" | "textPath" | "a") {
                part += n.children().filter(|t| t.is_text()).filter_map(|t| t.text()).map(str::len).sum::<usize>() as f64 / LETTERS;
            }
            // Nothing to add up, or more than can be.
            if !part.is_finite() {
                return None;
            }
            draws[i].extra = draws[i].extra.saturating_add(part as u64);
            part -= part.floor();
        }
        if colours > COLOURS {
            let painted = refs.iter().filter(|(_, how, id)| *how == By::Each && ids.get(id.as_str()).is_some_and(|&t| nodes[t].tag_name().name().ends_with("Gradient")));
            painted.for_each(|(i, ..)| draws[*i].extra = draws[*i].extra.saturating_add((colours / COLOURS) as u64));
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
    let spread = |how: By, each: u64| (anywhere.iter().filter(|(h, _)| *h == how).count() as u64).saturating_mul(each);
    let each = 1 + spread(By::Filter, dearest).saturating_add(spread(By::Mask, MASK)).saturating_add(spread(By::Layer, LAYER));
    let whole = cost.first().copied().unwrap_or(0).saturating_mul(each);
    let drawn = anywhere.iter().filter_map(|(_, id)| target(id)).fold(whole, |n, t| n.saturating_mul(cost[t].saturating_add(1)));
    Some(drawn).filter(|&n| n < u64::MAX).map(|n| n.saturating_sub(nodes.len() as u64))
}

/// Elements a use of a filter counts as, however little it covers.
const LEAST: u64 = 20;

/// One step of a filter: what it counts as when it covers the whole drawing,
/// and what that grows by when it looks as far as `reach` (a length) goes.
struct Step {
    flat: u64,
    far: f64,
    /// Where that growing stops.
    cap: f64,
    reach: f64,
    /// It works on what is around the shape too, as far as it reaches.
    around: bool,
}

impl Step {
    /// `reach` is a share of the drawing's shorter side.
    fn cost(&self, reach: f64) -> u64 {
        (self.flat as f64 + (self.far * reach).min(self.cap)) as u64
    }
}

/// The dashes of a line: a round of them takes `every`, and has `parts`.
#[derive(Clone, Copy)]
struct Dash {
    every: f64,
    parts: f64,
}

impl Dash {
    /// The dashes in a list of lengths, if it makes any. The outer `None` is
    /// a list that can't be read.
    #[allow(clippy::option_option)]
    fn read(value: &str) -> Option<Option<Dash>> {
        let value = value.trim().trim_end_matches("!important").trim();
        if value.is_empty() || ["none", "inherit", "initial", "unset"].iter().any(|w| value.eq_ignore_ascii_case(w)) {
            return Some(None);
        }
        let (mut every, mut parts) = (0.0, 0.0);
        for p in value.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()) {
            // A share of the drawing is at least as many of its units.
            let length: f64 = p.trim_end_matches("px").trim_end_matches('%').parse().ok()?;
            every += length;
            parts += 1.0;
            if length < 0.0 || !length.is_finite() {
                return None;
            }
        }
        Some((every > 0.0).then_some(Dash { every, parts }))
    }

    /// The one that makes more dashes.
    fn closer(a: Option<Dash>, b: Option<Dash>) -> Option<Dash> {
        match (a, b) {
            (Some(a), Some(b)) => Some(if a.parts / a.every >= b.parts / b.every { a } else { b }),
            (a, b) => a.or(b),
        }
    }
}

/// An element that changes an attribute over time.
fn moves(n: &Node) -> bool {
    n.tag_name().name().starts_with("animate") || n.tag_name().name() == "set"
}

/// `aimed`: an animation elsewhere may change what is written here.
fn steps(filter: Node, aimed: bool) -> Vec<Step> {
    let numbers = |n: &Node, a: &str| -> Vec<f64> {
        if aimed || n.children().any(|c| moves(&c)) {
            return vec![f64::INFINITY];
        }
        let read = |p: &str| p.parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(f64::INFINITY);
        n.attribute(a).unwrap_or_default().split([' ', ',', '\n', '\t', '\r']).filter(|p| !p.is_empty()).map(read).collect()
    };
    let most = |v: Vec<f64>| v.into_iter().fold(0.0, f64::max);
    // Lengths may be given in shares of the shape, which is at most the whole.
    let shares = filter.attribute("primitiveUnits") == Some("objectBoundingBox");
    let length = |n: &Node, a: &str| {
        let l = most(numbers(n, a));
        if shares && l > 0.0 { f64::INFINITY } else { l }
    };
    let step = |flat, far, cap, reach| Some(Step { flat, far, cap, reach, around: false });
    filter
        .descendants()
        .filter(|n| n.is_element() && n.id() != filter.id())
        .filter_map(|n| match n.tag_name().name() {
            // Looks at every pixel within its radius, for every pixel.
            "feMorphology" => Some(Step { flat: 2_000, far: 180_000.0, cap: f64::INFINITY, reach: length(&n, "radius"), around: true }),
            "feConvolveMatrix" => {
                let order = numbers(&n, "order");
                let area = order.first().copied().unwrap_or(3.0) * order.get(1).or(order.first()).copied().unwrap_or(3.0);
                step(300 + (area.clamp(0.0, 10_000.0) * 250.0) as u64, 0.0, 0.0, 0.0)
            }
            "feTurbulence" => step(300 + (most(numbers(&n, "numOctaves")).clamp(1.0, 10.0) * 60.0) as u64, 0.0, 0.0, 0.0),
            "feGaussianBlur" => step(200, 40_000.0, 2_000.0, length(&n, "stdDeviation")),
            "feDropShadow" => step(400, 40_000.0, 2_000.0, length(&n, "stdDeviation")),
            "feDiffuseLighting" | "feSpecularLighting" => step(1_100, 0.0, 0.0, 0.0),
            "feDisplacementMap" | "feImage" => step(300, 0.0, 0.0, 0.0),
            "feComposite" if n.attribute("operator") == Some("arithmetic") => step(450, 0.0, 0.0, 0.0),
            name if name.starts_with("fe") => step(150, 0.0, 0.0, 0.0),
            _ => None,
        })
        .map(|s| Step { reach: s.reach.min(1e12), ..s })
        .collect()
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

/// The ids a property's value shows. A filter that names none (`blur(9px)`),
/// and what is drawn apart, is there as an empty one.
fn shown(property: &str, value: &str) -> Option<Vec<String>> {
    let mut ids = urls(value)?;
    if by(property) == By::Dash {
        ids.push(value.to_owned());
    }
    if matches!(by(property), By::Filter | By::Mask) && ids.is_empty() && value.contains('(') || by(property) == By::Layer && apart(value) {
        ids.push(String::new());
    }
    Some(ids)
}

/// Whether an `opacity` or a blend has an effect.
fn apart(value: &str) -> bool {
    let value = value.trim().trim_end_matches("!important").trim();
    let part = value.strip_suffix('%').map_or_else(|| value.parse::<f64>(), |v| v.trim().parse::<f64>().map(|v| v / 100.0));
    part.map_or(value != "normal", |v| v > 0.0 && v < 1.0)
}

/// Selectors without their `[attribute=value]` parts, which only narrow what
/// they name. One left open stays, and is then not read further.
fn without_brackets(selectors: &str) -> String {
    let mut out = String::with_capacity(selectors.len());
    let mut rest = selectors;
    while let Some(open) = rest.find('[') {
        let mut quote = None;
        let close = rest[open..].char_indices().find(|&(_, c)| match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
                false
            }
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                false
            }
            None => c == ']',
        });
        let Some((close, _)) = close else { break };
        out.push_str(&rest[..open]);
        rest = &rest[open + close + 1..];
    }
    out + rest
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
    !["url", "filter", "opacity", "mix-blend", "mask", "dasharray"].iter().any(|w| lower.contains(w)) && !(css.contains('\\') && css.contains('('))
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
    fn shapes_on_top_of_each_other_are_weighed_by_what_they_cover() {
        let many = |n: usize, shape: &str| weight(&format!("<svg viewBox='0 0 1000 1000'>{}</svg>", shape.repeat(n)));
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        assert!(many(100_000, "<rect width='1000' height='1000'/>") > limit);
        assert!(many(200_000, "<path d='M0 0H700V700H0'/>") > limit, "half of it, twice as often");
        assert!(many(100_000, "<g transform='skewX(9)'><circle r='9'/></g>") > limit, "a size that can't be told");
        // A detailed map, and any drawing of a few thousand shapes.
        assert!(many(150_000, "<path d='M5 5L40 60 80 20Z'/>") < limit / 10);
        assert!(many(5_000, "<rect width='1000' height='1000'/>") < limit / 6);
        assert_eq!(many(1_000, "<rect width='1000' height='1000'/>"), 0);
    }

    #[test]
    fn long_lines_dashes_texts_and_gradients_are_weighed() {
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        let of = |body: &str| weight(&format!("<svg viewBox='0 0 1280 800'>{body}</svg>"));
        let ring = |dash: &str, n: usize| format!("<circle cx='640' cy='400' r='390' fill='none' {dash}/>").repeat(n);
        for dash in ["stroke-dasharray='0.01 0.01'", "style='stroke-dasharray:.01px,.01px'", "stroke-dasharray='1' pathLength='900000'", "class='d'"] {
            let css = "<style>.d{stroke-dasharray:0.01}</style>";
            assert!(of(&format!("{css}{}", ring(dash, 50))) > limit, "{dash}");
        }
        assert!(of(&format!("<g stroke-dasharray='.01'>{}</g>", ring("", 50))) > limit, "passed on");
        assert!(of(&format!("<defs><g id='a'>{}</g></defs><use href='#a' stroke-dasharray='.01'/>", ring("", 50))) > limit, "passed on to what is shown");
        let moved = "<circle r='390'><animate attributeName='stroke-dasharray' values='9;0.01 0.01'/></circle>";
        assert!(of(&moved.repeat(50)) > limit);
        assert_eq!(of("<rect stroke-dasharray='calc(1px)'/>"), u64::MAX);
        // A dashed border on a map, a chart's guides, a line that draws itself.
        assert!(of(&"<path stroke-dasharray='4 2' d='M0 0l90 40 60 70 80-20'/>".repeat(5_000)) < limit / 4);
        assert!(of(&ring("stroke-dasharray='none'", 1_000)) == 0);
        assert!(of("<path pathLength='1' stroke-dasharray='1' d='M0 0H9'><animate attributeName='stroke-dashoffset' values='1;0'/></path>") < 1_000);

        let wide = |n: usize| format!("<path d='M0 0{}'/>", "c400-900 800 900 1200 0s-900 700-1200 0".repeat(n));
        assert!(of(&wide(20_000)) > limit, "a line back and forth");
        assert!(of(&wide(1_000)) < limit / 4);
        assert!(of(&format!("<path d='M0 0{}'/>", "l.02.01.01-.02".repeat(60_000))) < limit / 10, "a coast in full detail");
        assert!(of(&format!("<text>{}</text>", "a ".repeat(2_000_000))) > limit);
        assert!(of(&format!("<text>{}</text>", "a ".repeat(60_000))) < limit / 4);
        let colours = format!("<linearGradient id='g'>{}</linearGradient>", "<stop/>".repeat(20_000));
        assert!(of(&format!("{colours}{}", "<rect width='9' height='9' fill='url(#g)'/>".repeat(2_000))) > limit);
    }

    #[test]
    fn an_animation_that_gives_a_class_is_refused() {
        for what in ["class", "style", "id"] {
            let s = format!("{SVG}<style>.a{{filter:url(#f)}}</style><filter id='f'/><rect><set attributeName='{what}' to='a'/></rect></svg>");
            assert_eq!(weight(&s), u64::MAX, "{what}");
        }
    }

    #[test]
    fn many_rules_for_names_are_looked_up() {
        let rules: String = (0..20_000).map(|i| format!("#x{i}{{opacity:.5}}")).collect();
        let s = format!("<svg><style>{rules}</style>{}</svg>", "<rect width='1' height='1'/>".repeat(200_000));
        let start = std::time::Instant::now();
        weight(&s);
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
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
        assert!(weight(&art) < crate::limits::MAX_THUMBNAIL_WEIGHT, "{}", weight(&art));
        // Inkscape: labels that name the element, and prefixes of its own.
        let ink = format!("{SVG}<g id='rect3004' inkscape:label='#rect3004'><rect/></g><a href='#rect3004'/><marker id='m'><path/></marker><path d='M0 0 L10 10' marker-end='url(#m)'/></svg>");
        assert!(weight(&ink) < 2_000, "{}", weight(&ink));
        let shadows = format!("{SVG}<filter id='f'><feGaussianBlur/></filter>{}</svg>", "<rect filter='url(#f)'/>".repeat(10));
        assert!(weight(&shadows) < crate::limits::MAX_THUMBNAIL_WEIGHT, "{}", weight(&shadows));
        let many = format!("{SVG}<filter id='f'><feGaussianBlur stdDeviation='9'/></filter>{}</svg>", "<rect filter='url(#f)'/>".repeat(200));
        assert!(weight(&many) > crate::limits::MAX_SLIDE_WEIGHT);
        // By what is in it: an outline drawn far from its shape takes seconds.
        let outline = |radius: &str, uses: usize| format!("{SVG}<filter id='f'><feMorphology radius='{radius}'/></filter>{}</svg>", "<rect filter='url(#f)'/>".repeat(uses)).replace("<svg ", "<svg viewBox='0 0 400 300' ");
        assert!(weight(&outline("300", 10)) > crate::limits::MAX_SLIDE_WEIGHT);
        assert!(weight(&outline("2", 10)) < crate::limits::MAX_SLIDE_WEIGHT);
        let design = "<feFlood/><feColorMatrix/><feOffset/><feGaussianBlur/><feComposite/><feColorMatrix/><feBlend/><feBlend/>";
        assert!(filtered("", design, "<rect width='200' height='100' filter='url(#f)'/>", 60) < crate::limits::MAX_SLIDE_WEIGHT);
        // However a filter is given.
        for given in ["<rect filter='blur(9px)'/>", "<rect style='FILTER:blur(9px)'/>", "<rect class='b'/>"] {
            let many = format!("{SVG}<style>/* ' */.b{{filter:blur(9px)}}</style>{}</svg>", given.repeat(200));
            assert!(weight(&many) > crate::limits::MAX_SLIDE_WEIGHT, "{given}");
        }
        assert!(weight(&format!("{SVG}<style>*{{filter:blur(9px)}}</style>{}</svg>", "<rect/>".repeat(200))) > crate::limits::MAX_SLIDE_WEIGHT);
        // Colours and a font's name with an escape in it hide nothing.
        assert_eq!(weight(&format!("{SVG}<style>.a{{fill:#fff;font-family:'\\5FAE'}}</style><text class='a'/></svg>")), 0);
    }

    /// A drawing of 1000 by 800 whose filter `f` has these steps.
    fn filtered(attributes: &str, steps: &str, uses: &str, n: usize) -> u64 {
        weight(&format!("{SVG}<filter id='f' {attributes}>{steps}</filter>{}</svg>", uses.repeat(n)).replace("<svg ", "<svg viewBox='0 0 1000 800' "))
    }

    #[test]
    fn a_filter_weighs_what_it_covers_and_how_far_it_reaches() {
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        let all = "<rect width='1000' height='800' filter='url(#f)'/>";
        let small = "<rect x='5' y='5' width='100' height='80' filter='url(#f)'/>";
        let blur = "<feGaussianBlur stdDeviation='200'/>";
        // These took from 8 seconds to more than a minute to draw.
        let light = "<feSpecularLighting><feDistantLight/></feSpecularLighting>";
        assert!(filtered("", blur, all, 100) > limit);
        assert!(filtered("", &blur.repeat(3), all, 40) > limit);
        assert!(filtered("", "<feMorphology radius='8'/>", all, 40) > limit);
        assert!(filtered("", &light.repeat(3), all, 40) > limit);
        assert!(filtered("", "<feConvolveMatrix order='9'/>", all, 10) > limit);
        // A spread works on what is around a shape, however small that is.
        assert!(filtered("", "<feMorphology radius='30'/>", "<rect width='60' height='40' filter='url(#f)'/>", 2_000) > limit);
        // The same small, or few, are nothing.
        assert!(filtered("", blur, small, 300) < limit);
        assert!(filtered("", blur, all, 5) < limit);
        // A region given in the drawing's own units is taken at its word.
        assert!(filtered("filterUnits='userSpaceOnUse' x='0' y='0' width='1000' height='800'", blur, small, 100) > limit);
        assert!(filtered("filterUnits='userSpaceOnUse' width='100' height='80'", blur, "<g filter='url(#f)'><path d='M0 0'/></g>", 300) < limit);
        // What hides its size counts as the whole drawing.
        for hidden in [
            "<g transform='scale(10)'><rect width='100' height='80' filter='url(#f)'/></g>",
            "<g style='transform:scale(10)'><rect width='100' height='80' filter='url(#f)'/></g>",
            "<rect width='100' height='80' filter='url(#f)'><animate attributeName='width' to='1000'/></rect>",
            "<rect width='100' height='80' style='width:1000px;height:800px' filter='url(#f)'/>",
            "<symbol><rect width='100' height='80' filter='url(#f)'/></symbol>",
            "<g transform='scale(10)'><use href='#x'/></g><rect id='x' width='100' height='80' filter='url(#f)'/>",
            "<text filter='url(#f)'>x</text>",
        ] {
            assert!(filtered("", blur, hidden, 100) > limit, "{hidden}");
        }
        assert!(filtered("", &format!("{blur}<style>rect{{height:800px}}</style>"), small, 5_000) > limit);
    }

    #[test]
    fn a_filter_finds_its_shapes_however_they_are_named() {
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        for s in ["[class = \"a\"]", "[class=\"A\" i]", "[ class ~= a ]", "[class\t=a]", "[class\n=\na]", "[class ]", "[title=\">\"]", "rect[title=\"],g\"]", "svg|rect", "g , rect [x] , .a[ y ]", "[class"] {
            let css = format!("<style>@namespace svg url(http://www.w3.org/2000/svg);{s}{{filter:url(#f)}}</style>");
            assert!(filtered("", &format!("<feGaussianBlur stdDeviation='200'/></filter>{css}<filter>"), "<rect width='1000' height='800' class='a'/>", 100) > limit, "{s}");
        }
        // An attribute narrows a class, and a name nothing has gives it to nothing.
        let few = "<style>.gone,.b[x = y]{filter:url(#f)}</style>";
        assert!(filtered("", &format!("<feGaussianBlur/></filter>{few}<rect class='b'/><filter>"), "<rect width='1000' height='800' class='a'/>", 5_000) < limit);
    }

    #[test]
    fn what_is_drawn_apart_is_weighed() {
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        let mask = "</filter><mask id='m'><rect width='1000' height='800'/></mask><filter>";
        assert!(filtered("", mask, "<rect width='1000' height='800' mask='url(#m)'/>", 5_000) > limit);
        assert!(filtered("", mask, "<rect width='80' height='60' mask='url(#m)'/>", 1_000) < limit);
        for (given, css) in [("opacity='.5'", ""), ("style='mix-blend-mode:multiply'", ""), ("class='a'", ".a{opacity:50%}"), ("style='-webkit-mask-image:linear-gradient(red,blue)'", "")] {
            let of = |size: &str, n: usize| weight(&format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1000 800'><style>{css}</style>{}</svg>", format!("<rect {size} {given}/>").repeat(n)));
            assert!(of("width='1000' height='800'", 20_000) > limit, "{given}");
            assert!(given.contains("mask") || of("width='20' height='10'", 20_000) < limit, "{given}: {}", of("width='20' height='10'", 20_000));
            assert!(of("", 600) < limit, "{given}");
        }
        // A wide line covers more than its ends do; these change nothing.
        let wide = "<path d='M0 0H1000' stroke-width='800' opacity='.5'/>".repeat(20_000);
        assert!(weight(&format!("<svg viewBox='0 0 1000 800'>{wide}</svg>")) > limit);
        assert_eq!(weight(&format!("<svg>#{}</svg>", "<rect opacity='1' fill-opacity='.5' style='mix-blend-mode:normal'/>".repeat(1_000))), 0);
    }

    #[test]
    fn an_animation_may_change_a_filter_from_elsewhere() {
        let steps = "<feGaussianBlur id='b' stdDeviation='0'/></filter><set href='#b' attributeName='stdDeviation' to='300'/><filter>";
        assert!(filtered("", steps, "<rect width='1000' height='800' filter='url(#f)'/>", 40) > crate::limits::MAX_SLIDE_WEIGHT);
        let inside = "<feMorphology><set attributeName='radius' to='300'/></feMorphology>";
        assert!(filtered("", inside, "<rect width='1000' height='800' filter='url(#f)'/>", 5) > crate::limits::MAX_SLIDE_WEIGHT);
    }

    #[test]
    fn shadows_from_drawing_programs_are_allowed() {
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        let shadow = "<feFlood/><feColorMatrix/><feMorphology radius='3'/><feOffset dy='4'/><feGaussianBlur stdDeviation='6'/><feComposite/><feColorMatrix/><feBlend/><feBlend/>";
        // Figma: a group, with a region of its own, and a picture fill elsewhere.
        let card = "<g filter='url(#f)'><rect width='60' height='90'/></g><use transform='scale(1.0)'/>";
        assert!(filtered("filterUnits='userSpaceOnUse' x='1' y='1' width='80' height='110'", shadow, card, 12) < limit);
        // Its picture fills and Illustrator's clips show parts that have no filter.
        let fill = "</filter><pattern id='p' patternContentUnits='objectBoundingBox' width='1' height='1'><use href='#i' transform='scale(0.0007 0.0011)'/></pattern><image id='i' width='1400' height='900'/><clipPath id='c'><use href='#s' style='overflow:visible'/></clipPath><path id='s' d='M0 0h9v9z'/><filter>";
        assert!(filtered("filterUnits='userSpaceOnUse' x='1' y='1' width='80' height='110'", &format!("{shadow}{fill}"), "<g filter='url(#f)'><rect width='60' height='90' fill='url(#p)'/></g>", 24) < limit);
        // But one shown larger, that has one, could be any size.
        let hidden = "<feGaussianBlur stdDeviation='9'/></filter><pattern id='p'><use href='#s'/></pattern><rect id='s' width='10' height='10' filter='url(#f)'/><filter>";
        assert!(filtered("", hidden, "<rect width='10' height='10' filter='url(#f)'/>", 100) > limit);
        let icon = format!("{SVG}<filter id='f'><feMorphology radius='1'/><feGaussianBlur stdDeviation='1'/></filter>{}</svg>", "<path d='M2 2h8v8h-8z' filter='url(#f)'/>".repeat(4)).replace("<svg ", "<svg viewBox='0 0 24 24' ");
        assert!(weight(&icon) < limit);
        // Illustrator: many shapes, each moved by a matrix.
        let shape = "<path transform='matrix(1 0 0 1 20 30)' d='M10,10h90v60h-90z' filter='url(#f)'/>";
        assert!(filtered("", "<feOffset/><feGaussianBlur stdDeviation='5'/><feFlood/><feComposite/><feComposite/>", shape, 150) < limit);
        // Inkscape: a scaled layer with outlines.
        let layer = format!("<g transform='matrix(0.99 0 0 0.99 1 2)'>{}</g>", "<path d='m 10,10 c 5,5 60,5 90,60 z' style='filter:url(#f);fill:#333'/>".repeat(10));
        assert!(filtered("x='-.012' width='1.024' y='-.012' height='1.024'", "<feMorphology radius='1.5'/><feGaussianBlur stdDeviation='2'/>", &layer, 4) < limit);
    }
}
