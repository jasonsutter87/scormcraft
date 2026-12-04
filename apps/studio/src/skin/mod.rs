//! App skins: themes for the studio itself (not for course slides, which
//! have their own themes). A skin is a handful of colour tokens, a corner
//! radius, a font and a layout. Everything else the stylesheet needs (hover
//! greys, tints, rings, shadows, text-safe accent) is derived from them here,
//! so any set of tokens gives a complete, readable interface.
//!
//! A `.scormskin` file is plain JSON; [`parse`] checks every value (see
//! `docs/development.md`): colours, `px` lengths and a font-family list from a
//! fixed pattern, and nothing that could load or run anything.

mod color;
pub mod dialog;
pub mod files;
pub mod store;

pub use color::{contrast, parse_color, Rgb};
use crate::i18n::{mark, tr};
use crate::trf;
use color::{hex, mix, readable, WHITE};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The file format's name and version, in every `.scormskin`.
pub const FORMAT: &str = "scormskin";
pub const VERSION: u32 = 1;
/// A skin file bigger than this is refused unread.
pub const MAX_FILE: usize = 16 * 1024;
const MAX_NAME: usize = 40;
const MAX_BLURB: usize = 160;
const MAX_TOKEN: usize = 200;
const MAX_FAMILIES: usize = 8;
/// The corner radius, in px, a skin may ask for.
pub const MAX_RADIUS: u32 = 24;

/// Where the toolbar lives: `Ribbon` is docked and tabbed (Office style);
/// `Floating` is SCORMCraft's own floating toolbar.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    Ribbon,
    Floating,
}

impl Layout {
    pub fn as_str(self) -> &'static str {
        match self {
            Layout::Ribbon => "ribbon",
            Layout::Floating => "floating",
        }
    }
}

/// The colour tokens: file key, label, and how each is used.
/// Labels are English, translated where they are shown.
pub const COLORS: [(&str, &str); 12] = [
    ("bg", mark("Background")),
    ("surface", mark("Panels")),
    ("ink", mark("Text")),
    ("muted", mark("Secondary text")),
    ("faint", mark("Hints")),
    ("line", mark("Borders")),
    ("hover", mark("Hover")),
    ("accent", mark("Accent")),
    ("accent-ink", mark("Text on accent")),
    ("good", mark("Success")),
    ("bad", mark("Error")),
    ("warn", mark("Warning")),
];

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Skin {
    pub id: String,
    pub name: String,
    pub blurb: String,
    /// Worked out from the background, never taken from a file.
    pub dark: bool,
    pub layout: Layout,
    /// Colour tokens as `#rrggbb`, in [`COLORS`] order.
    pub colors: Vec<(String, String)>,
    pub radius: u32,
    pub font: String,
}

pub const SYSTEM_FONT: &str = "-apple-system, BlinkMacSystemFont, \"Segoe UI\", system-ui, sans-serif";

/// Font choices the dialog offers (a custom list can be typed too).
pub const FONTS: [(&str, &str); 4] = [
    ("System", SYSTEM_FONT),
    ("Inter", "Inter, -apple-system, BlinkMacSystemFont, \"Segoe UI\", system-ui, sans-serif"),
    ("Serif", "Charter, \"Iowan Old Style\", Georgia, serif"),
    ("Monospace", "ui-monospace, Menlo, Consolas, monospace"),
];

/// The built-in skins' ids, names and blurbs. Names and blurbs are English,
/// translated where shown (see [`Skin::display_name`]); a skin's stored name
/// is never translated.
const BUILTIN_TEXT: [(&str, &str, &str); 5] = [
    ("classic", mark("Classic"), mark("Light grey chrome, a white ribbon with tabs and a blue accent, as in Office apps.")),
    ("workshop", mark("Workshop"), mark("The SCORMCraft look: eucalyptus green on drafting paper, with a floating toolbar.")),
    ("night-gum", mark("Night Gum"), mark("Dark eucalyptus with a pale gum-leaf accent, easy on the eyes after dark.")),
    ("studio", mark("Studio"), mark("Clean cool greys with a calm slate-blue accent.")),
    ("high-contrast", mark("High Contrast"), mark("Black on white with strong borders and a heavy focus ring (WCAG AAA).")),
];

