//! What a pointer drag on the canvas does: move, resize, rotate, marquee
//! select, or pull a motion path's handle. The block maths is in pure
//! functions over the blocks as they were when the drag began.

use dioxus::prelude::*;
use scormcraft_core::schema::{Block, ContainerLayout, Position, Size};
use scormcraft_core::Id;
use scormcraft_edit::{find_block, Op};

use super::flow;
use super::frame::Handle;
use super::geom::{self, Guide, Rect, Targets};
use super::motion_overlay;
use crate::editor::actions;
use crate::editor::flow as model;
use crate::editor::Doc;

/// Smallest size a resize can produce, in stage pixels.
pub const MIN_SIZE: f64 = 4.0;
/// Shift snaps a rotation to multiples of this many degrees.
const ROTATE_STEP: f64 = 15.0;
/// A marquee smaller than this (stage pixels) is a click, not a selection.
const MARQUEE_MIN: f64 = 3.0;

#[derive(Debug, Clone, PartialEq)]
pub enum DragKind {
    Move,
    Resize(Handle),
    Rotate,
    /// Marquee select; `base` is what was selected when it began, kept
    /// when Shift adds to the selection.
    Marquee { base: Vec<Id> },
    /// A motion path's end point.
    PathEnd(Id),
    /// A motion path's bend point, by index.
    PathBend(Id, usize),
    /// A flow child dragged to a new place among its `siblings` (where they
    /// are drawn). Nothing changes until it is dropped.
    Reorder { dragged: Id, layout: ContainerLayout, siblings: Vec<(Id, Rect)> },
    /// A flow child resized from `from`, where it is drawn: the handle sets
    /// fixed sizes. `parent` is its container's layout.
    FlowResize { handle: Handle, from: Rect, parent: ContainerLayout },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Drag {
    pub kind: DragKind,
    /// Where the pointer was, in client pixels.
    pub start: (f64, f64),
    /// Where the pointer was, in stage pixels, for drags that need to know
    /// (rotating, marquee, motion handles).
    pub anchor: (f64, f64),
    /// The blocks being dragged, as they were.
    pub originals: Vec<Block>,
    /// Undo key: one drag is one undo step.
    pub key: String,
}

/// Where the pointer is now.
#[derive(Debug, Clone, Copy)]
pub struct Pointer {
    /// Distance moved since the drag began, in stage pixels.
    pub delta: (f64, f64),
    /// Position on the stage, in stage pixels.
    pub at: (f64, f64),
    pub shift: bool,
}

/// What the canvas looks like to a drag: the slide, its blocks, and which
/// snapping is on.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub stage: Rect,
    /// Visible blocks: id, on-slide bounds, locked.
    pub blocks: Vec<(Id, Rect, bool)>,
    /// Snap to other blocks and the slide.
    pub guides: bool,
    pub grid: Option<f64>,
    /// The author's guides, when they show: upright by x, flat by y.
    pub upright: Vec<f64>,
    pub flat: Vec<f64>,
    /// Snap distance, in stage pixels.
    pub threshold: f64,
    /// Zoom, for things drawn at a fixed size on screen.
    pub scale: f64,
}

impl Scene {
    fn active(&self) -> bool {
        self.guides || self.grid.is_some() || !self.upright.is_empty() || !self.flat.is_empty()
    }

    /// The lines a drag of `moving` can snap to.
    pub fn targets(&self, moving: &[Block]) -> Targets {
        let mut rects = Vec::new();
        if self.guides {
            rects.push(self.stage);
            rects.extend(self.blocks.iter().filter(|(id, _, _)| !moving.iter().any(|m| m.id() == id)).map(|(_, r, _)| *r));
        }
        Targets { rects, grid: self.grid, upright: self.upright.clone(), flat: self.flat.clone() }
    }
}

/// What the canvas should draw after a drag step.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    pub guides: Vec<Guide>,
    pub marquee: Option<Rect>,
    /// Where a dragged flow child would land if dropped now.
    pub drop: Option<Landing>,
}

/// A flow child's pending move: it goes just before `before`, or last, and
/// `bar` is the insertion bar to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Landing {
    pub dragged: Id,
    pub before: Option<Id>,
    pub bar: Rect,
}

// ---------------------------------------------------------------------------
// Block maths
// ---------------------------------------------------------------------------

fn group_bounds(blocks: &[Block]) -> Option<Rect> {
    geom::union_all(blocks.iter().map(geom::block_bounds))
}

