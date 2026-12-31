//! CSS for course styling. Shared by the player and the studio canvas so
//! both paint identically.
//!
//! Every value written into a style comes from a validated type (`Color`,
//! numbers) or is checked here (media URLs, path data, position tokens),
//! so course data can't inject CSS.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::sync::LazyLock;

use scormcraft_core::schema::{
    BackdropFilter, BlendMode, Block, BlockBase, Border, BorderStyle, ClipPath, ClipPreset, Cursor, Direction, Easing, Fill,
    FontStyle, GradientStop, ImageFilter, ImageFit, Outline, OutlineStyle, RadialShape, Shadow, TextAlign,
    TextDecoration, TextOverflow, TextStyle, TextTransform, Transition, VerticalAlign,
};
use scormcraft_core::MediaSrc;
use regex::Regex;

use crate::flow::{self, FlowParent};

/// Turns a course media reference into a URL the browser can load.
pub trait Assets {
    /// `src` is already a validated relative path or https URL.
    fn url(&self, src: &MediaSrc) -> String;
}

/// Relative paths resolve against a base URL; https URLs pass through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseUrl(pub String);

impl Assets for BaseUrl {
    fn url(&self, src: &MediaSrc) -> String {
        let s = src.as_str();
        if s.starts_with("https://") {
            s.to_owned()
        } else {
            format!("{}/{}", self.0.trim_end_matches('/'), s)
        }
    }
}

/// `url("...")` for an untrusted string, or `None` if it isn't a safe
/// media reference.
pub fn css_url(src: &str, assets: &dyn Assets) -> Option<String> {
    let src = MediaSrc::try_from(src).ok()?;
    let url = assets.url(&src);
    // Escape everything that could close the string or the function.
    let escaped: String = url
        .chars()
        .flat_map(|c| match c {
            '"' | '\\' | '\n' | '\r' | '(' | ')' => format!("%{:02X}", c as u32).chars().collect::<Vec<_>>(),
            c => vec![c],
        })
        .collect();
    Some(format!("url(\"{escaped}\")"))
}

fn n(x: f64) -> String {
    // Short, locale-free number formatting.
    let r = (x * 1000.0).round() / 1000.0;
    if r == r.trunc() { format!("{}", r as i64) } else { format!("{r}") }
}

fn easing(e: Easing) -> &'static str {
    match e {
        Easing::Linear => "linear",
        Easing::Ease => "ease",
        Easing::EaseIn => "ease-in",
        Easing::EaseOut => "ease-out",
        Easing::EaseInOut => "ease-in-out",
        Easing::Bounce => "cubic-bezier(0.34, 1.56, 0.64, 1)",
    }
}

pub fn blend(b: BlendMode) -> &'static str {
    match b {
        BlendMode::Normal => "normal",
        BlendMode::Multiply => "multiply",
        BlendMode::Screen => "screen",
        BlendMode::Overlay => "overlay",
        BlendMode::SoftLight => "soft-light",
        BlendMode::HardLight => "hard-light",
        BlendMode::Darken => "darken",
        BlendMode::Lighten => "lighten",
        BlendMode::ColorDodge => "color-dodge",
    }
}

fn stops(stops: &[GradientStop]) -> String {
    stops.iter().map(|s| format!("{} {}%", s.color, n(s.offset * 100.0))).collect::<Vec<_>>().join(", ")
}

static POSITION_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:left|right|top|bottom|center|-?\d+(?:\.\d+)?(?:%|px)?)$").unwrap());

/// A CSS position (`center`, `top left`, `30% 70%`), or `None`.
pub fn position(s: &str) -> Option<String> {
    let tokens: Vec<&str> = s.split_whitespace().collect();
    ((1..=2).contains(&tokens.len()) && tokens.iter().all(|t| POSITION_TOKEN.is_match(t))).then(|| tokens.join(" "))
}