fn make(id: &str, name: &str, blurb: &str, layout: Layout, radius: u32, font: &str, c: [&str; 12]) -> Skin {
    let colors: Vec<(String, String)> = COLORS.iter().zip(c).map(|((k, _), v)| ((*k).to_owned(), v.to_owned())).collect();
    let mut s = Skin { id: id.into(), name: name.into(), blurb: blurb.into(), dark: false, layout, colors, radius, font: font.into() };
    s.dark = s.compute_dark();
    s
}

/// The default skin's id.
pub const DEFAULT_ID: &str = "classic";

/// The built-in skins, Classic first.
pub fn builtins() -> Vec<Skin> {
    use Layout::*;
    vec![
        make(
            BUILTIN_TEXT[0].0,
            BUILTIN_TEXT[0].1,
            BUILTIN_TEXT[0].2,
            Ribbon,
            3,
            SYSTEM_FONT,
            ["#e6e7e9", "#ffffff", "#1b1c1e", "#464a51", "#585d66", "#c2c6cc", "#e7e9ec", "#1a68d3", "#ffffff", "#157a3a", "#b42318", "#9a5200"],
        ),
        make(
            BUILTIN_TEXT[1].0,
            BUILTIN_TEXT[1].1,
            BUILTIN_TEXT[1].2,
            Floating,
            10,
            FONTS[1].1,
            ["#f6f1e4", "#fffdf7", "#15131c", "#4b4658", "#5f5a6b", "#d8cfb8", "#efe9da", "#1f6b5c", "#ffffff", "#15803d", "#b91c1c", "#9a4a06"],
        ),
        make(
            BUILTIN_TEXT[2].0,
            BUILTIN_TEXT[2].1,
            BUILTIN_TEXT[2].2,
            Floating,
            10,
            FONTS[1].1,
            ["#0b2a24", "#10332c", "#f6f1e4", "#c3d6cf", "#a2bdb3", "#2d5a4f", "#18453c", "#9fd8c6", "#0b2a24", "#7fd69b", "#ffa49c", "#f2c06b"],
        ),
        make(
            BUILTIN_TEXT[3].0,
            BUILTIN_TEXT[3].1,
            BUILTIN_TEXT[3].2,
            Floating,
            8,
            SYSTEM_FONT,
            ["#eceff3", "#ffffff", "#191c22", "#444a56", "#586070", "#d0d5dd", "#e6e9ee", "#35598a", "#ffffff", "#15803d", "#b42318", "#9a5200"],
        ),
        make(
            BUILTIN_TEXT[4].0,
            BUILTIN_TEXT[4].1,
            BUILTIN_TEXT[4].2,
            Ribbon,
            2,
            SYSTEM_FONT,
            ["#ffffff", "#ffffff", "#000000", "#141414", "#242424", "#000000", "#e4e4e4", "#0030c8", "#ffffff", "#005a1e", "#a30000", "#6e3600"],
        ),
    ]
}

pub fn classic() -> Skin {
    builtins().into_iter().find(|s| s.id == DEFAULT_ID).unwrap_or_else(|| unreachable!("Classic is built in"))
}

