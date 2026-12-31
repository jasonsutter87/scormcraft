//! CSS colours (what a course holds) as red, green, blue and alpha.

use scormcraft_core::schema::Theme;
use scormcraft_core::Color;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub rgb: [u8; 3],
    /// 0 is clear, 1 is solid.
    pub a: f64,
}

pub const BLACK: Rgba = Rgba { rgb: [0, 0, 0], a: 1.0 };
pub const WHITE: Rgba = Rgba { rgb: [255, 255, 255], a: 1.0 };
pub const CLEAR: Rgba = Rgba { rgb: [255, 255, 255], a: 0.0 };

impl Rgba {
    /// `1A2B3C`.
    pub fn hex(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.rgb[0], self.rgb[1], self.rgb[2])
    }

    pub fn faded(self, opacity: f64) -> Rgba {
        Rgba { a: (self.a * opacity).clamp(0.0, 1.0), ..self }
    }

    pub fn is_clear(self) -> bool {
        self.a < 0.004
    }
}

/// `color` with a theme colour (`var(--pd-…)`) looked up. `current` is what
/// `currentColor` means here.
pub fn resolve(color: &Color, theme: &Theme, current: Rgba) -> Rgba {
    parse(color.as_str(), theme, current, 0).unwrap_or(BLACK)
}

pub fn parse(s: &str, theme: &Theme, current: Rgba, depth: u8) -> Option<Rgba> {
    let s = s.trim();
    if let Some(name) = s.strip_prefix("var(--pd-").and_then(|r| r.strip_suffix(')')) {
        // A theme colour may name another; a loop of them ends here.
        if depth > 4 {
            return None;
        }
        let vars = theme.colors.vars();
        let (_, c) = vars.iter().find(|(n, _)| n == name)?;
        return parse(c.as_str(), theme, current, depth + 1);
    }
    match s {
        "transparent" => return Some(CLEAR),
        "currentColor" => return Some(current),
        _ => {}
    }
    if let Some(h) = s.strip_prefix('#') {
        let v = |i: usize, n: usize| h.get(i..i + n).and_then(|x| u8::from_str_radix(x, 16).ok());
        return match h.len() {
            3 => Some(Rgba { rgb: [v(0, 1)? * 17, v(1, 1)? * 17, v(2, 1)? * 17], a: 1.0 }),
            6 => Some(Rgba { rgb: [v(0, 2)?, v(2, 2)?, v(4, 2)?], a: 1.0 }),
            8 => Some(Rgba { rgb: [v(0, 2)?, v(2, 2)?, v(4, 2)?], a: f64::from(v(6, 2)?) / 255.0 }),
            _ => None,
        };
    }
    let (name, args) = s.strip_suffix(')')?.split_once('(')?;
    let parts: Vec<&str> = args.split([',', '/', ' ']).filter(|p| !p.is_empty()).collect();
    let num = |i: usize, whole: f64| -> Option<f64> {
        let p = parts.get(i)?;
        match p.strip_suffix('%') {
            Some(p) => Some(p.parse::<f64>().ok()? / 100.0 * whole),
            None => p.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse().ok(),
        }
    };
    let a = if parts.len() > 3 { num(3, 1.0)?.clamp(0.0, 1.0) } else { 1.0 };
    let byte = |v: f64| v.round().clamp(0.0, 255.0) as u8;
    match name.trim_end_matches('a') {
        "rgb" => Some(Rgba { rgb: [byte(num(0, 255.0)?), byte(num(1, 255.0)?), byte(num(2, 255.0)?)], a }),
        "hsl" => {
            let turn = match parts.first()? {
                p if p.ends_with("turn") => 360.0,
                p if p.ends_with("grad") => 0.9,
                p if p.ends_with("rad") => 180.0 / std::f64::consts::PI,
                _ => 1.0,
            };
            let h = (num(0, 360.0)? * turn).rem_euclid(360.0);
            let pct = |i: usize| parts.get(i)?.trim_end_matches('%').parse::<f64>().ok().map(|v| (v / 100.0).clamp(0.0, 1.0));
            let (s, l) = (pct(1)?, pct(2)?);
            let k = |n: f64| (n + h / 30.0) % 12.0;
            let f = |n: f64| l - s * l.min(1.0 - l) * (k(n) - 3.0).min(9.0 - k(n)).clamp(-1.0, 1.0);
            Some(Rgba { rgb: [byte(f(0.0) * 255.0), byte(f(8.0) * 255.0), byte(f(4.0) * 255.0)], a })
        }
        _ => None,
    }
}

/// `top` painted over a solid `under`.
pub fn over(top: Rgba, under: Rgba) -> Rgba {
    let mix = |i: usize| (f64::from(top.rgb[i]) * top.a + f64::from(under.rgb[i]) * (1.0 - top.a)).round() as u8;
    Rgba { rgb: [mix(0), mix(1), mix(2)], a: 1.0 }
}

/// Whether white reads better on it than black.
pub fn is_dark(c: Rgba) -> bool {
    let [r, g, b] = c.rgb.map(f64::from);
    0.299 * r + 0.587 * g + 0.114 * b < 140.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_form_a_course_may_hold() {
        let t = Theme::default();
        let p = |s: &str| parse(s, &t, WHITE, 0).unwrap();
        assert_eq!(p("#0af"), Rgba { rgb: [0, 170, 255], a: 1.0 });
        assert_eq!(p("#11223380").rgb, [17, 34, 51]);
        assert!((p("#11223380").a - 0.5).abs() < 0.01);
        assert_eq!(p("rgba(15, 23, 42, 0.10)"), Rgba { rgb: [15, 23, 42], a: 0.1 });
        assert_eq!(p("rgb(100% 0% 0% / 50%)"), Rgba { rgb: [255, 0, 0], a: 0.5 });
        assert_eq!(p("hsl(120, 100%, 25%)").rgb, [0, 128, 0]);
        assert_eq!(p("hsl(0.5turn 100% 50%)").rgb, [0, 255, 255]);
        assert!(p("transparent").is_clear());
        assert_eq!(p("currentColor"), WHITE);
        assert_eq!(p("var(--pd-primary)"), p(t.colors.primary.as_str()));
        assert!(parse("var(--pd-none)", &t, WHITE, 0).is_none());
    }
}
