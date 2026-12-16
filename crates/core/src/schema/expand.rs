//! What a slide draws once component instances are expanded.
//!
//! A component instance draws its component's blocks, and those may hold
//! instances of other components, so a few small components can stand for a
//! very large number of objects. [`Expansion`] counts them without drawing
//! anything, and finds components that contain themselves. Validation uses it
//! to refuse such courses, and the renderer uses it so a course that was
//! stored before the rules existed is drawn without the parts it can't afford.

use std::collections::HashMap;
use std::sync::LazyLock;

use super::blocks::{Block, BlockKind, Component, SlotFill, MAX_STATE_EXTRAS, STATE_EXTRAS};
use super::course::Course;
use super::primitives::Localized;
use super::interactions::VariableType;
use crate::limits::{
    MAX_COMPONENT_DEPTH, MAX_EXPANDED_BLOCKS, MAX_SLIDE_BLOCKS, MAX_SLIDE_BLURS, MAX_SLIDE_WEIGHT, MAX_THUMBNAIL_OBJECTS, MAX_THUMBNAIL_WEIGHT,
};
use crate::types::Id;

/// Why a component can't be drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// It holds an instance of itself, directly or through other components,
    /// or of a component that does.
    Cycle,
    /// Components nest deeper than [`MAX_COMPONENT_DEPTH`].
    TooDeep,
    /// It expands to more than [`MAX_SLIDE_BLOCKS`] objects.
    TooLarge,
    /// What it holds weighs more than [`MAX_SLIDE_WEIGHT`], or it blurs more
    /// than [`MAX_SLIDE_BLURS`] times.
    TooHeavy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    /// What it draws, instances expanded.
    cost: Cost,
    /// Levels of components, counting this one.
    depth: usize,
    resolved: bool,
}

/// The expanded size of every component of a course.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Expansion {
    index: HashMap<Id, usize>,
    entries: Vec<Entry>,
    added: Added,
}

#[cfg(test)]
thread_local! {
    /// Blocks `own` has walked on this thread, so a test can tell how often
    /// validation walks the same blocks.
    pub(crate) static VISITS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The most objects any one of the block's states draws over it: a state's
/// extras are drawn while it lasts, and one state shows at a time.
fn state_extras(b: &Block) -> u64 {
    let count = |s: &super::blocks::ObjectState| s.overrides.as_ref()?.get(STATE_EXTRAS)?.get("blocks")?.as_array().map(|a| a.len().min(MAX_STATE_EXTRAS));
    b.base.states.iter().filter_map(count).max().unwrap_or(0) as u64
}

/// What blocks draw with every component instance expanded. Saturates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cost {
    pub objects: u64,
    /// What they hold: every byte of them, and more for what costs more than
    /// its size says.
    pub weight: u64,
    /// Objects that blur what is behind them. Each makes the browser keep a
    /// picture of everything under it.
    pub blurs: u64,
}

impl Cost {
    pub fn plus(self, o: Cost) -> Cost {
        Cost {
            objects: self.objects.saturating_add(o.objects),
            weight: self.weight.saturating_add(o.weight),
            blurs: self.blurs.saturating_add(o.blurs),
        }
    }

    fn times(self, n: u64) -> Cost {
        Cost { objects: self.objects.saturating_mul(n), weight: self.weight.saturating_mul(n), blurs: self.blurs.saturating_mul(n) }
    }

    /// Whether a slide that draws this can't be drawn whole.
    pub fn over_a_slide(self) -> bool {
        self.objects > MAX_EXPANDED_BLOCKS as u64 || self.weight > MAX_SLIDE_WEIGHT || self.blurs > MAX_SLIDE_BLURS
    }

    /// Whether it is too much for a thumbnail or a card in the library.
    pub fn over_a_thumbnail(self) -> bool {
        self.objects > MAX_THUMBNAIL_OBJECTS as u64 || self.weight > MAX_THUMBNAIL_WEIGHT || self.blurs > MAX_SLIDE_BLURS
    }
}

