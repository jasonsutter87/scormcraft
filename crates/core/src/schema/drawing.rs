//! How much an SVG drawing really draws. A drawing can show a part of itself
//! again (`<use>`, patterns, masks, markers, clips), and those parts can do the
//! same, so a few hundred letters can stand for millions of shapes.
//!
//! The file is read with an XML reader, so names mean what they mean to a
//! browser. What can't be read, or hides a name, counts as endless.

use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

use roxmltree::{Document, Node, ParsingOptions};

use super::drawing_area::{growth, number, numbers_in, views, Areas, Looks, Work, SIZES};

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
/// How long a line (in widths and heights of the drawing), how many letters,
/// and how many colours of a gradient take as long as one element, as timed
/// in Chrome.
const LINES: f64 = 3.0;
const LETTERS: f64 = 50.0;
const COLOURS: usize = 100;
/// What painting the whole drawing once counts as, in a colour and with a
/// gradient.
const PAINT: f64 = 3.0;
const SHADED: f64 = 12.0;
/// What a shadow, or a gradient of a style sheet's own, counts as.
const SHADOW: u64 = 12;
/// Pixels across a large screen, for lines measured in those.
const SCREEN: f64 = 4_000.0;
/// A line that crosses itself is dearer the longer it is: this many times
/// its length squared.
const CROSSINGS: f64 = 1.0 / 3_300.0;
/// A browser draws a line with more dashes than this whole.
const MAX_DASHES: f64 = 1_000_000.0;
/// A dash list no drawing needs; one longer is refused rather than measured.
const MAX_DASH_PARTS: usize = 1_000;
/// How many points of a basic-shape clip, given to one element, take as long
/// as one element: a crossing polygon is dearer, but even a plain one adds up
/// over many elements.
const CLIP: f64 = 1.0 / 20.0;
/// How many numbers of a path an `animateMotion` walks, for each animation
/// that follows it, take as long as one element.
const WALK: f64 = 1.0 / 1_500.0;
/// How many pixels a raster picture decodes to take as long as one element.
const PIXELS: f64 = 1.0 / 1_000.0;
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
        // A browser strips tabs and returns from a URL, so a trigger word split
        // by one must still be seen; the file is small here, so this is cheap.
        let lower: String = markup.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).flat_map(char::to_lowercase).collect();
        if !lower.contains("data:") && !lower.contains("filter") && !lower.contains("dasharray")
            && !lower.contains("shadow") && !lower.contains("gradient(") && !lower.contains("path(")
            // A clip in the shape of a many-sided polygon, round caps on many
            // subpaths, and an animation with too short a round are all dear
            // however small the file is.
            && !lower.contains("polygon(") && !lower.contains("shape(") && !lower.contains("linecap") && !lower.contains("dur")
            // Letters with a very wide line take long however few they are.
            && !(lower.contains("text") && lower.contains("stroke"))
            && markup.len() <= SHORT && markup.matches('<').count() <= FEW {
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
    /// Once for each shape inside it, at one end: a start or end marker.
    End,
    Filter,
    /// Not a reference: the dashes of a line, as written.
    Dash,
    /// Not a reference: a clip in the shape of a basic shape, whose cost is
    /// its points on every element it is given to.
    Clip,
    /// A shadow, or a gradient written in a style.
    Shadow,
    /// A shadow of every text inside.
    TextShadow,
}

