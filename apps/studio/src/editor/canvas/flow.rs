//! Blocks in a flow container have no stored position: the browser lays them
//! out. So the canvas reads where they landed from the DOM, in stage pixels,
//! and uses that for their hit areas, selection frames and drags. Dragging
//! one doesn't move it; it picks a new place in its container, shown by an
//! insertion bar.
//!
//! The browser calls are the same plain DOM reads `a11y` uses (the content
//! security policy forbids evaluating script text). Everything that decides
//! something is a pure function, unit tested natively.

use std::collections::BTreeMap;

use podium_core::schema::{Block, BlockKind, ContainerLayout};
use podium_core::Id;
use web_sys::wasm_bindgen::JsCast;

use super::geom::Rect;

/// Where each block on the stage is drawn, in stage pixels.
pub type Measured = BTreeMap<Id, Rect>;

/// Thickness of the insertion bar, in screen pixels.
const BAR_PX: f64 = 3.0;

/// A client-space box on the stage, in stage pixels. `origin` is the stage's
/// top-left in client pixels and `scale` its zoom.
pub fn to_stage(client: (f64, f64, f64, f64), origin: (f64, f64), scale: f64) -> Rect {
    let s = if scale > 0.0 { scale } else { 1.0 };
    Rect::new((client.0 - origin.0) / s, (client.1 - origin.1) / s, client.2 / s, client.3 / s)
}

/// Read every block's box from the page. Empty when the canvas isn't there.
pub fn measure(stage_width: f64) -> Measured {
    let mut out = Measured::new();
    let Some(stage) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.query_selector("main.canvas .canvas-stage").ok().flatten())
    else {
        return out;
    };
    let at = stage.get_bounding_client_rect();
    // The zoom is what the browser actually drew, whatever the canvas thinks.
    let scale = if stage_width > 0.0 { at.width() / stage_width } else { 1.0 };
    let Ok(list) = stage.query_selector_all("[data-id]") else { return out };
    for i in 0..list.length() {
        let Some(el) = list.item(i).and_then(|n| n.dyn_into::<web_sys::Element>().ok()) else { continue };
        let Some(id) = el.get_attribute("data-id").and_then(|s| Id::try_from(s).ok()) else { continue };
        let r = el.get_bounding_client_rect();
        out.insert(id, to_stage((r.left(), r.top(), r.width(), r.height()), (at.left(), at.top()), scale));
    }
    out
}

/// A block in a flow container, with what its drag needs.
#[derive(Debug, Clone, PartialEq)]
pub struct FlowHit {
    pub block: Block,
    /// Where it is drawn.
    pub rect: Rect,
    pub container: Id,
    pub layout: ContainerLayout,
    /// Its siblings (itself included) in order, where they are drawn.
    pub siblings: Vec<(Id, Rect)>,
}

/// Every block the canvas can hit, parents before children so a child's box
/// is on top of its container's: the layer's blocks, each followed by its
/// descendants in flow (those that have been measured).
pub fn hit_list(blocks: &[Block], measured: &Measured) -> Vec<(Block, Option<FlowHit>)> {
    let mut out = Vec::new();
    for b in blocks {
        out.push((b.clone(), None));
        push_flow_children(b, measured, &mut out);
    }
    out
}

fn push_flow_children(parent: &Block, measured: &Measured, out: &mut Vec<(Block, Option<FlowHit>)>) {
    let BlockKind::Container { layout, children, .. } = &parent.kind else { return };
    if !layout.is_flow() {
        return;
    }
    let siblings: Vec<(Id, Rect)> = children.iter().filter_map(|c| Some((c.id().clone(), *measured.get(c.id())?))).collect();
    for c in children {
        let Some(rect) = measured.get(c.id()).copied() else { continue };
        let hit = FlowHit { block: c.clone(), rect, container: parent.id().clone(), layout: *layout, siblings: siblings.clone() };
        out.push((c.clone(), Some(hit)));
        push_flow_children(c, measured, out);
    }
}

/// Whether any block in `blocks` is a flow container, however deep: when
/// none is, there is nothing to measure.
pub fn has_flow(blocks: &[Block]) -> bool {
    blocks.iter().any(|b| match &b.kind {
        BlockKind::Container { layout, children, .. } => layout.is_flow() || has_flow(children),
        BlockKind::Group { children } => has_flow(children),
        _ => false,
    })
}

