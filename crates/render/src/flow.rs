//! CSS for flow containers (`row`, `column`, `grid`) and for the blocks
//! inside them.
//!
//! Like the rest of the crate, every value comes from a typed field (enums,
//! numbers), never from a string the author wrote, so flow layout can't
//! inject CSS. A row or column is a flex container, a grid is a CSS grid,
//! and a child's [`FlowItem`] becomes its flex or grid item properties.

use std::fmt::Write;

use podium_core::schema::{
    BlockBase, BlockKind, ContainerLayout, FlowAlign, FlowJustify, Sides, Sizing, Track,
};

/// What a child needs to know about the flow container it sits in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlowParent {
    pub layout: ContainerLayout,
    /// Grid columns a child spans when it sets no `colSpan`. A grid without
    /// explicit `columns` is the older 12-column kind, whose children each
    /// take the whole row; one with `columns` places children one per cell.
    pub default_span: u32,
}

impl FlowParent {
    /// The parent a container's children see, or `None` for a free container
    /// and for blocks that aren't containers.
    pub fn of(kind: &BlockKind) -> Option<Self> {
        match kind {
            BlockKind::Container { layout, cols, columns, .. } if layout.is_flow() => {
                Some(Self { layout: *layout, default_span: if columns.is_some() { 1 } else { *cols } })
            }
            _ => None,
        }
    }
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
/// free container and for every other kind.
pub fn container_css(kind: &BlockKind) -> String {
    let BlockKind::Container {
        layout, cols, gutter, padding: pad, gap, row_gap, column_gap, padding_sides, align: al, justify: ju, wrap,
        columns, clip_content, ..
    } = kind
    else {
        return String::new();
    };
    let mut s = String::new();
    match layout {
        ContainerLayout::Free => return String::new(),
        ContainerLayout::Row | ContainerLayout::Column => {
            let dir = if *layout == ContainerLayout::Row { "row" } else { "column" };
            let _ = write!(s, "display:flex;flex-direction:{dir};");
            if *wrap {
                s.push_str("flex-wrap:wrap;");
            }
            let _ = write!(s, "gap:{}px;", n(gap.unwrap_or(0.0)));
            let _ = write!(s, "align-items:{};", align(al.unwrap_or(FlowAlign::Start)));
            let _ = write!(s, "justify-content:{};", justify(ju.unwrap_or_default()));
        }
        ContainerLayout::Grid => {
            let tracks = match columns {
                Some(t) => t.iter().map(track).collect::<Vec<_>>().join(" "),
                None => format!("repeat({cols}, 1fr)"),
            };
            let base = gap.unwrap_or(*gutter);
            let _ = write!(s, "display:grid;grid-template-columns:{tracks};gap:{}px;", n(base));
            if let Some(a) = al {
                let _ = write!(s, "align-items:{};", align(*a));
            }
            if let Some(j) = ju {
                let _ = write!(s, "justify-content:{};", justify(*j));
            }
        }
    }
    if let Some(g) = row_gap {
        let _ = write!(s, "row-gap:{}px;", n(*g));
    }
    if let Some(g) = column_gap {
        let _ = write!(s, "column-gap:{}px;", n(*g));
    }
    s.push_str(&padding(*pad, padding_sides.as_ref()));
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
pub fn child_css(b: &BlockBase, parent: FlowParent) -> String {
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