fn by(property: &str) -> By {
    match property {
        "fill" | "stroke" => By::Each,
        "filter" | "backdrop-filter" => By::Filter,
        "opacity" | "mix-blend-mode" => By::Layer,
        "stroke-dasharray" => By::Dash,
        "text-shadow" => By::TextShadow,
        "box-shadow" | "-webkit-box-shadow" | "shadow" => By::Shadow,
        p if p.starts_with("mask") || p.starts_with("-webkit-mask") => By::Mask,
        // A start or end marker is drawn at one vertex of each shape, not all.
        "marker-start" | "marker-end" => By::End,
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
    let mut text = Cow::Borrowed(markup);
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
    analyse(doc, u64::MAX)
}

/// [`count`] with the work budget cut down to `tighten` if that is less: only
/// a test has a reason to give less.
fn analyse(doc: &Document, tighten: u64) -> Option<u64> {
    let nodes: Vec<Node> = doc.root_element().descendants().filter(Node::is_element).collect();
    if doc.root().children().any(|n| n.pi().is_some_and(|p| p.target.eq_ignore_ascii_case("xml-stylesheet"))) {
        return None;
    }
    // An animation with a round too short to draw, repeated or in a ring that
    // starts itself, freezes a browser for as long as it takes to catch up a
    // clock that runs faster than the drawing can; no drawing needs one.
    if frozen(&nodes) {
        return None;
    }
    // One budget for all the work below that is more than a look at each
    // element once; past it the drawing is refused, whichever pass ran dry.
    let work = Work::new(nodes.len(), doc.input_text().len(), tighten);
    let index: HashMap<_, usize> = nodes.iter().enumerate().map(|(i, n)| (n.id(), i)).collect();
    let mut ids: HashMap<&str, usize> = HashMap::new();
    let mut all_ids: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut classes: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut kinds: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut refs: Vec<(usize, By, Rc<str>)> = Vec::new();
    let mut sheets: Vec<String> = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        let name = n.tag_name().name();
        kinds.entry(name).or_default().push(i);
        if name.eq_ignore_ascii_case("style") {
            // A sheet's text is its own direct children. Reading descendants
            // would copy the text of a nested `<style>` once for each one it
            // sits inside, which a deep nest turns into far more than was
            // written; a browser reads each sheet's own text once.
            let text: String = n.children().filter(|t| t.is_text()).filter_map(|t| t.text()).collect();
            sheets.push(spelt_out(&text)?.into_owned());
        }
        let moving = moves(n);
        for a in n.attributes() {
            let value = a.value();
            work.spend(value.len() + 1)?;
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
                        refs.push((i, By::Once, unescaped(id)?.into()));
                    }
                }
                (None, "style") => {
                    let value = spelt_out(value)?;
                    if hides_a_drawing(&value) {
                        return None;
                    }
                    for (property, id) in declared(&value)? {
                        refs.push((i, how(&property, &id), id.into()));
                    }
                }
                // A reference that changes over time.
                (None, "to" | "from" | "by" | "values") if moving => {
                    let what = n.attribute("attributeName").unwrap_or_default();
                    // With another class, name or style it may become anything.
                    if what.ends_with("href") || matches!(what, "class" | "id" | "style" | "pathLength" | "vector-effect") || !urls(value)?.is_empty() {
                        return None;
                    }
                    if by(what) == By::Dash {
                        // Stop at the cap rather than build a ref per step first:
                        // a value of nothing but separators would otherwise run
                        // up millions of refs before the check between elements.
                        refs.extend(value.split(';').take(MAX_NODES as usize).map(|v| (i, By::Dash, v.into())));
                    }
                    if matches!(by(what), By::Filter | By::Layer) {
                        refs.push((i, by(what), "".into()));
                    }
                }
                (None, property) => {
                    for id in shown(property, value)? {
                        refs.push((i, how(property, &id), id.into()));
                    }
                }
                _ => {}
            }
        }
        if refs.len() > MAX_NODES as usize {
            return None;
        }
    }
    // References a style sheet gives, by the elements it gives them to; those
    // it could give to any go to `anywhere`.
    let mut anywhere: Vec<(By, Rc<str>)> = Vec::new();
    let mut named = 0usize;
    // The elements a rule is for, and whether it could be for any.
    let mut chosen = |selectors: &str| -> Option<(Vec<usize>, bool)> {
        work.spend(selectors.len() + 1)?;
        let (mut to, mut any) = (Vec::new(), false);
        for s in without_brackets(selectors).split(',') {
            let s = s.trim();
            let last = s.rsplit(|c: char| c.is_whitespace() || matches!(c, '>' | '+' | '~')).next().unwrap_or_default();
            let simple = last.split(':').next().unwrap_or_default();
            let found = if s.starts_with('@') || s.contains(['(', '&', '*', '|', '[', ']', '"', '\'', ODD]) || simple.is_empty() {
                any = true;
                None
            } else if let Some((_, class)) = simple.split_once('.') {
                classes.get(class.split(['.', '#']).next().unwrap_or_default())
            } else if let Some((_, name)) = simple.split_once('#') {
                all_ids.get(name)
            } else {
                kinds.get(simple)
            };
            if let Some(found) = found {
                // Each element a selector names is one match.
                work.spend(found.len())?;
                named += found.len();
                if named > MAX_NODES as usize {
                    return None;
                }
                to.extend_from_slice(found);
            }
        }
        to.sort_unstable();
        to.dedup();
        Some((to, any))
    };
    let mut looks = Looks::new(nodes.len());
    // What the steps of an animation make larger, for all that are animated.
    let (mut moving, mut steps_grow, mut steps_turn) = (vec![false; nodes.len()], Some(1.0f64), false);
    // Set once a universal rule animates everything, so a rule repeated many
    // times is O(1) each and not a fill of every element.
    let mut moving_all = false;
    let styles = || sheets.iter().map(String::as_str).chain(nodes.iter().filter_map(|n| n.attribute("style")));
    // How far past its steps an animation goes.
    let past = styles().try_fold(1.0, |most: f64, css| overshoot(css).map(|o| most.max(o)));
    if past != Some(1.0) && styles().any(|css| css.to_ascii_lowercase().contains("dasharray") && css.to_ascii_lowercase().contains("@keyframes")) {
        return None;
    }
    for sheet in &sheets {
        if hides_a_drawing(sheet) {
            return None;
        }
        // Each pass over a sheet reads all of it again.
        work.spend(sheet.len())?;
        for (selectors, step, given) in rules(sheet)? {
            let (to, any) = if step { (Vec::new(), true) } else { chosen(&selectors)? };
            for (property, id) in given {
                work.spend(to.len() + 1)?;
                let (how, id): (By, Rc<str>) = (how(&property, &id), id.into());
                if refs.len() + to.len() > MAX_NODES as usize {
                    return None;
                }
                refs.extend(to.iter().map(|&i| (i, how, id.clone())));
                if any {
                    anywhere.push((how, id));
                }
            }
        }
        work.spend(sheet.len())?;
        for (selectors, step, given) in sizes(sheet)? {
            let (to, any) = if step { (Vec::new(), true) } else { chosen(&selectors)? };
            work.spend(to.len() + 1)?;
            // All a rule does, then once for each element.
            let Does { size, by, turns, strokes, animates } = summed(&given, past, &mut looks);
            if step {
                steps_turn |= turns;
                looks.all_stroked |= strokes;
                steps_grow = steps_grow.zip(by).map(|(a, b)| a.max(b));
                looks.any_size |= size;
                continue;
            }
            if any {
                looks.any_size |= size;
                looks.all_turned |= turns;
                looks.all_stroked |= strokes;
                if animates {
                    moving_all = true;
                }
                if animates || by != Some(1.0) {
                    looks.all = None;
                }
            }
            for &i in &to {
                looks.sized[i] |= size;
                looks.turned[i] |= turns;
                looks.stroked[i] |= strokes;
                moving[i] |= animates;
                looks.grow(i, by);
            }
        }
    }
    let parents: Vec<Option<usize>> = nodes.iter().map(|n| n.parent_element().and_then(|p| index.get(&p.id()).copied())).collect();
    for (i, n) in nodes.iter().enumerate() {
        work.spend(1)?;
        if let Some(css) = n.attribute("style") {
            let Does { size, by, turns, strokes, animates } = summed(&settings(&spelt_out(css)?)?, past, &mut looks);
            looks.sized[i] |= size;
            looks.turned[i] |= turns;
            looks.stroked[i] |= strokes;
            moving[i] |= animates;
            looks.grow(i, by);
        }
        if moves(n) {
            // Each round may go on from the last, so its dashes are unknown.
            if goes_on(n) && n.attribute("attributeName").is_some_and(|a| a.trim() == "stroke-dasharray") {
                return None;
            }
            looks.animated(n, parents[i].map(|p| (p, nodes[p])));
        }
    }
    for (i, _) in moving.iter().enumerate().filter(|(_, m)| **m || moving_all) {
        looks.grow(i, steps_grow);
        looks.turned[i] |= steps_turn;
    }
    // Colours from a gradient are looked up, not drawn again. Each distinct id
    // text is resolved once, by the pointer that every element of a class
    // shares, so a rule holding one vast id is hashed once, not once per
    // element — a lookup that misses is still only one hash. An id longer than
    // the longest an element has cannot name one, so it is not even hashed.
    let gradient = |t: usize| nodes[t].tag_name().name().ends_with("Gradient");
    let longest_id = ids.keys().map(|k| k.len()).max().unwrap_or(0);
    let mut resolved: HashMap<*const u8, Option<usize>> = HashMap::new();
    for id in refs.iter().map(|(_, _, id)| id).chain(anywhere.iter().map(|(_, id)| id)) {
        resolved.entry(id.as_ptr()).or_insert_with(|| (id.len() <= longest_id).then(|| ids.get(&**id).copied()).flatten());
    }
    let find = |id: &Rc<str>| resolved.get(&id.as_ptr()).copied().flatten();
    let target = |id: &Rc<str>| find(id).filter(|&t| !gradient(t));
    // Except that many colours take longer. One without its own may have
    // another's, so it counts as the one with most.
    let stops: HashMap<usize, u64> = nodes.iter().enumerate().filter(|(i, _)| gradient(*i)).map(|(i, n)| (i, (n.children().filter(Node::is_element).count() / COLOURS) as u64)).collect();
    let most_stops = stops.values().copied().max().unwrap_or(0);
    let colours = |id: &Rc<str>| find(id).and_then(|t| stops.get(&t)).map_or(0, |&own| if own == 0 { most_stops } else { own });

    /// What an element draws: itself and `adds`, then all of it again for `times`.
    #[derive(Default)]
    struct Draws {
        extra: u64,
        adds: Vec<usize>,
        times: Vec<(usize, u64)>,
        /// What each shape inside costs more.
        each: u64,
    }
    // Corners a marker could be drawn at, in each element and what is inside it.
    let mut corners: Vec<u64> = nodes.iter().map(|n| ["d", "points"].iter().filter_map(|a| n.attribute(*a)).map(|v| v.len() as u64 / 4).sum::<u64>() + 2).collect();
    let all_corners: u64 = corners.iter().sum();
    let mut draws: Vec<Draws> = nodes.iter().map(|_| Draws::default()).collect();
    // Each thing that moves is looked at again for every picture.
    for (i, n) in nodes.iter().enumerate() {
        draws[i].extra = u64::from(moving[i] || moving_all) + u64::from(moves(n));
    }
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
    let again: Vec<usize> = refs.iter().filter(|(i, how, id)| *how == By::Once && nodes[*i].tag_name().name() == "use" && find(id).is_some_and(|t| sized[t])).map(|r| r.0).collect();
    // A `use` gives a nested drawing a size of its own.
    for (i, how, id) in &refs {
        if let Some(t) = find(id).filter(|&t| *how == By::Once && nodes[*i].tag_name().name() == "use" && nodes[t].tag_name().name() == "svg") {
            looks.grow(t, None);
        }
    }
    // Letters with a line around them, their own or that of something around.
    let mut stroked = std::mem::take(&mut looks.stroked);
    for (i, n) in nodes.iter().enumerate() {
        stroked[i] |= parents[i].is_some_and(|p| stroked[p]) || n.attribute("stroke").is_some_and(|s| !matches!(s.trim(), "none" | "transparent"));
        // What a `use` shows takes its line.
        looks.all_stroked |= stroked[i] && uses[i];
    }
    let all_stroked = looks.all_stroked || sheets.iter().map(String::as_str).chain(nodes.iter().filter_map(|n| n.attribute("style"))).any(|s| s.to_ascii_lowercase().contains("text-stroke"));
    let areas = Areas::of(&nodes, &parents, &sheets, &again, looks, work.clone());
    // An animation may change a filter's step from anywhere in the drawing.
    let aimed = nodes.iter().any(|n| moves(n) && n.attributes().any(|a| a.name() == "href"));
    let filters: HashMap<usize, Vec<Step>> = nodes.iter().enumerate().filter(|(_, n)| n.tag_name().name() == "filter").map(|(i, n)| (i, filter_steps(*n, aimed))).collect();
    let dearest = filters.values().map(|s| s.iter().map(|s| s.cost(1.0)).sum::<u64>()).max().unwrap_or(0).max(FILTER);
    // A basic-shape clip or a dash list given to many elements by one rule is
    // the same text each time: it is measured once, by where it is kept.
    let mut clip_cost: HashMap<*const u8, u64> = HashMap::new();
    let mut dash_read: HashMap<*const u8, Option<Dash>> = HashMap::new();
    // Each use looks at the filter's steps again.
    let mut read = 0usize;
    for (i, how, id) in &refs {
        // What an earlier reference spent in `areas` may have been the last.
        work.spend(1)?;
        if *how == By::Filter {
            let cost = match find(id).and_then(|t| Some((t, filters.get(&t)?))) {
                Some((t, steps)) => {
                    work.spend(steps.len())?;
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
        match how {
            By::Shadow => draws[*i].extra = draws[*i].extra.saturating_add(SHADOW),
            By::TextShadow => draws[*i].each = draws[*i].each.saturating_add(SHADOW),
            By::Each => draws[*i].each = draws[*i].each.saturating_add(colours(id)),
            By::Clip => {
                let cost = *clip_cost.entry(id.as_ptr()).or_insert_with(|| (numbers_in(id) as f64 * CLIP) as u64);
                draws[*i].extra = draws[*i].extra.saturating_add(cost);
            }
            _ => {}
        }
        // These name no part to draw again; looking one up would hash the whole
        // value (a dash list, a clip's points) once for each element it is on.
        if matches!(how, By::Layer | By::Dash | By::Shadow | By::TextShadow | By::Clip) {
            continue;
        }
        let Some(t) = target(id) else { continue };
        match how {
            By::Once | By::Mask | By::Filter => draws[*i].adds.push(t),
            By::Each => draws[*i].times.push((t, 1)),
            // A start or end marker is drawn at one vertex of each shape.
            By::End => draws[*i].times.push((t, 1)),
            // A `use` brings corners from elsewhere.
            By::Corner => draws[*i].times.push((t, if uses[*i] { all_corners } else { corners[*i] })),
            By::Layer | By::Dash | By::Shadow | By::TextShadow | By::Clip => {}
        }
    }
    // After the filters, which need what may be read of the sizes more.
    for (i, how, id) in &refs {
        work.spend(1)?;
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
    // An `animateMotion` makes a browser walk its path once for every
    // animation that follows it, so a long path a thousand of them share is a
    // thousand walks; the walk is in the path's numbers. Read once per path.
    let mut walked: HashMap<usize, u64> = HashMap::new();
    for (i, n) in nodes.iter().enumerate().filter(|(_, n)| n.tag_name().name() == "animateMotion") {
        // Both `href` and `xlink:href` may name a path; a browser draws one,
        // so the most either could cost is charged.
        let walk = |t: usize| *walked.entry(t).or_insert_with(|| nodes[t].attribute("d").map_or(0, numbers_in) as u64);
        let numbers = n
            .children()
            .find(|c| c.tag_name().name() == "mpath")
            .map(|m| {
                m.attributes()
                    .filter(|a| a.name() == "href")
                    .filter_map(|a| ids.get(unescaped(a.value().trim().strip_prefix('#')?)?.as_str()).copied())
                    .map(walk)
                    .max()
                    .unwrap_or(0)
            })
            .unwrap_or_else(|| n.attribute("path").map_or(0, numbers_in) as u64);
        draws[i].extra = draws[i].extra.saturating_add((numbers as f64 * WALK) as u64);
    }
    // Dashes pass on to what is inside, and an animation's are its parent's.
    let share = views(&nodes).map(|(least, _)| least / 100.0);
    let mut dashes: Vec<Option<Dash>> = vec![None; nodes.len()];
    let mut any_dash: Option<Dash> = None;
    for (how, value) in &anywhere {
        if *how == By::Dash {
            let d = match dash_read.get(&value.as_ptr()) {
                Some(d) => *d,
                None => *dash_read.entry(value.as_ptr()).or_insert(Dash::read(value, share)?),
            };
            any_dash = Dash::closer(any_dash, d);
        }
    }
    for (i, how, value) in &refs {
        if *how == By::Dash {
            let of = if moves(&nodes[*i]) { parents[*i].unwrap_or(0) } else { *i };
            let d = match dash_read.get(&value.as_ptr()) {
                Some(d) => *d,
                None => *dash_read.entry(value.as_ptr()).or_insert(Dash::read(value, share)?),
            };
            dashes[of] = Dash::closer(dashes[of], d);
            // An animation may change it from anywhere, and what a `use`
            // shows takes the dashes of the `use`.
            if aimed && moves(&nodes[*i]) || uses[of] {
                any_dash = Dash::closer(any_dash, dashes[of]);
            }
        }
    }
    // Measured on screen, whatever the drawing's own units are.
    let on_screen = doc.input_text().to_ascii_lowercase().contains("vector-effect") || doc.input_text().contains(['&', '\\']);
    // Raster pictures, wherever a browser loads one: an `image`, an `feImage`,
    // a page's `<img>`, a CSS `background`. A `data:` URL can unpack to
    // gigabytes however small the file is, so each is weighed by the pixels its
    // header says it has. The values are read as the parser gives them, with
    // entities resolved, so one hidden in an entity is still seen; a browser
    // strips tabs and returns from a URL, so those are dropped too. In an
    // attribute the whole value is the URL; in CSS it ends at the first `)`.
    let image_cost = {
        let mut px = 0.0;
        for n in &nodes {
            for a in n.attributes() {
                px += scan_images(a.value(), a.name() == "style");
            }
        }
        for sheet in &sheets {
            px += scan_images(sheet, true);
        }
        (px * PIXELS) as u64
    };
    // Parts shown again where something may make them larger.
    let larger = nodes.iter().enumerate().any(|(i, n)| n.tag_name().name() == "use" && areas.larger(i));
    let mut free = vec![false; nodes.len()];
    if larger {
        refs.iter().filter_map(|(.., id)| target(id)).for_each(|t| free[t] = true);
    }
    // Shapes an animation gives another outline may take any of them.
    let mut moved: HashMap<usize, f64> = HashMap::new();
    // The most subpaths an animation gives an outline, for round caps.
    let mut morphed: HashMap<usize, f64> = HashMap::new();
    for (i, n) in nodes.iter().enumerate().filter(|(_, n)| moves(n)) {
        let what = n.attribute("attributeName").map(str::trim);
        if !matches!(what, Some("d" | "points")) {
            continue;
        }
        let values = || ["values", "to", "from", "by"].iter().filter_map(|a| n.attribute(*a)).flat_map(|v| v.split(';'));
        let longest = values().map(numbers_in).max().unwrap_or(0);
        let caps = if what == Some("d") { values().map(subpaths).fold(0.0, f64::max) } else { 0.0 };
        let of = match n.attributes().find(|a| a.name() == "href") {
            Some(a) => ids.get(unescaped(a.value().trim().strip_prefix('#')?)?.as_str()).copied(),
            None => parents[i],
        };
        if let Some(of) = of {
            let most = moved.entry(of).or_default();
            *most = most.max(longest as f64);
            let most = morphed.entry(of).or_default();
            *most = most.max(caps);
        }
    }
    // What shapes cover and how long their lines are, and long texts: parts
    // of an element add up.
    // Painted with a gradient, its own or that of something around it.
    let mut shaded: Vec<bool> = vec![false; nodes.len()];
    let is_gradient = |id: &Rc<str>| find(id).is_some_and(gradient);
    let mut all_shaded = anywhere.iter().any(|(_, id)| is_gradient(id));
    for (i, how, _) in refs.iter().filter(|(_, how, id)| matches!(how, By::Each | By::Corner | By::End) && is_gradient(id)) {
        shaded[*i] = true;
        all_shaded |= uses[*i] || matches!(how, By::Corner | By::End);
    }
    // A basic-shape clip a rule may give to any element is given to all.
    let any_clip: f64 = anywhere.iter().filter(|(how, _)| *how == By::Clip).map(|(_, v)| numbers_in(v) as f64 * CLIP).sum();
    // Round or square caps paint a disc at each subpath's end. A cap may be
    // set on the element, inherited, carried by a `use`, or given by a rule,
    // so if any are round or square every path is weighed for them — a path
    // with a narrow line of its own is then charged almost nothing.
    // A `var()` cap may resolve to a round one, and an escape in an inline
    // style (which does not pass through `spelt_out`) can hide the cap from a
    // plain read though a browser resolves it, so either is taken as a possible
    // round cap. A sheet is already spelt out, so only its text is read. A
    // `stroke-linecap` attribute is trusted only when it is exactly `butt`
    // (the default): any other value, including a `var()` reference, is taken
    // as a possible round cap, since only `butt` is certainly not round.
    let round_any = sheets.iter().map(String::as_str).chain(nodes.iter().filter_map(|n| n.attribute("style"))).any(|s| {
        let l = s.to_ascii_lowercase();
        l.contains("linecap") && (l.contains("round") || l.contains("square") || l.contains("var(") || maybe_round_cap(&l))
    }) || nodes.iter().any(|n| n.attribute("stroke-linecap").is_some_and(|v| !v.trim().eq_ignore_ascii_case("butt")))
        || nodes.iter().filter_map(|n| n.attribute("style")).any(|s| s.contains('\\'))
        // An animation may set the cap itself; anything but `butt` may be round.
        || nodes.iter().filter(|n| moves(n)).any(|n| {
            n.attribute("attributeName").is_some_and(|a| a.trim().eq_ignore_ascii_case("stroke-linecap"))
                && ["values", "to", "from", "by"].iter().filter_map(|a| n.attribute(*a)).flat_map(|v| v.split(';')).any(|v| !v.trim().eq_ignore_ascii_case("butt"))
        });
    // When a rule or an animation sets the line width, or a `use` instances a
    // shape, an element's own attribute cannot be trusted for its width (a rule
    // overrides it, an animation changes it, and a `use` carries the width of
    // its own surroundings onto a shape defined elsewhere, out of that shape's
    // reach); its caps are then weighed at the drawing's widest line. That line
    // is small unless something really is wide, so this refuses nothing light.
    let styled_width = sheets.iter().any(|s| s.to_ascii_lowercase().contains("stroke-width"))
        || nodes.iter().filter(|n| moves(n)).any(|n| n.attribute("attributeName").is_some_and(|a| a.trim() == "stroke-width"))
        || nodes.iter().any(|n| n.tag_name().name() == "use");
    // The line width each element draws with, read once and inherited down the
    // tree (a parent precedes its children here), so round caps cost no walk up
    // the ancestors per path. `None` where the width is not a plain length.
    let widths: Vec<Option<f64>> = {
        let mut w = vec![Some(1.0); nodes.len()];
        for i in 0..nodes.len() {
            w[i] = match own_width(&nodes[i]) {
                Some(set) => set,
                None => parents[i].map_or(Some(1.0), |p| w[p]),
            };
        }
        w
    };
    // A rule may give paths a CSS `d`; the most subpaths any sheet gives is
    // taken for every path, as a rule's reach is not worked out here.
    let sheet_d = sheets.iter().map(String::as_str).chain(nodes.iter().filter_map(|n| n.attribute("style"))).map(sheet_subpaths).fold(0.0, f64::max);
    // A CSS `d` that a substitution function (`attr()`, `env()`, `if()`, ...)
    // supplies from outside the text cannot be counted, so it is the worst case.
    let css_texts = || sheets.iter().map(String::as_str).chain(nodes.iter().filter_map(|n| n.attribute("style")));
    let reads = css_texts().map(d_reads).fold(DReads::default(), DReads::merge);
    let mut part = 0.0;
    if reads.unknown() && nodes.iter().any(|n| n.tag_name().name() == "path") {
        part += crate::limits::MAX_SLIDE_WEIGHT as f64 * 2.0;
    }
    for (i, n) in nodes.iter().enumerate() {
        work.spend(1)?;
        dashes[i] = Dash::closer(dashes[i].or(any_dash), parents[i].and_then(|p| dashes[p]));
        free[i] |= parents[i].is_some_and(|p| free[p]);
        shaded[i] |= all_shaded || parents[i].is_some_and(|p| shaded[p]);
        part += any_clip;
        let name = n.tag_name().name();
        let letters = match name {
            "text" | "tspan" | "textPath" | "a" => n.children().filter(|t| t.is_text()).filter_map(|t| t.text()).map(str::len).sum::<usize>() as f64,
            // Letters of a page inside the drawing may be as large as it is.
            _ => match n.children().filter(|t| t.is_text()).filter_map(|t| t.text()).map(|t| t.trim().len()).sum::<usize>() {
                l if l > 0 && n.tag_name().namespace() == Some("http://www.w3.org/1999/xhtml") && !name.eq_ignore_ascii_case("style") => {
                    part += PAINT;
                    l as f64
                }
                _ => 0.0,
            },
        };
        part += letters / LETTERS;
        if letters > 0.0 && (all_stroked || stroked[i]) {
            part += letters * areas.outlined(i, free[i], on_screen);
        }
        if matches!(name, "path" | "rect" | "circle" | "ellipse" | "line" | "polygon" | "polyline" | "image" | "text") {
            let drawn = areas.drawn(i, *n, moved.get(&i).copied(), free[i]);
            part += drawn.covers * if shaded[i] { SHADED } else { PAINT } + drawn.line / LINES + drawn.line * drawn.line * CROSSINGS;
            if name == "path" && round_any {
                // The geometry may be in the `d` attribute or in a CSS `d`; take
                // whichever has more subpaths, and any an animation adds.
                let geom = n.attribute("d").map_or(0.0, subpaths).max(n.attribute("style").map_or(0.0, style_subpaths)).max(sheet_d);
                let count = geom + morphed.get(&i).copied().unwrap_or(0.0);
                let width = if styled_width { None } else { widths[i] };
                part += areas.caps(i, free[i], on_screen, count, width);
            }
            if let Some(dash) = dashes[i].filter(|_| name != "text") {
                let (length, small) = match n.attribute("pathLength").map(number) {
                    None => (drawn.length, Some(dash.small)),
                    // As long as it says it is.
                    Some(Some(l)) if l > 0.0 => (l, None),
                    Some(_) => return None,
                };
                let length = if on_screen { length.max(areas.on_screen(i, free[i], &drawn, SCREEN)) } else { length };
                let n = dash.number(length);
                part += n * areas.dash(i, free[i], on_screen, small, n);
            }
        }
        // Letters in a part of a text have the dashes of that part.
        if let Some(dash) = dashes[i].filter(|_| matches!(name, "text" | "tspan" | "textPath" | "a")) {
            let letters = n.children().filter(|t| t.is_text()).filter_map(|t| t.text()).flat_map(str::chars).filter(|c| !c.is_whitespace()).count() as f64;
            let length = if on_screen { f64::MAX } else { areas.letters(1.0) };
            let n = dash.number(length);
            if letters > 0.0 {
                part += letters * n * areas.dash(i, free[i], on_screen, Some(dash.small), n);
            }
        }
        // Nothing to add up, or more than can be.
        if !part.is_finite() {
            return None;
        }
        draws[i].extra = draws[i].extra.saturating_add(part as u64);
        part -= part.floor();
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
        let once = d.adds.iter().fold(d.extra.saturating_add(1), |n, &a| n.saturating_add(cost[a]));
        let again = d.times.iter().fold(1u64.saturating_add(d.each), |n, &(t, each)| n.saturating_add(cost[t].saturating_mul(each)));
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
    // A list of shadows is all of them.
    let shadows = anywhere.iter().filter(|(h, _)| matches!(h, By::Shadow | By::TextShadow)).count() as u64;
    anywhere.sort_unstable();
    anywhere.dedup();
    let spread = |how: By, each: u64| (anywhere.iter().filter(|(h, _)| *h == how).count() as u64).saturating_mul(each);
    let each = 1 + spread(By::Filter, dearest).saturating_add(spread(By::Mask, MASK)).saturating_add(spread(By::Layer, LAYER)).saturating_add(shadows.saturating_mul(SHADOW));
    // What a variable holds may be used for anything.
    let painted = anywhere.iter().map(|(_, id)| id).chain(refs.iter().filter(|(_, how, _)| matches!(how, By::Corner | By::End)).map(|(.., id)| id)).map(colours).max().unwrap_or(0);
    let each = each.saturating_mul(1 + painted);
    let whole = cost.first().copied().unwrap_or(0).saturating_mul(each);
    let drawn = anywhere.iter().filter_map(|(_, id)| target(id)).fold(whole, |n, t| n.saturating_mul(cost[t].saturating_add(1)));
    let drawn = drawn.saturating_add(image_cost);
    // A read of `areas` that found nothing left only gave the cautious answer.
    work.check()?;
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

/// The dashes of a line, with the gaps between them.
#[derive(Clone, Copy)]
struct Dash {
    /// How many there are in a length of 1.
    dense: f64,
    /// How many are in the list.
    parts: f64,
    /// How long the shortest are.
    small: f64,
}

impl Dash {
    /// The dashes in a list of lengths, if it makes any; `share` is what 1 %
    /// is at least. The outer `None` is a list that can't be read.
    #[allow(clippy::option_option)]
    fn read(value: &str, share: Option<f64>) -> Option<Option<Dash>> {
        let value = value.trim().trim_end_matches("!important").trim();
        if value.is_empty() || ["none", "inherit", "initial", "unset"].iter().any(|w| value.eq_ignore_ascii_case(w)) {
            return Some(None);
        }
        let mut lengths = Vec::new();
        for p in value.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()) {
            let length = match p.strip_suffix('%') {
                Some(p) => number(p)? * share?,
                None => number(p.strip_suffix("px").unwrap_or(p))?,
            };
            if length < 0.0 {
                return None;
            }
            lengths.push(length);
        }
        // No drawing needs a list this long; one longer is refused, not read.
        if lengths.len() > MAX_DASH_PARTS {
            return None;
        }
        let (every, parts) = (lengths.iter().sum::<f64>(), lengths.len() as f64);
        if every <= 0.0 {
            return Some(None);
        }
        // A dot has no length, but the gap after it has.
        let pairs = lengths.iter().zip(lengths.iter().cycle().skip(1)).map(|(a, b)| (a + b) / 2.0);
        let small = pairs.filter(|l| *l > 0.0).fold(every / parts, f64::min);
        Some(Some(Dash { dense: parts / every, parts, small }).filter(|d| d.dense.is_finite()))
    }

    /// How many a line has, if that isn't so many that a browser draws it whole.
    fn number(&self, length: f64) -> f64 {
        // The list starts again with every line.
        (length * self.dense + self.parts).min(MAX_DASHES)
    }

    /// What has the more dashes of both, and what is between them: the list
    /// of an animation has as many parts as both go into.
    fn closer(a: Option<Dash>, b: Option<Dash>) -> Option<Dash> {
        let (Some(a), Some(b)) = (a, b) else { return a.or(b) };
        let (mut x, mut y) = (a.parts, b.parts);
        while y > 0.0 {
            (x, y) = (y, x % y);
        }
        Some(Dash { dense: a.dense.max(b.dense), parts: (a.parts / x * b.parts).min(MAX_DASHES), small: a.small.min(b.small) })
    }
}

/// An animation that adds to what is there, or to its last round.
pub(super) fn goes_on(n: &Node) -> bool {
    n.has_attribute("accumulate") || n.has_attribute("additive")
}

/// An element that changes an attribute over time.
fn moves(n: &Node) -> bool {
    n.tag_name().name().starts_with("animate") || n.tag_name().name() == "set"
}

/// A SMIL clock value in seconds; `None` for `indefinite`, `media`, or
/// anything a browser would not read as a time.
fn seconds(v: &str) -> Option<f64> {
    let v = v.trim();
    // A full or partial clock: `hh:mm:ss.frac` or `mm:ss.frac`.
    if v.contains(':') {
        let parts: Option<Vec<f64>> = v.split(':').map(number).collect();
        return match parts?.as_slice() {
            [m, s] => Some(m * 60.0 + s),
            [h, m, s] => Some(h * 3_600.0 + m * 60.0 + s),
            _ => None,
        };
    }
    for (suffix, mult) in [("ms", 0.001), ("min", 60.0), ("h", 3_600.0), ("s", 1.0)] {
        if let Some(n) = v.strip_suffix(suffix) {
            return number(n).map(|n| n * mult);
        }
    }
    number(v)
}

/// An animation whose `begin` or `end` waits on another animation's `.begin`,
/// `.end` or `.repeat(…)`: a ring of these can make a browser catch up an
/// endless clock.
fn syncbase(n: &Node) -> bool {
    ["begin", "end"].iter().filter_map(|a| n.attribute(*a)).any(|v| {
        let v = v.to_ascii_lowercase();
        v.contains(".end") || v.contains(".begin") || v.contains(".repeat")
    })
}

/// How many subpaths a path's `d` has: one for each `M`/`m`, and one more
/// each time a drawing command reopens the pen after a `Z`/`z`. A subpath's
/// end is where a round or square cap paints its disc.
fn subpaths(d: &str) -> f64 {
    let (mut n, mut closed, mut open) = (0u64, false, false);
    for &c in d.as_bytes() {
        if !c.is_ascii_alphabetic() {
            continue;
        }
        match c.to_ascii_lowercase() {
            b'm' => {
                n += 1;
                (closed, open) = (false, true);
            }
            b'z' => closed = true,
            _ if closed || !open => {
                n += 1;
                (closed, open) = (false, true);
            }
            _ => {}
        }
    }
    n as f64
}

/// The subpaths of a path whose `d` is given by CSS, `d: path("…")`, rather
/// than the attribute. The geometry inside `path(…)` is counted the same way;
/// anything that is not a `path()` value has no subpaths to weigh.
fn style_subpaths(style: &str) -> f64 {
    let Some(value) = style.split(';').filter_map(|decl| decl.split_once(':').filter(|(p, _)| p.trim().eq_ignore_ascii_case("d")).map(|(_, v)| v)).next_back() else {
        return 0.0;
    };
    let Some(inside) = value.split_once('(').map(|(_, r)| r) else {
        return 0.0;
    };
    subpaths(inside.trim().trim_matches(['\'', '"', ')', ' ']))
}

/// Whether a stylesheet or inline style gives `stroke-linecap` a value that is
/// not confidently `butt`. Every `linecap` property found is read up to the end
/// of its declaration; its value must be exactly `butt` (case and `!important`
/// aside) to be trusted. A substitution function (`attr()`, `env()`, `if()`,
/// `first-valid()`, `var()`, any `name(`) or any other keyword may be round, so
/// it is taken as possibly round. Linear: each declaration is read once.
fn maybe_round_cap(l: &str) -> bool {
    // A comment can hide the colon or the value from this read (`linecap/*;*/:…`),
    // so drop comments first, exactly as a browser does, before scanning.
    let l = strip_comments(l);
    let l = l.as_str();
    let mut from = 0;
    while let Some(at) = l[from..].find("linecap") {
        let start = from + at + "linecap".len();
        let end = l[start..].find([';', '}']).map_or(l.len(), |e| start + e);
        if let Some((_, value)) = l[start..end].split_once(':') {
            let value = value.split('!').next().unwrap_or("").trim_matches(|c: char| c.is_ascii_whitespace());
            if value != "butt" {
                return true;
            }
        }
        from = end.max(start);
    }
    false
}

/// What the declarations of a style or sheet say about a CSS `d`.
#[derive(Default)]
struct DReads {
    /// A `d` whose value holds a function other than `path()` and `var()`, or
    /// an escape: its geometry comes from outside the text.
    direct: bool,
    /// A `d` that reads a `var()`.
    var: bool,
    /// A custom property that holds `attr()`, `env()`, `if()` or `first-valid()`.
    tainted: bool,
}

impl DReads {
    fn merge(self, o: DReads) -> DReads {
        DReads { direct: self.direct || o.direct, var: self.var || o.var, tainted: self.tainted || o.tainted }
    }

    /// The geometry cannot be counted: a `d` takes a function's result, or a
    /// variable that may hold one.
    fn unknown(&self) -> bool {
        self.direct || self.var && self.tainted
    }
}

/// The names of the functions called in a value.
fn calls_in(value: &str) -> Vec<&str> {
    value
        .match_indices('(')
        .map(|(i, _)| {
            let head = &value[..i];
            &head[head.rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).map_or(0, |p| p + 1)..]
        })
        .collect()
}

/// `css` with every `/* … */` comment replaced by a space, as a browser drops
/// comments before reading declarations. An unterminated comment runs to the
/// end, as in CSS.
fn strip_comments(css: &str) -> String {
    let mut clean = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(at) = rest.find("/*") {
        clean.push_str(&rest[..at]);
        clean.push(' ');
        rest = rest[at + 2..].find("*/").map_or("", |e| &rest[at + 2 + e + 2..]);
    }
    clean.push_str(rest);
    clean
}

/// Read `css` (comments removed) declaration by declaration, once.
fn d_reads(css: &str) -> DReads {
    let mut out = DReads::default();
    let l = strip_comments(css).to_ascii_lowercase();
    for decl in l.split([';', '{', '}']) {
        let Some((prop, value)) = decl.split_once(':') else { continue };
        let prop = prop.trim_matches(|c: char| c.is_ascii_whitespace());
        if prop.starts_with("--") {
            out.tainted |= calls_in(value).iter().any(|f| matches!(*f, "attr" | "env" | "if" | "first-valid"));
        } else if prop == "d" || prop.contains('\\') {
            let calls = calls_in(value);
            out.var |= calls.contains(&"var");
            out.direct |= prop.contains('\\') || value.contains('\\') || calls.iter().any(|f| !matches!(*f, "path" | "var"));
        }
    }
    out
}

/// The most subpaths in any `path("…")` function found anywhere in `css`,
/// whatever property it is given to. A comment before the colon
/// (`d/**/:path(…)`) or a `var()` indirection (`--x:path(…)` read by
/// `d:var(--x)`) hides a CSS `d` from a read that matches the property, so the
/// geometry is looked for by its function instead, and the most any sheet or
/// style holds is taken for every path. A `clip-path` or `offset-path` that
/// uses `path()` is counted too, which only charges them as geometry when
/// round caps are possible and they hold a great many subpaths.
fn sheet_subpaths(css: &str) -> f64 {
    let l = css.to_ascii_lowercase();
    let mut best = 0.0f64;
    let mut from = 0;
    while let Some(at) = l[from..].find("path(") {
        let start = from + at + "path(".len();
        let end = l[start..].find(')').map_or(l.len(), |e| start + e);
        best = best.max(subpaths(css[start..end].trim().trim_matches(['\'', '"'])));
        // Advance past this `path(`; `from = start` rescanned the tail for every
        // `path(` when one had no `)`, which is quadratic in the sheet (SC-370).
        from = end;
    }
    best
}

/// The `stroke-width` an element sets on itself, in the drawing's own units.
/// The outer `None` means it sets none (so it inherits); `Some(None)` that it
/// sets one that is not a plain length (a variable, `calc`, `em`, `%`) and must
/// be taken as unknown; `Some(Some(w))` a plain width. Read once per element
/// and handed down the tree, not walked up anew for every path. An inline
/// `style` beats the presentation attribute, and the last of repeated
/// declarations wins, as the cascade has it; a property is matched whole, so
/// `-stroke-width` is not mistaken for it.
fn own_width(n: &Node) -> Option<Option<f64>> {
    // A width a browser accepts: a non-negative plain number, optionally in
    // `px`. A negative width is invalid CSS, which a browser drops (the element
    // then keeps the width it inherits), so it is unknown here, never its
    // absolute value; so is anything else that is not a plain length. Only
    // ASCII CSS whitespace is trimmed, and none may be left: a browser drops a
    // width with a non-ASCII space or a space between the number and its unit
    // (`1 px`), so either is unknown here, not read as the bare number.
    let plain = |v: &str| {
        let v = v.trim_matches(|c: char| c.is_ascii_whitespace());
        let num = v.strip_suffix("px").unwrap_or(v);
        if num.chars().any(char::is_whitespace) {
            return None;
        }
        number(num).filter(|w| *w >= 0.0)
    };
    if let Some(s) = n.attribute("style") {
        // A comment or an escape can hide the property from a plain read though
        // a browser resolves both, so such a style is taken as an unknown width
        // and weighed at the drawing's widest line, which `widest_line` already
        // over-approximates for exactly these (any `\` makes it unbounded).
        if s.contains("/*") || s.contains('\\') {
            return Some(None);
        }
        // An unquoted `url(...)` is the one CSS token that does not nest (it
        // ends at its first `)`), and modelling it by hand has desynced from
        // browsers again and again (SC-364, SC-365). Any style with `url(` is
        // therefore deliberately over-approximated as an unknown width, however
        // it is spelled, rather than tokenized.
        if s.to_ascii_lowercase().contains("url(") {
            return Some(None);
        }
        // A style whose strings or brackets do not close cannot be split the
        // way a browser would, so its width is unknown too.
        let Some(decls) = declarations(s) else { return Some(None) };
        // The property name is trimmed of ASCII CSS whitespace only: a
        // non-ASCII space is part of the identifier in CSS, so `\u{a0}stroke-width`
        // is a different (dropped) property, not a later stroke-width that would
        // win the cascade over an earlier real one.
        let mut widths = decls.into_iter().filter(|(p, _)| p.trim_matches(|c: char| c.is_ascii_whitespace()).eq_ignore_ascii_case("stroke-width")).map(|(_, v)| v);
        let last = widths.next_back();
        // An `!important` stroke-width wins the cascade whatever its order, which
        // a plain last-declaration read would miss, so a style with one is taken
        // as an unknown width and weighed at the drawing's widest line.
        if last.is_some_and(|v| v.contains('!')) || widths.any(|v| v.contains('!')) {
            return Some(None);
        }
        if let Some(v) = last {
            return Some(plain(v));
        }
    }
    n.attribute("stroke-width").map(plain)
}

/// The `property:value` declarations of an inline style, split as a browser
/// splits them: a `;` or `:` inside a string or inside `()`, `[]` or `{}` is
/// part of a value, not a separator (`--x:"a;stroke-width:1"` is one
/// declaration). A style holding `url(` never gets here (see `own_width`), as
/// an unquoted url-token ends at its first `)` and does not nest. `None` when
/// a string or bracket is left open or closed without being opened, or a
/// string runs over a line end, since a browser then recovers in ways this
/// read does not follow.
fn declarations(style: &str) -> Option<Vec<(&str, &str)>> {
    let b = style.as_bytes();
    let (mut out, mut from, mut i) = (Vec::new(), 0usize, 0usize);
    let (mut quote, mut open) = (None::<u8>, Vec::<u8>::new());
    while i < b.len() {
        let c = b[i];
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), b'\n' | b'\r' | 0x0c) => return None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(c),
            (None, b'(') => open.push(b')'),
            (None, b'[') => open.push(b']'),
            (None, b'{') => open.push(b'}'),
            (None, b')' | b']' | b'}') => {
                if open.pop() != Some(c) {
                    return None;
                }
            }
            (None, b';') if open.is_empty() => {
                out.push(&style[from..i]);
                from = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if quote.is_some() || !open.is_empty() {
        return None;
    }
    out.push(&style[from..]);
    Some(out.into_iter().filter_map(|d| d.split_once(':')).collect())
}

/// An animation that runs its course again and again.
fn repeats(n: &Node) -> bool {
    n.has_attribute("repeatDur")
        || n.attribute("repeatCount").is_some_and(|c| c.trim().eq_ignore_ascii_case("indefinite") || c.trim().parse::<f64>().is_ok_and(|n| n > 1.0))
}

/// A round this short, repeated or started by another animation, freezes a
/// browser: it makes as many intervals as the page is old over the round, for
/// every animation in the ring. Longer rounds (a tenth of this is still 1 ms)
/// stay slow but bounded, so real step-by-step sequences are left alone.
const FLEETING: f64 = 0.01;

/// Whether an animation with so short a round that it would freeze a browser
/// is among `nodes`.
fn frozen(nodes: &[Node]) -> bool {
    nodes.iter().filter(|n| moves(n)).any(|n| {
        let round = n.attribute("dur").and_then(seconds).or_else(|| n.attribute("repeatDur").and_then(seconds));
        round.is_some_and(|d| d < FLEETING && (repeats(n) || syncbase(n)))
    })
}

/// Whether `s` carries the text `data:`, reading past tabs and returns as a
/// browser does and ignoring case, without allocating — the gate before the
/// costlier read, since almost no value holds one. The media type is not
/// required to say `image`: a browser draws a picture from the bytes of a
/// `data:` URL whatever type it claims, so the bytes, not the type, decide.
fn carries_data(s: &str) -> bool {
    const NEEDLE: &[u8] = b"data:";
    let mut k = 0;
    for &b in s.as_bytes() {
        if matches!(b, b'\t' | b'\n' | b'\r') {
            continue;
        }
        if b.eq_ignore_ascii_case(&NEEDLE[k]) {
            k += 1;
            if k == NEEDLE.len() {
                return true;
            }
        } else {
            k = usize::from(b.eq_ignore_ascii_case(&NEEDLE[0]));
        }
    }
    false
}

/// The pixels the `data:` raster pictures in one attribute value or stylesheet
/// decode to. In CSS (`css`) a URL ends at the first `)`, `"` or `'`; in an
/// attribute the whole value is the URL and runs to its end. Tabs and returns
/// are dropped first, as a browser drops them from a URL.
fn scan_images(text: &str, css: bool) -> f64 {
    if !carries_data(text) {
        return 0.0;
    }
    let cleaned: String = text.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
    let lower = cleaned.to_ascii_lowercase();
    let (mut px, mut from) = (0.0, 0);
    while let Some(at) = lower[from..].find("data:").map(|i| i + from) {
        let end = if css { cleaned[at..].find([')', '"', '\'']).map_or(cleaned.len(), |e| at + e) } else { cleaned.len() };
        px += image_pixels(&cleaned[at..end]).unwrap_or(0.0);
        from = end.max(at + 1);
    }
    px
}

/// The pixels a `data:` raster picture decodes to, read from its header. A
/// small file can claim an enormous size in a form that unpacks, so the size
/// is read, not the file's length. `None` for anything that is not a `data:`
/// picture a browser unpacks (PNG, GIF, JPEG, WebP, BMP, AVIF), or a header too
/// broken to read — a browser then draws nothing. `href` has already had its
/// tabs and returns stripped, as a browser strips them from a URL.
fn image_pixels(href: &str) -> Option<f64> {
    if !href.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("data:")) {
        return None;
    }
    let comma = href.find(',')?;
    let base64 = href[..comma].to_ascii_lowercase().contains(";base64");
    let payload = &href[comma + 1..];
    // A browser reads the body of the URL from its percent escapes first, then
    // from base64. A JPEG's or AVIF's size can sit behind a large block of
    // other data, so read on.
    let head = if base64 { from_base64(payload, 131_072) } else { from_percent(payload, 131_072) };
    let be32 = |i: usize| (0..4).try_fold(0u64, |n, k| head.get(i + k).map(|b| n << 8 | *b as u64));
    let le32 = |i: usize| (0..4).try_fold(0u64, |n, k| head.get(i + k).map(|b| n | (*b as u64) << (8 * k as u64)));
    let le16 = |i: usize| head.get(i).zip(head.get(i + 1)).map(|(a, b)| *a as u64 | (*b as u64) << 8);
    let at = |o: usize, sig: &[u8]| head.len() >= o + sig.len() && &head[o..o + sig.len()] == sig;
    let pixels = |w: Option<u64>, h: Option<u64>| w.zip(h).map(|(w, h)| w as f64 * h as f64);
    if at(0, b"\x89PNG\r\n\x1a\n") && at(12, b"IHDR") {
        return pixels(be32(16), be32(20));
    }
    if at(0, b"GIF87a") || at(0, b"GIF89a") {
        return pixels(le16(6), le16(8));
    }
    if at(0, b"RIFF") && at(8, b"WEBP") {
        return webp_pixels(&head);
    }
    if at(0, b"BM") {
        // Height is signed: negative means the rows run top-down, same size.
        let abs32 = |v: Option<u64>| v.map(|n| if n >= 0x8000_0000 { 0x1_0000_0000 - n } else { n });
        return pixels(abs32(le32(18)), abs32(le32(22)));
    }
    if at(0, b"\xff\xd8") {
        return Some(jpeg_pixels(&head));
    }
    // AVIF and other ISO base media: the size is in an `ispe` box.
    if at(4, b"ftyp") {
        let p = head.windows(4).position(|w| w == b"ispe")?;
        return pixels(be32(p + 8), be32(p + 12));
    }
    None
}

/// The pixels a JPEG decodes to, from its first start-of-frame; a size read
/// too far to reach is taken as a bomb.
fn jpeg_pixels(b: &[u8]) -> f64 {
    let mut i = 2;
    while i + 9 < b.len() {
        if b[i] != 0xff {
            i += 1;
            continue;
        }
        let marker = b[i + 1];
        // Fill bytes and markers that carry no length of their own.
        if marker == 0xff || matches!(marker, 0x00 | 0x01 | 0xd0..=0xd9) {
            i += 2;
            continue;
        }
        // A start-of-frame carries the size; it is not one of these three.
        if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            let h = (b[i + 5] as f64) * 256.0 + b[i + 6] as f64;
            let w = (b[i + 7] as f64) * 256.0 + b[i + 8] as f64;
            return w * h;
        }
        let len = (b[i + 2] as usize) << 8 | b[i + 3] as usize;
        if len < 2 {
            break;
        }
        i += 2 + len;
    }
    2e8
}

/// The pixels a WebP decodes to, by its chunk's kind. `None` when it can't be
/// read.
fn webp_pixels(b: &[u8]) -> Option<f64> {
    match b.get(12..16)? {
        b"VP8X" => {
            // Canvas width and height, each a 24-bit little-endian less one.
            let n = |i: usize| b.get(i).zip(b.get(i + 1)).zip(b.get(i + 2)).map(|((a, b), c)| *a as u64 | (*b as u64) << 8 | (*c as u64) << 16);
            Some((n(24)? + 1) as f64 * (n(27)? + 1) as f64)
        }
        b"VP8L" => {
            let bits = b.get(21).zip(b.get(22)).zip(b.get(23)).zip(b.get(24)).map(|(((a, b), c), d)| *a as u64 | (*b as u64) << 8 | (*c as u64) << 16 | (*d as u64) << 24)?;
            Some(((bits & 0x3fff) + 1) as f64 * ((bits >> 14 & 0x3fff) + 1) as f64)
        }
        b"VP8 " => {
            let le = |i: usize| b.get(i).zip(b.get(i + 1)).map(|(a, b)| *a as u64 | (*b as u64) << 8);
            Some((le(26)? & 0x3fff) as f64 * (le(28)? & 0x3fff) as f64)
        }
        _ => None,
    }
}

/// The bytes a base64 (or base64url) text stands for, up to `bytes` of them.
/// A `%XX` escape is read to its character first, as a browser reads a URL.
fn from_base64(s: &str, bytes: usize) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    let b = s.as_bytes();
    let hex = |c: u8| char::from(c).to_digit(16);
    let (mut out, mut acc, mut nbits, mut i) = (Vec::new(), 0u32, 0u32, 0);
    while i < b.len() {
        let c = match (b[i], b.get(i + 1).copied().and_then(hex), b.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(h), Some(l)) => {
                i += 3;
                (h * 16 + l) as u8
            }
            (c, ..) => {
                i += 1;
                c
            }
        };
        let Some(v) = val(c) else {
            if c == b'=' {
                break;
            }
            continue;
        };
        acc = acc << 6 | v as u32;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push((acc >> nbits) as u8);
            if out.len() >= bytes {
                break;
            }
        }
    }
    out
}

