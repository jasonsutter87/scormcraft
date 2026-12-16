//! The chrome's look: the layout's colours, radius, font and density as the
//! CSS variables `player.css` is written against.
//!
//! Every value comes from a validated type (a colour, a font stack, a
//! number), so it is safe inside a `style` attribute.

use scormcraft_core::schema::{is_font_stack, ChromeScheme, Course, Density, Fill, ResolvedPlayer};
use scormcraft_core::Color;
use scormcraft_render::css::{self, Assets};

/// Default corner radius, in pixels.
const DEFAULT_RADIUS: f64 = 8.0;
/// How tall a question header is when the theme gives only its colour.
const HEADER_HEIGHT: f64 = 4.0;
/// From this radius up, buttons are pills.
const PILL_FROM: f64 = 24.0;

/// What the player root carries: inline variables and the attributes the
/// stylesheet switches on.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub style: String,
    pub scheme: &'static str,
    pub density: &'static str,
}

/// The theme's question styling as variables for the question panel: its
/// header band and its options. Pictures resolve against `assets`.
pub fn question_look(course: &Course, assets: &dyn Assets) -> String {
    let Some(q) = &course.theme.question_chrome else { return String::new() };
    let vars = course.theme.colors.vars();
    let mut style = String::new();
    let mut set = |name: &str, value: &str| style.push_str(&format!("--scormcraft-{name}:{value};"));
    if let Some(r) = q.option_radius {
        set("option-r", &format!("{r}px"));
    }
    if let Some(c) = &q.option_border_color {
        set("option-border", c.as_str());
    }
    if let Some((f, css)) = q.option_selected_fill.as_ref().and_then(|f| Some((f, css::fill(f, assets)?))) {
        set("option-selected", &css);
        // Words that can be read on it, whatever colour it is.
        let under = match f {
            Fill::Solid { color } => Some(color),
            Fill::LinearGradient { stops, .. } | Fill::RadialGradient { stops, .. } | Fill::ConicGradient { stops, .. } => stops.first().map(|s| &s.color),
            Fill::Image { .. } => None,
        };
        if let Some(c) = under.map(|c| resolve(c, &vars)).filter(|c| luminance(c.as_str()).is_some()) {
            set("option-selected-text", &on_color(&c));
        }
    }
    if let Some(css) = q.header_fill.as_ref().and_then(|f| css::fill(f, assets)) {
        set("quiz-header", &css);
        set("quiz-header-h", &format!("{}px", q.header_height.unwrap_or(HEADER_HEIGHT)));
    }
    style
}