impl Skin {
    pub fn color(&self, key: &str) -> &str {
        self.colors.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).unwrap_or("#000000")
    }

    fn rgb(&self, key: &str) -> Rgb {
        parse_color(self.color(key)).unwrap_or([0, 0, 0])
    }

    pub fn set_color(&mut self, key: &str, value: &str) {
        if let Some(c) = parse_color(value) {
            if let Some(slot) = self.colors.iter_mut().find(|(k, _)| k == key) {
                slot.1 = hex(c);
            }
            self.dark = self.compute_dark();
        }
    }

    fn compute_dark(&self) -> bool {
        color::luminance(self.rgb("bg")) < 0.35
    }

    /// The stylesheet that applies this skin: custom properties on `:root`.
    pub fn css(&self) -> String {
        let (bg, surface, ink) = (self.rgb("bg"), self.rgb("surface"), self.rgb("ink"));
        let (line, hover, accent) = (self.rgb("line"), self.rgb("hover"), self.rgb("accent"));
        let (good, bad, warn) = (self.rgb("good"), self.rgb("bad"), self.rgb("warn"));
        let dark = self.dark;
        let toward = if dark { WHITE } else { [0, 0, 0] };
        let line_soft = mix(line, surface, 0.5);
        let press = mix(hover, ink, 0.07);
        let soft = mix(surface, accent, if dark { 0.22 } else { 0.12 });
        let soft_strong = mix(surface, accent, if dark { 0.38 } else { 0.24 });
        // Accent as text: darkened (or lightened) until it reads on every surface it sits on.
        let accent_text = readable(accent, &[bg, surface, soft, soft_strong], 4.6, toward);
        let tint = |c: Rgb, t: f64| mix(surface, c, if dark { t * 1.8 } else { t });
        let strong = contrast(ink, bg) >= 15.0;
        let shadow = if dark { "0,0,0" } else { "16,24,40" };
        let (a1, a2, a3) = if dark { (".4", ".5", ".6") } else { (".07", ".10", ".16") };
        let rgba = |c: Rgb, a: f64| format!("rgba({},{},{},{a})", c[0], c[1], c[2]);
        let r = self.radius.min(MAX_RADIUS) as f64;
        let mut s = String::from(":root{");
        let mut p = |k: &str, v: String| {
            s.push_str("--");
            s.push_str(k);
            s.push(':');
            s.push_str(&v);
            s.push(';');
        };
        p("bg", hex(bg));
        p("surface", hex(surface));
        p("ink", hex(ink));
        p("muted", self.color("muted").into());
        p("faint", self.color("faint").into());
        p("line", hex(line));
        p("line-soft", hex(line_soft));
        p("line-strong", hex(mix(line, ink, 0.3)));
        p("hover", hex(hover));
        p("press", hex(press));
        p("accent", hex(accent));
        p("accent-hover", hex(mix(accent, toward, 0.18)));
        p("accent-soft", hex(soft));
        p("accent-soft-strong", hex(soft_strong));
        p("accent-line", hex(mix(surface, accent, 0.5)));
        p("accent-ring", rgba(accent, 0.3));
        p("accent-wash", rgba(accent, 0.1));
        p("accent-text", hex(accent_text));
        p("on-accent", self.color("accent-ink").into());
        p("good", hex(good));
        p("bad", hex(bad));
        p("warn", hex(warn));
        p("on-good", hex(readable_on(good)));
        p("on-bad", hex(readable_on(bad)));
        p("on-warn", hex(readable_on(warn)));
        p("good-soft", hex(tint(good, 0.12)));
        p("bad-soft", hex(tint(bad, 0.09)));
        p("warn-soft", hex(tint(warn, 0.12)));
        p("bad-line", hex(tint(bad, 0.4)));
        p("warn-line", hex(tint(warn, 0.4)));
        p("scrim", rgba(if dark { [0, 0, 0] } else { ink }, if dark { 0.55 } else { 0.32 }));
        p("r-sm", format!("{}px", (r * 0.6).round()));
        p("r", format!("{}px", r));
        p("r-lg", format!("{}px", (r * 1.4).round()));
        p("r-xl", format!("{}px", (r * 1.8).round()));
        p("shadow-sm", format!("0 1px 2px rgba({shadow},{a1}), 0 1px 3px rgba({shadow},{a1})"));
        p("shadow", format!("0 2px 4px rgba({shadow},{a1}), 0 6px 16px rgba({shadow},{a2})"));
        p("shadow-lg", format!("0 4px 8px rgba({shadow},{a1}), 0 16px 40px rgba({shadow},{a3})"));
        p("focus-w", if strong { "3px".into() } else { "2px".into() });
        p("font", self.font.clone());
        p("o-accent", "var(--accent)".into());
        s.push_str(if dark { "color-scheme:dark;}" } else { "color-scheme:light;}" });
        s
    }

    /// The skin as a `.scormskin` file.
    pub fn to_file(&self) -> String {
        let mut tokens = Map::new();
        for (k, v) in &self.colors {
            tokens.insert(k.clone(), Value::String(v.clone()));
        }
        tokens.insert("radius".into(), Value::String(format!("{}px", self.radius)));
        tokens.insert("font".into(), Value::String(self.font.clone()));
        let v = serde_json::json!({
            "format": FORMAT, "version": VERSION, "name": self.name, "blurb": self.blurb,
            "dark": self.dark, "layout": self.layout.as_str(), "tokens": tokens,
        });
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }

    /// The name to show: a built-in skin's name in the studio's language,
    /// anything else (including an edited built-in) as it is stored.
    #[allow(dead_code)] // for skin/dialog.rs, which shows `s.name` today
    pub fn display_name(&self) -> String {
        match BUILTIN_TEXT.iter().find(|b| b.0 == self.id && b.1 == self.name) {
            Some(b) => tr(b.1).to_owned(),
            None => self.name.clone(),
        }
    }

    /// The blurb to show, translated the same way as [`Skin::display_name`].
    #[allow(dead_code)] // for skin/dialog.rs, which shows `blurb` today
    pub fn display_blurb(&self) -> String {
        match BUILTIN_TEXT.iter().find(|b| b.0 == self.id && b.2 == self.blurb) {
            Some(b) => tr(b.2).to_owned(),
            None => self.blurb.clone(),
        }
    }

    /// Contrast problems with this skin's text colours, for the dialog.
    pub fn contrast_notes(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut check = |fg: &str, bg: &str, label: &'static str| {
            let c = contrast(self.rgb(fg), self.rgb(bg));
            if c < 4.5 {
                out.push(trf!("{label} has a contrast of {ratio}:1; 4.5:1 is needed to be readable.", label = tr(label), ratio = format!("{c:.1}")));
            }
        };
        check("ink", "bg", mark("Text on the background"));
        check("ink", "surface", mark("Text on panels"));
        check("muted", "surface", mark("Secondary text on panels"));
        check("muted", "bg", mark("Secondary text on the background"));
        check("faint", "surface", mark("Hints on panels"));
        check("accent-ink", "accent", mark("Text on the accent"));
        check("accent", "surface", mark("The accent on panels"));
        for (k, label) in [("good", mark("Success text on panels")), ("bad", mark("Error text on panels")), ("warn", mark("Warning text on panels"))] {
            check(k, "surface", label);
        }
        out
    }
}