/// The bytes a percent-encoded text stands for, up to `bytes` of them.
fn from_percent(s: &str, bytes: usize) -> Vec<u8> {
    let b = s.as_bytes();
    let hex = |c: u8| char::from(c).to_digit(16);
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() && out.len() < bytes {
        match (b[i], b.get(i + 1).copied().and_then(hex), b.get(i + 2).copied().and_then(hex)) {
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
    out
}

/// `aimed`: an animation elsewhere may change what is written here.
fn filter_steps(filter: Node, aimed: bool) -> Vec<Step> {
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
    // The primitives are the filter's own children. Reading descendants would
    // count those of a nested `<filter>` once for each filter it sits inside,
    // which a deep nest multiplies without bound; each filter is read once.
    filter
        .children()
        .filter(Node::is_element)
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
    if value.contains(['\\', ODD]) {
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
        // Only names of the drawing's own parts are read.
        if !inside.trim_start().starts_with('#') {
            from = i;
            continue;
        }
        let len = inside.find(end).unwrap_or(inside.len());
        if let Some(id) = inside[..len].trim().strip_prefix('#') {
            out.push(unescaped(id)?);
            // Nothing in a name is an address of its own.
            from = value.len() - inside.len() + len;
        }
    }
    Some(out)
}

/// A shadow that has no blur: two lengths, or a third of nothing.
fn sharp(shadow: &str) -> bool {
    let bare = pieces(shadow.trim(), b" \t\n\r").into_iter().map(|p| p.0).filter(|p| !p.is_empty());
    let lengths: Vec<&str> = bare.filter(|p| p.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))).collect();
    !["var(", "calc(", "env(", "min(", "max(", "clamp("].iter().any(|f| shadow.contains(f)) && (lengths.len() == 2 || lengths.len() > 2 && matches!(lengths[2], "0" | "0px"))
}

