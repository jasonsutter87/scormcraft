//! Storyline motion paths into SCORMCraft motion paths.
//!
//! A path is an object of its own on the slide (`linePath`, `customPath`)
//! that names the object it moves (`shapeG`). Its `loc` holds the path's
//! start (left, top) and end (right, bottom) as offsets from where the
//! object is authored, or, for a custom path, the box its points (`pts`,
//! 0..1 across that box) are drawn in. SCORMCraft keeps a path on the block
//! it moves, so paths are collected while the objects are converted and
//! attached to their blocks once every block exists.

use roxmltree::Node;
use scormcraft_core::schema::{Block, BlockKind, Easing, MotionPath, MotionPathType, Position, SlideLayer};
use scormcraft_core::Id;

use crate::ctx::{Scope, Shared};
use crate::shapes::timing;
use crate::xml::{attr, child, children, duration_ms, flag, guid, num};

/// Longest a path may take, in ms (the format's own limit).
const MAX_PATH_MS: f64 = 60_000.0;
/// Most points a custom path keeps.
const MAX_POINTS: usize = 200;
/// How long a path takes when the file says nothing, in ms.
const DEFAULT_PATH_MS: f64 = 1000.0;

/// A path found while converting objects, waiting for its block.
pub struct PendingPath<'d> {
    pub node: Node<'d, 'd>,
    pub id: Id,
}

/// Does this element make an object move?
pub fn is_path(tag: &str) -> bool {
    matches!(tag, "linePath" | "customPath" | "arcPath" | "circlePath" | "loopPath")
}

/// The motion paths that triggers start (`Move`): the file does not mark
/// them, but a path that a trigger runs waits for it instead of playing by
/// itself when its object appears.
pub fn triggered<'d>(root: Node<'d, 'd>) -> std::collections::HashSet<String> {
    root.descendants().filter(|n| n.is_element()).filter_map(|n| guid(n, "motionPathG")).map(str::to_owned).collect()
}

/// Note a path object found on a slide and give it its SCORMCraft id.
pub fn found<'d>(sc: &mut Scope<'d>, node: Node<'d, 'd>) {
    let id = Id::with_prefix("path");
    if let Some(g) = node.attribute("g") {
        sc.paths.insert(g.to_owned(), id.clone());
    }
    sc.path_nodes.push(PendingPath { node, id });
}

/// Put every path found on the block it moves. Paths whose object is not on
/// the slide are noted and dropped.
pub fn attach(sh: &mut Shared, sc: &mut Scope, blocks: &mut [Block], layers: &mut [SlideLayer]) {
    for p in std::mem::take(&mut sc.path_nodes) {
        let target = guid(p.node, "shapeG").and_then(|g| sc.shapes.get(g)).map(|placed| placed.id.clone());
        let triggered = p.node.attribute("g").is_some_and(|g| sc.triggered.contains(g));
        let tops = blocks.iter_mut().chain(layers.iter_mut().flat_map(|l| l.blocks.iter_mut()));
        let kept = target.is_some_and(|target| {
            let mut tops = tops;
            tops.any(|top| place(sh, top, &target, &p, triggered))
        });
        if !kept {
            sh.notes.count("motion paths for an object SCORMCraft doesn't have were skipped");
        }
    }
    // A trigger can only run a path that was kept.
    let kept: std::collections::HashSet<Id> = blocks.iter().chain(layers.iter().flat_map(|l| &l.blocks)).flat_map(paths_of).collect();
    sc.paths.retain(|_, id| kept.contains(id));
}

fn paths_of(b: &Block) -> Vec<Id> {
    let mut out = Vec::new();
    b.walk(&mut |x| out.extend(x.base.motion_paths.iter().map(|m| m.id.clone())));
    out
}

