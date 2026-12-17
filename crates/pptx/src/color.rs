//! DrawingML colours: the literal forms, theme colours resolved through the
//! theme and the colour map, and the transforms applied on top (`lumMod`,
//! `lumOff`, `tint`, `shade`, `alpha`, ...).

use std::collections::HashMap;

use roxmltree::Node;

use scormcraft_core::limits::MAX_NAME;

use crate::xml;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f64,
}

impl Rgba {
    pub const BLACK: Rgba = Rgba { r: 0, g: 0, b: 0, a: 1.0 };
    pub const WHITE: Rgba = Rgba { r: 255, g: 255, b: 255, a: 1.0 };

    pub fn from_hex(s: &str) -> Option<Rgba> {
        let s = s.trim().trim_start_matches('#');
        if s.len() != 6 || !s.is_ascii() {
            return None;
        }
        let v = u32::from_str_radix(s, 16).ok()?;
        Some(Rgba { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8, a: 1.0 })
    }

    /// A CSS colour `scormcraft_core::Color` accepts: `#rrggbb`, or `rgba()`
    /// when translucent.
    pub fn css(self) -> String {
        if self.a >= 0.999 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("rgba({}, {}, {}, {:.3})", self.r, self.g, self.b, self.a.clamp(0.0, 1.0))
        }
    }

    fn to_hsl(self) -> (f64, f64, f64) {
        let (r, g, b) = (f64::from(self.r) / 255.0, f64::from(self.g) / 255.0, f64::from(self.b) / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let l = (max + min) / 2.0;
        if (max - min).abs() < 1e-9 {
            return (0.0, 0.0, l);
        }
        let d = max - min;
        let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
        let h = if (max - r).abs() < 1e-9 {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if (max - g).abs() < 1e-9 {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h / 6.0, s, l)
    }

    fn from_hsl(h: f64, s: f64, l: f64, a: f64) -> Rgba {
        let hue = |p: f64, q: f64, mut t: f64| {
            if t < 0.0 {
                t += 1.0;
            }
            if t > 1.0 {
                t -= 1.0;
            }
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
        let (r, g, b) = if s <= 0.0 {
            (l, l, l)
        } else {
            let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
            let p = 2.0 * l - q;
            (hue(p, q, h + 1.0 / 3.0), hue(p, q, h), hue(p, q, h - 1.0 / 3.0))
        };
        let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        Rgba { r: byte(r), g: byte(g), b: byte(b), a }
    }

    fn mix(self, other: Rgba, keep: f64) -> Rgba {
        let m = |a: u8, b: u8| (f64::from(a) * keep + f64::from(b) * (1.0 - keep)).round().clamp(0.0, 255.0) as u8;
        Rgba { r: m(self.r, other.r), g: m(self.g, other.g), b: m(self.b, other.b), a: self.a }
    }
}

/// The theme's colour scheme and font scheme.
#[derive(Debug, Clone, Default)]
pub struct Theme {
    colors: HashMap<String, Rgba>,
    pub major_font: String,
    pub minor_font: String,
}

impl Theme {
    /// Read `a:clrScheme` and `a:fontScheme`; a missing or odd theme gives
    /// the Office defaults for whatever it lacks.
    pub fn parse(xml_text: Option<&str>) -> Theme {
        let mut theme = Theme::office();
        let Some(doc) = xml_text.and_then(|t| xml::parse(t).ok()) else { return theme };
        if let Some(scheme) = xml::find(doc.root_element(), "clrScheme") {
            for slot in scheme.children().filter(|c| c.is_element()) {
                let Some(inner) = slot.children().find(|c| c.is_element()) else { continue };
                let hex = match inner.tag_name().name() {
                    "srgbClr" => xml::attr(inner, "val"),
                    "sysClr" => xml::attr(inner, "lastClr").or_else(|| xml::attr(inner, "val")),
                    _ => None,
                };
                // Copied for each slide: only the slots a theme has.
                if let (Some(c), Some(own)) = (hex.and_then(Rgba::from_hex), theme.colors.get_mut(slot.tag_name().name())) {
                    *own = c;
                }
            }
        }
        let font = |which: &str| {
            let f = xml::find(doc.root_element(), which)?;
            let latin = xml::child(f, "latin")?;
            xml::attr(latin, "typeface").filter(|t| !t.is_empty() && t.len() <= MAX_NAME).map(str::to_owned)
        };
        if let Some(f) = font("majorFont") {
            theme.major_font = f;
        }
        if let Some(f) = font("minorFont") {
            theme.minor_font = f;
        }
        theme
    }

    /// The default "Office" theme.
    pub fn office() -> Theme {
        let colors = [
            ("dk1", "000000"),
            ("lt1", "FFFFFF"),
            ("dk2", "44546A"),
            ("lt2", "E7E6E6"),
            ("accent1", "4472C4"),
            ("accent2", "ED7D31"),
            ("accent3", "A5A5A5"),
            ("accent4", "FFC000"),
            ("accent5", "5B9BD5"),
            ("accent6", "70AD47"),
            ("hlink", "0563C1"),
            ("folHlink", "954F72"),
        ];
        Theme {
            colors: colors.iter().filter_map(|(k, v)| Some(((*k).to_owned(), Rgba::from_hex(v)?))).collect(),
            major_font: "Calibri Light".into(),
            minor_font: "Calibri".into(),
        }
    }
}

/// Resolves colour elements against a theme and a colour map.
#[derive(Debug, Clone)]
pub struct Palette {
    pub theme: Theme,
    map: HashMap<String, String>,
}

impl Palette {
    /// `clr_map` is the `p:clrMap` (or `a:overrideClrMapping`) element.
    pub fn new(theme: Theme, clr_map: Option<Node>) -> Palette {
        let mut map: HashMap<String, String> =
            [("bg1", "lt1"), ("tx1", "dk1"), ("bg2", "lt2"), ("tx2", "dk2")].iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect();
        if let Some(m) = clr_map {
            for a in m.attributes().filter(|a| a.value().len() <= MAX_NAME) {
                map.insert(a.name().to_owned(), a.value().to_owned());
            }
        }
        Palette { theme, map }
    }

    fn scheme(&self, name: &str) -> Option<Rgba> {
        let mapped = self.map.get(name).map(String::as_str).unwrap_or(name);
        self.theme.colors.get(mapped).or_else(|| self.theme.colors.get(name)).copied()
    }

    /// The default text colour (`tx1`).
    pub fn text_color(&self) -> Rgba {
        self.scheme("tx1").unwrap_or(Rgba::BLACK)
    }

    /// A theme font reference (`+mj-lt`, `+mn-lt`) or a literal name.
    pub fn font(&self, typeface: &str) -> Option<String> {
        let name = match typeface {
            "+mj-lt" | "+mj-ea" | "+mj-cs" => &self.theme.major_font,
            "+mn-lt" | "+mn-ea" | "+mn-cs" => &self.theme.minor_font,
            t => t,
        };
        (!name.is_empty() && name.len() <= MAX_NAME).then(|| name.to_owned())
    }

    /// The colour of the first colour element under `parent` (a
    /// `solidFill`, a gradient stop, a `bgRef`, ...). `ph` is what the
    /// style-matrix colour `phClr` stands for.
    pub fn color_in(&self, parent: Node, ph: Option<Rgba>) -> Option<Rgba> {
        parent.children().filter(|c| c.is_element()).find_map(|c| self.color(c, ph))
    }

    /// Resolve one colour element, with its transforms applied in order.
    pub fn color(&self, n: Node, ph: Option<Rgba>) -> Option<Rgba> {
        let val = xml::attr(n, "val").unwrap_or("");
        let mut c = match n.tag_name().name() {
            "srgbClr" => Rgba::from_hex(val)?,
            "sysClr" => xml::attr(n, "lastClr").and_then(Rgba::from_hex).or(match val {
                "window" => Some(Rgba::WHITE),
                "windowText" => Some(Rgba::BLACK),
                _ => None,
            })?,
            "schemeClr" if val == "phClr" => ph?,
            "schemeClr" => self.scheme(val)?,
            "prstClr" => preset_color(val)?,
            _ => return None,
        };
        for t in n.children().filter(|c| c.is_element()) {
            let v = xml::num(t, "val").unwrap_or(0.0) / 100_000.0;
            match t.tag_name().name() {
                "lumMod" | "lumOff" | "satMod" | "satOff" => {
                    let (h, mut s, mut l) = c.to_hsl();
                    match t.tag_name().name() {
                        "lumMod" => l *= v,
                        "lumOff" => l += v,
                        "satMod" => s *= v,
                        _ => s += v,
                    }
                    c = Rgba::from_hsl(h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0), c.a);
                }
                "tint" => c = c.mix(Rgba::WHITE, v.clamp(0.0, 1.0)),
                "shade" => c = c.mix(Rgba::BLACK, v.clamp(0.0, 1.0)),
                "alpha" => c.a = v.clamp(0.0, 1.0),
                "alphaMod" => c.a = (c.a * v).clamp(0.0, 1.0),
                _ => {}
            }
        }
        Some(c)
    }
}

fn preset_color(name: &str) -> Option<Rgba> {
    let hex = match name {
        "black" => "000000",
        "white" => "FFFFFF",
        "red" => "FF0000",
        "green" => "008000",
        "blue" => "0000FF",
        "yellow" => "FFFF00",
        "gray" | "grey" => "808080",
        "orange" => "FFA500",
        "purple" => "800080",
        "cyan" => "00FFFF",
        "magenta" => "FF00FF",
        _ => return None,
    };
    Rgba::from_hex(hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pal() -> Palette {
        Palette::new(Theme::office(), None)
    }

    fn resolve(xml_text: &str) -> Option<Rgba> {
        let src = format!("<a:solidFill xmlns:a='x'>{xml_text}</a:solidFill>");
        let doc = xml::parse(&src).unwrap();
        pal().color_in(doc.root_element(), None)
    }

    #[test]
    fn literal_colours() {
        assert_eq!(resolve("<a:srgbClr val='B30000'/>").unwrap().css(), "#b30000");
        assert_eq!(resolve("<a:prstClr val='white'/>").unwrap().css(), "#ffffff");
        assert_eq!(resolve("<a:sysClr val='windowText' lastClr='000000'/>").unwrap().css(), "#000000");
        assert!(resolve("<a:hslClr val='1'/>").is_none());
    }

    #[test]
    fn theme_colours_go_through_the_colour_map() {
        assert_eq!(resolve("<a:schemeClr val='accent1'/>").unwrap().css(), "#4472c4");
        assert_eq!(resolve("<a:schemeClr val='bg1'/>").unwrap().css(), "#ffffff");
        assert_eq!(resolve("<a:schemeClr val='tx1'/>").unwrap().css(), "#000000");
        let src = "<p:clrMap xmlns:p='x' bg1='dk1' tx1='lt1'/>";
        let doc = xml::parse(src).unwrap();
        let p = Palette::new(Theme::office(), Some(doc.root_element()));
        let fill = xml::parse("<a:f xmlns:a='x'><a:schemeClr val='bg1'/></a:f>").unwrap();
        assert_eq!(p.color_in(fill.root_element(), None).unwrap().css(), "#000000");
    }

    #[test]
    fn transforms() {
        // 50% luminance modulation of white is mid grey.
        let c = resolve("<a:schemeClr val='bg1'><a:lumMod val='50000'/></a:schemeClr>").unwrap();
        assert!((i32::from(c.r) - 128).abs() <= 1 && c.r == c.g && c.g == c.b, "{c:?}");
        // lumMod 75% + lumOff 25% of black lightens it to 25% grey.
        let c = resolve("<a:srgbClr val='000000'><a:lumMod val='75000'/><a:lumOff val='25000'/></a:srgbClr>").unwrap();
        assert!((i32::from(c.r) - 64).abs() <= 1, "{c:?}");
        let c = resolve("<a:srgbClr val='FF0000'><a:alpha val='50000'/></a:srgbClr>").unwrap();
        assert_eq!(c.css(), "rgba(255, 0, 0, 0.500)");
        let c = resolve("<a:srgbClr val='000000'><a:tint val='50000'/></a:srgbClr>").unwrap();
        assert!((i32::from(c.r) - 128).abs() <= 1);
        let c = resolve("<a:srgbClr val='FFFFFF'><a:shade val='50000'/></a:srgbClr>").unwrap();
        assert!((i32::from(c.r) - 128).abs() <= 1);
    }

    #[test]
    fn every_css_form_validates_as_a_scormcraft_colour() {
        for c in [Rgba::BLACK, Rgba { r: 1, g: 2, b: 3, a: 0.25 }] {
            assert!(scormcraft_core::Color::try_from(c.css()).is_ok(), "{}", c.css());
        }
    }

    #[test]
    fn theme_fonts() {
        let theme = Theme::parse(Some(
            "<a:theme xmlns:a='x'><a:themeElements><a:clrScheme name='t'><a:dk1><a:sysClr val='windowText' lastClr='111111'/></a:dk1>\
             <a:accent1><a:srgbClr val='FF8800'/></a:accent1></a:clrScheme>\
             <a:fontScheme><a:majorFont><a:latin typeface='Georgia'/></a:majorFont><a:minorFont><a:latin typeface='Verdana'/></a:minorFont></a:fontScheme>\
             </a:themeElements></a:theme>",
        ));
        let p = Palette::new(theme, None);
        assert_eq!(p.font("+mj-lt").as_deref(), Some("Georgia"));
        assert_eq!(p.font("+mn-lt").as_deref(), Some("Verdana"));
        assert_eq!(p.font("Impact").as_deref(), Some("Impact"));
        assert_eq!(p.scheme("tx1").unwrap().css(), "#111111");
        assert_eq!(p.scheme("accent1").unwrap().css(), "#ff8800");
        assert_eq!(p.scheme("accent2").unwrap().css(), "#ed7d31", "gaps fall back to Office");
    }
}
