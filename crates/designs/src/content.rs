//! Reading a slide's content by role.
//!
//! A slide a design built names its blocks by role, and reads back exactly.
//! Any other slide is read by look and order:
//! - **Title:** the largest text.
//! - **Eyebrow:** a short, small text just before the title.
//! - **Lead:** the first text after the title that isn't part of an item.
//! - **Items:** in a flow slide, the children of the container with the most
//!   sibling groups of text (cards in a grid, rows in a list). In a freely
//!   placed slide, each bold text starts an item and the plain text after it
//!   is its body.
//! - **Footer:** a small text at the very end.
//!
//! Text that fits no role is kept as extra paragraphs after the lead, so
//! nothing is lost.

use std::collections::BTreeSet;

use scormcraft_core::schema::Slide;
use serde_json::Value;

use crate::Refusal;

/// Blocks a theme's layout drew have ids that start `theme-`
/// (`crate::layout`). On a slide that has any, a shape without the mark was
/// added by the author and is kept.
pub const THEME_ID_PREFIX: &str = "theme";

fn drawn_by_theme(id: &str) -> bool {
    id.strip_prefix(THEME_ID_PREFIX).is_some_and(|r| r.starts_with('-'))
}

/// Whether a theme's layout marked what it drew on this slide.
fn marked(blocks: &[Value]) -> bool {
    blocks.iter().any(|b| {
        s(b, "id").is_some_and(drawn_by_theme)
            || b.get("children").and_then(Value::as_array).is_some_and(|ch| marked(ch))
    })
}

#[derive(Debug, Clone, Default)]
pub struct Item {
    /// A number or symbol the item had (`1`), kept as it was written.
    pub mark: Option<Value>,
    pub title: Option<Value>,
    pub body: Vec<Value>,
}

/// A slide's content. Each entry is the original block, as JSON, with its
/// id, content, states and animations; a design restyles and places it.
#[derive(Debug, Clone, Default)]
pub struct Content {
    pub eyebrow: Option<Value>,
    pub title: Option<Value>,
    pub lead: Option<Value>,
    /// Text that has no other role, shown after the lead.
    pub extras: Vec<Value>,
    pub items: Vec<Item>,
    pub buttons: Vec<Value>,
    /// Images, video and SVG.
    pub media: Vec<Value>,
    pub footer: Option<Value>,
    /// Blocks a design leaves where they are: audio, hotspots and the like,
    /// decoration a trigger refers to, and shapes the author added to a
    /// slide a theme laid out.
    pub kept: Vec<Value>,
}

/// A block found inside the slide: where it sits in reading order and the
/// containers around it.
#[derive(Debug, Clone)]
struct Leaf {
    block: Value,
    /// Ids of the containers it is in, outermost first.
    path: Vec<String>,
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k)?.as_str()
}

fn num(v: &Value, path: &[&str]) -> Option<f64> {
    path.iter().try_fold(v, |v, k| v.get(*k))?.as_f64()
}

/// A block's box on the stage: x, y, width, height.
fn rect(b: &Value) -> (f64, f64, f64, f64) {
    (
        num(b, &["position", "x"]).unwrap_or(0.0),
        num(b, &["position", "y"]).unwrap_or(0.0),
        num(b, &["size", "width"]).unwrap_or(0.0),
        num(b, &["size", "height"]).unwrap_or(0.0),
    )
}

pub(crate) fn size(t: &Value) -> f64 {
    num(t, &["style", "fontSize"]).unwrap_or(16.0)
}

pub(crate) fn weight(t: &Value) -> f64 {
    match t.get("style").and_then(|s| s.get("fontWeight")) {
        Some(Value::String(w)) if w == "bold" => 700.0,
        Some(Value::String(w)) => w.parse().unwrap_or(400.0),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(400.0),
        _ => 400.0,
    }
}

/// The text a reader sees, without markup.
pub(crate) fn plain(t: &Value) -> String {
    let html = t.get("content").and_then(|c| c.as_object()).and_then(|m| m.values().next()).and_then(Value::as_str).unwrap_or("");
    let mut out = String::new();
    let mut tag = false;
    for c in html.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").replace("&nbsp;", " ").trim().to_owned()
}

