//! Editing flow layout: the containers a slide is built from, and the blocks
//! inside them. A block in a flow container has no stored position, so
//! "moving" it means changing its place in the container, and resizing it
//! means giving it a fixed size. These are plain functions over the course,
//! so the canvas, the keyboard, the Format pane and the menus share them.

use scormcraft_core::schema::{
    Block, BlockKind, ContainerLayout, Course, FlowAlign, FlowItem, Position, Size, Sizing, Track, MAX_FLOW_PX,
};
use scormcraft_core::Id;
use scormcraft_edit::{find_block, locate, Op, Parent};

/// Smallest fixed size a resize can set, in stage pixels.
pub const MIN_FIXED: f64 = 4.0;
/// Gap a new stack starts with, and the fallback when wrapping blocks that
/// have none to measure.
const GAP: f64 = 16.0;

/// A block's place in the flow container that holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct FlowSlot {
    pub container: Id,
    pub layout: ContainerLayout,
    pub index: usize,
    pub count: usize,
}

/// Where `id` sits in its flow container, or `None` if it is anywhere else
/// (on the slide, in a free container or a group).
pub fn flow_slot(course: &Course, id: &Id) -> Option<FlowSlot> {
    let (Parent::Block(container), index) = locate(course, id)? else { return None };
    let BlockKind::Container { layout, children, .. } = &find_block(course, &container)?.kind else { return None };
    layout.is_flow().then_some(FlowSlot { container, layout: *layout, index, count: children.len() })
}

/// Where a block inserted now goes: at the end of the selected flow
/// container, if one block is selected and it is one. Otherwise `None`, and
/// the block goes on the slide.
pub fn insert_target(course: &Course, selection: &[Id]) -> Option<(Parent, usize)> {
    let [id] = selection else { return None };
    match &find_block(course, id)?.kind {
        BlockKind::Container { layout, children, .. } if layout.is_flow() => Some((Parent::Block(id.clone()), children.len())),
        _ => None,
    }
}

/// How a block added to a flow container sizes itself: it shares the width,
/// and text is as tall as its words. Kept at its own fixed size, a row would
/// soon overflow its container.
pub fn new_child_sizing(kind: &BlockKind) -> FlowItem {
    let text = matches!(kind, BlockKind::Text { .. });
    FlowItem { width: Some(Sizing::Fill), height: text.then_some(Sizing::Hug), ..FlowItem::default() }
}

/// Which way to move a block in its container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shift {
    Earlier,
    Later,
    First,
    Last,
}

/// The op that moves flow child `id` as asked, or `None` if it can't move
/// that way (it is not in flow, or already at that end).
pub fn reorder_op(course: &Course, id: &Id, how: Shift) -> Option<Op> {
    let slot = flow_slot(course, id)?;
    let to = match how {
        Shift::Earlier => slot.index.saturating_sub(1),
        Shift::Later => (slot.index + 1).min(slot.count - 1),
        Shift::First => 0,
        Shift::Last => slot.count - 1,
    };
    move_to_op(course, id, to)
}

/// The op that puts flow child `id` at `index` among its container's
/// children (counted without it), or `None` if it is there already.
pub fn move_to_op(course: &Course, id: &Id, index: usize) -> Option<Op> {
    let slot = flow_slot(course, id)?;
    let index = index.min(slot.count - 1);
    (index != slot.index).then(|| Op::MoveBlock { id: id.clone(), parent: Parent::Block(slot.container), index })
}

/// The op that puts flow child `id` just before its sibling `before`, or last
/// when that is `None`. `None` if `before` isn't a sibling or nothing changes.
pub fn move_before_op(course: &Course, id: &Id, before: Option<&Id>) -> Option<Op> {
    let slot = flow_slot(course, id)?;
    let BlockKind::Container { children, .. } = &find_block(course, &slot.container)?.kind else { return None };
    let rest: Vec<&Id> = children.iter().map(|b| b.id()).filter(|c| *c != id).collect();
    let to = match before {
        Some(b) => rest.iter().position(|c| *c == b)?,
        None => rest.len(),
    };
    move_to_op(course, id, to)
}