/// `b` with its box set to `r`, to whole pixels.
fn with_rect(b: &Block, r: Rect) -> Block {
    let mut b = b.clone();
    b.base.position = Position { x: r.x.round(), y: r.y.round() };
    b.base.size = Size { width: r.w.round().max(MIN_SIZE), height: r.h.round().max(MIN_SIZE) };
    b
}

/// The blocks moved by `(dx, dy)`, snapped to guides and grid as one group.
pub fn move_blocks(originals: &[Block], dx: f64, dy: f64, scene: &Scene) -> (Vec<Block>, Vec<Guide>) {
    let (mut dx, mut dy, mut guides) = (dx, dy, Vec::new());
    if let Some(group) = group_bounds(originals).filter(|_| scene.active()) {
        let (sx, sy, g) = geom::snap_move(group.translated(dx, dy), &scene.targets(originals), scene.threshold);
        (dx, dy, guides) = (dx + sx, dy + sy, g);
    }
    (originals.iter().map(|b| actions::moved(b, dx, dy)).collect(), guides)
}

/// The blocks after dragging `handle` by `(dx, dy)`. One block resizes along
/// its own axes (even turned); several scale together inside their bounds.
pub fn resize_blocks(originals: &[Block], handle: Handle, dx: f64, dy: f64, scene: &Scene) -> (Vec<Block>, Vec<Guide>) {
    let edges = handle.edges();
    let [single] = originals else {
        let Some(from) = group_bounds(originals) else { return (Vec::new(), Vec::new()) };
        let (dx, dy, guides) = snapped_resize(from, edges, dx, dy, originals, scene);
        let to = geom::resize_rect(from, edges, dx, dy, MIN_SIZE);
        return (originals.iter().map(|b| with_rect(b, geom::scale_rect(geom::block_rect(b), from, to))).collect(), guides);
    };
    let (rect, turn) = (geom::block_rect(single), single.base.rotation);
    // A turned block's edges aren't on the guides' axes.
    let (dx, dy, guides) = if turn == 0.0 { snapped_resize(rect, edges, dx, dy, originals, scene) } else { (dx, dy, Vec::new()) };
    (vec![with_rect(single, geom::resize_rotated(rect, turn, edges, dx, dy, MIN_SIZE))], guides)
}

fn snapped_resize(from: Rect, edges: geom::Edges, dx: f64, dy: f64, moving: &[Block], scene: &Scene) -> (f64, f64, Vec<Guide>) {
    if scene.active() {
        geom::snap_resize(from, edges, dx, dy, &scene.targets(moving), scene.threshold, MIN_SIZE)
    } else {
        (dx, dy, Vec::new())
    }
}