fn every_string(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::String(s) => {
            out.insert(s.clone());
        }
        Value::Array(a) => a.iter().for_each(|x| every_string(x, out)),
        Value::Object(o) => o.values().for_each(|x| every_string(x, out)),
        _ => {}
    }
}

/// Ids the slide refers to outside its blocks and their animations:
/// triggers, interactions, layers.
fn referenced(slide: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if let Some(o) = slide.as_object() {
        for (k, v) in o {
            if k != "blocks" && k != "timeline" {
                every_string(v, &mut out);
            }
        }
    }
    out
}

fn reading_order(blocks: &[Value]) -> Vec<Value> {
    let mut v = blocks.to_vec();
    let key = |b: &Value| {
        let y = num(b, &["position", "y"]).unwrap_or(0.0);
        let x = num(b, &["position", "x"]).unwrap_or(0.0);
        ((y / 8.0).round() as i64, x as i64)
    };
    v.sort_by_key(key);
    v
}

/// What `walk` keeps apart from text: the ids triggers name, and whether
/// the slide's decoration is marked as the theme's.
struct Seen<'a> {
    refs: &'a BTreeSet<String>,
    marked: bool,
}

fn walk(blocks: &[Value], flow: bool, path: &mut Vec<String>, seen: &Seen, leaves: &mut Vec<Leaf>, c: &mut Content) -> Result<(), Refusal> {
    // A flow container's children are in reading order already; anything
    // placed freely is read top to bottom, left to right.
    let ordered = if flow { blocks.to_vec() } else { reading_order(blocks) };
    for b in ordered {
        let id = s(&b, "id").unwrap_or("").to_owned();
        match s(&b, "type").unwrap_or("") {
            "container" | "group" => {
                if seen.refs.contains(&id) {
                    return Err(Refusal::Interactions);
                }
                let children = b.get("children").and_then(Value::as_array).cloned().unwrap_or_default();
                let flows = s(&b, "type") == Some("container") && matches!(s(&b, "layout"), Some("row" | "column" | "grid"));
                path.push(id);
                walk(&children, flows, path, seen, leaves, c)?;
                path.pop();
            }
            "text" => leaves.push(Leaf { block: b, path: path.clone() }),
            "image" | "video" | "svg" => c.media.push(b),
            "button" => c.buttons.push(b),
            // Decoration is drawn again by the next design, unless a trigger
            // needs it or the author added it to a themed slide.
            "shape" if !seen.refs.contains(&id) && !(seen.marked && !drawn_by_theme(&id)) => {}
            _ => c.kept.push(b),
        }
    }
    Ok(())
}