/// Most parts of a list in a CSS variable.
const VARIED: usize = 12;

/// How a property refers to `id`; without one it is a gradient of its own.
fn how(property: &str, id: &str) -> By {
    match by(property) {
        By::Once if id.is_empty() => By::Shadow,
        // A clip, offset or shape given as a basic shape, not a `url(#…)`.
        By::Once if is_clip(property) && id.contains('(') => By::Clip,
        // A variable holding a basic shape, used in a clip from anywhere.
        By::Corner if property.starts_with("--") && (id.contains("polygon(") || id.contains("path(") || id.contains("shape(")) => By::Clip,
        how => how,
    }
}

/// A property whose value may be a basic shape (`polygon(…)`, `path(…)`) given
/// to each element it reaches, not only a `url(#…)`.
fn is_clip(property: &str) -> bool {
    matches!(property, "clip-path" | "-webkit-clip-path" | "offset-path" | "shape-outside")
}

/// Stands for a character that an escape keeps from having its meaning.
const ODD: char = '\u{1}';

/// A style with its `\\` escapes read as a browser reads them. `None` when
/// there are brackets too: what is in those could then be read in two ways.
fn spelt_out(css: &str) -> Option<Cow<'_, str>> {
    if !css.contains('\\') {
        return Some(Cow::Borrowed(css));
    }
    if css.contains('(') {
        return None;
    }
    let mut out = String::with_capacity(css.len());
    let mut rest = css.chars().peekable();
    while let Some(c) = rest.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let (mut code, mut digits) = (0, 0);
        while let Some(d) = rest.peek().and_then(|c| c.to_digit(16)).filter(|_| digits < 6) {
            code = code * 16 + d;
            digits += 1;
            rest.next();
        }
        let c = if digits == 0 {
            match rest.next() {
                // A string that goes on in the next line.
                Some('\n') => continue,
                c => c,
            }
        } else {
            rest.next_if(|c| c.is_whitespace());
            char::from_u32(code)
        };
        out.push(c.filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_')).unwrap_or(ODD));
    }
    Some(Cow::Owned(out))
}

/// What a property does to the size of things.
enum Look {
    /// Gives a shape another size or outline.
    Size,
    /// Makes it at most this much larger; `None` when that can't be told.
    Grows(Option<f64>),
    /// Gives it a line around it.
    Stroke,
    /// Has the steps of an animation do any of these.
    Animated,
}

fn look(property: &str, value: &str) -> Look {
    let value = value.trim().trim_end_matches("!important").trim();
    match property {
        "transform" | "-webkit-transform" => Look::Grows(if value == "none" { Some(1.0) } else { growth(value) }),
        "scale" => Look::Grows(if value == "none" { Some(1.0) } else { growth(&format!("scale({value})")) }),
        "zoom" => Look::Grows(None),
        "stroke" => Look::Stroke,
        p if SIZES.contains(&p) => Look::Size,
        _ => Look::Animated,
    }
}

/// What a list of declarations does: gives another size, makes larger by at
/// most this much, takes the place of a `transform`, has a line, and animates.
struct Does {
    size: bool,
    by: Option<f64>,
    turns: bool,
    strokes: bool,
    animates: bool,
}

/// `past` is how far animations overshoot.
fn summed(given: &[(String, String)], past: Option<f64>, looks: &mut Looks) -> Does {
    let mut does = Does { size: false, by: Some(1.0), turns: false, strokes: false, animates: false };
    for (property, value) in given {
        match look(property, value) {
            Look::Size => {
                does.size = true;
                looks.give(property, if past == Some(1.0) { value.trim().trim_end_matches("!important") } else { "?" });
            }
            Look::Grows(more) => {
                does.turns = true;
                does.by = does.by.zip(more).zip(past).map(|((a, b), past): ((f64, f64), f64)| a * b.max(1.0) * past);
            }
            Look::Stroke => does.strokes |= !matches!(value.trim().trim_end_matches("!important").trim(), "none" | "transparent"),
            Look::Animated => does.animates = true,
        }
    }
    does
}

/// How much further than its steps an animation of this style goes: some
/// spring back. `None` when that can't be told.
fn overshoot(css: &str) -> Option<f64> {
    let css = css.to_ascii_lowercase();
    if css.contains("linear(") && css.replace("-linear(", "").contains("linear(") || css.contains("composition") || css.contains("composite:") {
        return None;
    }
    css.split("cubic-bezier(").skip(1).try_fold(1.0, |most: f64, v| {
        let given = v.split(')').next()?;
        let numbers: Option<Vec<f64>> = given.split(',').map(|n| n.trim().parse().ok()).collect();
        let far = numbers?.into_iter().fold(0.0, |m: f64, n| m.max(n.abs()));
        // Below its start by as much as past its end.
        Some(if far > 1.0 { most.max(2.0 * far + 1.0) } else { most })
    })
}

/// The properties in a list of declarations that [`look`] is for.
fn settings(css: &str) -> Option<Vec<(String, String)>> {
    let lower = css.to_ascii_lowercase();
    // Most styles only give colours.
    if !["transform", "scale", "zoom", "animation"].iter().any(|w| lower.contains(w)) && !lower.split([';', '{']).any(|d| d.split_once(':').is_some_and(|(p, _)| p.contains("/*") || p.trim() == "stroke" || SIZES.contains(&p.trim()))) {
        return Some(Vec::new());
    }
    let lower = without_comments(&lower)?;
    Some(pieces(&lower, b";").into_iter().filter_map(|(d, _)| setting(d)).collect())
}

fn setting(declaration: &str) -> Option<(String, String)> {
    let (p, v) = declaration.split_once(':')?;
    let p = p.trim().to_ascii_lowercase();
    let is = matches!(p.as_str(), "transform" | "-webkit-transform" | "scale" | "zoom" | "stroke" | "animation" | "animation-name" | "-webkit-animation" | "-webkit-animation-name") || SIZES.contains(&p.as_str());
    is.then(|| (p, v.to_owned()))
}

