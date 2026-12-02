//! Colour transforms as DrawingML defines them, which Storyline writes beside
//! a colour (`<schemeClr val="accent1"/><lumMod val="75000"/>`): without them
//! a "darker accent" or a "lighter text colour" comes out as the plain colour.

/// An sRGB colour, each channel 0..=1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb(pub f64, pub f64, pub f64);

/// A transform, with its value as a fraction (`75000` is 0.75).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Transform {
    LumMod(f64),
    LumOff(f64),
    Lum(f64),
    SatMod(f64),
    SatOff(f64),
    Sat(f64),
    Tint(f64),
    Shade(f64),
}

impl Transform {
    /// The transform an element name stands for. `alpha` is not one: it is
    /// transparency, not a change of colour.
    pub fn parse(name: &str, val: f64) -> Option<Transform> {
        let v = val / 100_000.0;
        Some(match name {
            "lumMod" => Transform::LumMod(v),
            "lumOff" => Transform::LumOff(v),
            "lum" => Transform::Lum(v),
            "satMod" => Transform::SatMod(v),
            "satOff" => Transform::SatOff(v),
            "sat" => Transform::Sat(v),
            "tint" => Transform::Tint(v),
            "shade" => Transform::Shade(v),
            _ => return None,
        })
    }
}

pub fn parse_hex(hex: &str) -> Option<Rgb> {
    let h = hex.strip_prefix('#')?;
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|v| f64::from(v) / 255.0);
    Some(Rgb(c(0)?, c(2)?, c(4)?))
}

pub fn to_hex(c: Rgb) -> String {
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c.0), b(c.1), b(c.2))
}

fn to_linear(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(v: f64) -> f64 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn to_hsl(c: Rgb) -> (f64, f64, f64) {
    let (max, min) = (c.0.max(c.1).max(c.2), c.0.min(c.1).min(c.2));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-12 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if (max - c.0).abs() < 1e-12 {
        ((c.1 - c.2) / d).rem_euclid(6.0)
    } else if (max - c.1).abs() < 1e-12 {
        (c.2 - c.0) / d + 2.0
    } else {
        (c.0 - c.1) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
    if s < 1e-12 {
        return Rgb(l, l, l);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |t: f64| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    Rgb(f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0))
}

/// `c` with the transforms applied in order. Lightness and saturation work in
/// HSL; tint and shade mix with white or black in linear light, as Office does.
pub fn apply(c: Rgb, transforms: &[Transform]) -> Rgb {
    let mut c = c;
    for t in transforms {
        c = match *t {
            Transform::LumMod(v) => with_hsl(c, |h, s, l| (h, s, l * v)),
            Transform::LumOff(v) => with_hsl(c, |h, s, l| (h, s, l + v)),
            Transform::Lum(v) => with_hsl(c, |h, s, _| (h, s, v)),
            Transform::SatMod(v) => with_hsl(c, |h, s, l| (h, s * v, l)),
            Transform::SatOff(v) => with_hsl(c, |h, s, l| (h, s + v, l)),
            Transform::Sat(v) => with_hsl(c, |h, _, l| (h, v, l)),
            Transform::Tint(v) => {
                let m = |x: f64| from_linear(1.0 - (1.0 - to_linear(x)) * v);
                Rgb(m(c.0), m(c.1), m(c.2))
            }
            Transform::Shade(v) => {
                let m = |x: f64| from_linear(to_linear(x) * v);
                Rgb(m(c.0), m(c.1), m(c.2))
            }
        };
    }
    c
}

fn with_hsl(c: Rgb, f: impl FnOnce(f64, f64, f64) -> (f64, f64, f64)) -> Rgb {
    let (h, s, l) = to_hsl(c);
    let (h, s, l) = f(h, s, l);
    from_hsl(h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(hex: &str, t: &[Transform]) -> String {
        to_hex(apply(parse_hex(hex).unwrap(), t))
    }

    #[test]
    fn hex_round_trips() {
        assert_eq!(to_hex(parse_hex("#29b494").unwrap()), "#29b494");
        assert_eq!(parse_hex("29b494"), None);
        assert_eq!(parse_hex("#29b49"), None);
    }

    #[test]
    fn lightness_modulates_and_offsets_in_hsl() {
        // Office's "Accent 1, darker 25%": lumMod 75% on 4472C4.
        assert_eq!(run("#4472c4", &[Transform::LumMod(0.75)]), "#2f5597");
        // "Lighter 40%": lumMod 60% then lumOff 40%.
        assert_eq!(run("#4472c4", &[Transform::LumMod(0.6), Transform::LumOff(0.4)]), "#8faadc");
        assert_eq!(run("#ffffff", &[Transform::LumMod(0.5)]), "#808080");
    }

    #[test]
    fn saturation_scales_and_clamps() {
        assert_eq!(run("#808080", &[Transform::SatMod(1.75)]), "#808080", "grey has no saturation to scale");
        let more = parse_hex(&run("#4472c4", &[Transform::SatMod(1.75)])).unwrap();
        let (_, s0, _) = to_hsl(parse_hex("#4472c4").unwrap());
        let (_, s1, _) = to_hsl(more);
        assert!(s1 > s0 && s1 <= 1.0);
    }

    #[test]
    fn tint_lightens_and_shade_darkens_in_linear_light() {
        assert_eq!(run("#000000", &[Transform::Tint(0.5)]), "#bcbcbc");
        assert_eq!(run("#ffffff", &[Transform::Shade(0.5)]), "#bcbcbc");
        assert_eq!(run("#29b494", &[Transform::Tint(1.0)]), "#29b494");
        assert_eq!(run("#29b494", &[Transform::Shade(1.0)]), "#29b494");
        assert_eq!(run("#29b494", &[Transform::Shade(0.0)]), "#000000");
    }

    #[test]
    fn transforms_are_named_by_their_elements() {
        assert_eq!(Transform::parse("lumMod", 75_000.0), Some(Transform::LumMod(0.75)));
        assert_eq!(Transform::parse("alpha", 50_000.0), None);
        assert_eq!(Transform::parse("grad", 9.0), None);
    }
}