/// What the course adds to its texts as they are drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Added {
    /// Glossary terms a text may have marked.
    marks: u64,
    /// The longest a variable's value may be.
    value: u64,
}

/// What a text costs on top of its length: something for each place that
/// could become an element (a tag, a word that gets marked), and what the
/// course puts in it.
fn extra(s: &str, added: Added) -> u64 {
    static NAME: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"%[A-Za-z][A-Za-z0-9_.]{0,63}%").expect("valid"));
    /// What variables may add to one text (`html::with_values` stops there).
    const VALUES: u64 = 10_000;
    let breaks = s.chars().filter(|c| !c.is_alphanumeric()).count() as u64;
    let names = if s.contains('%') { NAME.find_iter(s).count() as u64 } else { 0 };
    let marks = if added.marks == 0 {
        0
    } else {
        // Words, and characters of scripts that don't space them.
        let alone = s.chars().filter(|c| matches!(*c as u32, 0x0E00..=0x0EFF | 0x2E80..)).count() as u64;
        added.marks.min(breaks + alone + 1)
    };
    15 * breaks + 100 * marks + (names * added.value).min(VALUES)
}

/// The most any of a text's languages costs: one shows at a time.
fn heaviest<const N: usize>(t: &Localized<N>, added: Added) -> u64 {
    t.0.values().map(|s| extra(s, added)).max().unwrap_or(0)
}

/// The same for what a state changes, which is kept as JSON, and how many
/// blurs it sets.
fn state_extra(v: &serde_json::Value, added: Added) -> (u64, u64) {
    let sum = |it: &mut dyn Iterator<Item = (u64, u64)>| it.fold((0u64, 0u64), |(w, b), (x, y)| (w.saturating_add(x), b + y));
    match v {
        serde_json::Value::String(s) => (extra(s, added), 0),
        serde_json::Value::Array(a) => sum(&mut a.iter().map(|v| state_extra(v, added))),
        serde_json::Value::Object(o) => sum(&mut o.iter().map(|(k, v)| match (k.as_str(), v) {
            ("markup", serde_json::Value::String(s)) => (super::drawing::weight(s), 0),
            ("backdropFilter", v) if !v.is_null() => (0, 1),
            _ => state_extra(v, added),
        })),
        // Little to write, and many times that to hold.
        _ => (15, 0),
    }
}

