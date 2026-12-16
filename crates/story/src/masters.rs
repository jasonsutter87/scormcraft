//! Slide layouts into SCORMCraft slide masters.
//!
//! A converted slide starts with its layout's objects, locked, behind its
//! own. Where slides share a layout, those objects and the background become
//! one master behind all of them, so an author changes it once. A master is
//! only drawn: an object that does something (a button, an animation, what a
//! trigger acts on) stays on each slide, and so does everything in front of
//! it, so nothing changes place.

use std::collections::{HashMap, HashSet};

use scormcraft_core::schema::{Background, Block, BlockKind, Scene, Slide, SlideMaster};
use scormcraft_core::Id;
use serde_json::Value;

/// Most masters a course keeps.
const MAX_MASTERS: usize = 50;

/// A slide's layout: its name, and how many of the slide's first blocks are
/// the layout's.
pub struct Behind {
    pub name: String,
    pub blocks: usize,
}

/// Move what slides share with their layout into masters.
pub fn make(scenes: &mut [Scene], behind: &HashMap<Id, Behind>) -> Vec<SlideMaster> {
    // What each slide could give a master, and the slides that could share it.
    let mut groups: Vec<(String, usize, Vec<Id>)> = Vec::new();
    let mut by_key: HashMap<String, usize> = HashMap::new();
    for slide in scenes.iter().flat_map(|s| &s.slides) {
        let Some(b) = behind.get(slide.id()) else { continue };
        let n = drawn_only(slide, b.blocks);
        if n == 0 && slide.base.background.is_none() {
            continue;
        }
        let key = look(&b.name, &slide.base.blocks[..n], slide.base.background.as_ref());
        let i = *by_key.entry(key).or_insert_with(|| {
            groups.push((b.name.clone(), n, Vec::new()));
            groups.len() - 1
        });
        groups[i].2.push(slide.id().clone());
    }
    // A layout one slide uses saves no work as a master.
    groups.retain(|(_, _, slides)| slides.len() > 1);
    groups.sort_by_key(|(_, _, slides)| std::cmp::Reverse(slides.len()));
    groups.truncate(MAX_MASTERS);

    let mut masters: Vec<SlideMaster> = Vec::new();
    let mut of: HashMap<Id, (usize, usize)> = HashMap::new();
    for (name, n, slides) in groups {
        let name = free_name(&name, &masters);
        of.extend(slides.into_iter().map(|id| (id, (masters.len(), n))));
        masters.push(SlideMaster { id: Id::with_prefix("master"), name, blocks: Vec::new(), background: None, a11y: None, placeholders: Vec::new() });
    }
    let mut filled = HashSet::new();
    for slide in scenes.iter_mut().flat_map(|s| &mut s.slides) {
        let Some(&(i, n)) = of.get(slide.id()) else { continue };
        let mut blocks: Vec<Block> = slide.base.blocks.drain(..n).collect();
        let background = slide.base.background.take();
        if filled.insert(i) {
            // Locked to keep them in place on a slide; on the master they are what is edited.
            blocks.iter_mut().for_each(|b| b.base.locked = false);
            masters[i].blocks = blocks;
            masters[i].background = background;
        }
        slide.base.slide_master_id = Some(masters[i].id.clone());
    }
    masters
}

/// How many of the slide's first `n` blocks are only drawn, and nothing on
/// the slide refers to.
fn drawn_only(slide: &Slide, n: usize) -> usize {
    let (under, own) = slide.base.blocks.split_at(n.min(slide.base.blocks.len()));
    if under.is_empty() {
        return 0;
    }
    let mut rest = slide.clone();
    rest.base.blocks = own.to_vec();
    let mut named = HashSet::new();
    strings(&serde_json::to_value(&rest).unwrap_or_default(), &mut named);
    let plain = |top: &Block| {
        let mut plain = true;
        top.walk(&mut |b| {
            let drawn = matches!(b.kind, BlockKind::Text { .. } | BlockKind::Image { .. } | BlockKind::Shape { .. } | BlockKind::Svg { .. } | BlockKind::Group { .. });
            plain &= drawn && b.base.visible && b.base.states.is_empty() && b.base.motion_paths.is_empty() && !named.contains(b.id().as_str());
        });
        plain
    };
    under.iter().take_while(|b| plain(b)).count()
}

fn strings(v: &Value, out: &mut HashSet<String>) {
    match v {
        Value::String(s) => {
            out.insert(s.clone());
        }
        Value::Array(a) => a.iter().for_each(|v| strings(v, out)),
        Value::Object(m) => m.values().for_each(|v| strings(v, out)),
        _ => {}
    }
}

/// What a master would look like, ids aside: the same for every slide that
/// can share it.
fn look(name: &str, blocks: &[Block], background: Option<&Background>) -> String {
    fn forget_ids(b: &mut Value) {
        match b {
            Value::Object(m) => {
                if m.contains_key("type") && m.contains_key("position") {
                    m.remove("id");
                }
                m.values_mut().for_each(forget_ids);
            }
            Value::Array(a) => a.iter_mut().for_each(forget_ids),
            _ => {}
        }
    }
    let mut v = serde_json::json!([name, blocks, background]);
    forget_ids(&mut v);
    v.to_string()
}

/// `name`, or `name 2` and so on when a master has it.
fn free_name(name: &str, masters: &[SlideMaster]) -> String {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = if name.is_empty() { "Slide master".into() } else { name.chars().take(scormcraft_core::limits::MAX_NAME - 8).collect() };
    let taken = |n: &str| masters.iter().any(|m| m.name == n);
    if !taken(&name) {
        return name;
    }
    (2..).map(|i| format!("{name} {i}")).find(|n| !taken(n)).unwrap_or(name)
}
