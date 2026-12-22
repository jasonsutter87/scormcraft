//! The pattern and decoration presets of a slide's background layers.
//!
//! Each is drawn with CSS gradients in the layer's own colour, so a course
//! carries no extra files for them and a theme colour stays a theme colour.
//! A preset this doesn't know draws nothing.

use std::fmt::Write as _;

use scormcraft_core::schema::{Position, Size};
use scormcraft_core::Color;

/// The patterns: they repeat across the whole slide.
pub const PATTERNS: [&str; 5] = ["dots", "grid", "lines", "diagonal", "checks"];
/// The decorations: one shape, stretched over the slide or placed on it.
pub const DECORATIONS: [&str; 5] = ["corner", "rings", "wedge", "band", "glow"];

/// The size of a pattern's repeat at scale 1, in stage pixels.
const TILE: f64 = 24.0;

/// To two decimals, as the rest of the styles are written.
fn px(v: f64) -> String {
    format!("{}px", (v * 100.0).round() / 100.0)
}

/// The declarations that paint pattern `preset`, or `None` if there is none
/// of that name.
pub fn pattern(preset: &str, color: &Color, scale: f64, rotation: f64) -> Option<String> {
    let tile = TILE * scale;
    let (thin, size) = (px(scale.max(1.0)), px(tile));
    let mut css = match preset {
        "dots" => format!("background:radial-gradient(circle,{color} {},transparent {}) 0 0/{size} {size};", px(tile / 10.0), px(tile / 10.0 + 0.7)),
        "grid" => format!(
            "background:linear-gradient({color} {thin},transparent {thin}) 0 0/{size} {size},linear-gradient(90deg,{color} {thin},transparent {thin}) 0 0/{size} {size};"
        ),
        "lines" => format!("background:linear-gradient({color} {thin},transparent {thin}) 0 0/{size} {size};"),
        "diagonal" => {
            let stripe = px(tile / 4.0);
            format!("background:repeating-linear-gradient(45deg,{color} 0 {stripe},transparent {stripe} {size});")
        }
        "checks" => format!("background:repeating-conic-gradient({color} 0% 25%,transparent 0% 50%) 0 0/{size} {size};"),
        _ => return None,
    };
    if rotation.rem_euclid(360.0) != 0.0 && rotation.is_finite() {
        // Bigger than the slide, so turning it leaves no bare corners; the
        // stage cuts off the rest.
        let _ = write!(css, "inset:-100%;transform:rotate({}deg);", (rotation.rem_euclid(360.0) * 100.0).round() / 100.0);
    }
    Some(css)
}

/// The declarations that paint decoration `preset`: over the whole slide, or
/// in the box it is given.
pub fn decoration(preset: &str, color: &Color, position: Option<Position>, size: Option<Size>) -> Option<String> {
    let mut css = match preset {
        "corner" => format!("background:radial-gradient(circle at 100% 0%,{color} 30%,transparent 30.2%);"),
        "rings" => format!(
            "background:radial-gradient(circle at 100% 100%,transparent 18%,{color} 18.2% 20%,transparent 20.2% 28%,{color} 28.2% 30%,transparent 30.2%);"
        ),
        "wedge" => format!("background:linear-gradient(135deg,{color} 22%,transparent 22.1%);"),
        "band" => format!("background:linear-gradient(90deg,{color} 3%,transparent 3%);"),
        "glow" => format!("background:radial-gradient(circle at 50% 0%,{color},transparent 60%);"),
        _ => return None,
    };
    if let Some(s) = size {
        let at = position.unwrap_or_default();
        let _ = write!(css, "inset:auto;left:{};top:{};width:{};height:{};", px(at.x), px(at.y), px(s.width), px(s.height));
    }
    Some(css)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_paints_in_the_layers_colour() {
        let c = Color::hex("#123456");
        for p in PATTERNS {
            let css = pattern(p, &c, 1.0, 0.0).unwrap_or_else(|| panic!("{p}"));
            assert!(css.starts_with("background:") && css.ends_with(';') && css.contains("#123456"), "{p}: {css}");
            assert!(!css.contains("rotate"), "{p}: {css}");
        }
        for d in DECORATIONS {
            let css = decoration(d, &c, None, None).unwrap_or_else(|| panic!("{d}"));
            assert!(css.starts_with("background:") && css.contains("#123456") && !css.contains("inset"), "{d}: {css}");
        }
    }

    #[test]
    fn an_unknown_preset_paints_nothing() {
        let c = Color::hex("#000000");
        assert_eq!(pattern("x;color:red", &c, 1.0, 0.0), None);
        assert_eq!(decoration("dots", &c, None, None), None);
    }

    #[test]
    fn scale_and_turn_change_a_pattern() {
        let c = Color::hex("#000000");
        assert!(pattern("grid", &c, 2.0, 0.0).unwrap().contains("48px 48px"));
        let turned = pattern("lines", &c, 1.0, -30.0).unwrap();
        assert!(turned.contains("inset:-100%;transform:rotate(330deg);"), "{turned}");
    }

    #[test]
    fn a_decoration_with_a_size_stays_in_its_box() {
        let css = decoration("glow", &Color::hex("#000000"), Some(Position { x: 10.0, y: 20.0 }), Some(Size { width: 300.0, height: 200.0 })).unwrap();
        assert!(css.ends_with("inset:auto;left:10px;top:20px;width:300px;height:200px;"), "{css}");
    }
}