pub fn look(course: &Course, layout: &ResolvedPlayer) -> Look {
    let l = &layout.look;
    let chrome = course.theme.player_chrome.as_ref();
    let mut style = String::new();
    // The theme's colours, so chrome colours that name them (`var(--pd-ink)`)
    // resolve here as they do on the stage.
    let vars = course.theme.colors.vars();
    for (k, v) in &vars {
        style.push_str(&format!("--pd-{k}:{v};"));
    }
    let real = |c: &Color| resolve(c, &vars);
    let mut set = |name: &str, value: &dyn std::fmt::Display| style.push_str(&format!("--scormcraft-{name}:{value};"));

    let surface = l.surface.as_ref().or(chrome.and_then(|c| c.background.as_ref()));
    let text = l.text.as_ref().or(chrome.and_then(|c| c.foreground.as_ref()));
    // The brand colour comes from the theme unless the look names one.
    let accent = l.primary.clone().unwrap_or_else(|| course.theme.colors.primary.clone());
    for (name, color) in [("bg", &l.background), ("surface", &surface.cloned()), ("text", &text.cloned()), ("muted", &l.muted), ("border", &l.line), ("soft", &l.soft)] {
        if let Some(c) = color {
            set(name, c);
        }
    }
    set("accent", &accent);
    set("accent-text", &l.on_primary.as_ref().map(|c| c.to_string()).unwrap_or_else(|| on_color(&real(&accent))));
    if let Some(c) = chrome.and_then(|c| c.progress_bar.as_ref()) {
        set("progress", c);
    }

    let radius = l.radius.unwrap_or(DEFAULT_RADIUS);
    let small = (radius * 0.75).round();
    set("r", &format!("{radius}px"));
    set("rs", &format!("{small}px"));
    set("pill", &if radius >= PILL_FROM { "999px".to_owned() } else { format!("{small}px") });

    let density = l.density.unwrap_or_default();
    let (control, gap) = match density {
        Density::Comfortable => (44, 12),
        Density::Compact => (36, 8),
    };
    set("control", &format!("{control}px"));
    set("gap", &format!("{gap}px"));

    for (name, font) in [("font", &l.font), ("heading-font", &l.heading_font)] {
        if let Some(f) = font.as_deref().filter(|f| is_font_stack(f)) {
            set(name, &format!("{f}, system-ui, -apple-system, \"Segoe UI\", sans-serif"));
        }
    }

    let scheme = match l.scheme.unwrap_or_default() {
        // Colours the theme chose decide light or dark, so they never
        // land on the other scheme's neutrals (dark ink on a dark page).
        ChromeScheme::Auto => match (l.background.as_ref().or(surface).map(real), text.map(real)) {
            (Some(bg), _) if luminance(bg.as_str()).is_some() => if luminance(bg.as_str()) > Some(0.4) { "light" } else { "dark" },
            (_, Some(fg)) if luminance(fg.as_str()).is_some() => if luminance(fg.as_str()) < Some(0.4) { "light" } else { "dark" },
            _ => "auto",
        },
        ChromeScheme::Light => "light",
        ChromeScheme::Dark => "dark",
    };
    // Feedback in the theme's own success, error and warning colours. A dark
    // chrome keeps the player's lighter ones: theme colours are picked for a
    // light page and would be hard to read on a dark one.
    if scheme != "dark" {
        let c = &course.theme.colors;
        for (name, color) in [("good", &c.success), ("bad", &c.error), ("warn", &c.warning)] {
            style.push_str(&format!("--scormcraft-{name}:{color};"));
        }
    }

    Look {
        style,
        scheme,
        density: match density {
            Density::Comfortable => "comfortable",
            Density::Compact => "compact",
        },
    }
}

/// `color` with theme references (`var(--pd-key)`) followed to the colour
/// they name, so its lightness can be worked out.
fn resolve(color: &Color, vars: &[(String, &Color)]) -> Color {
    let mut c = color.clone();
    // A few hops: a role may name a palette entry, which names a colour.
    for _ in 0..4 {
        let Some(key) = c.as_str().strip_prefix("var(--pd-").and_then(|r| r.strip_suffix(')')) else { break };
        match vars.iter().find(|(k, _)| k == key) {
            Some((_, v)) => c = (*v).clone(),
            None => break,
        }
    }
    c
}

/// White or black text, whichever reads better on `color`. A colour that
/// can't be worked out here (`transparent`, a theme reference) gets white.
pub fn on_color(color: &Color) -> String {
    match luminance(color.as_str()) {
        Some(l) if contrast(l, 0.0) > contrast(l, 1.0) => "#000000".into(),
        _ => "#ffffff".into(),
    }
}

