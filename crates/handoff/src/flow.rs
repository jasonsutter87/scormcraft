//! Where a flow container (`row`, `column`, `grid`) puts its children.
//!
//! A course keeps no positions for them: the browser works them out. The same
//! rules (`crates/render/src/flow.rs` has them as CSS) are worked out here by
//! a flexbox and grid engine, with text measured by [`crate::text`].

use scormcraft_core::schema::{Block, BlockKind, BorderStyle, ContainerLayout, FlowAlign, FlowJustify, Sides, Sizing, Track};
use taffy::prelude::*;
use taffy::{Overflow, Point};

use crate::text::{self, Para};

/// A box in its parent, and the boxes inside it when it is a flow container
/// (in the order of its visible children).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub kids: Vec<Place>,
}

/// The width a border takes from the inside of its box.
pub fn border_width(b: &Block) -> f64 {
    b.base.border.as_ref().filter(|b| b.style != BorderStyle::None).map_or(0.0, |b| b.width)
}

pub fn is_flow(b: &Block) -> bool {
    matches!(&b.kind, BlockKind::Container { layout, .. } if layout.is_flow())
}

/// The children that take up room: a hidden one isn't drawn at all.
pub fn shown(children: &[Block]) -> impl Iterator<Item = &Block> {
    children.iter().filter(|b| b.base.visible)
}

/// The text of a block that has some, and the room kept clear around it.
pub type Words<'a> = &'a dyn Fn(&Block) -> Option<(Vec<Para>, Sides)>;

/// Lays out `root`, a flow container of `size`. `words` gives the text a block holds.
pub fn place(root: &Block, size: (f64, f64), words: Words) -> Option<Place> {
    let mut tree: TaffyTree<Vec<Para>> = TaffyTree::new();
    // Positions stay as worked out, so a column of small boxes doesn't drift.
    tree.disable_rounding();
    let mut style = container(root);
    style.size = Size { width: length(size.0 as f32), height: length(size.1 as f32) };
    let node = grow(&mut tree, root, style, words, 0)?;
    let space = Size { width: AvailableSpace::Definite(size.0 as f32), height: AvailableSpace::Definite(size.1 as f32) };
    tree.compute_layout_with_measure(node, space, |inputs, _, paras, style| {
        taffy::compute_leaf_layout(inputs, style, |_, _| 0.0, |known, room| {
            let Some(paras) = paras else { return Size::ZERO };
            let width = known.width.unwrap_or(match room.width {
                AvailableSpace::Definite(w) => w,
                AvailableSpace::MaxContent => f32::MAX,
                AvailableSpace::MinContent => 0.0,
            });
            let (w, h) = text::measure(paras, f64::from(width));
            Size { width: known.width.unwrap_or(w as f32), height: known.height.unwrap_or(h as f32) }
        })
    })
    .ok()?;
    Some(read(&tree, node))
}

fn read(tree: &TaffyTree<Vec<Para>>, node: NodeId) -> Place {
    let l = tree.layout(node).copied().unwrap_or_default();
    let kids = tree.children(node).unwrap_or_default();
    Place {
        x: f64::from(l.location.x),
        y: f64::from(l.location.y),
        w: f64::from(l.size.width),
        h: f64::from(l.size.height),
        kids: kids.into_iter().map(|k| read(tree, k)).collect(),
    }
}

const MAX_DEPTH: usize = 40;

fn grow(tree: &mut TaffyTree<Vec<Para>>, b: &Block, style: Style, words: Words, depth: usize) -> Option<NodeId> {
    let BlockKind::Container { children, layout, columns, cols, wrap: _, align, .. } = &b.kind else { return None };
    let span = if columns.is_some() { 1 } else { *cols };
    let mut kids = Vec::new();
    for c in shown(children) {
        let mut s = if is_flow(c) { container(c) } else { Style::default() };
        child(&mut s, c, *layout, span, *align);
        let bw = border_width(c) as f32;
        s.border = Rect { left: length(bw), right: length(bw), top: length(bw), bottom: length(bw) };
        let made = if is_flow(c) && depth < MAX_DEPTH {
            grow(tree, c, s, words, depth + 1)?
        } else if let Some((paras, inset)) = words(c) {
            s.padding = sides(&inset);
            tree.new_leaf_with_context(s, paras).ok()?
        } else {
            // Nothing to measure: what would hug its content keeps its own
            // size, but for a bare shape, which has no content to hug.
            let item = c.base.flow.clone().unwrap_or_default();
            let bare = matches!(c.kind, BlockKind::Shape { .. });
            if item.width == Some(Sizing::Hug) {
                s.size.width = length(if bare { 0.0 } else { c.base.size.width as f32 });
            }
            if item.height == Some(Sizing::Hug) {
                s.size.height = length(if bare { 0.0 } else { c.base.size.height as f32 });
            }
            tree.new_leaf(s).ok()?
        };
        kids.push(made);
    }
    tree.new_with_children(style, &kids).ok()
}

fn sides(s: &Sides) -> Rect<LengthPercentage> {
    Rect { left: length(s.left as f32), right: length(s.right as f32), top: length(s.top as f32), bottom: length(s.bottom as f32) }
}

fn items(a: FlowAlign) -> AlignItems {
    match a {
        FlowAlign::Start => AlignItems::FLEX_START,
        FlowAlign::Center => AlignItems::CENTER,
        FlowAlign::End => AlignItems::FLEX_END,
        FlowAlign::Stretch => AlignItems::STRETCH,
        FlowAlign::Baseline => AlignItems::BASELINE,
    }
}

