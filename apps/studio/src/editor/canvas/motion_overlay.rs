//! Motion paths drawn on the canvas for the selected block, using the
//! player's own `path_point` so editor and player agree. Drag the end point
//! to retarget the path; on a custom path drag the bend points, double-click
//! the line to add one, and press Delete on a selected one to remove it.
//! Edits are one undo step per drag.

use std::rc::Rc;

use dioxus::prelude::*;
use scormcraft_core::schema::{Block, MotionPath, MotionPathType, Position};
use scormcraft_core::Id;
use scormcraft_edit::{find_block, Op};
use scormcraft_render::motion::path_point;

use super::geom::block_rect;
use super::{Drag, DragKind};
use crate::editor::Doc;
use crate::i18n::tr;

/// Points sampled along a path to draw it.
const SAMPLES: usize = 64;
/// Diameter of a path handle on screen, in pixels.
const HANDLE_PX: f64 = 12.0;

type Pt = (f64, f64);

// ---------------------------------------------------------------------------
// Geometry (offsets are from the block's own position, as `path_point`'s)
// ---------------------------------------------------------------------------

/// Where the path starts and ends, as offsets. Mirrors `path_point`'s reading
/// of `start_position`, `end_position` and `relative`.
pub fn endpoints(m: &MotionPath, block: &Block) -> (Pt, Pt) {
    let origin = if m.relative { (0.0, 0.0) } else { (block.base.position.x, block.base.position.y) };
    let at = |q: &Position| (q.x - origin.0, q.y - origin.1);
    let a = m.start_position.as_ref().map(at).unwrap_or((0.0, 0.0));
    let b = m.end_position.as_ref().map(at).unwrap_or((a.0 + 100.0, a.1));
    (a, b)
}

/// A custom path's bend points, as offsets.
pub fn bends(m: &MotionPath, block: &Block) -> Vec<Pt> {
    if m.kind != MotionPathType::Custom {
        return Vec::new();
    }
    let origin = if m.relative { (0.0, 0.0) } else { (block.base.position.x, block.base.position.y) };
    m.points.iter().flatten().map(|q| (q.x - origin.0, q.y - origin.1)).collect()
}

/// The path as a polyline of offsets, exactly as the player walks it.
pub fn sample(m: &MotionPath, block: &Block) -> Vec<Pt> {
    (0..=SAMPLES).map(|i| path_point(m, block, i as f64 / SAMPLES as f64)).collect()
}

/// The position to store for a point `offset` from the block.
pub fn stored(m: &MotionPath, block: &Block, offset: Pt) -> Position {
    let origin = if m.relative { (0.0, 0.0) } else { (block.base.position.x, block.base.position.y) };
    Position { x: (offset.0 + origin.0).round(), y: (offset.1 + origin.1).round() }
}

/// The offset of a point on the slide from the block, measured from the
/// block's centre (which is where paths are drawn from).
fn offset_of(block: &Block, stage_point: Pt) -> Pt {
    let r = block_rect(block);
    (stage_point.0 - r.cx(), stage_point.1 - r.cy())
}

