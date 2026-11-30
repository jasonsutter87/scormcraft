//! Colour maths for skins: parsing plain colours, mixing, WCAG contrast.

pub type Rgb = [u8; 3];
pub const WHITE: Rgb = [255, 255, 255];

/// A plain colour: `#rgb`, `#rrggbb`, `rgb(r, g, b)` or `rgba(r, g, b, a)`
/// (alpha is accepted and dropped: tokens are opaque). Nothing else.
pub fn parse_color(s: &str) -> Option<Rgb> {
    let t = s.trim();
    if t.len() > 40 {
        return None;
    }
    if let Some(h) = t.strip_prefix('#') {
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let d = |i: usize| u8::from_str_radix(&h[i..i + 1].repeat(2), 16).ok();
        let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        return match h.len() {
            3 => Some([d(0)?, d(1)?, d(2)?]),
            6 => Some([p(0)?, p(2)?, p(4)?]),
            _ => None,
        };
    }
    let lower = t.to_ascii_lowercase();
    let (body, with_alpha) = match lower.strip_prefix("rgba(") {
        Some(b) => (b, true),
        None => (lower.strip_prefix("rgb(")?, false),
    };
    let body = body.strip_suffix(')')?;
    let parts: Vec<&str> = body.split(',').map(str::trim).collect();
    if parts.len() != if with_alpha { 4 } else { 3 } {
        return None;
    }
    let mut c = [0u8; 3];
    for i in 0..3 {
        let p = parts[i];
        if p.is_empty() || p.len() > 3 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        c[i] = u8::try_from(p.parse::<u16>().ok()?).ok()?;
    }
    if with_alpha {
        let a = parts[3];
        if a.is_empty() || a.len() > 5 || !a.bytes().all(|b| b.is_ascii_digit() || b == b'.') || a.matches('.').count() > 1 {
            return None;
        }
        let a: f64 = a.parse().ok()?;
        if !(0.0..=1.0).contains(&a) {
            return None;
        }
    }
    Some(c)
}

pub fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// `a` towards `b` by `t` (0 is `a`, 1 is `b`).
pub fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let m = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t).round().clamp(0.0, 255.0) as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])]
}

pub fn luminance(c: Rgb) -> f64 {
    let f = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}

/// WCAG contrast ratio, 1 to 21.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `c`, moved towards `toward` just far enough to reach `min` contrast on
/// every one of `on`.
pub fn readable(c: Rgb, on: &[Rgb], min: f64, toward: Rgb) -> Rgb {
    for step in 0..=20 {
        let cand = mix(c, toward, step as f64 / 20.0);
        if on.iter().all(|b| contrast(cand, *b) >= min) {
            return cand;
        }
    }
    toward
}