/// Whether what this opens is, or is in, the steps of an animation.
fn steps(opens: &str, inside: bool) -> bool {
    let name = opens.trim().to_ascii_lowercase();
    inside || name.starts_with('@') && name.split(char::is_whitespace).next().is_some_and(|n| n.ends_with("keyframes"))
}

/// The same for a style sheet, by rule: its selectors, and whether it is a
/// step of an animation.
#[allow(clippy::type_complexity)]
fn sizes(sheet: &str) -> Option<Vec<(String, bool, Vec<(String, String)>)>> {
    let sheet = without_comments(sheet)?;
    let mut out: Vec<(String, bool, Vec<(String, String)>)> = Vec::new();
    let mut open: Vec<(&str, bool, Option<usize>)> = Vec::new();
    for (piece, end) in pieces(&sheet, b"{};") {
        if end == b'{' {
            open.push((piece.trim(), steps(piece, open.last().is_some_and(|o| o.1)), None));
            continue;
        }
        if let Some(given) = setting(piece) {
            let rule = open.last().copied().unwrap_or(("@", false, None));
            let at = rule.2.unwrap_or_else(|| {
                out.push((rule.0.to_owned(), rule.1, Vec::new()));
                out.len() - 1
            });
            if let Some(o) = open.last_mut() {
                o.2 = Some(at);
            }
            out[at].2.push(given);
        }
        if end == b'}' {
            open.pop();
        }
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
    // A basic-shape clip carries its points; a `url(#…)` one is a reference.
    // A variable may hold the shape and be used in a clip from anywhere.
    if is_clip(property) || property.starts_with("--") {
        let lower = value.to_ascii_lowercase();
        if lower.contains("polygon(") || lower.contains("path(") || lower.contains("shape(") {
            ids.push(value.to_owned());
        }
    }
    // One for each shadow or gradient in the list.
    let lower = value.to_ascii_lowercase();
    let gradients = lower.matches("gradient(").count();
    let parts = || pieces(value, b",").len();
    if property.starts_with("--") {
        // Used in a list, or in one another, a variable makes it longer.
        if gradients > 0 || lower.matches("var(").count() > 1 || parts() > VARIED {
            return None;
        }
    } else if gradients > 0 {
        ids.extend(std::iter::repeat_n(String::new(), gradients));
    } else if matches!(by(property), By::Shadow | By::TextShadow) && lower.trim() != "none" {
        // One without a blur is little more than the letters again.
        let all = pieces(&lower, b",");
        let sharp = all.iter().filter(|(one, _)| sharp(one)).count();
        let n = all.len() - sharp + sharp.div_ceil(6) + lower.matches("var(").count() * VARIED;
        if n > MAX_NODES as usize {
            return None;
        }
        ids.extend(std::iter::repeat_n(String::new(), n));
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

/// What a style that shows something, or is slow to draw, has in it.
const WORDS: [&str; 12] = ["url", "filter", "opacity", "mix-blend", "mask", "dasharray", "shadow", "gradient(", "--", "clip-path", "offset-path", "shape-outside"];

/// Could this style show anything, or hide that it does?
fn plain(css: &str) -> bool {
    let lower = css.to_ascii_lowercase();
    !WORDS.iter().any(|w| lower.contains(w))
}

/// The property and id of each reference in a list of declarations.
fn declared(css: &str) -> Option<Vec<(String, String)>> {
    if plain(css) {
        return Some(Vec::new());
    }
    let css = without_comments(css)?;
    let mut out = Vec::new();
    for (d, _) in pieces(&css, b";") {
        let (property, value) = d.split_once(':').unwrap_or(("", d));
        let property = property.trim().to_ascii_lowercase();
        out.extend(shown(&property, value)?.into_iter().map(|id| (property.clone(), id)));
        if out.len() > MAX_NODES as usize {
            return None;
        }
    }
    Some(out)
}

/// The references in a style sheet by rule: its selectors, whether it is a
/// step of an animation, and the property and id of each.
#[allow(clippy::type_complexity)]
fn rules(sheet: &str) -> Option<Vec<(String, bool, Vec<(String, String)>)>> {
    if plain(sheet) {
        return Some(Vec::new());
    }
    let sheet = without_comments(sheet)?;
    let mut out: Vec<(String, bool, Vec<(String, String)>)> = Vec::new();
    let mut open: Vec<(&str, bool, Option<usize>)> = Vec::new();
    let mut total = 0;
    for (piece, end) in pieces(&sheet, b"{};") {
        if end == b'{' {
            open.push((piece.trim(), steps(piece, open.last().is_some_and(|o| o.1)), None));
            continue;
        }
        let given = declared(piece)?;
        if !given.is_empty() {
            total += given.len();
            if total > MAX_NODES as usize {
                return None;
            }
            let rule = open.last().copied().unwrap_or(("@", false, None));
            let at = rule.2.unwrap_or_else(|| {
                out.push((rule.0.to_owned(), rule.1, Vec::new()));
                out.len() - 1
            });
            if let Some(o) = open.last_mut() {
                o.2 = Some(at);
            }
            out[at].2.extend(given);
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
        assert!(weight(&plain(1)) < 4_000);
        assert!(weight(&plain(5)) > crate::limits::MAX_SLIDE_WEIGHT);
        assert_eq!(weight(&format!("{SVG}<g id='a'><use href='#a'/></g></svg>")), u64::MAX, "a loop");
        assert_eq!(weight("<svg><rect/><path d=\"M0 0\"/></svg>"), 0);
        assert_eq!(weight(&format!("{SVG}<rect fill=\"#ff0000\"/></svg>")), 240, "a shape without a size");
    }

    #[test]
    fn shapes_on_top_of_each_other_are_weighed_by_what_they_cover() {
        let many = |n: usize, shape: &str| weight(&format!("<svg viewBox='0 0 1000 1000'>{}</svg>", shape.repeat(n)));
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        assert!(many(100_000, "<rect width='1000' height='1000'/>") > limit);
        assert!(many(200_000, "<path d='M0 0H700V700H0'/>") > limit, "half of it, twice as often");
        assert!(many(100_000, "<g transform='skewX(9)'><circle r='9'/></g>") > limit, "a size that can't be told");
        // A detailed map, and any drawing of a few thousand shapes.
        assert!(many(150_000, "<path d='M5 5L40 60 80 20Z'/>") < limit / 6);
        assert!(many(5_000, "<rect width='1000' height='1000'/>") < limit / 3);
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
        assert!(of(&ring("stroke-dasharray='none'", 1_000)) < limit / 10);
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
    fn what_cannot_be_measured_counts_as_the_most_it_could_be() {
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        let of = |body: &str| weight(&format!("<svg viewBox='0 0 1280 800'>{body}</svg>"));
        let wide = |n: usize| format!("M0 0{}", "c400-900 800 900 1200 0s-900 700-1200 0".repeat(n));
        let stops = |id: &str, n: usize| format!("<linearGradient id='{id}'>{}</linearGradient>", "<stop/>".repeat(n));
        let rects = "<rect width='1200' height='700'/>".repeat(3_000);
        let ring = "<circle cx='.64' cy='.4' r='.39' vector-effect='non-scaling-stroke' stroke-dasharray='.01 .01'/>";
        let shadows = vec!["0 0 90px red"; 200].join(",");
        let tiny = format!("<path d='M0 0{}'/>", "h1h-1".repeat(1_000)).repeat(200);
        for (what, body) in [
            ("a gradient given to a group", format!("{}<g fill='url(#g)'>{rects}</g>", stops("g", 5_000))),
            ("large shapes with a gradient", format!("{}<g fill='url(#g)'>{}</g>", stops("g", 2), rects.repeat(3))),
            ("a gradient with another's colours", format!("{}<linearGradient id='h' href='#g'/><g stroke='url(#h)'>{rects}</g>", stops("g", 5_000))),
            ("a gradient from a style sheet", format!("{}<style>*{{fill:url(#g)}}</style>{rects}", stops("g", 5_000))),
            ("a long line shown again", format!("<path id='p' d='{}'/>{}", wide(1_000), "<use href='#p'/>".repeat(1_000))),
            ("a line shown again larger", format!("<path id='p' d='M0 0{}'/>{}", "h1h-1".repeat(1_000), "<use href='#p' transform='scale(1200)'/>".repeat(1_000))),
            ("an outline with a mistake", format!("<path d='{} X'/>", wide(20_000))),
            ("an outline an animation gives", format!("<path d='M0 0h1'><set attributeName='d' to='{}'/></path>", wide(20_000))),
            ("outlines a style sheet gives", format!("<style>path{{d:path(\"{}\")}}</style>{}", wide(1_000), "<path/>".repeat(1_000))),
            ("dashes measured on screen", format!("<g transform='scale(1000)'>{}</g>", ring.repeat(200))),
            ("a dashed shape of another size", format!("<style>rect{{width:9999999px}}</style>{}", "<rect stroke-dasharray='.01'/>".repeat(50))),
            ("dashes spelt otherwise", format!("<style>circle{{stroke-d\\61sharray:.01}}</style>{}", "<circle r='390'/>".repeat(50))),
            ("dashes given to a class spelt otherwise", format!("<style>.\\64 ash{{stroke-dasharray:.01}}</style>{}", "<circle class='dash' r='390'/>".repeat(50))),
            ("dashes with a decoy", "<circle r='390' style='stroke-\\64 asharray:.01;\\dasharray:0'/>".repeat(50)),
            ("an outline in a variable", format!("<style>path{{d:path(var(--s))}}</style><g style='--s:\"{}\"'><path/></g>", wide(20_000))),
            ("a shape an animation makes larger", format!("<style>@keyframes k{{to{{transform:scale(1200)}}}}.k{{animation:k 1s}}</style>{}", format!("<path class='k' d='M0 0{}'/>", "h1h-1".repeat(1_000)).repeat(200))),
            ("a symbol shown larger", format!("<symbol id='s' viewBox='0 0 1 1'><path d='M0 0{}'/></symbol>{}", "h1h-1".repeat(1_000), "<use href='#s'/>".repeat(200))),
            ("a transform undone by another rule", format!("<style>:not(.x){{transform:scale(.001)}}:not(.y){{transform:scale(1000)}}</style>{tiny}")),
            ("many transforms", format!("<style>{}</style><g>{tiny}</g>", "g{transform:scale(1000)}".repeat(5))),
            ("a step of an animation to anywhere", format!("<style>@keyframes k{{to{{transform:scale(1e15)}}}}path{{animation:k}}</style>{tiny}")),
            ("a step between", format!("<style>@keyframes k{{12.5%{{stroke-dasharray:.01 .01}}}}circle{{animation:k}}</style>{}", "<circle r='390'/>".repeat(100))),
            ("an animation that adds up", format!("<g><animateTransform type='scale' by='1' accumulate='sum' repeatCount='2000'/>{tiny}</g>")),
            ("an animation that overshoots", format!("<style>@keyframes k{{to{{transform:scale(2)}}}}path{{animation:k 1s cubic-bezier(.5,500,.5,500)}}</style>{tiny}")),
            ("a nested drawing shown larger", format!("<defs><svg id='n' viewBox='0 0 1 1' width='1' height='1'>{tiny}</svg></defs><use href='#n' width='1280' height='800'/>")),
            ("a transform a rule takes the place of", format!("<style>circle{{transform:scale(1000)}}</style>{}", ring.replace("/>", " transform='scale(.001)'/>").repeat(100))),
            ("a transform undone", format!("<style>circle{{transform:none}}</style>{}", "<circle cx='640' cy='400' r='390' transform='scale(.001)' vector-effect='non-scaling-stroke' stroke-dasharray='.01'/>".repeat(100))),
            ("a transform an animation takes the place of", ring.replace("/>", " transform='scale(.001)'><animateTransform type='scale' from='1000' to='1001'/></circle>").repeat(100)),
            ("a transform of a symbol", format!("<symbol id='s' viewBox='0 0 1 1' transform='scale(.001)'>{ring}</symbol>{}", "<use href='#s' width='1280' height='800'/>".repeat(100))),
            ("a transform a browser ignores", format!("<g transform='translate(1px) scale(.001)'>{}</g>", "<circle cx='640' cy='400' r='390' vector-effect='non-scaling-stroke' stroke-dasharray='.01'/>".repeat(100))),
            ("a length a browser ignores", "<circle r='390' pathLength='1.' stroke-dasharray='.01'/>".repeat(50)),
            ("dashes of a part of a text", "<text font-size='600'>W<tspan stroke-dasharray='.01'>WWW</tspan></text>".repeat(100)),
            ("dashes of a class in a text", format!("<style>.d{{stroke-dasharray:.01}}</style>{}", "<text font-size='600'><textPath class='d'>WWW</textPath></text>".repeat(100))),
            ("dashes of large letters", format!("<style>@font-face{{size-adjust:9999%}}</style>{}", "<text stroke-dasharray='.1'>W</text>".repeat(100))),
            ("dashes in shares of a small drawing", format!("<symbol viewBox='0 0 1 1'/>{}", "<circle r='390' stroke-dasharray='.1%'/>".repeat(200))),
            ("dashes much shorter than a pixel", "<circle r='.39' stroke-width='3' stroke-dasharray='.0001'/>".repeat(30)),
            ("dashes of a wide line", "<path d='M0 0L1280 800' stroke-width='1280' stroke-dasharray='.1'/>".repeat(20)),
            ("dashes given before a long gap", format!("<g stroke-width='30' stroke-dasharray='{} 99999'>{}</g>", ".01 ".repeat(1_001), "<circle r='390'/>".repeat(2_000))),
            ("dashes shown much larger", format!("<circle id='c' r='1' vector-effect='non-scaling-stroke' stroke-dasharray='10 10'/>{}", "<use href='#c' transform='scale(100000)'/>".repeat(500))),
            ("letters with a very wide line", "<text font-size='60' stroke='red' stroke-width='3000'>WWW</text>".repeat(10)),
            ("letters with a wide line made smaller", format!("<g stroke='red' stroke-width='150000' transform='scale(.01)'>{}</g>", "<text font-size='60000'>WWW</text>".repeat(10))),
            ("letters of a page with a wide line", format!("<style>p{{-webkit-text-stroke:3000px red}}</style><foreignObject>{}</foreignObject>", "<p xmlns='http://www.w3.org/1999/xhtml'>WWW</p>".repeat(10))),
            ("letters a style gives a wide line", format!("<style>g{{stroke:red;stroke-width:50em}}</style><g>{}</g>", "<text font-size='60'>WWW</text>".repeat(10))),
            ("many things that move", format!("<style>@keyframes k{{to{{stroke-width:2}}}}path{{animation:k 8s}}</style>{}", "<path d='M1 1h9'/>".repeat(70_000))),
            ("many animations", "<path d='M1 1h9'><animate attributeName='stroke-width' to='2'/></path>".repeat(70_000)),
            ("shadows of texts", format!("<style>text{{text-shadow:{shadows}}}</style>{}", "<text>W</text>".repeat(200))),
            ("shadows passed on", format!("<g style='text-shadow:{shadows}'>{}</g>", "<text>W</text>".repeat(200))),
            ("gradients in a style", format!("<style>div{{background:{}}}</style><foreignObject>{}</foreignObject>", vec!["linear-gradient(red,blue)"; 200].join(","), "<div/>".repeat(200))),
        ] {
            assert!(of(&body) > limit, "{what}: {}", of(&body));
        }
        assert!(weight(&format!("<svg><path d='{}'/></svg>", wide(20_000))) > limit, "a drawing without a size");
        assert!(weight(&format!("<svg viewBox='0 0 1280 .001' preserveAspectRatio='none'><path d='M0 0{}'/></svg>", "v.001v-.001".repeat(60_000))) > limit, "stretched");
        // What people draw.
        let spin = "<style>.s{animation:s 1s infinite;transform-origin:50% 50%}@keyframes s{to{transform:rotate(360deg)}}</style>";
        let circle = "<circle class='s' cx='25' cy='25' r='20' fill='none' stroke='red' stroke-dasharray='90 150'/>";
        for (what, body) in [
            ("a spinner", format!("{spin}{}", circle.repeat(5))),
            ("an icon that morphs", format!("<path d='M0 0h9'><animate attributeName='d' values='M0 0{0};M9 9{0}'/></path>", "l9 9".repeat(50))),
            ("icons from one sheet", format!("<symbol id='i' viewBox='0 0 24 24'><path d='M0 0{}'/></symbol>{}", "l9 9".repeat(20), "<use href='#i' width='99'/>".repeat(200))),
            ("cards with a shadow", "<foreignObject width='9' height='9'><div style='box-shadow:0 1px 2px rgba(0,0,0,.3);background:linear-gradient(red,blue)'/></foreignObject>".repeat(20)),
            ("a chart's dashed guides", "<line x1='0' x2='100%' y1='9' y2='9' stroke-dasharray='4 2' vector-effect='non-scaling-stroke'/>".repeat(20)),
            ("a diagram with pages inside", format!("<style>div{{width:99px;height:9px}}</style>{}", "<path d='M9 9H900V700' stroke-dasharray='3 3'/><foreignObject width='99' height='9'><div style='width:90px'>Step</div></foreignObject>".repeat(60))),
            ("a drawing that fills its place", format!("<style>svg{{width:100%;height:auto}}</style>{}", "<path d='M9 9H900' stroke-dasharray='3 3'/>".repeat(200))),
            ("a map to point at", format!("<style>.p:hover{{transform:scale(1.05)}}</style>{}<g><animateTransform type='rotate' values='0;360'/></g>", format!("<path class='p' d='M9 9{}'/>", "l1 2".repeat(30)).repeat(3_200))),
            ("an icon sheet", (0..1_500).map(|i| format!("<symbol id='i{i}' viewBox='0 0 24 24'><path d='M0 0{}'/></symbol>", "l1 1l-1-1".repeat(37))).collect::<String>()),
            ("an icon that springs", format!("<style>@keyframes k{{0%{{transform:scale(.5) translate3d(0,0,0)}}62.5%{{transform:scale(1.2)}}}}.i{{animation:k 1s cubic-bezier(.34,1.56,.64,1)}}</style>{}", "<path class='i' d='M0 0l9 9 9 9 9-9'/>".repeat(200))),
            ("labels with a halo", format!("<style>text{{text-shadow:0 1px 0 #fff,1px 0 0 #fff,0 -1px 0 #fff,-1px 0 0 #fff}}</style>{}", "<text>Name</text>".repeat(100))),
            ("a spinner sized by its style", format!("{spin}<style>circle{{r:20px;stroke-width:4px;stroke-dasharray:90 150}}</style>{}", "<circle class='s' cx='25' cy='25'/>".repeat(5))),
            ("a dotted route", "<path d='M0 0l90 40 60 70 80-20' stroke-width='4' stroke-linecap='round' stroke-dasharray='0 8'/>".repeat(500)),
            ("a part of a chart", "<circle r='90' pathLength='100' stroke-width='60' stroke-dasharray='25 75'/>".repeat(500)),
            ("an outlined title", "<text font-size='40' stroke-dasharray='4 2'>Welcome to the course</text>".repeat(5)),
            ("labels with an outline", format!("<style>text{{stroke:#fff;stroke-width:.3em;font-size:.8em;paint-order:stroke}}</style>{}", "<text>A place</text>".repeat(500))),
            ("outlined letters of a page", format!("<foreignObject>{}</foreignObject>", "<p xmlns='http://www.w3.org/1999/xhtml' style='-webkit-text-stroke:1px #000'>A title</p>".repeat(50))),
            ("texts beside a wide line", format!("<path stroke='red' stroke-width='900' d='M0 0h9'/>{}", "<text>A place</text>".repeat(500))),
            ("a wave", "<path d='M0 0C9 9 9 9 99 99'/>".into()),
        ] {
            assert!(of(&body) < limit / 4, "{what}: {}", of(&body));
        }
    }

    #[test]
    fn names_and_rules_are_read_once() {
        let start = std::time::Instant::now();
        for s in [
            format!("<svg><path fill='{}'/></svg>", "url(".repeat(500_000)),
            format!("<svg><path fill='{}'/></svg>", "url(#".repeat(500_000)),
            format!("<svg><style>{}{{fill:url(#{})}}</style><rect/></svg>", vec!["*"; 20_000].join(","), "a".repeat(120_000)),
            format!("<svg><style>{}{{{}}}</style><rect/></svg>", vec!["rect"; 45_000].join(","), "opacity:.5;".repeat(100_000)),
            format!("<svg><style>a{{{}}}b{{{}}}</style>{}</svg>", "animation:k;".repeat(100_000), "transform:scale(1);".repeat(100_000), "<a/><b/>".repeat(20_000)),
            format!("<svg><style>{}</style>{}</svg>", "rect{width:9px;transform:scale(2)}".repeat(20_000), "<rect/>".repeat(20_000)),
        ] {
            weight(&s);
        }
        assert!(start.elapsed().as_secs() < 25, "{:?}", start.elapsed());
    }

    #[test]
    fn shapes_inside_shapes_are_read_once() {
        let s = format!("<svg viewBox='0 0 9 9'>{}{}{}</svg>", "<rect width='1' height='1'>".repeat(250), "<g/>".repeat(900_000), "</rect>".repeat(250));
        assert_eq!(weight(&format!("<svg>{}<a href='#x'/>", "<g>".repeat(50_000))), u64::MAX, "too deep to read");
        let start = std::time::Instant::now();
        weight(&s);
        assert!(start.elapsed().as_secs() < 25, "{:?}", start.elapsed());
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
        assert!(weight(&ink) < 10_000, "{}", weight(&ink));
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
        assert_eq!(weight(&format!("{SVG}<style>.a{{fill:#fff;font-family:'\\5FAE'}}</style><text class='a'/></svg>")), 240, "a text without a size");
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
            "<symbol viewBox='0 0 100 80'><rect width='100' height='80' filter='url(#f)'/></symbol><use/>",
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
        assert!(weight(&format!("<svg>#{}</svg>", "<rect opacity='1' fill-opacity='.5' style='mix-blend-mode:normal'/>".repeat(1_000))) < limit / 10);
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

    #[test]
    fn animations_with_a_round_too_short_to_draw_are_refused() {
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        let of = |body: &str| weight(&format!("<svg viewBox='0 0 1280 800'>{body}</svg>"));
        // SC-353: a ring of animations that start each other with a sub-ms round
        // freezes a browser. The animations are children of the shape, so the
        // file has no `#`, `&` or `\` and must not slip past the early exit.
        let ring: String = (0..100).map(|i| format!("<set attributeName='x' to='0' dur='0.000001s' begin='a{}.end;0s' id='a{i}'/>", (i + 1) % 100)).collect();
        assert_eq!(of(&format!("<rect width='10' height='10'>{ring}</rect>")), u64::MAX, "a ring, no reference");
        // SC-354: the same round repeated without end costs quadratic time.
        let many = "<animate attributeName='x' from='0' to='9' dur='0.000001s' repeatCount='indefinite'/>".repeat(1_000);
        assert_eq!(of(&format!("<rect width='10' height='10'>{many}</rect>")), u64::MAX, "a fleeting indefinite round");
        // A clock written with a colon is a time too.
        let clock = "<animate attributeName='x' dur='00:00.000001' repeatCount='indefinite'/>".repeat(1_000);
        assert_eq!(of(&format!("<rect width='10' height='10'>{clock}</rect>")), u64::MAX, "a colon clock");
        // What people write: a spinner's round is a second; a single short round
        // that neither repeats nor is started by another is harmless; and a real
        // step-by-step sequence of hundredths of a second is not a freeze.
        assert!(of("<g><animateTransform attributeName='transform' type='rotate' values='0;360' dur='1s' repeatCount='indefinite'/><rect width='9' height='9'/></g>") < limit);
        assert!(of(&format!("<rect width='10' height='10'>{}</rect>", "<set attributeName='x' to='1' dur='0.000001s'/>".repeat(1_000))) < limit, "a brief one-shot");
        let seq: String = (1..20).map(|i| format!("<set id='s{i}' attributeName='x' to='{i}' dur='0.02s' begin='s{}.end'/>", i - 1)).collect();
        assert!(of(&format!("<rect width='9' height='9'><set id='s0' attributeName='x' to='0' dur='0.02s'/>{seq}</rect>")) < limit, "a short sequence");
    }

    #[test]
    fn a_dash_list_given_to_many_elements_is_read_once() {
        // SC-356: a rule gives one list to every element of a class; it is the
        // same text each time, so it is measured once, not once per element —
        // and a list refused for its length is not hashed per element first.
        let big = |parts: usize, elements: usize| format!("{SVG}<style>.d{{stroke-dasharray:{}}}</style>{}</svg>", "1 ".repeat(parts), "<path class='d' d='M0 0h5' stroke='#000'/>".repeat(elements));
        let start = std::time::Instant::now();
        assert_eq!(weight(&big(100_000, 20_000)), u64::MAX, "too many parts");
        weight(&big(500, 20_000));
        assert!(start.elapsed().as_secs() < 8, "{:?}", start.elapsed());
        // Nor may a rule's huge `url(#id)`, shared by every element of a class,
        // be hashed once per element — not even when a long real id elsewhere
        // makes the length guard permissive: each id is resolved once, by the
        // pointer the class shares.
        let huge = "A".repeat(200_000);
        let other = "B".repeat(200_000);
        let shared = format!("{SVG}<style>rect{{fill:url(#{other})}}</style><g id='{huge}'/>{}</svg>", "<rect/>".repeat(20_000));
        let start = std::time::Instant::now();
        weight(&shared);
        assert!(start.elapsed().as_secs() < 8, "a huge id per element: {:?}", start.elapsed());
    }

    #[test]
    fn many_tiny_subpaths_with_a_wide_round_line_are_weighed() {
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        let of = |body: &str| weight(&format!("<svg viewBox='0 0 1280 800'>{body}</svg>"));
        // SC-350: each subpath paints a disc as wide as the line.
        let d: String = (0..30_000).map(|i| format!("M{} {}z", (i * 37) % 1280, (i * 91) % 800)).collect();
        let wide = |extra: &str| of(&format!("<path d='{d}' stroke='#000' stroke-width='1000' stroke-linecap='{extra}'/>"));
        assert!(wide("round") > limit, "{}", wide("round"));
        // The cap may be in any case, or set on a `use`, or the subpaths may be
        // implicit, reopened after a `z` without a new `M`.
        assert!(wide("ROUND") > limit, "an uppercase cap");
        assert!(of(&format!("<defs><path id='p' d='{d}' stroke='#000' stroke-width='1000'/></defs><use href='#p' stroke-linecap='round'/>")) > limit, "a cap on a use");
        let implicit: String = std::iter::once(String::from("M0 0")).chain((0..30_000).map(|i| format!("z l{} {}", i % 9 + 1, i % 7 + 1))).collect::<Vec<_>>().join(" ");
        assert!(of(&format!("<path d='{implicit}' stroke='#000' stroke-width='1000' stroke-linecap='round'/>")) > limit, "implicit subpaths");
        // The wide line may come from a rule or an animation, not the element's
        // own attribute; the caps are then weighed at the drawing's widest line.
        assert!(of(&format!("<style>.w{{stroke-width:1500;stroke-linecap:round}}</style><path class='w' d='{d}' stroke='#000'/>")) > limit, "width from a rule");
        assert!(of(&format!("<path d='{d}' stroke='#000' stroke-linecap='round'><animate attributeName='stroke-width' to='1500' dur='1s'/></path>")) > limit, "width from an animation");
        assert!(of(&format!("<defs><path id='q' d='{d}' stroke='#000' stroke-linecap='round'/></defs><use href='#q' stroke-width='1500'/>")) > limit, "width from a use");
        assert!(of(&format!("<defs><path id='q2' d='{d}' stroke='#000' stroke-linecap='round'/></defs><g stroke-width='1500'><use href='#q2'/></g>")) > limit, "width from a use's ancestor");
        // An inline style beats the attribute, the last declaration wins, and
        // `-stroke-width` is not the property; a wide width behind any of these
        // is charged, not the narrow decoy.
        assert!(of(&format!("<path d='{d}' stroke='#000' stroke-linecap='round' stroke-width='1' style='stroke-width:1500'/>")) > limit, "style over attribute");
        assert!(of(&format!("<path d='{d}' stroke='#000' stroke-linecap='round' style='stroke-width:1;stroke-width:1500'/>")) > limit, "last declaration wins");
        assert!(of(&format!("<path d='{d}' stroke='#000' stroke-linecap='round' style='x-stroke-width:1;stroke-width:1500'/>")) > limit, "a look-alike property");
        // An `!important` width wins the cascade whatever its order, so a wide
        // important width behind a narrow last declaration is still charged.
        assert!(of(&format!("<path d='{d}' stroke='#000' stroke-linecap='round' style='stroke-width:1500 !important;stroke-width:1'/>")) > limit, "an !important width wins over a later one");
        assert!(of(&format!("<path d='{d}' stroke='#000' stroke-linecap='round' style='stroke-width:1500!important;stroke-width:1'/>")) > limit, "!important with no space");
        // A comment or an escape hiding the width from a plain read is weighed
        // at the drawing's widest line, which is wide here, not the decoy 1.
        for style in ["/**/stroke-width:1500", "stroke-width/**/:1500", "stroke\\-width:1500", "stroke-w\\69dth:1500", "stroke-width:1;/*x*/stroke-width:1500"] {
            assert!(of(&format!("<path d='{d}' stroke='#000' stroke-linecap='round' stroke-width='1' style='{style}'/>")) > limit, "hidden width: {style}");
        }
        // The round cap itself may be hidden by an escape in an inline style or
        // given through a `var()`, but it still draws, so it is still weighed.
        assert!(of(&format!("<path d='{d}' stroke='#000' stroke-width='1500' style='stroke-linec\\61p:round'/>")) > limit, "an escaped cap property");
        assert!(of(&format!("<path d='{d}' stroke='#000' stroke-width='1500' style='stroke-linecap:ro\\75nd'/>")) > limit, "an escaped cap value");
        assert!(of(&format!("<path d='{d}' stroke='#000' style='stroke-width:1500;stroke-linec\\61p:round'/>")) > limit, "a width and escaped cap in one style");
        assert!(of(&format!("<g style='--c:round'><path d='{d}' stroke='#000' stroke-width='1500' style='stroke-linecap:var(--c)'/></g>")) > limit, "a cap through a var");
        assert!(of(&format!("<style>svg{{--c:round}}</style><path d='{d}' stroke='#000' stroke-width='1500' style='stroke-linecap:var(--c)'/>")) > limit, "a cap through a var from a sheet");
        // A `var()`, or any value other than `butt`, in the `stroke-linecap`
        // ATTRIBUTE (not a style) may still resolve to a round cap, so only
        // `butt` is trusted there; anything else is weighed as possibly round.
        assert!(of(&format!("<path d='{d}' stroke='#000' stroke-width='1500' stroke-linecap='var(--c)'/>")) > limit, "a cap through a var in the attribute");
        assert!(of(&format!("<path d='{d}' stroke='#000' stroke-width='1500' stroke-linecap=''/>")) > limit, "an empty cap attribute is not trusted as butt");
        // The geometry may be given by CSS `d` instead of the attribute.
        let css_d: String = (0..30_000).map(|i| format!("M{} {}z", (i * 37) % 1280, (i * 91) % 800)).collect();
        assert!(of(&format!("<path stroke='#000' stroke-width='1000' stroke-linecap='round' style=\"d:path('{css_d}')\"/>")) > limit, "geometry in a CSS d");
        // Fewer subpaths, a route's narrow line, or a narrow line beside an
        // unreadable one elsewhere, all stay light.
        let few: String = (0..10_000).map(|i| format!("M{} {}z", (i * 37) % 1280, (i * 91) % 800)).collect();
        assert!(of(&format!("<path d='{few}' stroke='#000' stroke-width='1000' stroke-linecap='round'/>")) < limit, "fewer");
        assert!(of(&"<path d='M0 0l90 40 60 70 80-20' stroke-width='4' stroke-linecap='round' stroke-dasharray='0 8'/>".repeat(500)) < limit / 4, "a dotted route");
        let map: String = (0..3_000).map(|i| format!("M{} {}z", i % 1280, i % 800)).collect();
        assert!(of(&format!("<circle r='1' stroke-width='var(--w)'/><path d='{map}' stroke='#000' stroke-width='1' stroke-linecap='round'/>")) < limit, "a narrow line by an unreadable one");
    }

    #[test]
    fn a_width_hidden_in_a_string_or_given_negative_is_weighed_as_the_browser_reads_it() {
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        let of = |body: &str| weight(&format!("<svg viewBox='0 0 1280 800'>{body}</svg>"));
        let d: String = (0..30_000).map(|i| format!("M{} {}z", (i * 37) % 1280, (i * 91) % 800)).collect();
        let path = |attrs: &str| of(&format!("<path d='{d}' stroke='#000' stroke-linecap='round' {attrs}/>"));
        // SC-362: a `;` inside a string, parentheses or `url()` of another
        // declaration is not a separator, so the real width is still 2000.
        for style in [
            "stroke-width:2000;--x:\"a;stroke-width:1;\"",
            "stroke-width:2000;--x:'a;stroke-width:1;'",
            "stroke-width:2000;--x:(;stroke-width:1;)",
            "stroke-width:2000;--x:[;stroke-width:1;]",
            "stroke-width:2000;--x:{;stroke-width:1;}",
            "stroke-width:2000;--x:url(\"a;stroke-width:1;\")",
            "stroke-width:2000;--x:url(a;stroke-width:1;)",
        ] {
            assert!(path(&format!("style='{style}'")) > limit, "hidden in a value: {style}");
        }
        // An unclosed string or bracket is not split at all, and is unknown.
        assert!(path("style='stroke-width:2000;--x:\"a;stroke-width:1'") > limit, "an unclosed string");
        assert!(path("style='stroke-width:2000;--x:(a;stroke-width:1'") > limit, "an unclosed paren");
        // SC-363: a negative width is invalid, a browser drops it and keeps the
        // width it had, so it is never read as its absolute value.
        assert!(path("style='stroke-width:2000;stroke-width:-1'") > limit, "a negative inline width");
        assert!(path("stroke-width='2000' style='stroke-width:-1'") > limit, "a negative inline over an attribute");
        let under = |attr: &str| of(&format!("<g stroke-width='2000'><path d='{d}' stroke='#000' stroke-linecap='round' {attr}/></g>"));
        assert!(under("stroke-width='-1'") > limit, "a negative attribute under a wide ancestor");
        assert!(under("style='stroke-width:-1px'") > limit, "a negative px width");
        // SC-366: a space between the number and its unit, or a non-ASCII
        // space, is invalid; a browser drops it and keeps the width it had, so
        // it is never read as the bare number.
        assert!(path("style='stroke-width:2000;stroke-width:1 px'") > limit, "a space before the unit");
        assert!(path("style='stroke-width:2000;stroke-width:1\tpx'") > limit, "a tab before the unit");
        assert!(path("style='stroke-width:2000;stroke-width:\u{a0}1'") > limit, "a non-breaking space before the number");
        assert!(path("style='stroke-width:2000;stroke-width:1\u{2003}'") > limit, "an em space after the number");
        assert!(under("stroke-width='1 px'") > limit, "a space before the unit in an attribute");
        // SC-367: a non-ASCII space in the property NAME is part of the ident in
        // CSS, so the declaration is a different (dropped) property, not a later
        // stroke-width that would win over the earlier real 2000.
        assert!(path("style='stroke-width:2000;\u{a0}stroke-width:1'") > limit, "a non-breaking space before the property name");
        assert!(path("style='stroke-width:2000;stroke-width\u{a0}:1'") > limit, "a non-breaking space after the property name");
        assert!(path("style='stroke-width:2000;\u{2003}stroke-width:1'") > limit, "an em space before the property name");
        assert!(path("style='stroke-width:2000; stroke-width : 1 '") < limit, "ASCII whitespace around the property still matches, last wins");
        // SC-364 / SC-365: an unquoted `url(...)` ends at its first `)` and does
        // not nest, which hand-written tokenizing kept getting wrong (`url(a(b)`,
        // `#url(`, `@url(`). So any inline style holding `url(`, in any case, is
        // intentionally over-approximated: its width is unknown and weighed at
        // the drawing's widest line, never read declaration by declaration.
        for style in [
            "stroke-width:1;--x:url(a(b);stroke-width:2000;--y:)",
            "stroke-width:1;--x:url( a b(c);stroke-width:2000;--y:)",
            "stroke-width:2000;--x:#url(a(b);stroke-width:1",
            "stroke-width:2000;--x:@url(a(b);stroke-width:1",
            "stroke-width:2000;--x:URL(a(b);stroke-width:1",
            "fill:url(#g);stroke-width:2000",
            "stroke-width:2000;fill:url(#g)",
        ] {
            assert!(path(&format!("style='{style}'")) > limit, "a url( beside a wide width: {style}");
        }
        // A url() style is unknown, so it is charged at the drawing's widest
        // line: light beside only narrow lines, heavy beside a wide one.
        let beside = |style: &str, other: &str| of(&format!("<path d='{d}' stroke='#000' stroke-linecap='round' style='{style}'/><path d='M0 0' stroke-width='{other}'/>"));
        assert!(beside("stroke-width:1;fill:url(#g)", "1") < limit, "a url() style beside only narrow lines stays light");
        assert!(beside("stroke-width:1;fill:url(#g)", "2000") > limit, "a url() style is charged at the widest line");
        assert!(beside("stroke-width:1;fill:red", "2000") < limit, "the same style without url() keeps its own narrow width");
        // Legitimate neighbours stay light: a custom property with a `;` in a
        // string beside a narrow real width, and ordinary positive widths.
        assert!(path("style='stroke-width:1;--x:myurl(a;stroke-width:2000)'") > limit, "any `url(` substring is taken as unknown, even myurl(");
        assert!(path("style='stroke-width:1;--x:\"a;stroke-width:2000;\"'") < limit, "a string with a width in it beside a narrow width");
        assert!(path("style='--font:\"a;b\";stroke-width:1'") < limit, "a custom property before a narrow width");
        assert!(path("style='stroke-width:1px'") < limit, "a px width");
        assert!(path("style='stroke-width:2000;stroke-width:1'") < limit, "the last valid width wins");
        assert!(path("stroke-width='1'") < limit, "a narrow attribute");
        assert!(path("style='stroke-width:2000'") > limit, "a wide width is still charged");
    }

    #[test]
    fn a_cap_or_geometry_given_by_a_sheet_or_an_animation_is_weighed() {
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        let of = |body: &str| weight(&format!("<svg viewBox='0 0 1280 800'>{body}</svg>"));
        // SC-358: a rule's `d: path()` hides the subpaths from the attribute.
        let dots = "M0 0h0".repeat(100);
        let bomb = |sheet: &str| of(&format!("<style>{sheet}</style>{}", "<path stroke-width='2000' stroke-linecap='round' d='M0 0'/>".repeat(447)));
        assert!(bomb(&format!("path{{d:path('{dots}')}}")) > limit, "a rule's d");
        assert!(bomb(&format!(".a{{d:path(\"{dots}\")}}")) > limit, "a rule's d, double quotes");
        // The same sheet without the big `d`, and a small one, stay light.
        assert!(bomb("path{fill:red}") < limit / 4, "no d in the sheet");
        assert!(bomb("path{d:path('M0 0h0')}") < limit / 4, "a small d in the sheet");
        // SC-359: an animation sets the cap.
        let many: String = "M0 0h0".repeat(500);
        let set = |anim: &str| of(&format!("<g>{anim}{}</g>", format!("<path stroke-width='2000' d='{many}'/>").repeat(16)));
        assert!(set("<set attributeName='stroke-linecap' to='round'/>") > limit, "set");
        assert!(set("<animate attributeName='stroke-linecap' values='round;round' dur='1s'/>") > limit, "animate values");
        assert!(set("<set attributeName='stroke-linecap' to=' SQUARE '/>") > limit, "square");
        assert!(set("<set attributeName='stroke-linecap' to='var(--c)'/>") > limit, "var");
        // Setting it to `butt`, or animating something else, stays light.
        assert!(set("<set attributeName='stroke-linecap' to='butt'/>") < limit, "butt");
        assert!(set("<set attributeName='opacity' to='round'/>") < limit, "another attribute");
    }

    #[test]
    fn a_cap_or_geometry_from_a_substitution_function_is_weighed_sc368() {
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        let of = |body: &str| weight(&format!("<svg viewBox='0 0 1280 800'>{body}</svg>"));
        let d: String = (0..30_000).map(|i| format!("M{} {}z", (i * 37) % 1280, (i * 91) % 800)).collect();
        // The cap comes from a function, in an inline style or a sheet.
        for f in ["attr(data-c type(*))", "attr(data-c)", "env(x, round)", "if(style(--a: 1): round; else: butt)", "first-valid(round, butt)", "var(--c)", "ATTR(data-c)"] {
            assert!(of(&format!("<path data-c='round' d='{d}' stroke='#000' style='stroke-width:2000;stroke-linecap:{f}'/>")) > limit, "inline cap {f}");
            assert!(of(&format!("<style>path{{stroke-linecap:{f}}}</style><path data-c='round' stroke-width='2000' d='{d}' stroke='#000'/>")) > limit, "sheet cap {f}");
        }
        // A variable that reads an attribute.
        assert!(of(&format!("<path data-c='round' d='{d}' stroke='#000' style='--c:attr(data-c type(*));stroke-width:2000;stroke-linecap:var(--c)'/>")) > limit, "var by attr");
        // SC-369: a comment between the property name and the colon must not
        // hide the cap declaration (the comment's `;` or `}` once ended the
        // read's slice before the real colon).
        assert!(of(&format!("<path data-c='round' d='{d}' stroke='#000' style='stroke-width:2000;stroke-linecap/*;*/:attr(data-c type(*))'/>")) > limit, "inline cap behind a semicolon comment");
        assert!(of(&format!("<path data-c='round' d='{d}' stroke='#000' style='stroke-width:2000;stroke-linecap/*}}*/:attr(data-c type(*))'/>")) > limit, "inline cap behind a brace comment");
        assert!(of(&format!("<style>path{{stroke-linecap/*;*/:attr(data-c type(*))}}</style><path data-c='round' stroke-width='2000' d='{d}' stroke='#000'/>")) > limit, "sheet cap behind a comment");
        // The geometry comes from an attribute or the environment.
        let big = format!("path('{d}')");
        for f in ["attr(data-d type(*))", "attr(data-d)", "env(x)", "if(style(--a: 1): none; else: none)", "first-valid(none)", "url(#x)"] {
            assert!(of(&format!("<path data-d=\"{big}\" stroke='#000' stroke-linecap='round' style='stroke-width:2000;d:{f}'/>")) > limit, "inline d {f}");
            assert!(of(&format!("<style>path{{d:{f}}}</style><path data-d=\"{big}\" stroke='#000' stroke-linecap='round' stroke-width='2000'/>")) > limit, "sheet d {f}");
        }
        assert!(of(&format!("<path data-d=\"{big}\" stroke='#000' stroke-linecap='round' style='--x:attr(data-d type(*));stroke-width:2000;d:var(--x)'/>")) > limit, "d by var by attr");
        assert!(of(&format!("<path data-d=\"{big}\" stroke='#000' stroke-linecap='round' style='stroke-width:2000;d/**/:attr(data-d type(*))'/>")) > limit, "d hidden by a comment");
        // Controls: butt stays light, an honest drawing with a function on a
        // colour stays light, and round or square literals are still charged.
        assert!(of(&format!("<path d='{d}' stroke='#000' stroke-width='2000' style='stroke-linecap:butt'/>")) < limit, "butt");
        assert!(of(&format!("<path d='{d}' stroke='#000' stroke-width='2000' style='stroke-linecap: BUTT !important'/>")) < limit, "butt, loud");
        assert!(of(&format!("<style>path{{stroke-linecap:butt}}</style><path d='{d}' stroke='#000' stroke-width='2000'/>")) < limit, "butt in a sheet");
        assert!(of(&format!("<path d='{d}' stroke='#000' stroke-width='2000' style='stroke-linecap:round'/>")) > limit, "round");
        assert!(of(&format!("<path d='{d}' stroke='#000' stroke-width='2000' style='stroke-linecap:square'/>")) > limit, "square");
        let honest = "<style>path{fill:var(--c);stroke:attr(data-s type(*));stroke-linecap:butt}svg{--c:red}</style><path data-s='blue' d='M0 0h100v100z' stroke-width='2'/><path d='M5 5h9' style='fill:rgb(1,2,3);stroke:env(x,red);stroke-linecap:butt'/>";
        assert!(of(honest) < limit / 100, "honest functions on colours");
        assert!(of("<path d='M0 0h10' stroke-width='2' style='d:path(\"M0 0h5\")'/>") < limit / 100, "a plain css d");
    }

    #[test]
    fn a_repeated_universal_animation_is_weighed_quickly_sc372() {
        // SC-372: each `*{animation:a}` refilled the whole `moving` vector, so
        // N elements times R rules was quadratic CPU in the checker.
        let rules = "*{animation:a 1s}".repeat(60_000);
        let markup = format!("<svg viewBox='0 0 1280 800'><style>{rules}</style>{}</svg>", "<g/>".repeat(60_000));
        let start = std::time::Instant::now();
        let _ = weight(&markup);
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "universal rules must stay linear; took {:?}", start.elapsed());
    }

    #[test]
    fn many_filter_refs_over_comments_are_weighed_quickly_sc371() {
        // SC-371: comment nodes did not spend the read budget, so K refs on a
        // group holding C comments walked K x C nodes for free.
        let refs = "url(#f) ".repeat(20_000);
        let markup = format!("<svg viewBox='0 0 1280 800'><filter id='f'/><g filter='{refs}'>{}</g></svg>", "<!---->".repeat(200_000));
        let start = std::time::Instant::now();
        let _ = weight(&markup);
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "subtree walks must be bounded; took {:?}", start.elapsed());
    }

    #[test]
    fn a_malformed_path_sheet_is_weighed_quickly_sc370() {
        // SC-370: `sheet_subpaths` rescanned the tail for every `path(` when one
        // had no `)`, which was quadratic in the sheet size and let a crafted
        // `<style>` burn CPU in the checker itself (weight stayed 0, so nothing
        // tripped). The scan must stay linear; a quadratic regression would make
        // this input take many seconds here and far longer at the upload cap.
        let sheet = "path(".repeat(200_000);
        let markup = format!("<svg viewBox='0 0 1280 800'><style>{sheet}</style><path stroke-width='2000' stroke-linecap='round' d='M0 0'/></svg>");
        let start = std::time::Instant::now();
        let _ = weight(&markup);
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "sheet_subpaths must stay linear; took {:?}", start.elapsed());
    }

    #[test]
    fn a_css_d_hidden_by_a_comment_or_a_variable_is_weighed() {
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        let of = |body: &str| weight(&format!("<svg viewBox='0 0 1280 800'>{body}</svg>"));
        let paths = |n: usize| "<path stroke-width='2000' stroke-linecap='round' d='M0 0'/>".repeat(n);
        // SC-360: the property may hide behind a comment, or the geometry in a variable.
        for (np, ns) in [(447, 100), (200, 200)] {
            let dots = "M0 0h0".repeat(ns);
            assert!(of(&format!("<style>path{{d/**/:path('{dots}')}}</style>{}", paths(np))) > limit, "comment before the colon {np}x{ns}");
            assert!(of(&format!("<style>svg{{--x:path('{dots}')}}path{{d:var(--x)}}</style>{}", paths(np))) > limit, "var in a sheet {np}x{ns}");
            assert!(of(&format!("<g style=\"--x:path('{dots}')\">{}</g>", "<path stroke-width='2000' stroke-linecap='round' d='M0 0' style='d:var(--x)'/>".repeat(np))) > limit, "inherited var {np}x{ns}");
        }
        // Neighbours stay light: small geometry, or no geometry at all.
        assert!(of(&format!("<style>path{{d/**/:path('M0 0h0')}}</style>{}", paths(447))) < limit / 4, "small d with a comment");
        assert!(of(&format!("<style>svg{{--x:red}}path{{fill:var(--x)}}</style>{}", paths(447))) < limit / 4, "a plain variable");
        // A single clip or offset path() is not geometry for many caps.
        assert!(of(&format!("<style>rect{{clip-path:path('M0 0h10v10z')}}</style>{}", paths(447))) < limit / 4, "a small clip path");
    }

    #[test]
    fn a_basic_shape_clip_on_many_elements_is_weighed() {
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        let polygon = (0..2_000).map(|i| format!("{}% {}%", i % 100, (i * 3) % 100)).collect::<Vec<_>>().join(",");
        let of = |css: &str, n: usize| weight(&format!("<svg viewBox='0 0 1280 800'><style>{css}</style>{}</svg>", "<rect width='1280' height='800' fill='red'/>".repeat(n)));
        let start = std::time::Instant::now();
        assert!(of(&format!("rect{{clip-path:polygon({polygon})}}"), 1_000) > limit, "a polygon");
        assert!(start.elapsed().as_secs() < 8, "not per element: {:?}", start.elapsed());
        assert!(of(&format!("rect{{clip-path:polygon({polygon})}}"), 1) < limit, "one");
        // Hidden in a variable, or written as `shape()`: still found.
        assert!(of(&format!("rect{{--c:polygon({polygon});clip-path:var(--c)}}"), 1_000) > limit, "a variable");
        let shape = (0..2_000).map(|i| format!("line to {}% {}%", i % 100, (i * 3) % 100)).collect::<Vec<_>>().join(",");
        assert!(of(&format!("rect{{clip-path:shape(from 0 0,{shape})}}"), 1_000) > limit, "a shape()");
        // A reference to a real clip is still only read once.
        let url = format!("{SVG}<clipPath id='c'><rect/></clipPath>{}</svg>", "<rect clip-path='url(#c)'/>".repeat(1_000));
        assert!(weight(&url) < limit / 4, "{}", weight(&url));
    }

    #[test]
    fn a_path_walked_by_many_animations_is_weighed() {
        // SC-352: each animateMotion makes a browser walk the whole path again.
        let of = |segments: usize, anims: usize| {
            let path = format!("<path id='p' d='M0 0{}' fill='none'/>", "l.01 .01".repeat(segments));
            let moved = "<circle r='3'><animateMotion dur='5s' repeatCount='indefinite'><mpath href='#p'/></animateMotion></circle>".repeat(anims);
            weight(&format!("<svg viewBox='0 0 1280 800'>{path}{moved}</svg>"))
        };
        assert!(of(100_000, 1_000) > crate::limits::MAX_SLIDE_WEIGHT, "{}", of(100_000, 1_000));
        // A short path, or a plain `path=` on each, stays light.
        assert!(of(20_000, 1_000) < crate::limits::MAX_SLIDE_WEIGHT, "{}", of(20_000, 1_000));
        let plain = format!("<svg viewBox='0 0 1280 800'>{}</svg>", "<circle r='3'><animateMotion dur='5s' path='M0 0L100 100'/></circle>".repeat(1_000));
        assert!(weight(&plain) < crate::limits::MAX_SLIDE_WEIGHT / 4, "{}", weight(&plain));
    }

    /// Base64 of some bytes, and the header of a `w`×`h` picture of each kind.
    fn base64(bytes: &[u8]) -> String {
        let set = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for c in bytes.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for k in 0..4 {
                out.push(if k <= c.len() { set[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
            }
        }
        out
    }

    fn png_bytes(w: u32, h: u32) -> Vec<u8> {
        let mut b = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        b.extend_from_slice(&w.to_be_bytes());
        b.extend_from_slice(&h.to_be_bytes());
        b.extend_from_slice(&[8, 0, 0, 0, 0]);
        b
    }

    fn png(w: u32, h: u32) -> String {
        base64(&png_bytes(w, h))
    }

    fn bmp(w: u32, h: u32) -> String {
        let mut b = vec![b'B', b'M', 0, 0, 0, 0, 0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0];
        b.extend_from_slice(&w.to_le_bytes());
        b.extend_from_slice(&h.to_le_bytes());
        base64(&b)
    }

    #[test]
    fn a_raster_picture_is_weighed_by_the_pixels_it_decodes_to() {
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        let of = |body: &str| weight(&format!("<svg viewBox='0 0 100 100'>{body}</svg>"));
        let img = |href: &str| of(&format!("<image width='100' height='100' href='{href}'/>"));
        // SC-355: a bomb unpacks to gigabytes of memory; one is enough to refuse.
        assert!(img(&format!("data:image/png;base64,{}", png(20_000, 20_000))) > limit, "a png bomb");
        // A picture people really embed is light.
        assert!(img(&format!("data:image/png;base64,{}", png(2_000, 2_000))) < limit, "a real png");
        let bomb = png(20_000, 20_000);
        // Hidden behind a decoy in another href, in a percent escape, in an
        // feImage, or as a BMP: all are found.
        assert!(of(&format!("<image width='100' height='100' xlink:href='data:image/png;base64,{}' href='data:image/png;base64,{bomb}'/>", png(1, 1))) > limit, "a decoy href");
        assert!(img(&format!("data:image/png;base64,{}", bomb.replacen('i', "%69", 1))) > limit, "a percent escape");
        assert!(of(&format!("<filter id='f'><feImage href='data:image/png;base64,{bomb}'/></filter><rect filter='url(#f)' width='100' height='100'/>")) > limit, "an feImage");
        assert!(img(&format!("data:image/bmp;base64,{}", bmp(20_000, 20_000))) > limit, "a bmp bomb");
        // A browser draws the bytes whatever media type the URL claims, or with
        // none at all, so the type is not trusted — the magic bytes decide.
        assert!(img(&format!("data:;base64,{bomb}")) > limit, "no media type");
        assert!(img(&format!("data:application/octet-stream;base64,{bomb}")) > limit, "a lying media type");
        // A browser resolves entities before reading the URL, and strips tabs
        // and returns, so a scheme split by an entity and a payload split by a
        // newline entity are still read.
        assert!(img(&format!("d&#97;ta:image/png;base64,{bomb}")) > limit, "an entity in the scheme");
        assert!(img(&format!("data:image/png;base64,{}&#10;{}", &bomb[..8], &bomb[8..])) > limit, "a newline entity in the payload");
        // A percent body ends only at the URL's end, not at a `)` byte in it, so
        // a header whose size bytes are literal `)` (0x29) is read, not cut off.
        let parens: String = png_bytes(0x2929, 0x2929).iter().map(|&b| if b == 0x29 { String::from(")") } else { format!("%{b:02X}") }).collect();
        assert!(img(&format!("data:image/png,{parens}")) > limit, "a parenthesis in a percent body");
    }

    #[test]
    fn deeply_nested_elements_are_read_in_linear_time() {
        // A `<style>`, a `<filter>` or an ancestor's style read once each, not
        // once for every element it encloses: nesting them must not multiply
        // the work by the depth. Each of these would be seconds and gigabytes
        // if a nest were walked for every element it wraps; all stay quick.
        let open = |tag: &str, n: usize| tag.repeat(n);
        let start = std::time::Instant::now();
        // A stylesheet inside 250 nested `<style>` is read once, not 250 times.
        let css = "a{fill:red}".repeat(8_000);
        weight(&format!("{SVG}{}{css}{}</svg>", open("<style>", 250), open("</style>", 250)));
        // 250 nested `<filter>` around a crowd of primitives, read once.
        weight(&format!("{SVG}{}{}{}</svg>", open("<filter>", 250), "<feFlood/>".repeat(200_000), open("</filter>", 250)));
        // A path's inherited width is not re-walked up 250 deep ancestors each.
        let groups = open("<g style='fill:red;stroke:none'>", 250);
        weight(&format!("{SVG}<style>path{{stroke-linecap:round}}</style>{groups}{}{}</svg>", "<path d='M0 0'/>".repeat(8_000), open("</g>", 250)));
        assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
    }

    #[test]
    fn a_mermaid_flowchart_is_light_and_a_short_dash_is_not_a_free_pass() {
        let limit = crate::limits::MAX_SLIDE_WEIGHT;
        let of = |body: &str| weight(&format!("<svg viewBox='0 0 1280 800'>{body}</svg>"));
        // SC-357: a start or end marker is one vertex, so a flowchart is light.
        let marker = "<defs><marker id='arr' class='marker' viewBox='0 0 10 10' refX='5' refY='5' markerUnits='userSpaceOnUse' markerWidth='8' markerHeight='8' orient='auto'><path d='M 0 0 L 10 5 L 0 10 z' style='stroke-width: 1; stroke-dasharray: 1, 0;'/></marker></defs>";
        let edges: String = (0..50).map(|i| format!("<path d='M{i} 0 L100 100 L200 50 L300 150' class='flowchart-link' marker-end='url(#arr)' style='fill:none'/><rect x='{i}' width='40' height='20'/>", i = i * 5)).collect();
        assert!(of(&format!("{marker}{edges}")) < limit, "a flowchart: {}", of(&format!("{marker}{edges}")));
        // But a short dash with a zero gap still draws a dash per step, so a tiny
        // one on a long wide line is not treated as a free solid line.
        let bypass = of("<path d='M0 0H1280' stroke='#000' stroke-width='40' stroke-dasharray='0.01 0'/>");
        assert!(bypass > limit, "a zero-gap dash: {bypass}");
    }

    /// The least work budget with which `markup` is still weighed, found by
    /// halving; it must be weighed with a large one.
    fn needs(markup: &str) -> u64 {
        let doc = Document::parse_with_options(markup, ParsingOptions { allow_dtd: true, nodes_limit: MAX_NODES, ..Default::default() }).unwrap();
        let (mut low, mut high) = (0u64, 1_000_000_000u64);
        assert!(analyse(&doc, high).is_some(), "weighed with a large budget");
        assert!(analyse(&doc, 0).is_none(), "refused with none");
        while low < high {
            let mid = (low + high) / 2;
            if analyse(&doc, mid).is_some() { high = mid } else { low = mid + 1 }
        }
        low
    }

    #[test]
    fn what_the_analysis_does_is_paid_for_from_one_budget() {
        // Each pass that does more than look at an element once spends from the
        // budget, so a drawing is refused when that is spent however it got
        // there. These ceilings are the least that still weighs each drawing:
        // they must be at least the work the pass is known to do.
        let wrap = |body: &str| format!("<svg viewBox='0 0 1280 800'><filter id='f'><feGaussianBlur stdDeviation='2'/></filter>{body}</svg>");
        // A selector's matches: each of 1,000 elements it names, in each pass.
        let named = wrap(&format!("<style>.a{{filter:url(#f)}}</style>{}", "<rect class='a' width='1' height='1'/>".repeat(1_000)));
        assert!(needs(&named) >= 2_000, "selector matches: {}", needs(&named));
        // A sheet is read again for each pass.
        let sheet = "g{opacity:.5}".repeat(300);
        assert!(needs(&wrap(&format!("<style>{sheet}</style><g/>"))) >= 2 * sheet.len() as u64, "sheet bytes");
        // Each reference to a group walks what is inside it.
        let walked = wrap(&format!("<g filter='{}'>{}</g>", "url(#f) ".repeat(40), "<rect width='1' height='1'/>".repeat(500)));
        assert!(needs(&walked) >= 20_000, "subtree walks: {}", needs(&walked));
        // An outline is read for the size it covers.
        let outline = format!("M0 0{}", " l1 1".repeat(1_000));
        assert!(needs(&wrap(&format!("<path d='{outline}' filter='url(#f)'/>"))) >= outline.len() as u64, "outline bytes");
    }

    #[test]
    fn a_large_honest_drawing_is_weighed_as_it_always_was() {
        // The budget only adds a way to refuse: this drawing's weight is what
        // it was before it, and it takes a small share of what is allowed.
        let mut body = String::new();
        for i in 0..3000 {
            body.push_str(&format!("<g opacity='.8' class='c{}'><rect x='{}' y='{}' width='20' height='10' fill='url(#gr)'/><path d='M{} 0 L10 10 C 20 20 30 30 40 {} z' stroke='#000'/></g>", i % 7, i % 60, i / 60, i % 9, i % 50));
        }
        for j in 0..5 {
            body.push_str(&format!("<g filter='url(#f)' id='fg{j}'><circle cx='{}' cy='50' r='20'/><text x='3' y='4'>Hello</text></g>", j * 30));
        }
        let markup = format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1280 800'><defs><linearGradient id='gr'><stop offset='0' stop-color='red'/><stop offset='1' stop-color='blue'/></linearGradient><filter id='f'><feGaussianBlur stdDeviation='3'/></filter></defs><style>.c1{{stroke-width:2}}.c2{{filter:url(#f)}}.c3{{opacity:.5}}</style>{body}</svg>");
        assert_eq!(weight(&markup), 885_120, "weight measured before the budget was added");
        let doc = Document::parse(&markup).unwrap();
        let budget = (markup.len() as u64) * 8 + 64 * doc.descendants().filter(Node::is_element).count() as u64 + 4_000_000;
        assert!(needs(&markup) < budget / 4, "an honest drawing uses {} of {budget}", needs(&markup));
    }

    #[test]
    fn many_references_to_many_matches_are_weighed_quickly_and_refused() {
        // A rule that names every element, given to each of them as a filter
        // reference: matches times references, if it were not paid for.
        let markup = format!("<svg viewBox='0 0 1280 800'><filter id='f'><feGaussianBlur stdDeviation='2'/></filter><style>.a{{filter:url(#f)}}</style>{}</svg>", "<rect class='a' width='1' height='1'/>".repeat(100_000));
        let start = std::time::Instant::now();
        assert!(weight(&markup) > crate::limits::MAX_SLIDE_WEIGHT, "refused");
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "took {:?}", start.elapsed());
    }

    #[test]
    fn a_sheet_nested_deep_in_media_rules_is_read_quickly() {
        let markup = format!("<svg viewBox='0 0 1280 800'><filter id='f'/><style>{}.a{{filter:url(#f)}}{}</style><rect class='a'/></svg>", "@media a{".repeat(200_000), "}".repeat(200_000));
        let start = std::time::Instant::now();
        let _ = weight(&markup);
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "took {:?}", start.elapsed());
    }

    #[test]
    fn many_selectors_naming_the_same_elements_are_weighed_quickly() {
        // Each selector in a list is matched to all its elements again.
        let selectors = ".a,".repeat(50_000) + ".a";
        let markup = format!("<svg viewBox='0 0 1280 800'><filter id='f'/><style>{selectors}{{filter:url(#f)}}</style>{}</svg>", "<rect class='a' width='1' height='1'/>".repeat(2_000));
        let start = std::time::Instant::now();
        assert!(weight(&markup) > crate::limits::MAX_SLIDE_WEIGHT, "refused");
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "took {:?}", start.elapsed());
    }

    #[test]
    fn many_walks_of_one_outline_are_weighed_quickly() {
        // Each of 20,000 references reads the same long outline again.
        let outline = format!("M0 0{}", " l1 1".repeat(200_000));
        let markup = format!("<svg viewBox='0 0 1280 800'><filter id='f'/><path d='{outline}' filter='{}'/></svg>", "url(#f) ".repeat(20_000));
        let start = std::time::Instant::now();
        let _ = weight(&markup);
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "took {:?}", start.elapsed());
    }
}
