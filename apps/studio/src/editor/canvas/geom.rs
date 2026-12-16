//! Pure geometry for the canvas: rectangles and rotation, marquee
//! hit-testing, smart-guide snapping, resizing through a rotation, align and
//! distribute, and flips. Nothing here touches the UI, so it is unit tested
//! natively. All lengths are stage pixels.

use scormcraft_core::schema::{Block, Position, Size};
use scormcraft_core::Id;

/// How close (in screen pixels) an edge must come to a guide to snap to it.
pub const SNAP_PX: f64 = 6.0;
/// Two lines closer than this count as aligned when drawing guides.
const ALIGNED: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    /// The rectangle with opposite corners `a` and `b`, in either order.
    pub fn from_points(a: (f64, f64), b: (f64, f64)) -> Self {
        Self::new(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs())
    }

    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn cx(&self) -> f64 {
        self.x + self.w / 2.0
    }

    pub fn cy(&self) -> f64 {
        self.y + self.h / 2.0
    }

    pub fn union(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }

    /// Whether the two overlap or touch.
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x <= o.right() && o.x <= self.right() && self.y <= o.bottom() && o.y <= self.bottom()
    }

    pub fn translated(&self, dx: f64, dy: f64) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }
}

/// The bounding box of all `rects`, if there are any.
pub fn union_all(rects: impl IntoIterator<Item = Rect>) -> Option<Rect> {
    rects.into_iter().reduce(|a, b| a.union(&b))
}

/// The block's box before rotation.
pub fn block_rect(b: &Block) -> Rect {
    Rect::new(b.base.position.x, b.base.position.y, b.base.size.width, b.base.size.height)
}

/// The smallest upright box around `r` turned `deg` degrees about its centre.
pub fn rotated_bounds(r: Rect, deg: f64) -> Rect {
    let (s, c) = deg.to_radians().sin_cos();
    let w = r.w * c.abs() + r.h * s.abs();
    let h = r.w * s.abs() + r.h * c.abs();
    Rect::new(r.cx() - w / 2.0, r.cy() - h / 2.0, w, h)
}

/// The block's upright bounding box as it appears on the slide.
pub fn block_bounds(b: &Block) -> Rect {
    rotated_bounds(block_rect(b), b.base.rotation)
}

/// `v` turned `deg` degrees (clockwise on screen, y pointing down).
pub fn rotate_vec(v: (f64, f64), deg: f64) -> (f64, f64) {
    let (s, c) = deg.to_radians().sin_cos();
    (v.0 * c - v.1 * s, v.0 * s + v.1 * c)
}

/// Ids of the items whose bounds touch the marquee, in order.
pub fn marquee_hits(marquee: Rect, items: &[(Id, Rect)]) -> Vec<Id> {
    items.iter().filter(|(_, r)| marquee.intersects(r)).map(|(id, _)| id.clone()).collect()
}

// ---------------------------------------------------------------------------
// Rotation
// ---------------------------------------------------------------------------

/// The rotation, in `0..360` degrees, that points the top of a block
/// centred on `center` at `pointer`.
pub fn angle_to(center: (f64, f64), pointer: (f64, f64)) -> f64 {
    let deg = (pointer.1 - center.1).atan2(pointer.0 - center.0).to_degrees() + 90.0;
    deg.rem_euclid(360.0)
}

/// `deg` rounded to the nearest multiple of `step`, back into `0..360`.
pub fn snap_angle(deg: f64, step: f64) -> f64 {
    ((deg / step).round() * step).rem_euclid(360.0)
}

// ---------------------------------------------------------------------------
// Resize
// ---------------------------------------------------------------------------

/// Which edges a resize moves: (left, top, right, bottom).
pub type Edges = (bool, bool, bool, bool);