fn readable_on(c: Rgb) -> Rgb {
    if contrast(c, WHITE) >= contrast(c, [0, 0, 0]) { WHITE } else { [0, 0, 0] }
}

// ---------------------------------------------------------------------------
// Reading a skin file
// ---------------------------------------------------------------------------

/// A skin read from a file, with what had to be replaced.
#[derive(Debug, PartialEq)]
pub struct Parsed {
    pub skin: Skin,
    pub notes: Vec<String>,
}

/// Read a `.scormskin` file. Anything wrong with the file as a whole is an
/// error; a bad token falls back to Classic's value for it and is noted.
pub fn parse(text: &str) -> Result<Parsed, String> {
    if text.len() > MAX_FILE {
        return Err(trf!("That file is too big for a skin (over {size} KB).", size = MAX_FILE / 1024));
    }
    let v: Value = serde_json::from_str(text).map_err(|_| tr("That isn't a skin file (not valid JSON).").to_owned())?;
    let obj = v.as_object().ok_or_else(|| tr("That isn't a skin file."))?;
    if obj.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(tr("That isn't a SCORMCraft skin file.").into());
    }
    match obj.get("version").and_then(Value::as_u64) {
        Some(n) if n <= VERSION as u64 => {}
        _ => return Err(tr("That skin file is from a newer version of SCORMCraft.").into()),
    }
    let base = classic();
    let mut notes = Vec::new();
    let name = clean_text(obj.get("name"), MAX_NAME).filter(|s| !s.is_empty()).unwrap_or_else(|| {
        notes.push(tr("The skin had no usable name, so it is called \"Imported skin\".").into());
        "Imported skin".into()
    });
    let blurb = clean_text(obj.get("blurb"), MAX_BLURB).unwrap_or_default();
    let layout = match obj.get("layout").and_then(Value::as_str) {
        Some("ribbon") => Layout::Ribbon,
        Some("floating") => Layout::Floating,
        _ => {
            notes.push(tr("The layout wasn't \"ribbon\" or \"floating\"; using the ribbon.").into());
            Layout::Ribbon
        }
    };
    let empty = Map::new();
    let tokens = obj.get("tokens").and_then(Value::as_object).unwrap_or(&empty);
    let mut colors = Vec::new();
    for (k, label) in COLORS {
        let fallback = base.color(k).to_owned();
        let value = match tokens.get(k) {
            None => fallback,
            Some(Value::String(s)) if s.len() <= MAX_TOKEN => match parse_color(s) {
                Some(c) => hex(c),
                None => {
                    notes.push(trf!("{label}: \"{value}\" isn't a plain colour; using the default.", label = tr(label), value = shorten(s)));
                    fallback
                }
            },
            Some(_) => {
                notes.push(trf!("{label}: not a colour; using the default.", label = tr(label)));
                fallback
            }
        };
        colors.push((k.to_owned(), value));
    }
    let radius = match tokens.get("radius") {
        None => base.radius,
        Some(Value::String(s)) => parse_px(s).filter(|n| *n <= MAX_RADIUS).unwrap_or_else(|| {
            notes.push(trf!("Corner radius: \"{value}\" isn't a length from 0px to {max}px; using the default.", value = shorten(s), max = MAX_RADIUS));
            base.radius
        }),
        Some(_) => {
            notes.push(tr("Corner radius: not a length; using the default.").into());
            base.radius
        }
    };
    let font = match tokens.get("font") {
        None => base.font.clone(),
        Some(Value::String(s)) => clean_font(s).unwrap_or_else(|| {
            notes.push(trf!("Font: \"{value}\" isn't a plain list of font names; using the default.", value = shorten(s)));
            base.font.clone()
        }),
        Some(_) => {
            notes.push(tr("Font: not a font list; using the default.").into());
            base.font.clone()
        }
    };
    let mut skin = Skin { id: String::new(), name, blurb, dark: false, layout, colors, radius, font };
    skin.dark = skin.compute_dark();
    skin.id = user_id(&skin.name);
    Ok(Parsed { skin, notes })
}