/// `b` with fixed size(s) set, for a resize in flow. Growing along the
/// container's main axis would fight a fixed size, so `grow` is cleared there.
pub fn with_fixed_size(b: &Block, parent: ContainerLayout, width: Option<f64>, height: Option<f64>) -> Block {
    let clamp = |v: f64| Sizing::Fixed(v.round().clamp(MIN_FIXED, MAX_FLOW_PX));
    let mut b = b.clone();
    let item = b.base.flow.get_or_insert_with(FlowItem::default);
    if let Some(w) = width {
        item.width = Some(clamp(w));
        if parent == ContainerLayout::Row {
            item.grow = None;
        }
    }
    if let Some(h) = height {
        item.height = Some(clamp(h));
        if parent == ContainerLayout::Column {
            item.grow = None;
        }
    }
    b
}

/// What a flow child's width is when it sets none: its `size` as a fixed
/// width, except in a grid, where it fills its cell (see `FlowItem`).
pub fn effective_width(b: &Block, parent: ContainerLayout) -> Sizing {
    b.base.flow.as_ref().and_then(|f| f.width).unwrap_or(if parent == ContainerLayout::Grid {
        Sizing::Fill
    } else {
        Sizing::Fixed(b.base.size.width)
    })
}

/// What a flow child's height is when it sets none.
pub fn effective_height(b: &Block) -> Sizing {
    b.base.flow.as_ref().and_then(|f| f.height).unwrap_or(Sizing::Fixed(b.base.size.height))
}

// ---------------------------------------------------------------------------
// New containers
// ---------------------------------------------------------------------------

/// An empty container of `layout` and the size it is inserted at.
pub fn new_container(layout: ContainerLayout) -> (BlockKind, Size) {
    let (columns, size) = match layout {
        ContainerLayout::Grid => (Some(vec![Track::Fr(1.0); 3]), Size { width: 720.0, height: 300.0 }),
        ContainerLayout::Column => (None, Size { width: 320.0, height: 400.0 }),
        _ => (None, Size { width: 640.0, height: 200.0 }),
    };
    let kind = BlockKind::Container {
        layout,
        cols: 12,
        gutter: GAP,
        padding: GAP,
        children: Vec::new(),
        gap: Some(GAP),
        row_gap: None,
        column_gap: None,
        padding_sides: None,
        align: None,
        justify: None,
        wrap: false,
        columns,
        clip_content: false,
    };
    (kind, size)
}

/// The box of a block as stored, for ordering and measuring a selection
/// that is about to be wrapped. Rotation is ignored.
fn boxed(b: &Block) -> (f64, f64, f64, f64) {
    (b.base.position.x, b.base.position.y, b.base.size.width, b.base.size.height)
}

/// How a stack should align `items` on the cross axis so they keep looking
/// the way they do now: tops (or lefts) together, or centred on a line.
fn cross_align(items: &[(f64, f64, f64, f64)], row: bool) -> FlowAlign {
    let (start, size): (Vec<f64>, Vec<f64>) = items.iter().map(|&(x, y, w, h)| if row { (y, h) } else { (x, w) }).unzip();
    let near = |a: f64, b: f64| (a - b).abs() < 1.0;
    if start.windows(2).all(|p| near(p[0], p[1])) {
        FlowAlign::Start
    } else if start.iter().zip(&size).map(|(s, z)| s + z / 2.0).collect::<Vec<_>>().windows(2).all(|p| near(p[0], p[1])) {
        FlowAlign::Center
    } else {
        FlowAlign::Start
    }
}