/// The `background` shorthand for a fill.
pub fn fill(f: &Fill, assets: &dyn Assets) -> Option<String> {
    Some(match f {
        Fill::Solid { color } => color.to_string(),
        Fill::LinearGradient { angle, stops: s } => format!("linear-gradient({}deg, {})", n(*angle), stops(s)),
        Fill::RadialGradient { shape, stops: s } => {
            let shape = if *shape == RadialShape::Circle { "circle" } else { "ellipse" };
            format!("radial-gradient({shape}, {})", stops(s))
        }
        Fill::ConicGradient { from, stops: s } => format!("conic-gradient(from {}deg, {})", n(*from), stops(s)),
        Fill::Image { src, fit, position: pos } => {
            let url = css_url(src, assets)?;
            let pos = position(pos).unwrap_or_else(|| "center".into());
            let (size, repeat) = match fit {
                ImageFit::Cover => ("cover", "no-repeat"),
                ImageFit::Contain => ("contain", "no-repeat"),
                ImageFit::Fill => ("100% 100%", "no-repeat"),
                ImageFit::Tile => ("auto", "repeat"),
            };
            format!("{url} {pos} / {size} {repeat}")
        }
    })
}

pub fn shadow(s: &Shadow) -> String {
    format!(
        "{}{}px {}px {}px {}px {}",
        if s.inset { "inset " } else { "" },
        n(s.offset_x),
        n(s.offset_y),
        n(s.blur),
        n(s.spread),
        s.color
    )
}

pub fn filter(f: &ImageFilter) -> String {
    let mut parts = Vec::new();
    let mut push = |name: &str, v: Option<f64>, unit: &str| {
        if let Some(v) = v {
            parts.push(format!("{name}({}{unit})", n(v)));
        }
    };
    push("grayscale", f.grayscale, "");
    push("brightness", f.brightness, "");
    push("contrast", f.contrast, "");
    push("saturate", f.saturate, "");
    push("blur", f.blur, "px");
    push("hue-rotate", f.hue_rotate, "deg");
    push("sepia", f.sepia, "");
    push("invert", f.invert, "");
    parts.join(" ")
}

fn backdrop(b: &BackdropFilter) -> String {
    let mut parts = Vec::new();
    if let Some(v) = b.blur {
        parts.push(format!("blur({}px)", n(v)));
    }
    for (name, v) in [("saturate", b.saturate), ("contrast", b.contrast), ("brightness", b.brightness)] {
        if let Some(v) = v {
            parts.push(format!("{name}({})", n(v)));
        }
    }
    parts.join(" ")
}

static PATH_DATA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[MmLlHhVvCcSsQqTtAaZz0-9eE.,+\-\s]*$").unwrap());

/// `clip-path` for a mask.
pub fn clip(c: &ClipPath) -> Option<String> {
    match c {
        ClipPath::Path { d } => PATH_DATA.is_match(d).then(|| format!("path(\"{d}\")")),
        ClipPath::Preset { shape, params } => {
            let p = params.clone().unwrap_or_default();
            let inset = p.inset.unwrap_or(0.0) * 50.0;
            let h = p.height.unwrap_or(0.5) * 100.0;
            let dir = p.direction.unwrap_or(Direction::Up);
            Some(match shape {
                ClipPreset::Circle => format!("circle({}% at 50% 50%)", n(50.0 - inset)),
                ClipPreset::Ellipse => format!("ellipse({0}% {0}% at 50% 50%)", n(50.0 - inset)),
                ClipPreset::RoundedRect => {
                    let r = |v: Option<f64>| format!("{}px", n(v.unwrap_or(16.0)));
                    format!("inset({}% round {} {} {} {})", n(inset), r(p.tl), r(p.tr), r(p.br), r(p.bl))
                }
                ClipPreset::Stadium | ClipPreset::Pill => format!("inset({}% round 9999px)", n(inset)),
                ClipPreset::Arch => {
                    let h = n(h);
                    match dir {
                        Direction::Up => format!("inset(0 round 50% 50% 0 0 / {h}% {h}% 0 0)"),
                        Direction::Down => format!("inset(0 round 0 0 50% 50% / 0 0 {h}% {h}%)"),
                        Direction::Left => format!("inset(0 round {h}% 0 0 {h}% / 50% 0 0 50%)"),
                        Direction::Right => format!("inset(0 round 0 {h}% {h}% 0 / 0 50% 50% 0)"),
                    }
                }
                ClipPreset::Halfmoon => match dir {
                    Direction::Up => format!("ellipse(50% {}% at 50% 100%)", n(h * 2.0)),
                    Direction::Down => format!("ellipse(50% {}% at 50% 0%)", n(h * 2.0)),
                    Direction::Left => format!("ellipse({}% 50% at 100% 50%)", n(h * 2.0)),
                    Direction::Right => format!("ellipse({}% 50% at 0% 50%)", n(h * 2.0)),
                },
            })
        }
    }
}

