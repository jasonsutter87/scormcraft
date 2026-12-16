//! What a slide draws once component instances are expanded.
//!
//! A component instance draws its component's blocks, and those may hold
//! instances of other components, so a few small components can stand for a
//! very large number of objects. [`Expansion`] counts them without drawing
//! anything, and finds components that contain themselves. Validation uses it
//! to refuse such courses, and the renderer uses it so a course that was
//! stored before the rules existed is drawn without the parts it can't afford.

use std::collections::HashMap;

use super::blocks::{Block, BlockKind, Component, SlotFill, MAX_STATE_EXTRAS, STATE_EXTRAS};
use super::course::Course;
use crate::limits::{MAX_COMPONENT_DEPTH, MAX_SLIDE_BLOCKS};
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    /// Objects drawn, instances expanded. Saturates.
    size: u64,
    /// Levels of components, counting this one.
    depth: usize,
    resolved: bool,
}

/// The expanded size of every component of a course.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Expansion {
    index: HashMap<Id, usize>,
    entries: Vec<Entry>,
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

/// Blocks in `blocks`, with the most their states add, instances counted as one object each, and the ids of
/// the components the instances name (once per instance).
fn own(blocks: &[Block]) -> (u64, Vec<&Id>) {
    let (mut n, mut uses) = (0u64, Vec::new());
    for top in blocks {
        top.walk(&mut |b| {
            n += 1 + state_extras(b);
            #[cfg(test)]
            VISITS.with(|v| v.set(v.get() + 1));
            if let BlockKind::ComponentInstance { component_id, .. } = &b.kind {
                uses.push(component_id);
            }
        });
    }
    (n, uses)
}

impl Expansion {
    /// Sizes every component. Linear in the course and without recursion, so
    /// a chain or a loop of any length is safe.
    pub fn of(course: &Course) -> Self {
        Self::from_components(&course.components)
    }

    pub fn from_components(components: &[Component]) -> Self {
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
            let (count, ids) = own(&c.blocks);
            own_n.push(count);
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
        let mut entries = vec![Entry { size: 0, depth: 0, resolved: false }; n];
        let mut ready: Vec<usize> = (0..n).filter(|&i| pending[i] == 0).collect();
        while let Some(i) = ready.pop() {
            let mut size = own_n[i];
            let mut depth = 0;
            for &(j, times) in &uses[i] {
                size = size.saturating_add(entries[j].size.saturating_mul(times));
                depth = depth.max(entries[j].depth);
            }
            entries[i] = Entry { size, depth: depth + 1, resolved: true };
            for &u in &users[i] {
                pending[u] -= 1;
                if pending[u] == 0 {
                    ready.push(u);
                }
            }
        }
        // What is left is in a loop, or uses one: its size is unknown.
        Expansion { index, entries }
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
        } else if e.size > MAX_SLIDE_BLOCKS as u64 {
            Some(Problem::TooLarge)
        } else {
            None
        }
    }

    /// Objects the component expands to, `None` when it is in a loop (or
    /// doesn't exist).
    pub fn size(&self, id: &Id) -> Option<u64> {
        self.entry(id).filter(|e| e.resolved).map(|e| e.size)
    }

    /// Levels of components under and including this one.
    pub fn depth(&self, id: &Id) -> Option<usize> {
        self.entry(id).filter(|e| e.resolved).map(|e| e.depth)
    }

    /// Objects the blocks draw with every instance expanded. An instance of
    /// a component in a loop counts as itself only.
    pub fn blocks_size(&self, blocks: &[Block]) -> u64 {
        let (n, uses) = own(blocks);
        uses.into_iter().fold(n, |n, id| n.saturating_add(self.size(id).unwrap_or(0)))
    }

    /// Objects one slide draws: its blocks and layers and its master's, with
    /// every instance expanded. What the editor pays to draw it.
    pub fn slide_size(&self, course: &Course, slide: &super::Slide) -> u64 {
        let base = &slide.base;
        let own = self.blocks_size(&base.blocks);
        let layers = base.layers.iter().fold(own, |n, l| n.saturating_add(self.blocks_size(&l.blocks)));
        let master = base.slide_master_id.as_ref().and_then(|id| course.slide_masters.iter().find(|m| &m.id == id));
        master.map_or(layers, |m| layers.saturating_add(self.blocks_size(&m.blocks)))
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
