//! CSS for flow containers (`row`, `column`, `grid`) and for the blocks
//! inside them.
//!
//! Like the rest of the crate, every value comes from a typed field (enums,
//! numbers), never from a string the author wrote, so flow layout can't
//! inject CSS. A row or column is a flex container, a grid is a CSS grid,
//! and a child's [`FlowItem`] becomes its flex or grid item properties.
//!
//! **Reflow** (decision 0004) is how a flow slide fits a phone held upright.
//! The slide is laid out at a phone's width and grows downwards instead of
//! keeping the stage's height. A row that doesn't wrap stacks into a column
//! and a grid becomes one column, as Bootstrap's columns do below a
//! breakpoint. A row that wraps keeps its items side by side, so a line of
//! chips or buttons stays a line. Children of a stacked row or grid that
//! fill take the full width; a fixed width (a badge, an icon) is kept, but
//! never wider than the parent. Text and containers grow to fit their
//! content unless their height is fixed in `flow`, padding and
//! gaps are capped at [`REFLOW_MAX_SPACE`], and nothing is wider than its
//! parent. The root of a flow slide (see [`is_reflow_root`]) fills the
//! phone's width. Freely positioned blocks keep their stage geometry.

use std::fmt::Write;

use scormcraft_core::schema::{
    Block, BlockBase, BlockKind, ContainerLayout, FlowAlign, FlowJustify, Sides, Sizing, Slide, Track,
};

/// The most padding or gap a container keeps when reflowed, in px.
pub const REFLOW_MAX_SPACE: f64 = 24.0;

/// What a child needs to know about the flow container it sits in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlowParent {
    pub layout: ContainerLayout,
    /// Grid columns a child spans when it sets no `colSpan`. A grid without
    /// explicit `columns` is the older 12-column kind, whose children each
    /// take the whole row; one with `columns` places children one per cell.
    pub default_span: u32,
    /// The parent is a row that wraps.
    pub wrap: bool,
    /// The parent is laid out for a phone (see the module docs).
    pub reflow: bool,
}

impl FlowParent {
    /// The parent a container's children see, or `None` for a free container
    /// and for blocks that aren't containers.
    pub fn of(kind: &BlockKind) -> Option<Self> {
        match kind {
            BlockKind::Container { layout, cols, columns, wrap, .. } if layout.is_flow() => Some(Self {
                layout: *layout,
                default_span: if columns.is_some() { 1 } else { *cols },
                wrap: *wrap,
                reflow: false,
            }),
            _ => None,
        }
    }

    /// The same parent, reflowed for a phone or not.
    pub fn reflowed(self, reflow: bool) -> Self {
        Self { reflow, ..self }
    }

    /// Reflowed from side by side into one column: a row that doesn't wrap,
    /// or a grid.
    fn stacked(self) -> bool {
        self.reflow && (self.layout == ContainerLayout::Grid || (self.layout == ContainerLayout::Row && !self.wrap))
    }
}

/// The block a flow slide is built in: a flow container at the stage's
/// top-left corner. When a slide is reflowed it fills the phone's width and
/// grows with its content.
pub fn is_reflow_root(block: &Block) -> bool {
    matches!(&block.kind, BlockKind::Container { layout, .. } if layout.is_flow())
        && block.base.position.x.abs() < 1.0
        && block.base.position.y.abs() < 1.0
}

/// Whether a slide can be reflowed for a phone: it has a flow root.
pub fn reflows(slide: &Slide) -> bool {
    slide.base.blocks.iter().any(is_reflow_root)
}

/// The root's box when the slide is reflowed, in place of its stage geometry.
pub const REFLOW_ROOT_CSS: &str = "position:relative;width:100%;flex:1 0 auto;box-sizing:border-box;";

/// Text and containers grow to fit their content when reflowed, unless their
/// height is fixed in `flow`; pictures, shapes and the like keep their height.
fn grows(kind: &BlockKind) -> bool {
    matches!(kind, BlockKind::Text { .. } | BlockKind::Container { .. } | BlockKind::Group { .. } | BlockKind::Button { .. })
}

fn n(x: f64) -> String {
    let r = (x * 1000.0).round() / 1000.0;
    if r == r.trunc() { format!("{}", r as i64) } else { format!("{r}") }
}

fn align(a: FlowAlign) -> &'static str {
    match a {
        FlowAlign::Start => "flex-start",
        FlowAlign::Center => "center",
        FlowAlign::End => "flex-end",
        FlowAlign::Stretch => "stretch",
        FlowAlign::Baseline => "baseline",
    }
}