fn outline(o: &Outline) -> String {
    let style = match o.style {
        OutlineStyle::Solid => "solid",
        OutlineStyle::Dashed => "dashed",
        OutlineStyle::Dotted => "dotted",
        OutlineStyle::Double => "double",
        OutlineStyle::None => "none",
    };
    format!("outline:{}px {style} {};outline-offset:{}px;", n(o.width), o.color, n(o.offset))
}

fn cursor(c: Cursor) -> &'static str {
    match c {
        Cursor::Default => "default",
        Cursor::Pointer => "pointer",
        Cursor::Grab => "grab",
        Cursor::Text => "text",
        Cursor::Move => "move",
        Cursor::Help => "help",
        Cursor::NotAllowed => "not-allowed",
    }
}

/// The block's own transform functions (rotation, flips). An animation frame
/// composes its functions after these, so they must not be dropped.
pub fn base_transform(b: &BlockBase) -> Vec<String> {
    let mut transform = Vec::new();
    if b.rotation != 0.0 {
        transform.push(format!("rotate({}deg)", n(b.rotation)));
    }
    if b.flip_h || b.flip_v {
        transform.push(format!("scale({}, {})", if b.flip_h { -1 } else { 1 }, if b.flip_v { -1 } else { 1 }));
    }
    transform
}

/// The outline of a shape kind, applied to the block's own box. An explicit
/// mask (`clip`) on the block takes its place.
pub fn shape_outline(shape: scormcraft_core::schema::ShapeKind) -> &'static str {
    use scormcraft_core::schema::ShapeKind;
    match shape {
        ShapeKind::Rectangle => "",
        ShapeKind::Circle => "border-radius:50%;",
        ShapeKind::Triangle => "clip-path:polygon(50% 0, 100% 100%, 0 100%);",
        ShapeKind::RightTriangle => "clip-path:polygon(0 0, 100% 100%, 0 100%);",
        ShapeKind::Line => "clip-path:inset(calc(50% - 1px) 0);",
        ShapeKind::Arrow => "clip-path:polygon(0 35%, 65% 35%, 65% 10%, 100% 50%, 65% 90%, 65% 65%, 0 65%);",
        ShapeKind::Star => {
            "clip-path:polygon(50% 0, 61% 35%, 98% 35%, 68% 57%, 79% 91%, 50% 70%, 21% 91%, 32% 57%, 2% 35%, 39% 35%);"
        }
    }
}

/// Inline style for a block's box: geometry, transform and surface paint.
/// Each part is optional and emitted in a fixed order.
pub fn block_box(block: &Block, assets: &dyn Assets) -> String {
    block_box_in(block, assets, None, false)
}