/// WCAG contrast ratio of two relative luminances.
fn contrast(a: f64, b: f64) -> f64 {
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

/// Relative luminance of a `#hex` or `rgb()` colour.
fn luminance(c: &str) -> Option<f64> {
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

    fn course(player: serde_json::Value) -> Course {
        let mut c = scormcraft_core::schema::Course::from_json(
            r#"{ "id": "00000001-0000-4000-8000-000000000000", "metadata": { "title": { "en": "T" } },
              "scenes": [{ "id": "00000002-0000-4000-8000-000000000000", "name": "S", "slides": [{ "id": "00000003-0000-4000-8000-000000000000", "name": "A", "type": "content" }] }] }"#,
        )
        .unwrap();
        c.theme.player = Some(serde_json::from_value(player).unwrap());
        c
    }

    fn of(player: serde_json::Value) -> Look {
        let c = course(player);
        look(&c, &c.theme.player.as_ref().unwrap().resolve())
    }

    #[test]
    fn the_brand_colour_comes_from_the_theme() {
        let l = of(serde_json::json!({}));
        assert!(l.style.contains("--scormcraft-accent:#0066cc;"), "{}", l.style);
        assert!(l.style.contains("--scormcraft-accent-text:#ffffff;"));
        assert_eq!((l.scheme, l.density), ("auto", "comfortable"));
    }

    #[test]
    fn the_look_overrides_the_theme_and_the_preset() {
        let l = of(serde_json::json!({
            "preset": "classic",
            "look": { "primary": "#ffe066", "surface": "#101010", "radius": 30.0, "density": "comfortable", "scheme": "dark",
                      "font": "'Plus Jakarta Sans', serif" }
        }));
        assert!(l.style.contains("--scormcraft-accent:#ffe066;"));
        // Light on dark brand colours, dark on light ones.
        assert!(l.style.contains("--scormcraft-accent-text:#000000;"));
        assert!(l.style.contains("--scormcraft-surface:#101010;"));
        assert!(l.style.contains("--scormcraft-r:30px;") && l.style.contains("--scormcraft-pill:999px;"));
        assert!(l.style.contains("--scormcraft-font:'Plus Jakarta Sans', serif, system-ui"));
        assert_eq!((l.scheme, l.density), ("dark", "comfortable"));
    }

    #[test]
    fn presets_set_their_own_radius_and_density() {
        let c = of(serde_json::json!({ "preset": "classic" }));
        assert!(c.style.contains("--scormcraft-r:6px;") && c.style.contains("--scormcraft-control:36px;"));
        assert_eq!(c.density, "compact");
        let p = of(serde_json::json!({}));
        assert!(p.style.contains("--scormcraft-r:8px;") && p.style.contains("--scormcraft-pill:6px;"));
    }

    #[test]
    fn feedback_takes_the_themes_colours_on_a_light_chrome_only() {
        let mut c = course(json!({ "preset": "panels", "look": { "scheme": "light" } }));
        c.theme.colors.success = Color::try_from("#0a7d4f").unwrap();
        c.theme.colors.error = Color::try_from("#c0262d").unwrap();
        let l = look(&c, &c.theme.player.as_ref().unwrap().resolve());
        assert!(l.style.contains("--scormcraft-good:#0a7d4f;") && l.style.contains("--scormcraft-bad:#c0262d;"), "{}", l.style);
        let dark = course(json!({ "preset": "panels", "look": { "scheme": "dark" } }));
        let l = look(&dark, &dark.theme.player.as_ref().unwrap().resolve());
        assert!(!l.style.contains("--scormcraft-good:"), "a dark chrome keeps its own: {}", l.style);
    }

    /// Two parts of the player with the same class restyle each other: the
    /// subtitle buttons once took the theme's borders off quiz answers.
    #[test]
    fn a_class_is_styled_in_one_place() {
        let mut seen = std::collections::BTreeSet::new();
        for line in crate::STYLES.lines() {
            let Some((selector, _)) = line.split_once(" {") else { continue };
            if selector.starts_with('.') && !selector.contains([' ', ',', ':', '[', '>']) {
                assert!(seen.insert(selector), "{selector} has two base rules");
            }
        }
        assert!(seen.len() > 50, "found only {}", seen.len());
    }

    #[test]
    fn the_themes_question_styling_reaches_the_options() {
        let mut c = course(json!({ "preset": "panels" }));
        c.theme.question_chrome = Some(serde_json::from_value(json!({
            "optionRadius": 0, "optionBorderColor": "var(--pd-ink)", "headerHeight": 6,
            "optionSelectedFill": { "kind": "solid", "color": "var(--pd-accent)" },
            "headerFill": { "kind": "solid", "color": "#111111" }
        })).unwrap());
        let base = css::BaseUrl("/m".into());
        let l = question_look(&c, &base);
        for want in ["--scormcraft-option-r:0px;", "--scormcraft-option-border:var(--pd-ink);", "--scormcraft-option-selected:var(--pd-accent);", "--scormcraft-quiz-header:#111111;", "--scormcraft-quiz-header-h:6px;"] {
            assert!(l.contains(want), "{want} in {l}");
        }
        // Gradients too, and words that read on a dark selected option.
        c.theme.question_chrome = Some(serde_json::from_value(json!({
            "headerFill": { "kind": "linear-gradient", "angle": 90, "stops": [{ "color": "#2B1346", "offset": 0 }, { "color": "#5B2A86", "offset": 1 }] },
            "optionSelectedFill": { "kind": "solid", "color": "#101020" }
        })).unwrap());
        let l = question_look(&c, &base);
        assert!(l.contains("--scormcraft-quiz-header:linear-gradient(90deg") && l.contains("--scormcraft-quiz-header-h:4px;"), "{l}");
        assert!(l.contains("--scormcraft-option-selected-text:#ffffff;"), "{l}");
        c.theme.question_chrome = None;
        assert_eq!(question_look(&c, &base), "");
    }

    /// A theme whose chrome names its own colours: the names resolve on the
    /// player root, the scheme follows them, and the button text reads.
    #[test]
    fn theme_colours_in_the_chrome_resolve_and_choose_the_scheme() {
        let mut c = course(json!({ "preset": "panels" }));
        c.theme.colors.palette.insert("ground".into(), Color::try_from("#f7f6fb").unwrap());
        c.theme.colors.palette.insert("ink".into(), Color::try_from("#1c1b29").unwrap());
        c.theme.colors.palette.insert("deep".into(), Color::try_from("#0f7a55").unwrap());
        c.theme.colors.primary = Color::try_from("var(--pd-deep)").unwrap();
        c.theme.player_chrome = Some(serde_json::from_value(json!({ "background": "var(--pd-ground)", "foreground": "var(--pd-ink)" })).unwrap());
        let l = look(&c, &c.theme.player.as_ref().unwrap().resolve());
        assert!(l.style.contains("--pd-ground:#f7f6fb;") && l.style.contains("--pd-deep:#0f7a55;"), "{}", l.style);
        assert_eq!(l.scheme, "light", "a light surface means the light scheme, whatever the OS uses");
        assert!(l.style.contains("--scormcraft-accent:var(--pd-deep);") && l.style.contains("--scormcraft-accent-text:#ffffff;"), "{}", l.style);

        c.theme.player_chrome = Some(serde_json::from_value(json!({ "foreground": "#f0f0f0" })).unwrap());
        assert_eq!(look(&c, &c.theme.player.as_ref().unwrap().resolve()).scheme, "dark", "light text means a dark chrome");
    }

    #[test]
    fn contrast_picks_a_readable_text_colour() {
        for (bg, want) in [("#1b3a6b", "#ffffff"), ("#ffffff", "#000000"), ("rgb(255, 224, 102)", "#000000"), ("#b54708", "#ffffff"), ("#0f0", "#000000")] {
            assert_eq!(on_color(&Color::try_from(bg).unwrap()), want, "{bg}");
        }
        assert_eq!(on_color(&Color::try_from("transparent").unwrap()), "#ffffff");
    }

    #[test]
    fn an_unsafe_font_stack_is_left_out() {
        // The schema refuses it, but a hand-built layout must not reach the style attribute.
        let c = course(serde_json::json!({}));
        let mut r = c.theme.player.as_ref().unwrap().resolve();
        r.look.font = Some("x; background:url(//evil)".into());
        assert!(!look(&c, &r).style.contains("evil"));
    }
}