fn justify(j: FlowJustify) -> &'static str {
    match j {
        FlowJustify::Start => "flex-start",
        FlowJustify::Center => "center",
        FlowJustify::End => "flex-end",
        FlowJustify::SpaceBetween => "space-between",
        FlowJustify::SpaceAround => "space-around",
        FlowJustify::SpaceEvenly => "space-evenly",
    }
}

fn track(t: &Track) -> String {
    match t {
        // `minmax(0, ..)` lets a track shrink below its content, like `flex: 1 1 0`.
        Track::Fr(f) => format!("minmax(0, {}fr)", n(*f)),
        Track::Px(p) => format!("{}px", n(*p)),
        Track::Auto => "auto".into(),
    }
}

fn padding(uniform: f64, sides: Option<&Sides>) -> String {
    match sides {
        Some(s) => format!("padding:{}px {}px {}px {}px;", n(s.top), n(s.right), n(s.bottom), n(s.left)),
        None if uniform > 0.0 => format!("padding:{}px;", n(uniform)),
        None => String::new(),
    }
}

/// The container's own layout rules, added to its block box. Empty for a
/// free container and for every other kind. With `reflow`, laid out for a
/// phone (see the module docs).
pub fn container_css(kind: &BlockKind, reflow: bool) -> String {
    let BlockKind::Container {
        layout, cols, gutter, padding: pad, gap, row_gap, column_gap, padding_sides, align: al, justify: ju, wrap,
        columns, clip_content, ..
    } = kind
    else {
        return String::new();
    };
    // Reflowed, space is capped so a phone's width goes to the content.
    let space = |x: f64| if reflow { x.min(REFLOW_MAX_SPACE) } else { x };
    let mut s = String::new();
    match layout {
        ContainerLayout::Free => return String::new(),
        ContainerLayout::Row | ContainerLayout::Column => {
            let stack = reflow && *layout == ContainerLayout::Row && !*wrap;
            let dir = if *layout == ContainerLayout::Row && !stack { "row" } else { "column" };
            let _ = write!(s, "display:flex;flex-direction:{dir};");
            if *wrap {
                s.push_str("flex-wrap:wrap;");
            }
            let _ = write!(s, "gap:{}px;", n(space(gap.unwrap_or(0.0))));
            // A stacked row's children take the full width.
            let items = if stack { FlowAlign::Stretch } else { al.unwrap_or(FlowAlign::Start) };
            let _ = write!(s, "align-items:{};", align(items));
            if !stack {
                let _ = write!(s, "justify-content:{};", justify(ju.unwrap_or_default()));
            }
        }
        ContainerLayout::Grid => {
            let tracks = match columns {
                _ if reflow => "minmax(0, 1fr)".to_owned(),
                Some(t) => t.iter().map(track).collect::<Vec<_>>().join(" "),
                None => format!("repeat({cols}, 1fr)"),
            };
            let base = gap.unwrap_or(*gutter);
            let _ = write!(s, "display:grid;grid-template-columns:{tracks};gap:{}px;", n(space(base)));
            if let Some(a) = al {
                let _ = write!(s, "align-items:{};", align(*a));
            }
            if let Some(j) = ju {
                let _ = write!(s, "justify-content:{};", justify(*j));
            }
        }
    }
    if let Some(g) = row_gap {
        let _ = write!(s, "row-gap:{}px;", n(space(*g)));
    }
    if let Some(g) = column_gap {
        let _ = write!(s, "column-gap:{}px;", n(space(*g)));
    }
    let sides = padding_sides.as_ref().map(|p| Sides { top: space(p.top), right: space(p.right), bottom: space(p.bottom), left: space(p.left) });
    s.push_str(&padding(space(*pad), sides.as_ref()));
    if *clip_content {
        s.push_str("overflow:hidden;");
    }
    s
}

/// One axis of a child's size. `main` is the parent's main axis.
fn axis(s: &mut String, prop: &str, sizing: Sizing, parent: FlowParent, main: bool) {
    let grid = parent.layout == ContainerLayout::Grid;
    // Grid items align themselves with `justify-self` across and `align-self` down.
    let self_prop = if prop == "width" { "justify-self" } else { "align-self" };
    match sizing {
        Sizing::Fixed(px) => {
            let _ = write!(s, "{prop}:{}px;", n(px));
            if main {
                s.push_str("flex-shrink:0;");
            }
        }
        Sizing::Hug if grid => {
            let _ = write!(s, "{prop}:fit-content;{self_prop}:start;");
        }
        Sizing::Hug => {
            let _ = write!(s, "{prop}:fit-content;");
        }
        Sizing::Fill if main => {
            let _ = write!(s, "flex:1 1 0;min-{prop}:0;");
        }
        Sizing::Fill => {
            // Across the axis, or in a grid cell: stretch to the line.
            let _ = write!(s, "{};", if grid { format!("{self_prop}:stretch") } else { "align-self:stretch".into() });
        }
    }
}

