//! Flow layout: how a container arranges its children without stored
//! coordinates, and how a child asks for its share of the space.
//!
//! A container whose `layout` is `row`, `column` or `grid` is a *flow*
//! container. Its children are laid out by CSS flex or grid, so an author
//! (usually an AI) never computes pixel positions. A child's own `position`
//! is ignored there, and its `size` is only the fixed size it falls back on
//! when [`FlowItem`] says nothing else (see `docs/ai-authoring.md`).
//!
//! Every value is typed. Nothing here is a CSS string, because renderers
//! write these straight into style attributes.

use serde::{Deserialize, Serialize};

use crate::validate::{Validate, Validator};

/// Largest fixed length, in stage pixels, that flow properties accept.
pub const MAX_FLOW_PX: f64 = 10_000.0;
/// Most explicit column tracks in a grid.
pub const MAX_TRACKS: usize = 24;

/// Cross-axis alignment: `y` in a row, `x` in a column.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum FlowAlign {
    #[default]
    Start,
    Center,
    End,
    Stretch,
    Baseline,
}

/// Main-axis distribution of a stack's children.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum FlowJustify {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

/// One side-specific length, in stage pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct Sides {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

impl Validate for Sides {
    fn validate(&self, v: &mut Validator) {
        for (name, n) in [("top", self.top), ("right", self.right), ("bottom", self.bottom), ("left", self.left)] {
            v.range(name, n, 0.0, 500.0);
        }
    }
}

/// A grid column: `{"fr": 1}`, `{"px": 240}` or `"auto"`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Track {
    /// A share of the free space (CSS `fr`).
    Fr(f64),
    /// A fixed width in stage pixels.
    Px(f64),
    /// As wide as its content needs.
    Auto,
}

impl Validate for Track {
    fn validate(&self, v: &mut Validator) {
        match self {
            Track::Fr(n) => v.range("fr", *n, 0.1, 100.0),
            Track::Px(n) => v.range("px", *n, 1.0, MAX_FLOW_PX),
            Track::Auto => {}
        }
    }
}

/// How a flow child sizes itself along one axis: `"hug"`, `"fill"` or
/// `{"fixed": 240}`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Sizing {
    /// Exactly this many stage pixels.
    Fixed(f64),
    /// As big as the content.
    Hug,
    /// The rest of the space: a share of the free space along the parent's
    /// main axis, the whole extent across it, the whole cell in a grid.
    Fill,
}

impl Validate for Sizing {
    fn validate(&self, v: &mut Validator) {
        if let Sizing::Fixed(n) = self {
            v.range("fixed", *n, 1.0, MAX_FLOW_PX);
        }
    }
}

/// A child's sizing inside a flow container, ignored anywhere else. Every
/// field is optional; an unset `width`/`height` uses the block's `size` as a
/// fixed size, except `width` in a grid, which fills the cell.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default, rename_all = "camelCase")]
pub struct FlowItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<Sizing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<Sizing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_height: Option<f64>,
    /// Share of leftover main-axis space (CSS `flex-grow`). Wins over what
    /// `fill` implies on that axis.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grow: Option<f64>,
    /// Overrides the container's `align` for this child. A child that
    /// `fill`s the cross axis stretches regardless.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align_self: Option<FlowAlign>,
    /// Grid rows spanned (columns use the block's `colSpan`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_span: Option<u32>,
}

impl Validate for FlowItem {
    fn validate(&self, v: &mut Validator) {
        v.nested("width", &self.width);
        v.nested("height", &self.height);
        for (name, n) in [
            ("minWidth", self.min_width),
            ("maxWidth", self.max_width),
            ("minHeight", self.min_height),
            ("maxHeight", self.max_height),
        ] {
            v.opt_range(name, n, 0.0, MAX_FLOW_PX);
        }
        v.opt_range("grow", self.grow, 0.0, 100.0);
        if let Some(r) = self.row_span {
            v.range("rowSpan", r.into(), 1.0, 24.0);
        }
        if let (Some(lo), Some(hi)) = (self.min_width, self.max_width) {
            if lo > hi {
                v.error("minWidth", "must not exceed maxWidth");
            }
        }
        if let (Some(lo), Some(hi)) = (self.min_height, self.max_height) {
            if lo > hi {
                v.error("minHeight", "must not exceed maxHeight");
            }
        }
    }
}