/// [`block_box`] for a block that may sit in a flow container: `parent` is
/// that container, and the block is sized by flow, not placed by `position`.
/// A flow container also gets its own layout rules. With `reflow`, the slide
/// is laid out for a phone (see [`flow`]).
pub fn block_box_in(block: &Block, assets: &dyn Assets, parent: Option<FlowParent>, reflow: bool) -> String {
    let b: &BlockBase = &block.base;
    let mut s = box_geometry(block, parent, reflow);
    s.push_str(&flow::container_css(&block.kind, reflow));
    if let Some(p) = box_paint(block, assets) {
        let _ = write!(s, "background:{p};");
    }
    if let Some(border) = &b.border {
        s.push_str(&border_css(border));
    }
    let shadows: Vec<String> = b.shadow.iter().chain(&b.shadows).map(shadow).collect();
    if !shadows.is_empty() {
        let _ = write!(s, "box-shadow:{};", shadows.join(", "));
    }
    if let Some(o) = &b.outline {
        s.push_str(&outline(o));
    }
    if let Some(c) = b.clip.as_ref().and_then(clip) {
        let _ = write!(s, "clip-path:{c};");
    } else if let scormcraft_core::schema::BlockKind::Shape { shape, .. } = &block.kind {
        // The box carries the shape's fill, so the box takes its outline.
        s.push_str(shape_outline(*shape));
    }
    if let Some(f) = b.backdrop_filter.as_ref().map(backdrop).filter(|f| !f.is_empty()) {
        let _ = write!(s, "backdrop-filter:{f};");
    }
    if let Some(c) = b.cursor {
        let _ = write!(s, "cursor:{};", cursor(c));
    }
    if let Some(t) = &b.transition {
        s.push_str(&transition(t));
    }
    s
}

/// Position, size, opacity, stacking and the block's own transform.
fn box_geometry(block: &Block, parent: Option<FlowParent>, reflow: bool) -> String {
    let b = &block.base;
    let mut s = match parent {
        None if reflow && flow::is_reflow_root(block) => flow::REFLOW_ROOT_CSS.to_owned(),
        None => format!(
            "position:absolute;left:{}px;top:{}px;width:{}px;height:{}px;box-sizing:border-box;",
            n(b.position.x),
            n(b.position.y),
            n(b.size.width),
            n(b.size.height),
        ),
        Some(p) => flow::child_css(block, p),
    };
    let _ = write!(s, "opacity:{};z-index:{};", n(b.opacity), b.layer_order);
    let transform = base_transform(b);
    if !transform.is_empty() {
        let _ = write!(s, "transform:{};", transform.join(" "));
    }
    if let Some(o) = b.transform_origin.as_deref().and_then(position) {
        let _ = write!(s, "transform-origin:{o};");
    }
    s
}

/// The `background` fill if it is paintable, else the plain `fill`, else
/// the kind's default (shapes and buttons have one).
fn box_paint(block: &Block, assets: &dyn Assets) -> Option<String> {
    let b = &block.base;
    b.background
        .as_ref()
        .and_then(|f| fill(f, assets))
        .or_else(|| b.fill.clone().or_else(|| block.kind.default_fill()).map(|c| c.to_string()))
}

/// Per-corner radii win over the single radius; a zero radius is omitted.
fn border_css(border: &Border) -> String {
    let style = match border.style {
        BorderStyle::Solid => "solid",
        BorderStyle::Dashed => "dashed",
        BorderStyle::Dotted => "dotted",
        BorderStyle::None => "none",
    };
    let mut s = format!("border:{}px {style} {};", n(border.width), border.color);
    match &border.radii {
        Some(r) => {
            let _ = write!(s, "border-radius:{}px {}px {}px {}px;", n(r.tl), n(r.tr), n(r.br), n(r.bl));
        }
        None if border.radius > 0.0 => {
            let _ = write!(s, "border-radius:{}px;", n(border.radius));
        }
        None => {}
    }
    s
}

/// A property name that isn't plain lowercase-and-dashes becomes `all`, so
/// the author's string can't break out of the declaration.
fn transition(t: &Transition) -> String {
    let prop = if t.property.bytes().all(|c| c.is_ascii_lowercase() || c == b'-') { t.property.as_str() } else { "all" };
    format!("transition:{prop} {}ms {};", n(t.duration_ms), easing(t.easing))
}