/// The role a block built here was given, from its name.
enum Named {
    Eyebrow,
    Title,
    Lead,
    Extra,
    Footer,
    Item(usize, &'static str),
    /// A number, check or label a design added; it is drawn again as needed.
    Added,
}

fn named(t: &Value) -> Option<Named> {
    let name = s(t, "name")?;
    Some(match name {
        "Eyebrow" => Named::Eyebrow,
        "Title" => Named::Title,
        "Lead" => Named::Lead,
        "Extra" => Named::Extra,
        "Footer" => Named::Footer,
        "Label" => Named::Added,
        _ => {
            let rest = name.strip_prefix("Item ")?;
            let (n, part) = rest.split_once(' ')?;
            let n: usize = n.parse().ok()?;
            match part {
                "mark" => Named::Item(n, "mark"),
                "title" => Named::Item(n, "title"),
                "body" => Named::Item(n, "body"),
                "number" | "check" => Named::Added,
                _ => return None,
            }
        }
    })
}

fn by_name(leaves: Vec<Leaf>, c: &mut Content) {
    let mut items: std::collections::BTreeMap<usize, Item> = Default::default();
    for l in leaves {
        let b = l.block;
        match named(&b) {
            Some(Named::Eyebrow) if c.eyebrow.is_none() => c.eyebrow = Some(b),
            Some(Named::Title) if c.title.is_none() => c.title = Some(b),
            Some(Named::Lead) if c.lead.is_none() => c.lead = Some(b),
            Some(Named::Footer) if c.footer.is_none() => c.footer = Some(b),
            Some(Named::Item(n, part)) => {
                let it = items.entry(n).or_default();
                match part {
                    "mark" if it.mark.is_none() => it.mark = Some(b),
                    "title" if it.title.is_none() => it.title = Some(b),
                    _ => it.body.push(b),
                }
            }
            Some(Named::Added) => {}
            _ => c.extras.push(b),
        }
    }
    c.items = items.into_values().collect();
}

/// An item from the texts of one group: a short text is its mark, the
/// boldest (else largest) its title, the rest its body.
fn item_of(texts: Vec<Value>) -> Item {
    let mut it = Item::default();
    let mut rest = Vec::new();
    for t in texts {
        if it.mark.is_none() && it.title.is_none() && plain(&t).chars().count() <= 3 && !plain(&t).is_empty() {
            it.mark = Some(t);
        } else {
            rest.push(t);
        }
    }
    if rest.len() == 1 {
        let only = rest.remove(0);
        if weight(&only) >= 600.0 { it.title = Some(only) } else { it.body.push(only) }
        return it;
    }
    let pick = rest
        .iter()
        .enumerate()
        .max_by(|(ia, a), (ib, b)| (weight(a), size(a), -(*ia as i64)).partial_cmp(&(weight(b), size(b), -(*ib as i64))).unwrap())
        .map(|(i, _)| i);
    if let Some(i) = pick {
        it.title = Some(rest.remove(i));
    }
    it.body = rest;
    it
}

fn by_look(leaves: Vec<Leaf>, c: &mut Content) {
    let ti = (0..leaves.len()).max_by(|&a, &b| size(&leaves[a].block).total_cmp(&size(&leaves[b].block)).then(b.cmp(&a))).expect("not empty");
    let mut used = vec![false; leaves.len()];
    used[ti] = true;
    c.title = Some(leaves[ti].block.clone());
    // The eyebrow: the last short, small text before the title.
    if let Some(i) = (0..ti).rev().find(|&i| size(&leaves[i].block) <= 20.0 && plain(&leaves[i].block).chars().count() <= 60) {
        used[i] = true;
        c.eyebrow = Some(leaves[i].block.clone());
    }
    // The footer: a small text at the very end.
    let last = leaves.len() - 1;
    if last > ti && size(&leaves[last].block) <= 13.0 && plain(&leaves[last].block).chars().count() <= 80 {
        used[last] = true;
        c.footer = Some(leaves[last].block.clone());
    }

    // Items in a flow slide: the container with the most sibling groups.
    let title_path = &leaves[ti].path;
    let mut best: Option<(usize, usize, Vec<String>)> = None; // (groups, depth, keys)
    let mut seen = BTreeSet::new();
    for l in leaves.iter().filter(|_| true) {
        for k in 0..l.path.len() {
            let c_id = &l.path[k];
            if !seen.insert(c_id.clone()) || title_path.get(k) == Some(c_id) && title_path.get(k + 1).is_some() && false {
                continue;
            }
            let mut keys: Vec<String> = Vec::new();
            for (j, m) in leaves.iter().enumerate() {
                if used[j] || m.path.get(k) != Some(c_id) {
                    continue;
                }
                if let Some(key) = m.path.get(k + 1) {
                    if !keys.contains(key) {
                        keys.push(key.clone());
                    }
                }
            }
            // The title's own group isn't an item.
            if title_path.get(k) == Some(c_id) {
                if let Some(tk) = title_path.get(k + 1) {
                    keys.retain(|x| x != tk);
                }
            }
            if keys.len() >= 2 && best.as_ref().is_none_or(|b| (keys.len(), k) > (b.0, b.1)) {
                best = Some((keys.len(), k, keys));
            }
        }
    }
    let mut item_of_leaf: Vec<Option<usize>> = vec![None; leaves.len()];
    if let Some((_, k, keys)) = &best {
        for (j, m) in leaves.iter().enumerate() {
            if !used[j] {
                if let Some(pos) = m.path.get(k + 1).and_then(|key| keys.iter().position(|x| x == key)) {
                    if m.path.get(*k) == leaves.iter().find(|l| l.path.get(k + 1) == Some(&keys[0])).and_then(|l| l.path.get(*k)) {
                        item_of_leaf[j] = Some(pos);
                    }
                }
            }
        }
    }

    // The lead: the first text after the title that isn't in an item.
    // A lead is a sentence, not a mark, and comes before the first item title.
    let first_item = (ti + 1..leaves.len()).find(|&i| !used[i] && weight(&leaves[i].block) >= 600.0 && plain(&leaves[i].block).chars().count() > 3);
    let leadish = |i: usize| {
        !used[i] && item_of_leaf[i].is_none() && size(&leaves[i].block) >= 15.0 && plain(&leaves[i].block).chars().count() > 3 && first_item.is_none_or(|f| i < f)
    };
    if let Some(i) = (ti + 1..leaves.len()).find(|&i| leadish(i)) {
        used[i] = true;
        c.lead = Some(leaves[i].block.clone());
    }

    if let Some((_, _, keys)) = best {
        let mut groups: Vec<Vec<Value>> = vec![Vec::new(); keys.len()];
        for (j, g) in item_of_leaf.iter().enumerate() {
            if let Some(g) = g {
                if !used[j] {
                    used[j] = true;
                    groups[*g].push(leaves[j].block.clone());
                }
            }
        }
        c.items = groups.into_iter().filter(|g| !g.is_empty()).map(item_of).collect();
    } else {
        // Placed freely: each bold text is an item's title. A text below a
        // title, in its column, is its body; a short text above or beside
        // it is its mark. Columns matter: cards side by side read row by row
        // would hand every body to the last title.
        let rest: Vec<usize> = (0..leaves.len()).filter(|&i| !used[i]).collect();
        let titles: Vec<usize> = rest.iter().copied().filter(|&i| weight(&leaves[i].block) >= 600.0 && plain(&leaves[i].block).chars().count() > 3).collect();
        if titles.len() >= 2 {
            let mut items: Vec<Item> = titles.iter().map(|&i| Item { title: Some(leaves[i].block.clone()), ..Item::default() }).collect();
            for &i in &titles {
                used[i] = true;
            }
            for &i in rest.iter().filter(|i| !titles.contains(i)) {
                let b = &leaves[i].block;
                let (bx, by, bw, bh) = rect(b);
                let short = plain(b).chars().count() <= 3;
                let owner = titles
                    .iter()
                    .enumerate()
                    .filter_map(|(n, &ti)| {
                        let (tx, ty, tw, th) = rect(&leaves[ti].block);
                        let overlaps = bx < tx + tw && tx < bx + bw;
                        let beside = (by - ty).abs() < th.max(bh) && bx + bw <= tx + 4.0;
                        let fits = if short { (overlaps && by <= ty + 4.0) || beside } else { overlaps && by >= ty };
                        fits.then(|| (n, (by - ty).abs() + (bx - tx).abs() * 0.01))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(n, _)| n);
                match owner {
                    Some(n) if short && items[n].mark.is_none() => items[n].mark = Some(b.clone()),
                    Some(n) if !short => items[n].body.push(b.clone()),
                    _ => continue,
                }
                used[i] = true;
            }
            c.items = items;
        }
    }
    for (i, l) in leaves.into_iter().enumerate() {
        if !used[i] {
            c.extras.push(l.block);
        }
    }
}

/// Read `slide`'s base blocks by role.
pub fn read(slide: &Slide) -> Result<Content, Refusal> {
    let v = serde_json::to_value(slide).map_err(|_| Refusal::NoContent)?;
    let refs = referenced(&v);
    let blocks = v.get("blocks").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut c = Content::default();
    let mut leaves = Vec::new();
    walk(&blocks, false, &mut Vec::new(), &Seen { refs: &refs, marked: marked(&blocks) }, &mut leaves, &mut c)?;
    if leaves.is_empty() {
        return Err(Refusal::NoContent);
    }
    // Names are only trusted on a page a design built: other slides may name
    // a text "Title" without naming the rest.
    let designed = blocks.iter().any(|b| {
        s(b, "name").is_some_and(|n| n.starts_with(crate::build::DESIGN_PREFIX) || n.starts_with(scormcraft_theme_packs::layout::LAYOUT_PREFIX))
    });
    if designed {
        by_name(leaves, &mut c);
    } else {
        by_look(leaves, &mut c);
    }
    Ok(c)
}