/// The leg of the polyline `poly` nearest `p`, and the closest point on it.
pub fn nearest_segment(poly: &[Pt], p: Pt) -> Option<(usize, Pt)> {
    poly.windows(2)
        .enumerate()
        .map(|(i, w)| {
            let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 0.0 { (((p.0 - w[0].0) * dx + (p.1 - w[0].1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let q = (w[0].0 + dx * t, w[0].1 + dy * t);
            (i, q, (p.0 - q.0).hypot(p.1 - q.1))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(i, q, _)| (i, q))
}

/// The corner points of a custom path: start, bends, end.
fn corners(m: &MotionPath, block: &Block) -> Vec<Pt> {
    let (a, b) = endpoints(m, block);
    let mut v = vec![a];
    v.extend(bends(m, block));
    v.push(b);
    v
}

// ---------------------------------------------------------------------------
// Edits
// ---------------------------------------------------------------------------

fn edit_path(doc: Doc, block: &Id, path: &Id, key: &str, f: impl FnOnce(&mut MotionPath, &Block)) {
    let Some(current) = find_block(&doc.course.peek(), block).cloned() else { return };
    let mut next = current.clone();
    if let Some(p) = next.base.motion_paths.iter_mut().find(|p| &p.id == path) {
        f(p, &current);
    }
    if next != current {
        doc.edit(Op::ReplaceBlock { block: next }, Some(key));
    }
}

/// Apply a path drag with the pointer now at `pointer` on the slide.
pub fn drag_path(doc: Doc, d: &Drag, pointer: Pt) {
    let Some(block) = d.originals.first() else { return };
    let (path, bend) = match &d.kind {
        DragKind::PathEnd(p) => (p, None),
        DragKind::PathBend(p, i) => (p, Some(*i)),
        _ => return,
    };
    let at = offset_of(block, pointer);
    edit_path(doc, block.id(), path, &d.key, |m, b| {
        let pos = stored(m, b, at);
        match bend {
            None => m.end_position = Some(pos),
            Some(i) => {
                if let Some(slot) = m.points.as_mut().and_then(|v| v.get_mut(i)) {
                    *slot = pos;
                }
            }
        }
    });
}

/// Add a bend at `stage_point` on the leg of the custom path nearest it.
fn add_bend(doc: Doc, block: &Id, path: &Id, stage_point: Pt) {
    edit_path(doc, block, path, &format!("bend-add-{path}"), |m, b| {
        let at = offset_of(b, stage_point);
        let Some((leg, _)) = nearest_segment(&corners(m, b), at) else { return };
        let bend = stored(m, b, at);
        let points = m.points.get_or_insert_with(Vec::new);
        points.insert(leg.min(points.len()), bend);
    });
    doc.seal();
}

/// Remove bend `index` of a custom path.
pub fn remove_bend(doc: Doc, block: &Id, path: &Id, index: usize) {
    edit_path(doc, block, path, &format!("bend-del-{path}"), |m, _| {
        if let Some(points) = m.points.as_mut().filter(|v| index < v.len()) {
            points.remove(index);
        }
    });
    doc.seal();
}

// ---------------------------------------------------------------------------
// View
// ---------------------------------------------------------------------------

/// Every motion path of the selected `block`.
#[component]
pub fn MotionOverlay(
    block: Block,
    scale: f64,
    drag: Signal<Option<Drag>>,
    bend: Signal<Option<(Id, usize)>>,
    overlay: Signal<Option<Rc<MountedData>>>,
) -> Element {
    rsx! {
        for path in block.base.motion_paths.iter() {
            PathView { key: "{path.id}", block: block.clone(), path: path.clone(), scale, drag, bend, overlay }
        }
    }
}

/// A round handle centred on `at` (stage pixels), `HANDLE_PX` across on screen.
fn handle_style(at: Pt, scale: f64) -> String {
    let d = HANDLE_PX / scale;
    format!("left:{}px;top:{}px;width:{d}px;height:{d}px;border-width:{}px;", at.0 - d / 2.0, at.1 - d / 2.0, 1.5 / scale)
}

/// Start dragging a path handle centred at `handle_at` (stage pixels).
fn begin_drag(mut drag: Signal<Option<Drag>>, block: &Block, scale: f64, e: PointerEvent, handle_at: Pt, kind: DragKind) {
    e.stop_propagation();
    if e.trigger_button() == Some(dioxus::html::input_data::MouseButton::Secondary) {
        return;
    }
    let d = HANDLE_PX / scale;
    let local = e.element_coordinates();
    let anchor = (handle_at.0 - d / 2.0 + local.x, handle_at.1 - d / 2.0 + local.y);
    let p = e.client_coordinates();
    let key = match &kind {
        DragKind::PathBend(path, i) => format!("path-bend-{path}-{i}"),
        DragKind::PathEnd(path) => format!("path-end-{path}"),
        _ => String::new(),
    };
    drag.set(Some(Drag { kind, start: (p.x, p.y), anchor, originals: vec![block.clone()], key }));
}

#[component]
fn PathView(
    block: Block,
    path: MotionPath,
    scale: f64,
    drag: Signal<Option<Drag>>,
    bend: Signal<Option<(Id, usize)>>,
    overlay: Signal<Option<Rc<MountedData>>>,
) -> Element {
    let doc = use_context::<Doc>();
    let r = block_rect(&block);
    let centre = (r.cx(), r.cy());
    let abs = |o: Pt| (centre.0 + o.0, centre.1 + o.1);
    let line: String = sample(&path, &block)
        .into_iter()
        .map(abs)
        .map(|(x, y)| format!("{x:.1},{y:.1}"))
        .collect::<Vec<_>>()
        .join(" ");
    let (start, end) = endpoints(&path, &block);
    let (start, end) = (abs(start), abs(end));
    let ghost = path_point(&path, &block, 1.0);
    let ghost_style = format!(
        "left:{}px;top:{}px;width:{}px;height:{}px;transform:rotate({}deg);border-width:{}px;",
        r.x + ghost.0, r.y + ghost.1, r.w, r.h, block.base.rotation, 1.5 / scale
    );
    let custom = path.kind == MotionPathType::Custom;
    let (dash, thick, hit) = (6.0 / scale, 2.0 / scale, 14.0 / scale);
    let selected_bend = bend().filter(|(p, _)| p == &path.id).map(|(_, i)| i);

    let (block_id, path_id) = (block.id().clone(), path.id.clone());
    let end_kind = DragKind::PathEnd(path.id.clone());
    let end_block = block.clone();
    
    rsx! {
        svg { class: "motion-svg", width: "1", height: "1",
            polyline { class: "motion-line", points: "{line}", stroke_width: "{thick}", stroke_dasharray: "{dash} {dash * 0.7}" }
            if custom {
                polyline {
                    class: "motion-hit",
                    points: "{line}",
                    stroke_width: "{hit}",
                    ondoubleclick: move |e: MouseEvent| {
                        e.stop_propagation();
                        let client = e.client_coordinates();
                        let (block_id, path_id) = (block_id.clone(), path_id.clone());
                        spawn(async move {
                            let Some(area) = overlay.peek().clone() else { return };
                            let Ok(origin) = area.get_client_rect().await else { return };
                            let at = ((client.x - origin.origin.x) / scale, (client.y - origin.origin.y) / scale);
                            add_bend(doc, &block_id, &path_id, at);
                        });
                    },
                }
            }
            circle { class: "motion-start", cx: "{start.0}", cy: "{start.1}", r: "{3.5 / scale}" }
        }
        div { class: "motion-ghost", style: "{ghost_style}" }
        if custom {
            for (i, o) in bends(&path, &block).into_iter().enumerate() {
                {
                    let at = abs(o);
                    let block = block.clone();
                    let id = path.id.clone();
                    rsx! {
                        div {
                            key: "{id}-{i}",
                            class: if selected_bend == Some(i) { "motion-handle bend selected" } else { "motion-handle bend" },
                            "aria-hidden": "true",
                            style: "{handle_style(at, scale)}",
                            title: tr("Bend point. Drag to move, Delete to remove"),
                            onpointerdown: move |e: PointerEvent| {
                                bend.set(Some((id.clone(), i)));
                                begin_drag(drag, &block, scale, e, at, DragKind::PathBend(id.clone(), i));
                            },
                        }
                    }
                }
            }
        }
        div {
            class: "motion-handle end",
            // Pointer-only: the Animation pane has the end point's X and Y.
            "aria-hidden": "true",
            style: "{handle_style(end, scale)}",
            title: tr("End of the path. Drag to move"),
            onpointerdown: move |e: PointerEvent| begin_drag(drag, &end_block, scale, e, end, end_kind.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scormcraft_core::schema::{ShapeKind, Size};

    fn block() -> Block {
        Block::new(Position { x: 100.0, y: 50.0 }, Size { width: 40.0, height: 20.0 }, crate::editor::actions::new_shape(ShapeKind::Rectangle))
    }

    fn path(kind: &str, extra: serde_json::Value) -> MotionPath {
        let mut v = serde_json::json!({
            "id": Id::new().to_string(), "objectId": Id::new().to_string(), "type": kind,
            "endPosition": { "x": 200, "y": 0 }
        });
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(v).unwrap()
    }

    fn near(a: Pt, b: Pt) -> bool {
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
    }

    #[test]
    fn the_sampled_line_runs_from_start_to_end() {
        let (b, m) = (block(), path("line", serde_json::json!({})));
        let pts = sample(&m, &b);
        assert_eq!(pts.len(), SAMPLES + 1);
        assert!(near(pts[0], (0.0, 0.0)) && near(*pts.last().unwrap(), (200.0, 0.0)));
        let (a, e) = endpoints(&m, &b);
        assert!(near(a, (0.0, 0.0)) && near(e, (200.0, 0.0)));
    }

    #[test]
    fn absolute_paths_are_offsets_from_the_block() {
        let b = block();
        let m = path("line", serde_json::json!({ "relative": false, "endPosition": { "x": 300, "y": 50 } }));
        // The block's top-left goes from (100, 50) to (300, 50).
        let (_, e) = endpoints(&m, &b);
        assert!(near(e, (200.0, 0.0)));
        assert_eq!(stored(&m, &b, (200.0, 0.0)), Position { x: 300.0, y: 50.0 });
        let rel = path("line", serde_json::json!({}));
        assert_eq!(stored(&rel, &b, (12.4, -3.6)), Position { x: 12.0, y: -4.0 });
    }

    #[test]
    fn custom_paths_pass_through_their_bends() {
        let b = block();
        let m = path("custom", serde_json::json!({ "points": [{ "x": 100, "y": -80 }] }));
        assert_eq!(bends(&m, &b), vec![(100.0, -80.0)]);
        assert!(bends(&path("line", serde_json::json!({})), &b).is_empty());
        let pts = sample(&m, &b);
        assert!(pts.iter().any(|p| (p.0 - 100.0).abs() < 8.0 && (p.1 + 80.0).abs() < 8.0));
        assert_eq!(corners(&m, &b).len(), 3);
    }

    #[test]
    fn a_new_bend_goes_on_the_nearest_leg() {
        let poly = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)];
        let (leg, at) = nearest_segment(&poly, (50.0, 10.0)).unwrap();
        assert_eq!(leg, 0);
        assert!(near(at, (50.0, 0.0)));
        assert_eq!(nearest_segment(&poly, (110.0, 60.0)).unwrap().0, 1);
        // Beyond the end clamps to it.
        assert!(near(nearest_segment(&poly[..2], (500.0, 0.0)).unwrap().1, (100.0, 0.0)));
        assert!(nearest_segment(&poly[..1], (0.0, 0.0)).is_none());
    }

    #[test]
    fn offsets_are_measured_from_the_block_centre() {
        // Centre is (120, 60).
        assert!(near(offset_of(&block(), (170.0, 40.0)), (50.0, -20.0)));
    }
}