/// `r` with the chosen edges moved by `(dx, dy)`, never smaller than `min`.
pub fn resize_rect(r: Rect, edges: Edges, dx: f64, dy: f64, min: f64) -> Rect {
    let (l, t, rt, b) = edges;
    let (mut x0, mut y0, mut x1, mut y1) = (r.x, r.y, r.right(), r.bottom());
    if l { x0 = (x0 + dx).min(x1 - min); }
    if rt { x1 = (x1 + dx).max(x0 + min); }
    if t { y0 = (y0 + dy).min(y1 - min); }
    if b { y1 = (y1 + dy).max(y0 + min); }
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// Resize a block turned `deg` degrees by dragging a handle `(dx, dy)` on
/// the slide. The drag is measured along the block's own axes and the edge
/// opposite the handle stays where it was on screen.
pub fn resize_rotated(r: Rect, deg: f64, edges: Edges, dx: f64, dy: f64, min: f64) -> Rect {
    if deg == 0.0 {
        return resize_rect(r, edges, dx, dy, min);
    }
    let (ldx, ldy) = rotate_vec((dx, dy), -deg);
    let local = resize_rect(Rect::new(0.0, 0.0, r.w, r.h), edges, ldx, ldy, min);
    let shift = rotate_vec((local.cx() - r.w / 2.0, local.cy() - r.h / 2.0), deg);
    let (cx, cy) = (r.cx() + shift.0, r.cy() + shift.1);
    Rect::new(cx - local.w / 2.0, cy - local.h / 2.0, local.w, local.h)
}

/// `r` swung `deg` degrees about `pivot`, its own turn left to the caller.
pub fn orbit(r: Rect, pivot: (f64, f64), deg: f64) -> Rect {
    let v = rotate_vec((r.cx() - pivot.0, r.cy() - pivot.1), deg);
    Rect::new(pivot.0 + v.0 - r.w / 2.0, pivot.1 + v.1 - r.h / 2.0, r.w, r.h)
}

/// Where `r` lands when the box `from` is stretched into the box `to`.
pub fn scale_rect(r: Rect, from: Rect, to: Rect) -> Rect {
    let sx = if from.w > 0.0 { to.w / from.w } else { 1.0 };
    let sy = if from.h > 0.0 { to.h / from.h } else { 1.0 };
    Rect::new(to.x + (r.x - from.x) * sx, to.y + (r.y - from.y) * sy, r.w * sx, r.h * sy)
}

// ---------------------------------------------------------------------------
// Smart guides and snapping
// ---------------------------------------------------------------------------

/// What a drag can snap to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Targets {
    /// Boxes whose edges and centres attract: other blocks and the slide.
    pub rects: Vec<Rect>,
    /// Grid spacing to snap to, if grid snapping is on.
    pub grid: Option<f64>,
    /// The author's guides: upright ones by x, flat ones by y.
    pub upright: Vec<f64>,
    pub flat: Vec<f64>,
}

/// A guide line drawn while snapped: a vertical line at x `at`, or a
/// horizontal one at y `at`, from `from` to `to` along the other axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Guide {
    pub vertical: bool,
    pub at: f64,
    pub from: f64,
    pub to: f64,
}

/// The three snap lines of a span: start, middle and end.
fn lines(start: f64, len: f64) -> [f64; 3] {
    [start, start + len / 2.0, start + len]
}

fn axis_lines(rects: &[Rect], vertical: bool) -> Vec<f64> {
    rects.iter().flat_map(|r| if vertical { lines(r.x, r.w) } else { lines(r.y, r.h) }).collect()
}

/// The smallest move that brings one of `points` onto one of `candidates`,
/// if any is within `threshold`.
fn nearest_move(points: &[f64], candidates: &[f64], threshold: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    for p in points {
        for c in candidates {
            let d = c - p;
            if d.abs() <= threshold && best.is_none_or(|b| d.abs() < b.abs()) {
                best = Some(d);
            }
        }
    }
    best
}

/// The grid lines nearest each of `points`.
fn grid_lines(points: &[f64], grid: Option<f64>) -> Vec<f64> {
    match grid {
        Some(g) if g > 0.0 => points.iter().map(|p| (p / g).round() * g).collect(),
        _ => Vec::new(),
    }
}

fn candidates(t: &Targets, vertical: bool, points: &[f64]) -> Vec<f64> {
    let mut c = axis_lines(&t.rects, vertical);
    c.extend(if vertical { &t.upright } else { &t.flat });
    c.extend(grid_lines(points, t.grid));
    c
}