fn content(j: FlowJustify) -> JustifyContent {
    match j {
        FlowJustify::Start => JustifyContent::FLEX_START,
        FlowJustify::Center => JustifyContent::CENTER,
        FlowJustify::End => JustifyContent::FLEX_END,
        FlowJustify::SpaceBetween => JustifyContent::SPACE_BETWEEN,
        FlowJustify::SpaceAround => JustifyContent::SPACE_AROUND,
        FlowJustify::SpaceEvenly => JustifyContent::SPACE_EVENLY,
    }
}

/// What the container asks of its children.
fn container(b: &Block) -> Style {
    let mut s = Style::default();
    let BlockKind::Container { layout, cols, gutter, padding, gap, row_gap, column_gap, padding_sides, align, justify, wrap, columns, clip_content, .. } = &b.kind else {
        return s;
    };
    let grid = *layout == ContainerLayout::Grid;
    let base = gap.unwrap_or(if grid { *gutter } else { 0.0 });
    s.gap = Size { width: length(column_gap.unwrap_or(base) as f32), height: length(row_gap.unwrap_or(base) as f32) };
    s.padding = sides(&padding_sides.unwrap_or(Sides { top: *padding, right: *padding, bottom: *padding, left: *padding }));
    let bw = border_width(b) as f32;
    s.border = Rect { left: length(bw), right: length(bw), top: length(bw), bottom: length(bw) };
    if *clip_content {
        s.overflow = Point { x: Overflow::Hidden, y: Overflow::Hidden };
    }
    if grid {
        s.display = Display::Grid;
        s.grid_template_columns = match columns {
            Some(t) => t
                .iter()
                .map(|t| match t {
                    Track::Fr(f) => minmax(length(0.0), fr(*f as f32)),
                    Track::Px(p) => length(*p as f32),
                    Track::Auto => auto(),
                })
                .collect(),
            None => (0..*cols).map(|_| fr(1.0)).collect(),
        };
        if let Some(a) = align {
            s.align_items = items(*a);
        }
    } else {
        s.display = Display::Flex;
        s.flex_direction = if *layout == ContainerLayout::Row { FlexDirection::Row } else { FlexDirection::Column };
        s.flex_wrap = if *wrap { FlexWrap::Wrap } else { FlexWrap::NoWrap };
        s.align_items = items(align.unwrap_or(FlowAlign::Start));
    }
    if let Some(j) = justify {
        s.justify_content = content(*j);
    }
    s
}

/// What the child asks of the container it is in.
fn child(s: &mut Style, b: &Block, parent: ContainerLayout, span: u32, parent_align: Option<FlowAlign>) {
    let item = b.base.flow.clone().unwrap_or_default();
    let (grid, row) = (parent == ContainerLayout::Grid, parent == ContainerLayout::Row);
    let width = item.width.unwrap_or(if grid { Sizing::Fill } else { Sizing::Fixed(b.base.size.width) });
    let height = item.height.unwrap_or(Sizing::Fixed(b.base.size.height));
    let cross = if row || grid { height } else { width };
    if let (Some(a), false) = (item.align_self, cross == Sizing::Fill) {
        s.align_self = Some(items(a));
    }
    // Hugging its content, it doesn't stretch whatever the line does.
    let stretched = item.align_self.or(parent_align).is_none_or(|a| a == FlowAlign::Stretch);
    let flex = !grid;
    match width {
        Sizing::Fixed(w) => {
            s.size.width = length(w as f32);
            if row {
                s.flex_shrink = 0.0;
            }
        }
        Sizing::Hug if grid => s.justify_self = Some(AlignItems::START),
        Sizing::Hug if !row && stretched && flex => s.align_self = Some(AlignItems::FLEX_START),
        Sizing::Hug => {}
        Sizing::Fill if row => fill(s, true),
        Sizing::Fill if grid => s.justify_self = Some(AlignItems::STRETCH),
        Sizing::Fill => s.align_self = Some(AlignItems::STRETCH),
    }
    match height {
        Sizing::Fixed(h) => {
            s.size.height = length(h as f32);
            if !row && flex {
                s.flex_shrink = 0.0;
            }
        }
        Sizing::Hug if grid => s.align_self = Some(AlignItems::START),
        Sizing::Hug if row && stretched => s.align_self = Some(AlignItems::FLEX_START),
        Sizing::Hug => {}
        Sizing::Fill if !row && flex => fill(s, false),
        Sizing::Fill => s.align_self = Some(AlignItems::STRETCH),
    }
    if let Some(g) = item.grow.filter(|_| flex) {
        s.flex_grow = g as f32;
    }
    let px = |v: Option<f64>| v.map(|v| length(v as f32));
    if let Some(v) = px(item.min_width) {
        s.min_size.width = v;
    }
    if let Some(v) = px(item.min_height) {
        s.min_size.height = v;
    }
    if let Some(v) = px(item.max_width) {
        s.max_size.width = v;
    }
    if let Some(v) = px(item.max_height) {
        s.max_size.height = v;
    }
    if grid {
        s.grid_column = taffy::prelude::span(b.base.col_span.unwrap_or(span).clamp(1, 100) as u16);
        if let Some(r) = item.row_span {
            s.grid_row = taffy::prelude::span(r.clamp(1, 100) as u16);
        }
    }
}

fn fill(s: &mut Style, across: bool) {
    (s.flex_grow, s.flex_shrink, s.flex_basis) = (1.0, 1.0, length(0.0));
    if across {
        s.min_size.width = length(0.0);
    } else {
        s.min_size.height = length(0.0);
    }
}