/// Inline style for text content.
pub fn text(t: &TextStyle) -> String {
    let align = match t.text_align {
        TextAlign::Left => "left",
        TextAlign::Center => "center",
        TextAlign::Right => "right",
        TextAlign::Justify => "justify",
    };
    let valign = match t.vertical_align {
        VerticalAlign::Top => "flex-start",
        VerticalAlign::Center => "center",
        VerticalAlign::Bottom => "flex-end",
    };
    let deco = match t.text_decoration {
        TextDecoration::None => "none",
        TextDecoration::Underline => "underline",
        TextDecoration::LineThrough => "line-through",
    };
    let transform = match t.text_transform {
        TextTransform::None => "none",
        TextTransform::Uppercase => "uppercase",
        TextTransform::Lowercase => "lowercase",
        TextTransform::Capitalize => "capitalize",
    };
    let weight = serde_json_str(&t.font_weight);
    let mut s = format!(
        "font-family:{};font-size:{}px;font-weight:{weight};font-style:{};color:{};text-align:{align};\
         display:flex;flex-direction:column;justify-content:{valign};line-height:{};letter-spacing:{}px;\
         text-decoration:{deco};text-transform:{transform};width:100%;height:100%;overflow:hidden;",
        font_family(&t.font_family),
        n(t.font_size),
        if t.font_style == FontStyle::Italic { "italic" } else { "normal" },
        t.color,
        n(t.line_height),
        n(t.letter_spacing),
    );
    if let Some(sh) = &t.text_shadow {
        let _ = write!(s, "text-shadow:{}px {}px {}px {};", n(sh.offset_x), n(sh.offset_y), n(sh.blur), sh.color);
    }
    if matches!(t.overflow, Some(TextOverflow::ExpandX | TextOverflow::Expand)) {
        s.push_str("white-space:nowrap;");
    }
    // A box that grows to its words shows them all, even before the
    // studio has measured it (an import can't).
    if matches!(t.overflow, Some(TextOverflow::ExpandY | TextOverflow::Expand)) {
        s.push_str("overflow:visible;");
    }
    if let Some(i) = &t.inset {
        let _ = write!(s, "box-sizing:border-box;padding:{}px {}px {}px {}px;", n(i.top), n(i.right), n(i.bottom), n(i.left));
    }
    s
}

/// Inline style for words set in `t` inside something else's box: its font,
/// colour and spacing, without the layout [`text`] adds.
pub fn font(t: &TextStyle) -> String {
    format!(
        "font-family:{};font-size:{}px;font-weight:{};font-style:{};color:{};line-height:{};letter-spacing:{}px;",
        font_family(&t.font_family),
        n(t.font_size),
        serde_json_str(&t.font_weight),
        if t.font_style == FontStyle::Italic { "italic" } else { "normal" },
        t.color,
        n(t.line_height),
        n(t.letter_spacing),
    )
}

fn serde_json_str<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

/// The two theme font stacks a text style may name instead of a family. The
/// stage defines them from the theme's `fonts.heading` and `fonts.body`.
pub const THEME_FONTS: [&str; 2] = ["var(--pd-font-heading)", "var(--pd-font-body)"];

/// A quoted font family with a generic fallback. Characters that could end
/// the declaration are dropped. `var(--pd-font-heading)` and
/// `var(--pd-font-body)` pass through, to follow the theme's fonts.
pub fn font_family(name: &str) -> String {
    if THEME_FONTS.contains(&name) {
        return name.to_owned();
    }
    let clean: String = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).collect();
    let clean = clean.trim();
    if clean.is_empty() { "sans-serif".into() } else { format!("\"{clean}\", sans-serif") }
}