/// The offset that snaps `moving` to the targets, and the guides showing
/// what it snapped to. `threshold` is in stage pixels.
pub fn snap_move(moving: Rect, t: &Targets, threshold: f64) -> (f64, f64, Vec<Guide>) {
    let xs = lines(moving.x, moving.w);
    let ys = lines(moving.y, moving.h);
    let dx = nearest_move(&xs, &candidates(t, true, &xs), threshold).unwrap_or(0.0);
    let dy = nearest_move(&ys, &candidates(t, false, &ys), threshold).unwrap_or(0.0);
    (dx, dy, guides_for(moving.translated(dx, dy), &t.rects))
}

/// Where a guide at `at` settles: on the nearest line of the slide, a block
/// or the grid, if one is within `threshold`.
pub fn snap_line(at: f64, vertical: bool, t: &Targets, threshold: f64) -> f64 {
    at + nearest_move(&[at], &candidates(t, vertical, &[at]), threshold).unwrap_or(0.0)
}

/// The adjusted drag `(dx, dy)` of a resize that snaps the moved edges of
/// `orig` to the targets, and the guides for the resulting box.
pub fn snap_resize(orig: Rect, edges: Edges, dx: f64, dy: f64, t: &Targets, threshold: f64, min: f64) -> (f64, f64, Vec<Guide>) {
    let (l, top, r, b) = edges;
    let adjust = |moved: bool, edge: f64, vertical: bool| {
        if !moved {
            return 0.0;
        }
        nearest_move(&[edge], &candidates(t, vertical, &[edge]), threshold).unwrap_or(0.0)
    };
    let ex = if l { orig.x + dx } else { orig.right() + dx };
    let ey = if top { orig.y + dy } else { orig.bottom() + dy };
    let dx = dx + adjust(l || r, ex, true);
    let dy = dy + adjust(top || b, ey, false);
    let snapped = resize_rect(orig, edges, dx, dy, min);
    (dx, dy, guides_for(snapped, &t.rects))
}