/// An id for a skin of ours, from its name.
pub fn user_id(name: &str) -> String {
    let slug: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let slug = slug.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    let slug: String = slug.chars().take(32).collect();
    format!("user-{}", if slug.is_empty() { "skin" } else { &slug })
}

fn shorten(s: &str) -> String {
    let t: String = s.chars().filter(|c| !c.is_control()).take(24).collect();
    if s.chars().count() > 24 { format!("{t}…") } else { t }
}

/// Plain text: no control characters or markup brackets, trimmed, capped.
fn clean_text(v: Option<&Value>, max: usize) -> Option<String> {
    let s = v?.as_str()?;
    let t: String = s.chars().filter(|c| !c.is_control() && !matches!(c, '<' | '>')).collect();
    let t = t.trim();
    Some(t.chars().take(max).collect())
}

/// `12px` (or a bare `12`) as 12.
pub fn parse_px(s: &str) -> Option<u32> {
    let t = s.trim();
    let n = t.strip_suffix("px").unwrap_or(t).trim();
    if n.is_empty() || n.len() > 3 || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}

const GENERIC: [&str; 8] = ["serif", "sans-serif", "monospace", "cursive", "fantasy", "system-ui", "ui-monospace", "ui-sans-serif"];

/// A font-family list in its canonical form, or `None` if it isn't one:
/// at most eight families, each a generic keyword, a bare name of letters,
/// digits, hyphens and spaces, or the same in quotes. No `url(`, no
/// `;`, `{`, `\`, `/`, `:` or `@`, so nothing can load or inject anything.
pub fn clean_font(s: &str) -> Option<String> {
    if s.is_empty() || s.len() > MAX_TOKEN {
        return None;
    }
    let mut out = Vec::new();
    for part in s.split(',') {
        let p = part.trim();
        let inner = match (p.strip_prefix('"').and_then(|x| x.strip_suffix('"')), p.strip_prefix('\'').and_then(|x| x.strip_suffix('\''))) {
            (Some(i), _) | (_, Some(i)) => i,
            _ => p,
        };
        let inner = inner.trim();
        if inner.is_empty() || inner.len() > 40 || !inner.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '-' || c == '_') {
            return None;
        }
        // "inherit", "initial" and friends are not font names.
        if matches!(inner.to_ascii_lowercase().as_str(), "inherit" | "initial" | "unset" | "revert" | "default") {
            return None;
        }
        let lower = inner.to_ascii_lowercase();
        out.push(if GENERIC.contains(&lower.as_str()) {
            lower
        } else if inner.contains(' ') || inner.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            format!("\"{inner}\"")
        } else {
            inner.to_owned()
        });
    }
    if out.is_empty() || out.len() > MAX_FAMILIES {
        return None;
    }
    Some(out.join(", "))
}

#[cfg(test)]
mod tests;