/// The blocks turned as the pointer swings from `anchor` to `now` about the
/// centre of their bounds. `snap` rounds the first block to 15 degree steps.
pub fn rotate_blocks(originals: &[Block], anchor: (f64, f64), now: (f64, f64), snap: bool) -> Vec<Block> {
    let Some(bounds) = group_bounds(originals) else { return Vec::new() };
    let pivot = (bounds.cx(), bounds.cy());
    let mut turn = geom::angle_to(pivot, now) - geom::angle_to(pivot, anchor);
    if let (true, Some(first)) = (snap, originals.first()) {
        turn = geom::snap_angle(first.base.rotation + turn, ROTATE_STEP) - first.base.rotation;
    }
    originals
        .iter()
        .map(|b| {
            let moved = geom::orbit(geom::block_rect(b), pivot, turn);
            let mut b = b.clone();
            b.base.position = Position { x: round1(moved.x), y: round1(moved.y) };
            let deg = round1((b.base.rotation + turn).rem_euclid(360.0));
            // Rounding can land exactly on a full turn, which is out of range.
            b.base.rotation = if deg >= 360.0 { 0.0 } else { deg };
            b
        })
        .collect()
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Which of `items` a marquee selects, added to `base` when `add` is set.
pub fn marquee_selection(marquee: Rect, items: &[(Id, Rect)], base: &[Id], add: bool) -> Vec<Id> {
    let mut sel: Vec<Id> = if add { base.to_vec() } else { Vec::new() };
    for id in geom::marquee_hits(marquee, items) {
        if !sel.contains(&id) {
            sel.push(id);
        }
    }
    sel
}

// ---------------------------------------------------------------------------
// Applying a drag
// ---------------------------------------------------------------------------

/// Whether any of `updated` differs from that block as it is now.
fn changed(doc: Doc, updated: &[Block]) -> bool {
    let course = doc.course.peek();
    updated.iter().any(|u| find_block(&course, u.id()) != Some(u))
}

fn commit(doc: Doc, key: &str, updated: Vec<Block>) {
    if changed(doc, &updated) {
        let ops = updated.into_iter().map(|block| Op::ReplaceBlock { block }).collect();
        doc.edit(Op::Batch { ops }, Some(key));
    }
}

/// Carry out one step of `d`, with the pointer now at `p`.
pub fn apply(doc: Doc, d: &Drag, p: &Pointer, scene: &Scene) -> Outcome {
    let (dx, dy) = p.delta;
    match &d.kind {
        DragKind::Move => {
            let (blocks, guides) = move_blocks(&d.originals, dx, dy, scene);
            commit(doc, &d.key, blocks);
            Outcome { guides, marquee: None, drop: None }
        }
        DragKind::Resize(h) => {
            let (blocks, guides) = resize_blocks(&d.originals, *h, dx, dy, scene);
            commit(doc, &d.key, blocks);
            Outcome { guides, marquee: None, drop: None }
        }
        DragKind::Rotate => {
            commit(doc, &d.key, rotate_blocks(&d.originals, d.anchor, p.at, p.shift));
            Outcome::default()
        }
        DragKind::Marquee { base } => {
            let rect = Rect::from_points(d.anchor, p.at);
            if rect.w >= MARQUEE_MIN || rect.h >= MARQUEE_MIN {
                let items: Vec<(Id, Rect)> = scene.blocks.iter().filter(|b| !b.2).map(|b| (b.0.clone(), b.1)).collect();
                let next = marquee_selection(rect, &items, base, p.shift);
                if *doc.selection.peek() != next {
                    doc.select(next);
                }
            }
            Outcome { guides: Vec::new(), marquee: Some(rect), drop: None }
        }
        DragKind::Reorder { dragged, layout, siblings } => {
            let target = flow::drop_target(*layout, siblings, dragged, p.at, flow::bar_thickness(scene.scale));
            let drop = target.map(|(index, bar)| {
                let before = siblings.iter().map(|(id, _)| id).filter(|id| *id != dragged).nth(index).cloned();
                Landing { dragged: dragged.clone(), before, bar }
            });
            Outcome { drop, ..Outcome::default() }
        }
        DragKind::FlowResize { handle, from, parent } => {
            let to = geom::resize_rect(*from, handle.edges(), dx, dy, MIN_SIZE);
            let (l, t, r, b) = handle.edges();
            let (w, h) = ((l || r).then_some(to.w), (t || b).then_some(to.h));
            commit(doc, &d.key, d.originals.iter().map(|b| model::with_fixed_size(b, *parent, w, h)).collect());
            Outcome::default()
        }
        DragKind::PathEnd(_) | DragKind::PathBend(..) => {
            motion_overlay::drag_path(doc, d, p.at);
            Outcome::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scormcraft_core::schema::ShapeKind;

    fn block(x: f64, y: f64, w: f64, h: f64) -> Block {
        Block::new(Position { x, y }, Size { width: w, height: h }, actions::new_shape(ShapeKind::Rectangle))
    }

    fn scene(blocks: &[&Block]) -> Scene {
        Scene {
            stage: Rect::new(0.0, 0.0, 1280.0, 720.0),
            blocks: blocks.iter().map(|b| (b.id().clone(), geom::block_bounds(b), b.base.locked)).collect(),
            guides: true,
            grid: None,
            upright: Vec::new(),
            flat: Vec::new(),
            threshold: 6.0,
            scale: 1.0,
        }
    }

    fn pos(b: &Block) -> (f64, f64) {
        (b.base.position.x, b.base.position.y)
    }

    #[test]
    fn a_selection_moves_together_and_snaps_as_a_group() {
        let (a, b) = (block(100.0, 100.0, 50.0, 50.0), block(200.0, 100.0, 50.0, 50.0));
        let other = block(500.0, 400.0, 80.0, 80.0);
        let sc = scene(&[&a, &b, &other]);
        // The group spans 100..250; dragged 247 its right edge is 3px short
        // of the other block's left edge at 500, so it snaps there.
        let (moved, guides) = move_blocks(&[a.clone(), b.clone()], 247.0, 0.0, &sc);
        assert_eq!(pos(&moved[0]), (350.0, 100.0));
        assert_eq!(pos(&moved[1]), (450.0, 100.0));
        assert!(guides.iter().any(|g| g.vertical && (g.at - 500.0).abs() < 0.5));
        // With snapping off nothing adjusts.
        let free = Scene { guides: false, ..sc };
        let (moved, guides) = move_blocks(&[a], 3.0, 4.0, &free);
        assert_eq!(pos(&moved[0]), (103.0, 104.0));
        assert!(guides.is_empty());
    }

    #[test]
    fn moving_snaps_to_the_slide_centre() {
        let a = block(100.0, 100.0, 100.0, 100.0);
        let sc = scene(&[&a]);
        // Centre starts at 150; moved 493 it is 3px past 640... 643, so it pulls back.
        let (moved, guides) = move_blocks(&[a], 493.0, 0.0, &sc);
        assert_eq!(pos(&moved[0]).0, 590.0);
        assert!(guides.iter().any(|g| g.vertical && (g.at - 640.0).abs() < 0.5));
    }

    #[test]
    fn resizing_one_block_follows_its_rotation() {
        let mut a = block(0.0, 0.0, 100.0, 50.0);
        a.base.rotation = 90.0;
        let sc = Scene { guides: false, ..scene(&[&a]) };
        // The east handle points down on screen.
        let (out, _) = resize_blocks(&[a], Handle::E, 0.0, 10.0, &sc);
        assert_eq!(out[0].base.size.width, 110.0);
        assert_eq!(out[0].base.size.height, 50.0);
    }

    #[test]
    fn resizing_a_group_scales_each_block() {
        let (a, b) = (block(0.0, 0.0, 100.0, 100.0), block(100.0, 0.0, 100.0, 100.0));
        let sc = Scene { guides: false, ..scene(&[&a, &b]) };
        let (out, _) = resize_blocks(&[a, b], Handle::E, 200.0, 0.0, &sc);
        assert_eq!((out[0].base.position.x, out[0].base.size.width), (0.0, 200.0));
        assert_eq!((out[1].base.position.x, out[1].base.size.width), (200.0, 200.0));
    }

    #[test]
    fn rotating_follows_the_pointer_and_snaps_with_shift() {
        let a = block(50.0, 50.0, 100.0, 100.0);
        // Centre (100, 100): from straight up to straight right is a quarter turn.
        let out = rotate_blocks(std::slice::from_ref(&a), (100.0, 0.0), (200.0, 100.0), false);
        assert_eq!(out[0].base.rotation, 90.0);
        assert_eq!(pos(&out[0]), (50.0, 50.0));
        // 37 degrees snaps to 30.
        let to = (100.0 + 100.0 * 37f64.to_radians().sin(), 100.0 - 100.0 * 37f64.to_radians().cos());
        let out = rotate_blocks(std::slice::from_ref(&a), (100.0, 0.0), to, true);
        assert_eq!(out[0].base.rotation, 30.0);
        let out = rotate_blocks(&[a], (100.0, 0.0), to, false);
        assert_eq!(out[0].base.rotation, 37.0);
    }

    #[test]
    fn a_rotated_group_swings_round_its_centre() {
        let (a, b) = (block(0.0, 0.0, 20.0, 20.0), block(80.0, 0.0, 20.0, 20.0));
        // Bounds centre (50, 10); a half turn swaps the two.
        let out = rotate_blocks(&[a, b], (50.0, 0.0), (50.0, 20.0), false);
        assert_eq!(pos(&out[0]), (80.0, 0.0));
        assert_eq!(pos(&out[1]), (0.0, 0.0));
        assert_eq!(out[0].base.rotation, 180.0);
    }

    #[test]
    fn a_marquee_replaces_or_extends_the_selection() {
        let (a, b) = (block(0.0, 0.0, 10.0, 10.0), block(100.0, 0.0, 10.0, 10.0));
        let items = vec![(a.id().clone(), geom::block_rect(&a)), (b.id().clone(), geom::block_rect(&b))];
        let m = Rect::new(-5.0, -5.0, 30.0, 30.0);
        assert_eq!(marquee_selection(m, &items, &[b.id().clone()], false), vec![a.id().clone()]);
        assert_eq!(marquee_selection(m, &items, &[b.id().clone()], true), vec![b.id().clone(), a.id().clone()]);
    }
}