/// The op that wraps `ids` in a new row or column, ordered by where they sit
/// now (left to right, or top to bottom). The blocks keep their ids, so
/// triggers and timelines that point at them still do. The stack takes the
/// spacing between them as its `gap`. Needs blocks that share a parent.
pub fn wrap_op(course: &Course, ids: &[Id], layout: ContainerLayout) -> Option<Op> {
    let row = match layout {
        ContainerLayout::Row => true,
        ContainerLayout::Column => false,
        _ => return None,
    };
    let places: Vec<(Parent, usize)> = ids.iter().map(|i| locate(course, i)).collect::<Option<_>>()?;
    let (parent, first) = places.first().cloned()?;
    if places.iter().any(|(p, _)| *p != parent) {
        return None;
    }
    let in_flow = flow_slot(course, &ids[0]).is_some();
    let mut picked: Vec<(&Block, usize)> =
        ids.iter().zip(&places).map(|(i, (_, at))| Some((find_block(course, i)?, *at))).collect::<Option<_>>()?;
    if in_flow {
        // Flow children have no position; their order is their place.
        picked.sort_by_key(|(_, at)| *at);
    } else if row {
        picked.sort_by(|a, b| boxed(a.0).0.total_cmp(&boxed(b.0).0).then(boxed(a.0).1.total_cmp(&boxed(b.0).1)));
    } else {
        picked.sort_by(|a, b| boxed(a.0).1.total_cmp(&boxed(b.0).1).then(boxed(a.0).0.total_cmp(&boxed(b.0).0)));
    }
    let boxes: Vec<_> = picked.iter().map(|(b, _)| boxed(b)).collect();
    let (x0, y0) = boxes.iter().fold((f64::MAX, f64::MAX), |m, b| (m.0.min(b.0), m.1.min(b.1)));
    let (x1, y1) = boxes.iter().fold((f64::MIN, f64::MIN), |m, b| (m.0.max(b.0 + b.2), m.1.max(b.1 + b.3)));
    let gaps: Vec<f64> = boxes
        .windows(2)
        .map(|p| if row { p[1].0 - (p[0].0 + p[0].2) } else { p[1].1 - (p[0].1 + p[0].3) })
        .filter(|g| *g >= 0.0)
        .collect();
    let gap = if gaps.is_empty() { GAP } else { (gaps.iter().sum::<f64>() / gaps.len() as f64).round().min(200.0) };

    let (mut kind, _) = new_container(layout);
    if let BlockKind::Container { padding, gap: g, align, .. } = &mut kind {
        *padding = 0.0;
        *g = Some(gap);
        *align = Some(if in_flow { FlowAlign::Start } else { cross_align(&boxes, row) });
    }
    let size = Size { width: (x1 - x0).round().max(1.0), height: (y1 - y0).round().max(1.0) };
    let mut stack = Block::new(Position { x: x0.round(), y: y0.round() }, size, kind);
    if in_flow {
        stack.base.flow = Some(FlowItem { width: Some(Sizing::Hug), height: Some(Sizing::Hug), ..Default::default() });
    }
    let stack_id = stack.id().clone();
    let at = places.iter().map(|(_, i)| *i).min().unwrap_or(first);
    let mut ops = vec![Op::InsertBlock { parent, index: at, block: stack }];
    ops.extend(picked.iter().enumerate().map(|(i, (b, _))| Op::MoveBlock {
        id: b.id().clone(),
        parent: Parent::Block(stack_id.clone()),
        index: i,
    }));
    Some(Op::Batch { ops })
}

// ---------------------------------------------------------------------------
// Grid columns as text
// ---------------------------------------------------------------------------

fn num(n: f64) -> String {
    let r = (n * 100.0).round() / 100.0;
    if r == r.trunc() { format!("{}", r as i64) } else { format!("{r}") }
}