/// WCAG contrast ratio of two relative luminances.
pub fn contrast(a: f64, b: f64) -> f64 {
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

/// Relative luminance of a `#hex` or `rgb()` colour.
pub fn luminance(c: &str) -> Option<f64> {
    let [r, g, b] = rgb(c)?;
    let lin = |v: f64| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    Some(0.2126 * lin(r / 255.0) + 0.7152 * lin(g / 255.0) + 0.0722 * lin(b / 255.0))
}

fn rgb(c: &str) -> Option<[f64; 3]> {
    if let Some(h) = c.strip_prefix('#') {
        let h: Vec<u8> = match h.len() {
            3 | 4 => h.bytes().take(3).flat_map(|b| [b, b]).collect(),
            6 | 8 => h.bytes().take(6).collect(),
            _ => return None,
        };
        let v = |i: usize| u8::from_str_radix(std::str::from_utf8(&h[i..i + 2]).ok()?, 16).ok().map(f64::from);
        return Some([v(0)?, v(2)?, v(4)?]);
    }
    let inner = c.strip_prefix("rgb")?.trim_start_matches('a').trim_start_matches('(').trim_end_matches(')');
    let mut parts = inner.split(|ch: char| ch == ',' || ch == '/' || ch.is_whitespace()).filter(|p| !p.is_empty());
    let mut next = || parts.next()?.trim_end_matches('%').parse::<f64>().ok();
    Some([next()?, next()?, next()?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn assets() -> BaseUrl {
        BaseUrl("https://cdn.example.com/course".into())
    }

    #[test]
    fn fills() {
        let f: Fill = serde_json::from_value(json!({ "kind": "linear-gradient", "angle": 90,
            "stops": [{ "color": "#000", "offset": 0 }, { "color": "#fff", "offset": 1 }] })).unwrap();
        assert_eq!(fill(&f, &assets()).unwrap(), "linear-gradient(90deg, #000 0%, #fff 100%)");
        let img: Fill = serde_json::from_value(json!({ "kind": "image", "src": "media/a.png", "position": "top left" })).unwrap();
        assert_eq!(
            fill(&img, &assets()).unwrap(),
            "url(\"https://cdn.example.com/course/media/a.png\") top left / cover no-repeat"
        );
    }

    #[test]
    fn hostile_values_never_reach_css() {
        let bad: Fill = serde_json::from_value(json!({ "kind": "image", "src": "javascript:alert(1)" })).unwrap();
        assert_eq!(fill(&bad, &assets()), None);
        let sneaky: Fill =
            serde_json::from_value(json!({ "kind": "image", "src": "https://x.com/a\")};body{display:none" })).unwrap();
        let css = fill(&sneaky, &assets()).unwrap_or_default();
        // The string can only close where url(...) itself ends.
        assert_eq!(css.matches("\")").count(), 1, "{css}");
        assert!(css.contains("a%22%29"), "{css}");
        assert_eq!(position("center; color:red"), None);
        assert_eq!(clip(&ClipPath::Path { d: "M0 0\"); x(".into() }), None);
        let fam = font_family("Inter\"; } body { x");
        let inner = fam.trim_start_matches('"').trim_end_matches("\", sans-serif");
        assert!(!inner.contains(['"', ';', '{', '}']), "{fam}");
    }

    #[test]
    fn block_box_paints_defaults_and_transforms() {
        let b: Block = serde_json::from_value(json!({
            "id": "00000001-0000-4000-8000-000000000000", "type": "shape", "shape": "rectangle",
            "position": { "x": 10, "y": 20 }, "size": { "width": 100, "height": 50 },
            "rotation": 45, "flipH": true, "border": { "width": 2, "radius": 8 },
            "clip": { "kind": "preset", "shape": "circle" }
        }))
        .unwrap();
        let css = block_box(&b, &assets());
        for part in [
            "left:10px;top:20px;width:100px;height:50px;",
            "transform:rotate(45deg) scale(-1, 1);",
            "background:#cccccc;",
            "border:2px solid #000000;border-radius:8px;",
            "clip-path:circle(50% at 50% 50%);",
        ] {
            assert!(css.contains(part), "missing {part} in {css}");
        }
        // An animation frame is composed after these, so flips survive it.
        assert_eq!(base_transform(&b.base), ["rotate(45deg)", "scale(-1, 1)"]);
    }

    /// Pins `block_box` with every optional property set, in output order.
    #[test]
    fn block_box_with_every_property() {
        let b: Block = serde_json::from_value(json!({
            "id": "00000001-0000-4000-8000-000000000000", "type": "shape", "shape": "rectangle",
            "position": { "x": 1.5, "y": 2 }, "size": { "width": 30, "height": 40 }, "opacity": 0.5, "layerOrder": 3,
            "rotation": 10, "flipV": true, "transformOrigin": "top left",
            "background": { "kind": "solid", "color": "#112233" }, "fill": "#445566",
            "border": { "width": 1, "style": "dashed", "color": "#ff0000", "radii": { "tl": 1, "tr": 2, "br": 3, "bl": 4 } },
            "shadow": { "offsetX": 1, "offsetY": 2, "blur": 3, "spread": 4, "color": "#000000", "inset": true },
            "shadows": [{ "blur": 5 }],
            "outline": { "width": 2, "color": "#00ff00", "style": "dotted", "offset": 1 },
            "clip": { "kind": "preset", "shape": "circle" },
            "backdropFilter": { "blur": 4, "saturate": 1.5 },
            "cursor": "pointer",
            "transition": { "property": "opacity", "durationMs": 200, "easing": "easeIn" }
        }))
        .unwrap();
        let css = block_box(&b, &assets());
        assert_eq!(
            css,
            "position:absolute;left:1.5px;top:2px;width:30px;height:40px;box-sizing:border-box;opacity:0.5;z-index:3;\
             transform:rotate(10deg) scale(1, -1);transform-origin:top left;background:#112233;\
             border:1px dashed #ff0000;border-radius:1px 2px 3px 4px;\
             box-shadow:inset 1px 2px 3px 4px #000000, 0px 2px 5px 0px rgba(0,0,0,0.25);\
             outline:2px dotted #00ff00;outline-offset:1px;clip-path:circle(50% at 50% 50%);\
             backdrop-filter:blur(4px) saturate(1.5);cursor:pointer;transition:opacity 200ms ease-in;"
        );
        let mut no_paint = b.clone();
        no_paint.base.background = None;
        no_paint.base.border.as_mut().unwrap().radii = None;
        no_paint.base.border.as_mut().unwrap().radius = 6.0;
        no_paint.base.transition.as_mut().unwrap().property = "opacity; x".into();
        // Falls back to the plain fill, a single radius, and `all` for an
        // unsafe property name.
        let want = css
            .replace("background:#112233;", "background:#445566;")
            .replace("border-radius:1px 2px 3px 4px;", "border-radius:6px;")
            .replace("transition:opacity", "transition:all");
        assert_eq!(block_box(&no_paint, &assets()), want);
    }
}

/// The property names an inline style sets, lower case.
pub fn property_names(style: &str) -> BTreeSet<String> {
    style
        .split(';')
        .filter_map(|d| d.split_once(':'))
        .map(|(name, _)| name.trim().to_ascii_lowercase())
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'))
        .collect()
}

/// A value for `property` that undoes whatever a block set it to: what it
/// is when no style sets it.
pub fn neutral(property: &str) -> &'static str {
    match property {
        "pointer-events" | "cursor" | "touch-action" | "z-index" | "width" | "height" | "left" | "top" | "right" | "bottom" => "auto",
        "opacity" => "1",
        "translate" => "none",
        "mix-blend-mode" => "normal",
        "visibility" => "visible",
        "background" | "background-image" | "border" | "box-shadow" | "outline" | "filter" | "backdrop-filter" | "clip-path" | "transform"
        | "transition" | "animation" | "text-shadow" | "mask" => "none",
        _ => "initial",
    }
}

#[cfg(test)]
mod neutral_tests {
    use super::*;

    #[test]
    fn property_names_skip_what_isnt_one() {
        let names = property_names("pointer-events:none;filter:grayscale(0.6);background:url(data:image/png;base64,AAA=) center;Opacity:0.6;");
        assert_eq!(names.into_iter().collect::<Vec<_>>(), ["background", "filter", "opacity", "pointer-events"]);
        assert_eq!(neutral("pointer-events"), "auto");
        assert_eq!(neutral("filter"), "none");
    }
}