/// Add the path to `block` or the block below it that is `target`. True when
/// `target` was found.
fn place(sh: &mut Shared, block: &mut Block, target: &Id, p: &PendingPath, triggered: bool) -> bool {
    if block.base.id == *target {
        if block.base.motion_paths.len() >= 20 {
            sh.notes.count("motion paths beyond 20 on an object were skipped");
        } else if let Some(m) = convert(sh, p.node, &p.id, target, &block.base.position, triggered) {
            block.base.motion_paths.push(m);
        }
        return true;
    }
    let kids: &mut [Block] = match &mut block.kind {
        BlockKind::Group { children } | BlockKind::Container { children, .. } => children,
        _ => return false,
    };
    kids.iter_mut().any(|k| place(sh, k, target, p, triggered))
}

fn round2(v: f64) -> f64 {
    (v.clamp(-100_000.0, 100_000.0) * 100.0).round() / 100.0
}

/// One path. `at` is where its object sits, which a path that does not start
/// from the object is placed against.
pub fn convert(sh: &mut Shared, node: Node, id: &Id, object: &Id, at: &Position, triggered: bool) -> Option<MotionPath> {
    let tag = node.tag_name().name();
    let loc = child(node, "loc")?;
    let (l, t, r, b) = (num(loc, "l")?, num(loc, "t")?, num(loc, "r")?, num(loc, "b")?);
    let relative = flag(node, "relativeStart").unwrap_or(true);
    // Offsets from where the object is authored; a path that does not follow
    // the object is placed on the stage.
    let (ox, oy) = if relative { (0.0, 0.0) } else { (at.x, at.y) };
    let pos = |x: f64, y: f64| Position { x: round2(ox + x), y: round2(oy + y) };

    let kind = match tag {
        "customPath" => MotionPathType::Custom,
        "arcPath" => MotionPathType::Arc,
        "circlePath" => MotionPathType::Circle,
        "loopPath" => MotionPathType::Loop,
        _ => MotionPathType::Line,
    };
    let (start, end, points) = if kind == MotionPathType::Custom {
        let pts: Vec<(f64, f64)> = child(node, "pts")
            .map(|p| children(p, "pt").filter_map(|pt| Some((num(pt, "x")?, num(pt, "y")?))).collect())
            .unwrap_or_default();
        if pts.len() < 2 {
            sh.notes.count("curved motion paths with no points were skipped");
            return None;
        }
        if pts.len() > MAX_POINTS + 2 {
            sh.notes.count("motion paths with more than 200 points were skipped");
            return None;
        }
        let at_box = |(px, py): (f64, f64)| pos(l + px * (r - l), t + py * (b - t));
        let middle = pts[1..pts.len() - 1].iter().map(|p| at_box(*p)).collect::<Vec<_>>();
        (at_box(pts[0]), at_box(pts[pts.len() - 1]), (!middle.is_empty()).then_some(middle))
    } else {
        (pos(l, t), pos(r, b), None)
    };

    let duration = attr(node, "aniDur").and_then(duration_ms).unwrap_or(DEFAULT_PATH_MS).clamp(0.0, MAX_PATH_MS);
    let easing = match node.attribute("easingDir") {
        Some("none") => Easing::Linear,
        Some("in") => Easing::EaseIn,
        Some("out") => Easing::EaseOut,
        _ => Easing::EaseInOut,
    };
    // A path that nothing starts plays at its own place on the timeline.
    let start_time = if triggered { None } else { timing(node).map(|t| t.start_ms) };
    Some(MotionPath {
        id: id.clone(),
        object_id: object.clone(),
        kind,
        points,
        // Storyline draws its curve tool's path smoothly through the points;
        // its other custom paths (a square, say) keep their corners.
        smooth: kind == MotionPathType::Custom && node.attribute("pathType") == Some("curve"),
        start_position: Some(start),
        end_position: Some(end),
        start_time,
        duration,
        easing,
        reverse: flag(node, "reverse") == Some(true),
        auto_reverse: flag(node, "autoReverse") == Some(true),
        relative,
        orient_to_path: flag(node, "orientShape") == Some(true),
        on_trigger: triggered,
        overrides: None,
    })
}