/// A child's box inside a flow container: replaces the absolute geometry.
pub fn child_css(block: &Block, parent: FlowParent) -> String {
    let b = &block.base;
    if parent.reflow {
        return reflowed_child_css(block, parent);
    }
    let item = b.flow.clone().unwrap_or_default();
    let grid = parent.layout == ContainerLayout::Grid;
    let row = parent.layout == ContainerLayout::Row;
    let width = item.width.unwrap_or(if grid { Sizing::Fill } else { Sizing::Fixed(b.size.width) });
    let height = item.height.unwrap_or(Sizing::Fixed(b.size.height));
    let mut s = String::from("position:relative;box-sizing:border-box;");
    axis(&mut s, "width", width, parent, row);
    axis(&mut s, "height", height, parent, !row && !grid);
    if let Some(g) = item.grow.filter(|_| !grid) {
        let _ = write!(s, "flex-grow:{};", n(g));
    }
    // A child that fills the cross axis stretches whatever `alignSelf` says.
    let cross = if row || grid { height } else { width };
    if let (Some(a), false) = (item.align_self, matches!(cross, Sizing::Fill)) {
        let _ = write!(s, "align-self:{};", align(a));
    }
    for (name, v) in [
        ("min-width", item.min_width),
        ("max-width", item.max_width),
        ("min-height", item.min_height),
        ("max-height", item.max_height),
    ] {
        if let Some(v) = v {
            let _ = write!(s, "{name}:{}px;", n(v));
        }
    }
    if grid {
        let _ = write!(s, "grid-column:span {};", b.col_span.unwrap_or(parent.default_span));
        if let Some(r) = item.row_span {
            let _ = write!(s, "grid-row:span {r};");
        }
    }
    s
}

/// [`child_css`] in a reflowed parent (see the module docs).
fn reflowed_child_css(block: &Block, parent: FlowParent) -> String {
    let b: &BlockBase = &block.base;
    let item = b.flow.clone().unwrap_or_default();
    let mut s = String::from("position:relative;box-sizing:border-box;flex-shrink:0;");
    let width = item.width.unwrap_or(if parent.layout == ContainerLayout::Grid { Sizing::Fill } else { Sizing::Fixed(b.size.width) });
    let max_width = item.max_width.map_or("100%".to_owned(), |m| format!("min({}px, 100%)", n(m)));
    let _ = write!(s, "max-width:{max_width};");
    match width {
        Sizing::Hug => s.push_str("width:fit-content;"),
        // Side by side before, full width now.
        Sizing::Fill if parent.stacked() => s.push_str("width:100%;"),
        Sizing::Fixed(px) => {
            let _ = write!(s, "width:{}px;", n(px));
        }
        // In a wrapping row it shares the line; in a column it fills it.
        Sizing::Fill if parent.layout == ContainerLayout::Row => s.push_str("flex:1 1 0;min-width:0;"),
        Sizing::Fill => s.push_str("align-self:stretch;"),
    }
    // A height the author fixed is kept (a badge stays round); otherwise text
    // and containers grow to fit, and the rest keep the size they were drawn at.
    match item.height {
        Some(Sizing::Fixed(px)) => {
            let _ = write!(s, "height:{}px;", n(px));
        }
        Some(Sizing::Hug) => s.push_str("height:fit-content;"),
        _ if grows(&block.kind) => s.push_str("height:auto;"),
        _ => {
            let _ = write!(s, "height:{}px;", n(b.size.height));
        }
    }
    if let Some(v) = item.min_width {
        let _ = write!(s, "min-width:min({}px, 100%);", n(v));
    }
    for (name, v) in [("min-height", item.min_height), ("max-height", item.max_height)] {
        if let Some(v) = v {
            let _ = write!(s, "{name}:{}px;", n(v));
        }
    }
    if let (Some(a), false) = (item.align_self, parent.stacked()) {
        let _ = write!(s, "align-self:{};", align(a));
    }
    if parent.layout == ContainerLayout::Grid {
        s.push_str("grid-column:1 / -1;");
    }
    s
}