/// Where dropping a dragged child at `pointer` (stage pixels) would put it:
/// its index among its siblings once it is lifted out, and the insertion bar
/// to draw. `thickness` is the bar's width in stage pixels. `None` when the
/// child has no sibling to go before or after.
pub fn drop_target(
    layout: ContainerLayout,
    siblings: &[(Id, Rect)],
    dragged: &Id,
    pointer: (f64, f64),
    thickness: f64,
) -> Option<(usize, Rect)> {
    let others: Vec<Rect> = siblings.iter().filter(|(id, _)| id != dragged).map(|(_, r)| *r).collect();
    if others.is_empty() {
        return None;
    }
    // A sibling is passed once the pointer is beyond its middle in reading
    // order: below a row of items, or past the centre of one in its row.
    let passed = |r: &Rect| match layout {
        ContainerLayout::Column => pointer.1 > r.cy(),
        _ => pointer.1 > r.bottom() || (pointer.1 >= r.y && pointer.0 > r.cx()),
    };
    let index = others.iter().position(|r| !passed(r)).unwrap_or(others.len());
    let horizontal_flow = layout != ContainerLayout::Column;
    let bar = match others.get(index) {
        // Before a sibling: on its leading edge.
        Some(r) if horizontal_flow => Rect::new(r.x - thickness / 2.0, r.y, thickness, r.h),
        Some(r) => Rect::new(r.x, r.y - thickness / 2.0, r.w, thickness),
        // After the last one: on its trailing edge.
        None => {
            let r = others[others.len() - 1];
            if horizontal_flow {
                Rect::new(r.right() - thickness / 2.0, r.y, thickness, r.h)
            } else {
                Rect::new(r.x, r.bottom() - thickness / 2.0, r.w, thickness)
            }
        }
    };
    Some((index, bar))
}

/// The insertion bar's thickness in stage pixels at `scale`.
pub fn bar_thickness(scale: f64) -> f64 {
    BAR_PX / scale
}

#[cfg(test)]
mod tests {
    use super::*;
    use podium_core::schema::{Position, Size};

    fn id(n: u32) -> Id {
        Id::try_from(format!("{n:08x}-0000-4000-8000-000000000000")).unwrap()
    }

    fn rects(layout: ContainerLayout) -> Vec<(Id, Rect)> {
        match layout {
            // Three 100x40 children in a row, 20 apart.
            ContainerLayout::Row => (0..3).map(|i| (id(i + 1), Rect::new(i as f64 * 120.0, 0.0, 100.0, 40.0))).collect(),
            _ => (0..3).map(|i| (id(i + 1), Rect::new(0.0, i as f64 * 60.0, 100.0, 40.0))).collect(),
        }
    }

    #[test]
    fn client_boxes_become_stage_boxes_at_any_zoom() {
        let r = to_stage((150.0, 120.0, 100.0, 50.0), (50.0, 20.0), 0.5);
        assert_eq!((r.x, r.y, r.w, r.h), (200.0, 200.0, 200.0, 100.0));
        assert_eq!(to_stage((10.0, 10.0, 4.0, 4.0), (0.0, 0.0), 0.0).w, 4.0, "a zero zoom doesn't divide by zero");
    }

    #[test]
    fn a_row_drop_goes_before_the_first_item_whose_middle_is_ahead() {
        let row = rects(ContainerLayout::Row);
        let at = |x: f64| drop_target(ContainerLayout::Row, &row, &id(1), (x, 20.0), 4.0).unwrap().0;
        // Dragging the first item: the others sit at 120..220 and 240..340.
        assert_eq!(at(10.0), 0);
        assert_eq!(at(200.0), 1, "past the second item's middle (170)");
        assert_eq!(at(280.0), 1, "before the third item's middle (290)");
        assert_eq!(at(300.0), 2);
        assert_eq!(at(400.0), 2, "after the last");
        let (_, bar) = drop_target(ContainerLayout::Row, &row, &id(1), (400.0, 20.0), 4.0).unwrap();
        assert_eq!((bar.x, bar.y, bar.w, bar.h), (338.0, 0.0, 4.0, 40.0));
        let (_, bar) = drop_target(ContainerLayout::Row, &row, &id(1), (10.0, 20.0), 4.0).unwrap();
        assert_eq!((bar.x, bar.w), (118.0, 4.0));
    }