/// Guides for every line of `r` that sits on a line of one of `others`.
pub fn guides_for(r: Rect, others: &[Rect]) -> Vec<Guide> {
    let mut out: Vec<Guide> = Vec::new();
    let mut add = |g: Guide| {
        match out.iter_mut().find(|e| e.vertical == g.vertical && (e.at - g.at).abs() < ALIGNED) {
            Some(e) => {
                e.from = e.from.min(g.from);
                e.to = e.to.max(g.to);
            }
            None => out.push(g),
        }
    };
    for o in others {
        for a in lines(r.x, r.w) {
            if lines(o.x, o.w).iter().any(|b| (a - b).abs() < ALIGNED) {
                add(Guide { vertical: true, at: a, from: r.y.min(o.y), to: r.bottom().max(o.bottom()) });
            }
        }
        for a in lines(r.y, r.h) {
            if lines(o.y, o.h).iter().any(|b| (a - b).abs() < ALIGNED) {
                add(Guide { vertical: false, at: a, from: r.x.min(o.x), to: r.right().max(o.right()) });
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Align and distribute
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
}

/// A block id and how far to move it.
pub type Move = (Id, f64, f64);

/// How far each item moves to line up with `frame` (the selection's bounds,
/// or the slide). Items already in place are left out.
pub fn align(items: &[(Id, Rect)], how: Align, frame: Rect) -> Vec<Move> {
    items
        .iter()
        .filter_map(|(id, r)| {
            let (dx, dy) = match how {
                Align::Left => (frame.x - r.x, 0.0),
                Align::Center => (frame.cx() - r.cx(), 0.0),
                Align::Right => (frame.right() - r.right(), 0.0),
                Align::Top => (0.0, frame.y - r.y),
                Align::Middle => (0.0, frame.cy() - r.cy()),
                Align::Bottom => (0.0, frame.bottom() - r.bottom()),
            };
            (dx != 0.0 || dy != 0.0).then(|| (id.clone(), dx, dy))
        })
        .collect()
}

/// How far each item moves to leave equal gaps between neighbours, keeping
/// the outermost two where they are. Needs three or more items.
pub fn distribute(items: &[(Id, Rect)], horizontal: bool) -> Vec<Move> {
    if items.len() < 3 {
        return Vec::new();
    }
    let start: fn(&Rect) -> f64 = if horizontal { |r| r.x } else { |r| r.y };
    let len: fn(&Rect) -> f64 = if horizontal { |r| r.w } else { |r| r.h };
    let mut order: Vec<&(Id, Rect)> = items.iter().collect();
    order.sort_by(|a, b| (start(&a.1) + len(&a.1) / 2.0).total_cmp(&(start(&b.1) + len(&b.1) / 2.0)));
    let first = start(&order[0].1);
    let last = order.last().map(|(_, r)| start(r) + len(r)).unwrap_or(first);
    let widths: f64 = order.iter().map(|(_, r)| len(r)).sum();
    let gap = (last - first - widths) / (order.len() - 1) as f64;
    let mut at = first;
    let mut out = Vec::new();
    for (id, r) in order {
        let delta = at - start(r);
        if delta.abs() > 1e-9 {
            out.push(if horizontal { (id.clone(), delta, 0.0) } else { (id.clone(), 0.0, delta) });
        }
        at += len(r) + gap;
    }
    out
}

// ---------------------------------------------------------------------------
// Flip
// ---------------------------------------------------------------------------

/// `b` flipped horizontally or vertically. With a `group` box, the block
/// also swaps sides within it, as when the whole selection is flipped.
pub fn flipped(b: &Block, horizontal: bool, group: Option<Rect>) -> Block {
    let mut b = b.clone();
    if horizontal { b.base.flip_h = !b.base.flip_h } else { b.base.flip_v = !b.base.flip_v }
    // A mirror image turns the other way.
    b.base.rotation = (-b.base.rotation).rem_euclid(360.0);
    if let Some(g) = group {
        let r = block_rect(&b);
        let pos = if horizontal {
            Position { x: (2.0 * g.cx() - r.cx() - r.w / 2.0).round(), y: r.y }
        } else {
            Position { x: r.x, y: (2.0 * g.cy() - r.cy() - r.h / 2.0).round() }
        };
        b.base.position = pos;
        b.base.size = Size { width: r.w, height: r.h };
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u32) -> Id {
        Id::try_from(format!("00000000-0000-4000-8000-{n:012}")).unwrap()
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn rotated_bounds_grow_and_swap() {
        let r = Rect::new(0.0, 0.0, 100.0, 50.0);
        let q = rotated_bounds(r, 90.0);
        assert!(close(q.w, 50.0) && close(q.h, 100.0));
        // Same centre.
        assert!(close(q.cx(), 50.0) && close(q.cy(), 25.0));
        assert_eq!(rotated_bounds(r, 0.0), r);
        let d = rotated_bounds(Rect::new(0.0, 0.0, 10.0, 10.0), 45.0);
        assert!(close(d.w, 14.142135623730951));
    }

    #[test]
    fn marquee_selects_touching_blocks() {
        let items = vec![(id(1), Rect::new(0.0, 0.0, 10.0, 10.0)), (id(2), Rect::new(100.0, 100.0, 10.0, 10.0))];
        let m = Rect::from_points((50.0, 50.0), (5.0, 5.0));
        assert_eq!(marquee_hits(m, &items), vec![id(1)]);
        assert!(marquee_hits(Rect::new(20.0, 20.0, 5.0, 5.0), &items).is_empty());
    }

    #[test]
    fn angle_points_the_top_at_the_pointer() {
        let c = (100.0, 100.0);
        assert!(close(angle_to(c, (100.0, 0.0)), 0.0));
        assert!(close(angle_to(c, (200.0, 100.0)), 90.0));
        assert!(close(angle_to(c, (100.0, 200.0)), 180.0));
        assert!(close(angle_to(c, (0.0, 100.0)), 270.0));
    }

    #[test]
    fn angles_snap_to_steps() {
        assert!(close(snap_angle(37.0, 15.0), 30.0));
        assert!(close(snap_angle(38.0, 15.0), 45.0));
        assert!(close(snap_angle(359.0, 15.0), 0.0));
    }

    #[test]
    fn resize_respects_the_minimum() {
        let r = Rect::new(10.0, 10.0, 100.0, 50.0);
        let e = (false, false, true, false);
        assert_eq!(resize_rect(r, e, 20.0, 0.0, 4.0), Rect::new(10.0, 10.0, 120.0, 50.0));
        assert_eq!(resize_rect(r, e, -500.0, 0.0, 4.0).w, 4.0);
        let w = (true, false, false, false);
        let q = resize_rect(r, w, 500.0, 0.0, 4.0);
        assert!(close(q.right(), 110.0) && q.w == 4.0);
    }

    #[test]
    fn rotated_resize_keeps_the_far_edge_in_place() {
        // A 100x50 block turned a quarter: its east edge points down.
        let r = Rect::new(0.0, 0.0, 100.0, 50.0);
        let east = (false, false, true, false);
        let q = resize_rotated(r, 90.0, east, 0.0, 10.0, 4.0);
        assert!(close(q.w, 110.0) && close(q.h, 50.0));
        // The west edge's midpoint on screen: centre + turn(-w/2, 0).
        let far = |r: Rect| {
            let v = rotate_vec((-r.w / 2.0, 0.0), 90.0);
            (r.cx() + v.0, r.cy() + v.1)
        };
        let (a, b) = (far(r), far(q));
        assert!(close(a.0, b.0) && close(a.1, b.1));
        // Upright, it is the plain resize.
        assert_eq!(resize_rotated(r, 0.0, east, 10.0, 0.0, 4.0), resize_rect(r, east, 10.0, 0.0, 4.0));
    }

    #[test]
    fn orbiting_moves_the_centre_round_the_pivot() {
        let r = Rect::new(90.0, 0.0, 20.0, 20.0);
        // Centre (100, 10) about (100, 110) a half turn lands at (100, 210).
        let q = orbit(r, (100.0, 110.0), 180.0);
        assert!(close(q.cx(), 100.0) && close(q.cy(), 210.0) && q.w == 20.0);
        assert_eq!(orbit(r, (r.cx(), r.cy()), 77.0), r);
    }

    #[test]
    fn group_scaling_maps_proportionally() {
        let from = Rect::new(0.0, 0.0, 100.0, 100.0);
        let to = Rect::new(0.0, 0.0, 200.0, 50.0);
        let r = scale_rect(Rect::new(50.0, 50.0, 10.0, 10.0), from, to);
        assert_eq!(r, Rect::new(100.0, 25.0, 20.0, 5.0));
    }

    #[test]
    fn moving_snaps_to_edges_centres_and_the_slide() {
        let stage = Rect::new(0.0, 0.0, 1280.0, 720.0);
        let other = Rect::new(500.0, 100.0, 100.0, 100.0);
        let t = Targets { rects: vec![stage, other], grid: None, ..Targets::default() };
        // 3px short of the other block's left edge, 4px off the slide top.
        let (dx, dy, guides) = snap_move(Rect::new(497.0, 4.0, 50.0, 50.0), &t, 6.0);
        assert!(close(dx, 3.0) && close(dy, -4.0));
        assert!(guides.iter().any(|g| g.vertical && close(g.at, 500.0)));
        assert!(guides.iter().any(|g| !g.vertical && close(g.at, 0.0)));
        // The block's centre catches the slide's centre.
        let (dx, _, _) = snap_move(Rect::new(615.0, 300.0, 50.0, 50.0), &t, 6.0);
        assert!(close(dx, 0.0));
        let (dx, _, _) = snap_move(Rect::new(612.0, 300.0, 50.0, 50.0), &t, 6.0);
        assert!(close(dx, 3.0));
        // Out of range: no snap, no guide.
        let (dx, dy, guides) = snap_move(Rect::new(300.0, 300.0, 50.0, 50.0), &t, 6.0);
        assert_eq!((dx, dy), (0.0, 0.0));
        assert!(guides.is_empty());
    }

    #[test]
    fn the_authors_guides_attract_only_their_own_way() {
        let t = Targets { upright: vec![300.0], ..Targets::default() };
        let (dx, dy, _) = snap_move(Rect::new(297.0, 298.0, 40.0, 40.0), &t, 6.0);
        assert_eq!((dx, dy), (3.0, 0.0));
        assert_eq!(snap_line(296.0, true, &t, 6.0), 300.0);
        assert_eq!(snap_line(296.0, false, &t, 6.0), 296.0);
    }

    #[test]
    fn grid_snaps_when_nothing_else_is_near() {
        let t = Targets { rects: vec![], grid: Some(20.0), ..Targets::default() };
        let (dx, dy, _) = snap_move(Rect::new(43.0, 58.0, 30.0, 30.0), &t, 6.0);
        // The centre (58) is nearest a grid line (60).
        assert!(close(dx, 2.0) && close(dy, 2.0));
    }

    #[test]
    fn resizing_snaps_only_the_moved_edge() {
        let t = Targets { rects: vec![Rect::new(300.0, 0.0, 10.0, 10.0)], grid: None, ..Targets::default() };
        let orig = Rect::new(100.0, 100.0, 100.0, 100.0);
        // Dragging the east edge from 200 to 297: snaps to 300.
        let (dx, dy, g) = snap_resize(orig, (false, false, true, false), 97.0, 0.0, &t, 6.0, 4.0);
        assert!(close(dx, 100.0) && close(dy, 0.0));
        assert!(g.iter().any(|g| g.vertical && close(g.at, 300.0)));
        // The west edge stays free of it.
        let (dx, _, _) = snap_resize(orig, (true, false, false, false), 5.0, 0.0, &t, 6.0, 4.0);
        assert!(close(dx, 5.0));
    }

    #[test]
    fn align_moves_to_the_frame() {
        let items = vec![(id(1), Rect::new(0.0, 0.0, 10.0, 10.0)), (id(2), Rect::new(50.0, 20.0, 30.0, 10.0))];
        let frame = union_all(items.iter().map(|i| i.1)).unwrap();
        let left = align(&items, Align::Left, frame);
        assert_eq!(left, vec![(id(2), -50.0, 0.0)]);
        let right = align(&items, Align::Right, frame);
        assert_eq!(right, vec![(id(1), 70.0, 0.0)]);
        let mid = align(&items, Align::Middle, frame);
        assert_eq!(mid.len(), 2);
        let slide = Rect::new(0.0, 0.0, 200.0, 100.0);
        assert_eq!(align(&items[..1], Align::Center, slide), vec![(id(1), 95.0, 0.0)]);
        assert_eq!(align(&items[..1], Align::Bottom, slide), vec![(id(1), 0.0, 90.0)]);
    }

    #[test]
    fn distribute_equalises_gaps() {
        let items = vec![
            (id(1), Rect::new(0.0, 0.0, 10.0, 10.0)),
            (id(2), Rect::new(15.0, 0.0, 20.0, 10.0)),
            (id(3), Rect::new(90.0, 0.0, 10.0, 10.0)),
        ];
        // Gaps: (100 - 40) / 2 = 30.
        assert_eq!(distribute(&items, true), vec![(id(2), 25.0, 0.0)]);
        assert!(distribute(&items[..2], true).is_empty());
        // Order on screen, not in the list, decides who sits in the middle.
        let shuffled = vec![items[2].clone(), items[0].clone(), items[1].clone()];
        assert_eq!(distribute(&shuffled, true), vec![(id(2), 25.0, 0.0)]);
        assert!(distribute(&items, false).is_empty());
    }

    #[test]
    fn flipping_toggles_and_mirrors_in_a_group() {
        let mut b = Block::new(Position { x: 10.0, y: 10.0 }, Size { width: 20.0, height: 20.0 }, crate::editor::actions::new_shape(scormcraft_core::schema::ShapeKind::Rectangle));
        b.base.rotation = 30.0;
        let f = flipped(&b, true, None);
        assert!(f.base.flip_h && !f.base.flip_v);
        assert!(close(f.base.rotation, 330.0));
        assert_eq!(f.base.position, b.base.position);
        assert!(!flipped(&f, true, None).base.flip_h);
        // Within a group 0..100 wide, x=10..30 mirrors to 70..90.
        let g = flipped(&b, true, Some(Rect::new(0.0, 0.0, 100.0, 100.0)));
        assert_eq!(g.base.position, Position { x: 70.0, y: 10.0 });
        let v = flipped(&b, false, Some(Rect::new(0.0, 0.0, 100.0, 100.0)));
        assert_eq!(v.base.position, Position { x: 10.0, y: 70.0 });
    }
}