/// The bytes of `v` as JSON, without writing it anywhere.
fn bytes(v: &impl serde::Serialize) -> u64 {
    struct Count(u64);
    impl std::io::Write for Count {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0 += b.len() as u64;
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut n = Count(0);
    // What can't be written can't be weighed, and isn't a course.
    if serde_json::to_writer(&mut n, v).is_err() { u64::MAX } else { n.0 }
}

/// What one block costs on top of its size, the blocks inside it left out.
fn weight(b: &Block, added: Added) -> Cost {
    /// A page of its own, and a player, whatever little the course says of them.
    const EMBED: u64 = 40_000;
    const VIDEO: u64 = 20_000;
    const CHAPTER: u64 = 150;
    const AUDIO: u64 = 8_000;
    /// One value of a chart: its mark, what pointing at it says, and its cell.
    const VALUE: u64 = 500;
    let own = match &b.kind {
        BlockKind::Text { content, .. } => heaviest(content, added),
        BlockKind::Button { label, .. } => heaviest(label, Added::default()),
        BlockKind::Marker { label, content, .. } => heaviest(label, Added::default()) + heaviest(content, Added::default()),
        BlockKind::Embed { .. } => EMBED,
        BlockKind::Video { chapters, .. } => VIDEO + CHAPTER * chapters.len() as u64,
        BlockKind::Audio { show_on_canvas: Some(true), .. } => AUDIO,
        BlockKind::Chart { series, rows, .. } => VALUE * (series.len() * rows.len()) as u64,
        BlockKind::Svg { markup: Some(m), .. } => super::drawing::weight(m),
        BlockKind::ComponentInstance { changes, .. } => {
            changes.values().map(|c| [&c.content, &c.label].into_iter().flatten().map(|t| heaviest(t, added)).sum::<u64>()).sum()
        }
        _ => 0,
    };
    let states = b.base.states.iter().filter_map(|s| s.overrides.as_ref()).map(|o| {
        o.iter().fold((0u64, 0u64), |(w, n), (k, v)| {
            let (x, y) = if k == "backdropFilter" && !v.is_null() { (0, 1) } else { state_extra(v, added) };
            (w.saturating_add(x), n + y)
        })
    });
    // One state shows at a time.
    let (states, blurs) = states.fold((0, 0), |(w, n), (x, y)| (w.max(x), n.max(y)));
    Cost { objects: 1 + state_extras(b), weight: own.saturating_add(states), blurs: blurs.max(u64::from(b.base.backdrop_filter.is_some())) }
}

/// What `blocks` cost, instances counted as one object each, and the ids of
/// the components the instances name (once per instance).
fn own(blocks: &[Block], added: Added) -> (Cost, Vec<&Id>) {
    /// Bytes of an object with nothing in it.
    const PLAIN: u64 = 400;
    let (mut cost, mut uses) = (Cost::default(), Vec::new());
    for top in blocks {
        let mut blocks = 0;
        top.walk(&mut |b| {
            blocks += 1;
            cost = cost.plus(weight(b, added));
            #[cfg(test)]
            VISITS.with(|v| v.set(v.get() + 1));
            if let BlockKind::ComponentInstance { component_id, .. } = &b.kind {
                uses.push(component_id);
            }
        });
        // Once for the block and all that is inside it. What any object
        // writes about itself is counted as an object already.
        cost.weight = cost.weight.saturating_add(bytes(top).saturating_sub(PLAIN * blocks));
    }
    (cost, uses)
}

impl Expansion {
    /// Sizes every component. Linear in the course and without recursion, so
    /// a chain or a loop of any length is safe.
    pub fn of(course: &Course) -> Self {
        let player = course.player.as_ref().filter(|p| p.glossary_in_text);
        let added = Added {
            marks: player.map_or(0, |p| p.glossary.len().min(100) as u64),
            // Numbers and yes or no are short; a text may be anything.
            value: if course.variables.iter().any(|v| v.kind == VariableType::String) { 5_000 } else { 20 },
        };
        Self::sized(&course.components, added)
    }

    /// The components on their own, outside a course.
    pub fn from_components(components: &[Component]) -> Self {
        Self::sized(components, Added::default())
    }

    fn sized(components: &[Component], added: Added) -> Self {
        let mut index = HashMap::with_capacity(components.len());
        for (i, c) in components.iter().enumerate() {
            index.entry(c.id.clone()).or_insert(i);
        }
        let n = components.len();
        // Per component: its own object count and, per component it uses, how
        // many instances name it; and the reverse, to resolve upwards.
        let mut own_n = Vec::with_capacity(n);
        let mut uses: Vec<Vec<(usize, u64)>> = Vec::with_capacity(n);
        let mut users: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut pending = vec![0usize; n];
        for (i, c) in components.iter().enumerate() {
            let (cost, ids) = own(&c.blocks, added);
            own_n.push(cost);
            let mut counts: HashMap<usize, u64> = HashMap::new();
            // An instance of a component that doesn't exist draws nothing.
            for j in ids.into_iter().filter_map(|id| index.get(id)) {
                *counts.entry(*j).or_default() += 1;
            }
            let mut counts: Vec<_> = counts.into_iter().collect();
            counts.sort_unstable();
            for &(j, _) in &counts {
                users[j].push(i);
            }
            pending[i] = counts.len();
            uses.push(counts);
        }
        let mut entries = vec![Entry { cost: Cost::default(), depth: 0, resolved: false }; n];
        let mut ready: Vec<usize> = (0..n).filter(|&i| pending[i] == 0).collect();
        while let Some(i) = ready.pop() {
            let mut cost = own_n[i];
            let mut depth = 0;
            for &(j, times) in &uses[i] {
                cost = cost.plus(entries[j].cost.times(times));
                depth = depth.max(entries[j].depth);
            }
            entries[i] = Entry { cost, depth: depth + 1, resolved: true };
            for &u in &users[i] {
                pending[u] -= 1;
                if pending[u] == 0 {
                    ready.push(u);
                }
            }
        }
        // What is left is in a loop, or uses one: its size is unknown.
        Expansion { index, entries, added }
    }

    fn entry(&self, id: &Id) -> Option<&Entry> {
        self.index.get(id).map(|&i| &self.entries[i])
    }

    /// Why this component can't be drawn, or `None` when it can. A component
    /// that doesn't exist has no problem: an instance of it draws nothing.
    pub fn problem(&self, id: &Id) -> Option<Problem> {
        let e = self.entry(id)?;
        if !e.resolved {
            Some(Problem::Cycle)
        } else if e.depth > MAX_COMPONENT_DEPTH {
            Some(Problem::TooDeep)
        } else if e.cost.objects > MAX_SLIDE_BLOCKS as u64 {
            Some(Problem::TooLarge)
        } else if e.cost.weight > MAX_SLIDE_WEIGHT || e.cost.blurs > MAX_SLIDE_BLURS {
            Some(Problem::TooHeavy)
        } else {
            None
        }
    }

    /// Objects the component expands to, `None` when it is in a loop (or
    /// doesn't exist).
    pub fn size(&self, id: &Id) -> Option<u64> {
        self.entry(id).filter(|e| e.resolved).map(|e| e.cost.objects)
    }

    /// Levels of components under and including this one.
    pub fn depth(&self, id: &Id) -> Option<usize> {
        self.entry(id).filter(|e| e.resolved).map(|e| e.depth)
    }

    /// Objects the blocks draw with every instance expanded. An instance of
    /// a component in a loop counts as itself only.
    pub fn blocks_size(&self, blocks: &[Block]) -> u64 {
        self.blocks_cost(blocks).objects
    }

    /// What the blocks cost with every instance expanded.
    pub fn blocks_cost(&self, blocks: &[Block]) -> Cost {
        let (cost, uses) = own(blocks, self.added);
        uses.into_iter().filter_map(|id| self.entry(id)).filter(|e| e.resolved).fold(cost, |c, e| c.plus(e.cost))
    }

    /// Objects one slide draws: its blocks and layers and its master's, with
    /// every instance expanded. What the editor pays to draw it.
    pub fn slide_size(&self, course: &Course, slide: &super::Slide) -> u64 {
        self.slide_cost(course, slide).objects
    }

    /// What one slide costs, the same way.
    pub fn slide_cost(&self, course: &Course, slide: &super::Slide) -> Cost {
        let base = &slide.base;
        let master = base.slide_master_id.as_ref().and_then(|id| course.slide_masters.iter().find(|m| &m.id == id));
        self.parts_cost(slide, master.map(|m| m.blocks.as_slice()))
    }

    /// What a slide costs with `master` behind it.
    pub fn parts_cost(&self, slide: &super::Slide, master: Option<&[Block]>) -> Cost {
        let layers = slide.base.layers.iter().map(|l| l.blocks.as_slice());
        std::iter::once(slide.base.blocks.as_slice()).chain(layers).chain(master).map(|b| self.blocks_cost(b)).fold(Cost::default(), Cost::plus)
    }
}

/// Replace every component instance in `blocks`, at any depth, with an empty
/// group, so nothing is expanded.
pub fn drop_instances(blocks: &mut [Block]) {
    for b in blocks {
        match &mut b.kind {
            BlockKind::ComponentInstance { .. } => b.kind = BlockKind::Group { children: Vec::new() },
            BlockKind::Group { children } | BlockKind::Container { children, .. } => drop_instances(children),
            BlockKind::ScrollPanel { inner_blocks, .. } => drop_instances(inner_blocks),
            BlockKind::TemplateInstance { slots, .. } => {
                for fill in slots.values_mut() {
                    match fill {
                        SlotFill::One(b) => drop_instances(std::slice::from_mut(&mut **b)),
                        SlotFill::Many(bs) => drop_instances(bs),
                    }
                }
            }
            _ => {}
        }
    }
}
