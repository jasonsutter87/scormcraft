//! Visual primitives: borders, clip paths, shadows, fills, background stacks,
//! image filters and text style.

use serde::{Deserialize, Serialize};

use super::flow::Sides;
use super::primitives::{d, FontWeight};
use crate::limits::*;
use crate::types::{Color, HexColor, Id};
use crate::validate::{Validate, Validator};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct CornerRadii {
    pub tl: f64,
    pub tr: f64,
    pub br: f64,
    pub bl: f64,
}

impl Validate for CornerRadii {
    fn validate(&self, v: &mut Validator) {
        for (f, n) in [("tl", self.tl), ("tr", self.tr), ("br", self.br), ("bl", self.bl)] {
            v.range(f, n, 0.0, 1000.0);
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum BorderStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct Border {
    pub width: f64,
    pub color: Color,
    pub style: BorderStyle,
    /// Uniform radius, used when `radii` is absent.
    pub radius: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radii: Option<CornerRadii>,
}

impl Default for Border {
    fn default() -> Self {
        Self { width: 0.0, color: Color::hex("#000000"), style: BorderStyle::Solid, radius: 0.0, radii: None }
    }
}

impl Validate for Border {
    fn validate(&self, v: &mut Validator) {
        v.range("width", self.width, 0.0, 100.0);
        v.range("radius", self.radius, 0.0, 1000.0);
        v.nested("radii", &self.radii);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum ClipPreset {
    Circle,
    Ellipse,
    RoundedRect,
    Stadium,
    Pill,
    Arch,
    Halfmoon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// Preset mask parameters; each preset reads only the fields it needs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct ClipPresetParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tl: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tr: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub br: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bl: Option<f64>,
    /// Which side an arch / halfmoon bulges toward.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// Bulge height as a fraction of the short edge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// Shrinks the shape inside the block bounds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inset: Option<f64>,
}

impl Validate for ClipPresetParams {
    fn validate(&self, v: &mut Validator) {
        for (f, n) in [("tl", self.tl), ("tr", self.tr), ("br", self.br), ("bl", self.bl)] {
            v.opt_range(f, n, 0.0, 10_000.0);
        }
        v.opt_range("height", self.height, 0.0, 1.0);
        v.opt_range("inset", self.inset, 0.0, 1.0);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ClipPath {
    Preset {
        shape: ClipPreset,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        params: Option<ClipPresetParams>,
    },
    /// Raw SVG path `d`, for imported shapes with no preset equivalent.
    Path { d: String },
}

impl Validate for ClipPath {
    fn validate(&self, v: &mut Validator) {
        match self {
            ClipPath::Preset { params, .. } => v.nested("params", params),
            ClipPath::Path { d } => v.max_len("d", d, MAX_PATH_D),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default, rename_all = "camelCase")]
pub struct Shadow {
    pub offset_x: f64,
    pub offset_y: f64,
    pub blur: f64,
    pub spread: f64,
    pub color: Color,
    /// Inner shadow instead of drop shadow.
    pub inset: bool,
}

impl Default for Shadow {
    fn default() -> Self {
        Self {
            offset_x: 0.0,
            offset_y: 2.0,
            blur: 4.0,
            spread: 0.0,
            color: Color::hex("rgba(0,0,0,0.25)"),
            inset: false,
        }
    }
}

impl Validate for Shadow {
    fn validate(&self, v: &mut Validator) {
        v.range("offsetX", self.offset_x, -200.0, 200.0);
        v.range("offsetY", self.offset_y, -200.0, 200.0);
        v.range("blur", self.blur, 0.0, 200.0);
        v.range("spread", self.spread, -200.0, 200.0);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct GradientStop {
    pub color: Color,
    /// Offset along the gradient, 0..=1.
    pub offset: f64,
}

impl Validate for GradientStop {
    fn validate(&self, v: &mut Validator) {
        v.range("offset", self.offset, 0.0, 1.0);
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    SoftLight,
    HardLight,
    Darken,
    Lighten,
    ColorDodge,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DuotoneFilter {
    /// Colour mapped to shadows. Hex-only: the duotone maths parses hex.
    pub shadow: HexColor,
    /// Colour mapped to highlights.
    pub highlight: HexColor,
    /// 1 = full duotone, 0 = original image.
    #[serde(default = "d::one")]
    pub intensity: f64,
}

impl Validate for DuotoneFilter {
    fn validate(&self, v: &mut Validator) {
        v.range("intensity", self.intensity, 0.0, 1.0);
    }
}

/// CSS filter adjustments plus optional duotone. Absent fields contribute
/// nothing to the rendered filter.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default, rename_all = "camelCase")]
pub struct ImageFilter {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duotone: Option<DuotoneFilter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grayscale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brightness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contrast: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saturate: Option<f64>,
    /// Pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blur: Option<f64>,
    /// Degrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hue_rotate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sepia: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invert: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blend_mode: Option<BlendMode>,
}

impl Validate for ImageFilter {
    fn validate(&self, v: &mut Validator) {
        v.nested("duotone", &self.duotone);
        v.opt_range("grayscale", self.grayscale, 0.0, 1.0);
        v.opt_range("brightness", self.brightness, 0.0, 3.0);
        v.opt_range("contrast", self.contrast, 0.0, 3.0);
        v.opt_range("saturate", self.saturate, 0.0, 3.0);
        v.opt_range("blur", self.blur, 0.0, 50.0);
        v.opt_range("hueRotate", self.hue_rotate, -360.0, 360.0);
        v.opt_range("sepia", self.sepia, 0.0, 1.0);
        v.opt_range("invert", self.invert, 0.0, 1.0);
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ImageFit {
    #[default]
    Cover,
    Contain,
    Fill,
    Tile,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum RadialShape {
    Circle,
    #[default]
    Ellipse,
}

fn default_angle() -> f64 {
    180.0
}

fn default_position() -> String {
    "center".into()
}

/// Every "paint a colour / gradient / image" site.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Fill {
    Solid {
        color: Color,
    },
    LinearGradient {
        /// Degrees; 180 = top to bottom.
        #[serde(default = "default_angle")]
        angle: f64,
        stops: Vec<GradientStop>,
    },
    RadialGradient {
        #[serde(default)]
        shape: RadialShape,
        stops: Vec<GradientStop>,
    },
    ConicGradient {
        /// Starting angle in degrees.
        #[serde(default)]
        from: f64,
        stops: Vec<GradientStop>,
    },
    Image {
        src: String,
        #[serde(default)]
        fit: ImageFit,
        /// CSS `background-position`.
        #[serde(default = "default_position")]
        position: String,
    },
}

impl Validate for Fill {
    fn validate(&self, v: &mut Validator) {
        match self {
            Fill::Solid { .. } => {}
            Fill::LinearGradient { stops, .. }
            | Fill::RadialGradient { stops, .. }
            | Fill::ConicGradient { stops, .. } => {
                v.count("stops", stops.len(), 2, 10);
                v.each("stops", stops, 10);
            }
            Fill::Image { src, position, .. } => {
                v.max_len("src", src, MAX_URL);
                v.max_len("position", position, 50);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LayerCommon {
    #[serde(default = "d::one")]
    pub opacity: f64,
    #[serde(default)]
    pub blend_mode: BlendMode,
    #[serde(default = "d::t")]
    pub visible: bool,
}

impl Default for LayerCommon {
    fn default() -> Self {
        Self { opacity: 1.0, blend_mode: BlendMode::Normal, visible: true }
    }
}

impl Validate for LayerCommon {
    fn validate(&self, v: &mut Validator) {
        v.range("opacity", self.opacity, 0.0, 1.0);
    }
}

fn black() -> Color {
    Color::hex("#000000")
}

/// One layer in a background stack, painted back to front.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum BackgroundLayer {
    Color {
        value: Color,
        #[serde(flatten)]
        common: LayerCommon,
    },
    Gradient {
        fill: Fill,
        #[serde(flatten)]
        common: LayerCommon,
    },
    Image {
        src: String,
        #[serde(default)]
        fit: ImageFit,
        #[serde(default = "default_position")]
        position: String,
        /// Zoom applied around `position`; 1 = none.
        #[serde(default = "d::one")]
        scale: f64,
        #[serde(flatten)]
        common: LayerCommon,
    },
    Pattern {
        /// Id into the pattern preset library.
        preset: String,
        #[serde(default = "black")]
        color: Color,
        #[serde(default = "d::one")]
        scale: f64,
        #[serde(default)]
        rotation: f64,
        #[serde(flatten)]
        common: LayerCommon,
    },
    Decoration {
        /// Id into the decoration preset library.
        preset: String,
        #[serde(default = "black")]
        color: Color,
        /// Stage position; absent = stretch to cover the stage.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<super::primitives::Position>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<super::primitives::Size>,
        #[serde(flatten)]
        common: LayerCommon,
    },
}

impl Validate for BackgroundLayer {
    fn validate(&self, v: &mut Validator) {
        match self {
            BackgroundLayer::Color { common, .. } => common.validate(v),
            BackgroundLayer::Gradient { fill, common } => {
                v.nested("fill", fill);
                common.validate(v);
            }
            BackgroundLayer::Image { src, position, scale, common, .. } => {
                v.max_len("src", src, MAX_URL);
                v.max_len("position", position, 50);
                v.range("scale", *scale, 0.1, 10.0);
                common.validate(v);
            }
            BackgroundLayer::Pattern { preset, scale, common, .. } => {
                v.max_len("preset", preset, 50);
                v.range("scale", *scale, 0.1, 10.0);
                common.validate(v);
            }
            BackgroundLayer::Decoration { preset, size, common, .. } => {
                v.max_len("preset", preset, 50);
                v.nested("size", size);
                common.validate(v);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum StackMode {
    /// Ignore the theme background.
    #[default]
    Replace,
    /// Paint over the theme background.
    Over,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct BackgroundStack {
    pub layers: Vec<BackgroundLayer>,
    /// Only meaningful on slides; ignored on themes.
    pub mode: StackMode,
}

impl Validate for BackgroundStack {
    fn validate(&self, v: &mut Validator) {
        v.each("layers", &self.layers, MAX_BG_LAYERS);
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum FontStyle {
    #[default]
    Normal,
    Italic,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum VerticalAlign {
    #[default]
    Top,
    Center,
    Bottom,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum TextDecoration {
    #[default]
    None,
    Underline,
    LineThrough,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TextTransform {
    #[default]
    None,
    Uppercase,
    Lowercase,
    Capitalize,
}

/// How a text box handles overflowing content. Absent = clip. The expand
/// modes grow the box at author time; rendered, `expandX` doesn't wrap and
/// the modes that grow downward show words past the box's bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum TextOverflow {
    ExpandX,
    ExpandY,
    Expand,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default, rename_all = "camelCase")]
pub struct TextStyle {
    pub font_family: String,
    pub font_size: f64,
    pub font_weight: FontWeight,
    pub font_style: FontStyle,
    pub color: Color,
    pub text_align: TextAlign,
    pub vertical_align: VerticalAlign,
    pub line_height: f64,
    pub letter_spacing: f64,
    pub text_decoration: TextDecoration,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_shadow: Option<Shadow>,
    pub text_transform: TextTransform,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overflow: Option<TextOverflow>,
    /// The theme style this text follows: a `theme.textStyles` id on a text
    /// block, a `theme.buttonStyles` id on a button. The style's values are
    /// copied in when it is picked, and again when a theme is applied, so a
    /// course renders the same without it. (Added in 1.3.0.)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<Id>,
    /// Space between the box's edges and its words, as a text box's
    /// margins in PowerPoint and Storyline. None when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inset: Option<Sides>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font_family: "Inter".into(),
            font_size: 16.0,
            font_weight: FontWeight::W400,
            font_style: FontStyle::Normal,
            color: black(),
            text_align: TextAlign::Left,
            vertical_align: VerticalAlign::Top,
            line_height: 1.5,
            letter_spacing: 0.0,
            text_decoration: TextDecoration::None,
            text_shadow: None,
            text_transform: TextTransform::None,
            overflow: None,
            preset: None,
            inset: None,
        }
    }
}

impl Validate for TextStyle {
    fn validate(&self, v: &mut Validator) {
        v.max_len("fontFamily", &self.font_family, MAX_NAME);
        v.positive("fontSize", self.font_size);
        v.range("fontSize", self.font_size, 0.0, 1000.0);
        v.positive("lineHeight", self.line_height);
        v.range("lineHeight", self.line_height, 0.0, 10.0);
        v.range("letterSpacing", self.letter_spacing, -20.0, 100.0);
        v.nested("textShadow", &self.text_shadow);
        v.nested("inset", &self.inset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn background_layers_decode_with_defaults() {
        let stack: BackgroundStack = serde_json::from_value(json!({
            "layers": [
                { "kind": "color", "value": "#112233" },
                { "kind": "gradient", "fill": { "kind": "linear-gradient",
                    "stops": [{ "color": "#000", "offset": 0 }, { "color": "#fff", "offset": 1 }] } },
                { "kind": "image", "src": "bg.png", "opacity": 0.5 }
            ],
            "mode": "over"
        }))
        .unwrap();
        assert_eq!(stack.mode, StackMode::Over);
        match &stack.layers[1] {
            BackgroundLayer::Gradient { fill: Fill::LinearGradient { angle, .. }, common } => {
                assert_eq!(*angle, 180.0);
                assert!(common.visible);
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(stack.check().is_ok());
        let round: BackgroundStack = serde_json::from_value(serde_json::to_value(&stack).unwrap()).unwrap();
        assert_eq!(round, stack);
    }

    #[test]
    fn out_of_range_values_are_reported_with_paths() {
        let stack: BackgroundStack = serde_json::from_value(json!({
            "layers": [{ "kind": "gradient", "fill": { "kind": "radial-gradient",
                "stops": [{ "color": "#000", "offset": 2 }] } }]
        }))
        .unwrap();
        let errs = stack.check().unwrap_err().0;
        let paths: Vec<_> = errs.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(paths, ["/layers/0/fill/stops", "/layers/0/fill/stops/0/offset"]);
    }

    #[test]
    fn hostile_colour_is_rejected_at_decode() {
        let r: Result<Shadow, _> = serde_json::from_value(json!({ "color": "red,0 0 9e9px red" }));
        assert!(r.is_err());
    }
}