/// Column tracks as the author types them: `1fr 2fr 240px auto`.
pub fn format_tracks(tracks: &[Track]) -> String {
    tracks
        .iter()
        .map(|t| match t {
            Track::Fr(n) => format!("{}fr", num(*n)),
            Track::Px(n) => format!("{}px", num(*n)),
            Track::Auto => "auto".to_owned(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parse `1fr 2fr 240px auto`. A bare number counts as `fr`. `None` if any
/// word is not a track, or there are none or too many.
pub fn parse_tracks(text: &str) -> Option<Vec<Track>> {
    let tracks: Vec<Track> = text
        .split_whitespace()
        .map(|w| {
            let w = w.to_ascii_lowercase();
            if w == "auto" {
                return Some(Track::Auto);
            }
            let (digits, px) = match (w.strip_suffix("px"), w.strip_suffix("fr")) {
                (Some(d), _) => (d, true),
                (_, Some(d)) => (d, false),
                _ => (w.as_str(), false),
            };
            let n: f64 = digits.parse().ok().filter(|n: &f64| n.is_finite())?;
            Some(if px { Track::Px(n) } else { Track::Fr(n) })
        })
        .collect::<Option<_>>()?;
    (!tracks.is_empty() && tracks.len() <= scormcraft_core::schema::MAX_TRACKS).then_some(tracks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use scormcraft_core::Validate;
    use serde_json::json;

    fn id(n: u32) -> Id {
        Id::try_from(format!("{n:08x}-0000-4000-8000-000000000000")).unwrap()
    }

    fn shape(n: u32, x: i32, y: i32, w: i32, h: i32) -> serde_json::Value {
        json!({ "id": id(n), "type": "shape", "shape": "rectangle", "position": { "x": x, "y": y }, "size": { "width": w, "height": h } })
    }

    fn course(blocks: serde_json::Value) -> Course {
        serde_json::from_value(json!({
            "id": id(1), "metadata": { "title": { "en": "T" } },
            "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "One", "type": "content", "blocks": blocks }] }]
        }))
        .unwrap()
    }

    /// A row of three children inside a column, plus a free shape.
    fn flow_course() -> Course {
        course(json!([
            { "id": id(10), "type": "container", "layout": "row", "position": { "x": 0, "y": 0 }, "size": { "width": 600, "height": 100 },
              "children": [shape(11, 0, 0, 10, 10), shape(12, 0, 0, 10, 10), shape(13, 0, 0, 10, 10)] },
            shape(20, 5, 5, 50, 50),
        ]))
    }

    /// Apply the op `f` makes from the course, and check the result is valid.
    fn run(c: &mut Course, f: impl FnOnce(&Course) -> Option<Op>) {
        let op = f(c).expect("an op");
        scormcraft_edit::apply(c, op).unwrap();
        c.check().unwrap();
    }

    fn order(c: &Course, container: u32) -> Vec<Id> {
        match &find_block(c, &id(container)).unwrap().kind {
            BlockKind::Container { children, .. } => children.iter().map(|b| b.id().clone()).collect(),
            _ => panic!(),
        }
    }

    #[test]
    fn only_children_of_flow_containers_are_in_flow() {
        let c = flow_course();
        let slot = flow_slot(&c, &id(12)).unwrap();
        assert_eq!((slot.container, slot.layout, slot.index, slot.count), (id(10), ContainerLayout::Row, 1, 3));
        assert!(flow_slot(&c, &id(20)).is_none(), "a block on the slide is placed by position");
        assert!(flow_slot(&c, &id(10)).is_none());
        let free = course(json!([{ "id": id(10), "type": "container", "position": { "x": 0, "y": 0 },
            "size": { "width": 9, "height": 9 }, "children": [shape(11, 0, 0, 1, 1)] }]));
        assert!(flow_slot(&free, &id(11)).is_none(), "a free container's children are absolute");
    }

    #[test]
    fn arrows_move_a_child_earlier_or_later_and_stop_at_the_ends() {
        let mut c = flow_course();
        let op = reorder_op(&c, &id(12), Shift::Earlier).unwrap();
        let undo = scormcraft_edit::apply(&mut c, op).unwrap();
        assert_eq!(order(&c, 10), [id(12), id(11), id(13)]);
        scormcraft_edit::apply(&mut c, undo).unwrap();
        assert_eq!(order(&c, 10), [id(11), id(12), id(13)]);
        assert!(reorder_op(&c, &id(11), Shift::Earlier).is_none());
        assert!(reorder_op(&c, &id(13), Shift::Later).is_none());
        run(&mut c, |c| reorder_op(c, &id(11), Shift::Last));
        assert_eq!(order(&c, 10), [id(12), id(13), id(11)]);
        run(&mut c, |c| reorder_op(c, &id(11), Shift::First));
        assert_eq!(order(&c, 10), [id(11), id(12), id(13)]);
        assert!(reorder_op(&c, &id(20), Shift::Later).is_none());
    }

    #[test]
    fn dropping_at_an_index_counts_without_the_dragged_child() {
        let mut c = flow_course();
        // Drag the first child past the other two.
        run(&mut c, |c| move_to_op(c, &id(11), 2));
        assert_eq!(order(&c, 10), [id(12), id(13), id(11)]);
        assert!(move_to_op(&c, &id(11), 2).is_none(), "already there");
        assert!(move_to_op(&c, &id(11), 99).is_none(), "past the end is the end");
    }

    #[test]
    fn dropping_before_a_sibling_or_last() {
        let mut c = flow_course();
        run(&mut c, |c| move_before_op(c, &id(13), Some(&id(11))));
        assert_eq!(order(&c, 10), [id(13), id(11), id(12)]);
        run(&mut c, |c| move_before_op(c, &id(13), None));
        assert_eq!(order(&c, 10), [id(11), id(12), id(13)]);
        assert!(move_before_op(&c, &id(11), Some(&id(12))).is_none(), "already before it");
        assert!(move_before_op(&c, &id(11), Some(&id(20))).is_none(), "not a sibling");
        assert!(move_before_op(&c, &id(11), Some(&id(11))).is_none());
    }

    #[test]
    fn a_resize_sets_fixed_sizes_and_stops_growth_on_the_main_axis() {
        let mut b: Block = serde_json::from_value(shape(1, 0, 0, 10, 10)).unwrap();
        b.base.flow = Some(FlowItem { grow: Some(1.0), width: Some(Sizing::Fill), ..Default::default() });
        let wide = with_fixed_size(&b, ContainerLayout::Row, Some(200.4), None);
        let item = wide.base.flow.as_ref().unwrap();
        assert_eq!((item.width, item.height, item.grow), (Some(Sizing::Fixed(200.0)), None, None));
        let tall = with_fixed_size(&b, ContainerLayout::Row, None, Some(80.0));
        assert_eq!(tall.base.flow.as_ref().unwrap().grow, Some(1.0), "height is the cross axis in a row");
        assert_eq!(tall.base.flow.as_ref().unwrap().height, Some(Sizing::Fixed(80.0)));
        let tiny = with_fixed_size(&b, ContainerLayout::Column, Some(0.0), Some(1e9));
        assert_eq!(tiny.base.flow.as_ref().unwrap().width, Some(Sizing::Fixed(MIN_FIXED)));
        assert_eq!(tiny.base.flow.as_ref().unwrap().height, Some(Sizing::Fixed(MAX_FLOW_PX)));
        assert!(tiny.check().is_ok());
    }

    #[test]
    fn unset_sizes_read_as_the_renderer_treats_them() {
        let b: Block = serde_json::from_value(shape(1, 0, 0, 30, 40)).unwrap();
        assert_eq!(effective_width(&b, ContainerLayout::Row), Sizing::Fixed(30.0));
        assert_eq!(effective_width(&b, ContainerLayout::Grid), Sizing::Fill);
        assert_eq!(effective_height(&b), Sizing::Fixed(40.0));
    }

    #[test]
    fn blocks_added_to_a_stack_share_its_width() {
        let text = BlockKind::Text { content: Default::default(), style: Default::default() };
        assert_eq!(new_child_sizing(&text), FlowItem { width: Some(Sizing::Fill), height: Some(Sizing::Hug), ..FlowItem::default() });
        let (shape, _) = new_container(ContainerLayout::Row);
        assert_eq!(new_child_sizing(&shape).height, None, "only text hugs its height");
    }

    #[test]
    fn new_containers_are_valid_and_empty() {
        for layout in [ContainerLayout::Row, ContainerLayout::Column, ContainerLayout::Grid] {
            let (kind, size) = new_container(layout);
            let b = Block::new(Position::default(), size, kind);
            assert!(b.check().is_ok(), "{layout:?}");
            assert!(b.kind.children().is_empty());
        }
        let (BlockKind::Container { columns, .. }, _) = new_container(ContainerLayout::Grid) else { panic!() };
        assert_eq!(columns.unwrap().len(), 3);
    }

    #[test]
    fn wrapping_orders_by_position_and_keeps_the_gaps_and_ids() {
        let mut c = course(json!([shape(101, 300, 20, 100, 50), shape(102, 0, 20, 100, 50), shape(103, 150, 20, 100, 50), shape(104, 0, 400, 5, 5)]));
        let ids = [id(101), id(102), id(103)];
        let op = wrap_op(&c, &ids, ContainerLayout::Row).unwrap();
        scormcraft_edit::apply(&mut c, op).unwrap();
        c.check().unwrap();
        let slide = c.slides().next().unwrap();
        assert_eq!(slide.base.blocks.len(), 2, "three became one row; the fourth stays");
        let stack = &slide.base.blocks[0];
        let BlockKind::Container { layout, gap, align, children, .. } = &stack.kind else { panic!() };
        assert_eq!(*layout, ContainerLayout::Row);
        assert_eq!(children.iter().map(|b| b.id().clone()).collect::<Vec<_>>(), [id(102), id(103), id(101)]);
        assert_eq!((*gap, *align), (Some(50.0), Some(FlowAlign::Start)));
        assert_eq!((stack.base.position.x, stack.base.position.y, stack.base.size.width, stack.base.size.height), (0.0, 20.0, 400.0, 50.0));
        assert!(flow_slot(&c, &id(103)).is_some());
        // Undo puts all three back, in their old order.
        let mut c2 = course(json!([shape(101, 300, 20, 100, 50), shape(102, 0, 20, 100, 50), shape(103, 150, 20, 100, 50), shape(104, 0, 400, 5, 5)]));
        let before = c2.clone();
        let op = wrap_op(&c2, &ids, ContainerLayout::Row).unwrap();
        let undo = scormcraft_edit::apply(&mut c2, op).unwrap();
        scormcraft_edit::apply(&mut c2, undo).unwrap();
        assert_eq!(c2, before);
    }

    #[test]
    fn wrapping_into_a_column_orders_top_to_bottom_and_centres_when_centred() {
        let mut c = course(json!([shape(101, 40, 200, 20, 20), shape(102, 0, 0, 100, 20)]));
        run(&mut c, |c| wrap_op(c, &[id(101), id(102)], ContainerLayout::Column));
        let stack = &c.slides().next().unwrap().base.blocks[0];
        let BlockKind::Container { children, align, gap, .. } = &stack.kind else { panic!() };
        assert_eq!(children[0].id(), &id(102));
        assert_eq!((*align, *gap), (Some(FlowAlign::Center), Some(180.0)));
    }

    #[test]
    fn wrapping_refuses_what_it_cannot_do() {
        let c = flow_course();
        assert!(wrap_op(&c, &[], ContainerLayout::Row).is_none());
        assert!(wrap_op(&c, &[id(11), id(20)], ContainerLayout::Row).is_none(), "different parents");
        assert!(wrap_op(&c, &[id(20)], ContainerLayout::Grid).is_none());
        // Flow children wrap in place, in their container's order, as a hugging stack.
        let mut c = flow_course();
        run(&mut c, |c| wrap_op(c, &[id(13), id(11)], ContainerLayout::Column));
        let BlockKind::Container { children, .. } = &find_block(&c, &id(10)).unwrap().kind else { panic!() };
        assert_eq!(children.len(), 2);
        let wrapper = &children[0];
        assert_eq!(wrapper.base.flow.as_ref().unwrap().width, Some(Sizing::Hug));
        assert_eq!(wrapper.kind.children().iter().map(|b| b.id().clone()).collect::<Vec<_>>(), [id(11), id(13)]);
    }

    #[test]
    fn a_new_block_goes_into_the_selected_flow_container() {
        let c = flow_course();
        assert_eq!(insert_target(&c, &[id(10)]), Some((Parent::Block(id(10)), 3)));
        assert_eq!(insert_target(&c, &[id(20)]), None);
        assert_eq!(insert_target(&c, &[id(10), id(20)]), None);
        assert_eq!(insert_target(&c, &[]), None);
    }

    #[test]
    fn tracks_round_trip_as_text() {
        let t = parse_tracks("1fr 2.5FR 240px auto 3").unwrap();
        assert_eq!(t, [Track::Fr(1.0), Track::Fr(2.5), Track::Px(240.0), Track::Auto, Track::Fr(3.0)]);
        assert_eq!(format_tracks(&t), "1fr 2.5fr 240px auto 3fr");
        assert_eq!(parse_tracks(&format_tracks(&t)).unwrap(), t);
        for bad in ["", "   ", "1em", "calc(1px)", "1fr; color:red", "fr", "NaN", "inf px"] {
            assert!(parse_tracks(bad).is_none(), "{bad:?}");
        }
        assert!(parse_tracks(&"auto ".repeat(25)).is_none());
    }
}