    #[test]
    fn a_column_drop_follows_the_pointers_height() {
        let col = rects(ContainerLayout::Column);
        let at = |y: f64| drop_target(ContainerLayout::Column, &col, &id(3), (50.0, y), 4.0).unwrap().0;
        assert_eq!(at(-10.0), 0);
        assert_eq!(at(45.0), 1);
        assert_eq!(at(500.0), 2);
        let (_, bar) = drop_target(ContainerLayout::Column, &col, &id(3), (50.0, 0.0), 4.0).unwrap();
        assert_eq!((bar.x, bar.y, bar.w, bar.h), (0.0, -2.0, 100.0, 4.0));
    }

    #[test]
    fn a_wrapped_row_reads_left_to_right_then_down() {
        // Two lines of two.
        let wrapped = vec![
            (id(1), Rect::new(0.0, 0.0, 100.0, 40.0)),
            (id(2), Rect::new(120.0, 0.0, 100.0, 40.0)),
            (id(3), Rect::new(0.0, 60.0, 100.0, 40.0)),
            (id(4), Rect::new(120.0, 60.0, 100.0, 40.0)),
        ];
        let at = |p: (f64, f64)| drop_target(ContainerLayout::Row, &wrapped, &id(1), p, 4.0).unwrap().0;
        assert_eq!(at((200.0, 10.0)), 1, "right of item 2's middle on the first line");
        assert_eq!(at((10.0, 70.0)), 1, "left half of the second line, before item 3");
        assert_eq!(at((200.0, 80.0)), 3);
        assert_eq!(at((200.0, 200.0)), 3, "below everything");
    }

    #[test]
    fn a_lone_child_has_nowhere_to_go() {
        let one = vec![(id(1), Rect::new(0.0, 0.0, 10.0, 10.0))];
        assert!(drop_target(ContainerLayout::Row, &one, &id(1), (5.0, 5.0), 4.0).is_none());
    }

    fn container(n: u32, layout: &str, children: Vec<Block>) -> Block {
        let mut b: Block = serde_json::from_value(serde_json::json!({
            "id": id(n), "type": "container", "layout": layout,
            "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 100 },
        }))
        .unwrap();
        if let BlockKind::Container { children: c, .. } = &mut b.kind {
            *c = children;
        }
        b
    }

    fn leaf(n: u32) -> Block {
        Block::new(Position::default(), Size { width: 1.0, height: 1.0 }, crate::editor::actions::new_shape(podium_core::schema::ShapeKind::Circle))
            .with_id(id(n))
    }

    trait WithId {
        fn with_id(self, id: Id) -> Self;
    }
    impl WithId for Block {
        fn with_id(mut self, id: Id) -> Self {
            self.base.id = id;
            self
        }
    }

    #[test]
    fn hits_list_parents_before_their_children_and_skip_the_unmeasured() {
        let inner = container(20, "column", vec![leaf(21), leaf(22)]);
        let free = container(30, "free", vec![leaf(31)]);
        let tree = vec![container(10, "row", vec![leaf(11), inner, leaf(12)]), free, leaf(40)];
        let mut m = Measured::new();
        for (n, x) in [(11, 0.0), (20, 50.0), (21, 50.0), (22, 50.0), (31, 0.0)] {
            m.insert(id(n), Rect::new(x, 0.0, 10.0, 10.0));
        }
        let hits = hit_list(&tree, &m);
        let ids: Vec<u32> = hits.iter().map(|(b, _)| u32::from_str_radix(&b.id().as_str()[..8], 16).unwrap()).collect();
        assert_eq!(ids, [10, 11, 20, 21, 22, 30, 40], "12 was never measured; 31 is in a free container");
        let (_, hit) = &hits[1];
        let hit = hit.as_ref().unwrap();
        assert_eq!((hit.container.clone(), hit.layout, hit.siblings.len()), (id(10), ContainerLayout::Row, 2));
        assert!(hits[0].1.is_none() && hits[5].1.is_none());
        assert!(has_flow(&tree) && !has_flow(&[leaf(1)]));
    }
}
