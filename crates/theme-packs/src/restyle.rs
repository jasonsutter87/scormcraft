//! Restyling a course's slides for a new theme.
//!
//! Applying a theme replaces `course.theme`, but a slide only follows the
//! theme where it refers to it: a colour written as `var(--pd-primary)`, a
//! font as `var(--pd-font-heading)`. Slides drawn with fixed colours and
//! fonts (most imported ones, and anything made before themes) would not
//! change at all. [`restyle_slide`] makes them follow, in two steps:
//!
//! 1. **Adopt the current theme.** Each fixed colour becomes the current
//!    theme colour it is closest to: the same colour if the theme has it,
//!    else a neutral of similar lightness for greys, or for the rest the
//!    theme colour nearest to it, matching lightness first (dark stays dark). Success, error and warning are only taken for
//!    an exact match, so a red heading doesn't become the error colour. Each
//!    fixed font becomes the theme's heading or body font. The slide now
//!    looks the same, but is written in the theme's terms, so it takes on
//!    the new theme's colours and fonts.
//! 2. **Take the new theme's styles.** Text takes the new theme's text style
//!    for its role: Display, Heading, Card title, Body or Label, from the
//!    style it followed before, else from its size and weight. Buttons take
//!    the theme's button style (Primary unless they followed another). The
//!    style's font, weight, line height and spacing are copied in; sizes
//!    are kept, since the slide's boxes were laid out for them, and so are
//!    text colours, which step 1 already tied to the theme.
//!
//! Colours with transparency, and the hex-only duotone colours of an image
//! filter, are left as they are.

use scormcraft_core::schema::{Block, BlockKind, Border, ButtonStylePreset, Slide, TextStyle, TextStylePreset, Theme};
use scormcraft_core::Color;
use serde_json::{json, Map, Value};

/// `slide`, restyled from the theme `from` (the course's now) to `to`.
/// A slide that can't be restyled comes back unchanged.
pub fn restyle_slide(slide: &Slide, from: &Theme, to: &Theme) -> Slide {
    let Ok(mut v) = serde_json::to_value(slide) else { return slide.clone() };
    let palette = Palette::of(from);
    adopt(&mut v, &palette, from);
    take_styles(&mut v, from, to);
    serde_json::from_value(v).unwrap_or_else(|_| slide.clone())
}

// ---------------------------------------------------------------------------
// Colours
// ---------------------------------------------------------------------------

type Rgb = [f64; 3];

/// `#rgb`, `#rrggbb`, `#rrggbbff` or `rgb(r, g, b)`; anything translucent or
/// symbolic is `None`.
fn parse_color(s: &str) -> Option<Rgb> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let h = |i: usize, n: usize| u8::from_str_radix(&hex[i..i + n], 16).ok().map(f64::from);
        return match hex.len() {
            3 => Some([h(0, 1)? * 17.0, h(1, 1)? * 17.0, h(2, 1)? * 17.0]),
            6 => Some([h(0, 2)?, h(2, 2)?, h(4, 2)?]),
            8 if hex[6..].eq_ignore_ascii_case("ff") => Some([h(0, 2)?, h(2, 2)?, h(4, 2)?]),
            _ => None,
        };
    }
    let inner = s.strip_prefix("rgb(")?.strip_suffix(')')?;
    let parts: Vec<f64> = inner.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    match parts[..] {
        [r, g, b] if [r, g, b].iter().all(|c| (0.0..=255.0).contains(c)) => Some([r, g, b]),
        _ => None,
    }
}

/// CIE L*a*b* (D65) of an sRGB colour.
fn lab(rgb: Rgb) -> Rgb {
    let lin = |c: f64| {
        let c = c / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let [r, g, b] = rgb.map(lin);
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
    let f = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn distance(a: Rgb, b: Rgb) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Distance with lightness counted twice: a stand-in must keep a colour's
/// lightness first, so dark stays dark and text stays readable on it.
fn stand_in(a: Rgb, b: Rgb) -> f64 {
    ((2.0 * (a[0] - b[0])).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn chroma(l: Rgb) -> f64 {
    (l[1] * l[1] + l[2] * l[2]).sqrt()
}

/// Below this Lab distance two colours count as the same.
const SAME: f64 = 12.0;
/// Below this chroma a colour counts as a grey.
const GREY: f64 = 12.0;
/// Theme colours with a meaning, only taken for an exact match.
const SEMANTIC: [&str; 3] = ["success", "error", "warning"];

/// The current theme's colours, by the name a slide refers to them with.
struct Palette {
    colors: Vec<(String, Rgb)>,
}

impl Palette {
    fn of(theme: &Theme) -> Self {
        let vars = theme.colors.vars();
        let resolve = |c: &Color| -> Option<Rgb> {
            let mut c = c.as_str().to_owned();
            for _ in 0..4 {
                match c.strip_prefix("var(--pd-").and_then(|r| r.strip_suffix(')')) {
                    Some(key) => c = vars.iter().find(|(k, _)| k == key)?.1.as_str().to_owned(),
                    None => break,
                }
            }
            parse_color(&c).map(lab)
        };
        let colors = vars.iter().filter_map(|(k, c)| Some((k.clone(), resolve(c)?))).collect();
        Self { colors }
    }

    /// The theme colour to write in place of `rgb`, as `var(--pd-…)`.
    fn nearest(&self, rgb: Rgb) -> Option<String> {
        let target = lab(rgb);
        let pick = |filter: &dyn Fn(&str, Rgb) -> bool, metric: &dyn Fn(Rgb) -> f64| {
            self.colors
                .iter()
                .filter(|(k, c)| filter(k, *c))
                .min_by(|a, b| metric(a.1).total_cmp(&metric(b.1)))
                .map(|(k, c)| (k.clone(), *c))
        };
        let exact = pick(&|_, _| true, &|c| distance(c, target)).filter(|(_, c)| distance(*c, target) <= SAME);
        let chosen = exact.or_else(|| {
            let ordinary = |k: &str| !SEMANTIC.contains(&k);
            if chroma(target) < GREY {
                // A grey: the theme neutral of the most similar lightness.
                pick(&|k, c| ordinary(k) && chroma(c) < GREY, &|c| (c[0] - target[0]).abs())
            } else {
                // A colour: the theme colour closest to it, lightness first,
                // so a dark navy becomes the theme's dark ink, not its accent.
                pick(&|k, _| ordinary(k), &|c| stand_in(c, target))
            }
            .or_else(|| pick(&|k, _| ordinary(k), &|c| distance(c, target)))
        });
        chosen.map(|(k, _)| format!("var(--pd-{k})"))
    }
}

// ---------------------------------------------------------------------------
// Step 1: adopt the current theme
// ---------------------------------------------------------------------------

/// The first family of a font stack, unquoted and lower-cased.
fn family(stack: &str) -> String {
    stack.split(',').next().unwrap_or("").trim().trim_matches(['"', '\'']).to_lowercase()
}

fn is_mono(stack: &str) -> bool {
    let s = stack.to_lowercase();
    ["mono", "courier", "consolas", "menlo", "code"].iter().any(|m| s.contains(m))
}

fn weight(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::String(s)) if s == "bold" => 700.0,
        Some(Value::String(s)) => s.parse().unwrap_or(400.0),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(400.0),
        _ => 400.0,
    }
}

fn size(v: Option<&Value>) -> f64 {
    v.and_then(Value::as_f64).unwrap_or(16.0)
}

/// Which theme font a fixed font stands for: the heading font for headings
/// and anything bold or large, else the body font. A monospaced font stays.
fn font_var(obj: &Map<String, Value>, stack: &str, theme: &Theme) -> Option<&'static str> {
    if stack.starts_with("var(") || is_mono(stack) {
        return None;
    }
    let f = family(stack);
    let heading = family(&theme.fonts.heading);
    let body = family(&theme.fonts.body);
    let headingish = weight(obj.get("fontWeight")) >= 600.0 || size(obj.get("fontSize")) >= 28.0;
    Some(if f == heading && f != body || (f != body && headingish) || (heading == body && headingish) {
        "var(--pd-font-heading)"
    } else {
        "var(--pd-font-body)"
    })
}

/// Colours in a rich-text `style="color: …"`.
fn adopt_html(html: &str, palette: &Palette) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(i) = rest.find("color:") {
        let (before, after) = rest.split_at(i + "color:".len());
        out.push_str(before);
        let value_len = after.find([';', '"', '\'']).unwrap_or(after.len());
        let value = &after[..value_len];
        match parse_color(value).and_then(|c| palette.nearest(c)) {
            Some(var) => out.push_str(&var),
            None => out.push_str(value),
        }
        rest = &after[value_len..];
    }
    out.push_str(rest);
    out
}

fn adopt(v: &mut Value, palette: &Palette, theme: &Theme) {
    match v {
        Value::Object(obj) => {
            if let Some(Value::String(stack)) = obj.get("fontFamily") {
                if let Some(var) = font_var(obj, stack, theme) {
                    obj.insert("fontFamily".into(), json!(var));
                }
            }
            let rich = obj.get("type").and_then(Value::as_str) == Some("text");
            for (k, child) in obj.iter_mut() {
                match child {
                    // An image's duotone takes hex only.
                    Value::String(_) if k == "shadow" || k == "highlight" => {}
                    Value::String(s) => {
                        if let Some(var) = parse_color(s).and_then(|c| palette.nearest(c)) {
                            *s = var;
                        }
                    }
                    Value::Object(content) if rich && k == "content" => {
                        for html in content.values_mut() {
                            if let Value::String(h) = html {
                                *h = adopt_html(h, palette);
                            }
                        }
                    }
                    _ => adopt(child, palette, theme),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|i| adopt(i, palette, theme)),
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Step 2: take the new theme's styles
// ---------------------------------------------------------------------------

/// Text roles, largest first: the names a theme's text styles go by, and
/// the size each stands for when a theme names none of them.
const ROLES: [(&[&str], f64); 5] = [
    (&["display", "hero", "title"], 80.0),
    (&["heading", "heading 1", "h1", "headline"], 48.0),
    (&["card title", "subheading", "subtitle", "heading 2", "h2"], 26.0),
    (&["body", "paragraph", "text"], 18.0),
    (&["label", "caption", "small", "eyebrow"], 13.0),
];

/// The role a text of this size and weight plays on a 720-high slide.
fn role_of(size: f64, weight: f64) -> usize {
    match size {
        s if s >= 60.0 => 0,
        s if s >= 34.0 => 1,
        s if s >= 22.0 => 2,
        s if s >= 15.0 && weight >= 600.0 => 2,
        s if s >= 15.0 => 3,
        _ => 4,
    }
}

fn role_named(name: &str) -> Option<usize> {
    let n = name.trim().to_lowercase();
    ROLES.iter().position(|(names, _)| names.contains(&n.as_str()))
}

/// The theme's style for a role: by name, else the nearest in size.
fn style_for(role: usize, styles: &[TextStylePreset]) -> Option<&TextStylePreset> {
    styles.iter().find(|s| role_named(&s.name) == Some(role)).or_else(|| {
        let want = ROLES[role].1;
        styles.iter().filter(|s| s.font_size.is_some()).min_by(|a, b| {
            let d = |s: &TextStylePreset| (s.font_size.unwrap_or(want) / want).ln().abs();
            d(a).total_cmp(&d(b))
        })
    })
}

/// The name of the style a block's `style.preset` points at, in `theme`.
fn followed<'a>(style: &Map<String, Value>, names: impl Iterator<Item = (String, &'a str)>) -> Option<&'a str> {
    let id = style.get("preset")?.as_str()?;
    names.into_iter().find(|(i, _)| i == id).map(|(_, n)| n)
}

fn set_opt(obj: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(v) = value {
        obj.insert(key.into(), v);
    }
}

fn take_styles(v: &mut Value, from: &Theme, to: &Theme) {
    match v {
        Value::Object(obj) => {
            match obj.get("type").and_then(Value::as_str) {
                Some("text") if !to.text_styles.is_empty() => text_style(obj, from, to),
                Some("button") if !to.button_styles.is_empty() => button_style(obj, from, to),
                _ => {}
            }
            obj.values_mut().for_each(|c| take_styles(c, from, to));
        }
        Value::Array(items) => items.iter_mut().for_each(|i| take_styles(i, from, to)),
        _ => {}
    }
}

/// Carry the styles the author saved from the theme being replaced into the
/// new one, after its own.
pub fn keep_saved_styles(from: &Theme, to: &mut Theme) {
    for id in &from.saved_styles {
        let text = from.text_styles.iter().find(|s| &s.id == id).filter(|_| to.text_styles.iter().all(|s| &s.id != id));
        let button = from.button_styles.iter().find(|s| &s.id == id).filter(|_| to.button_styles.iter().all(|s| &s.id != id));
        if text.is_some() || button.is_some() {
            to.saved_styles.push(id.clone());
        }
        to.text_styles.extend(text.cloned());
        to.button_styles.extend(button.cloned());
    }
}

/// The saved style `style.preset` names, if the new theme still has it.
fn saved<'a>(style: &Map<String, Value>, to: &'a Theme) -> Option<&'a scormcraft_core::Id> {
    let id = style.get("preset")?.as_str()?;
    to.saved_styles.iter().find(|s| s.as_str() == id)
}

fn text_style(obj: &mut Map<String, Value>, from: &Theme, to: &Theme) {
    let style = obj.entry("style").or_insert_with(|| json!({}));
    let Some(style) = style.as_object_mut() else { return };
    // Text in a style of the author's own keeps it, colours included.
    if let Some(p) = saved(style, to).and_then(|id| to.text_styles.iter().find(|p| &p.id == id)) {
        set_opt(style, "color", p.color.as_ref().map(|c| json!(c)));
        set_opt(style, "fontFamily", p.font_family.clone().map(Value::from));
        return;
    }
    let before = followed(style, from.text_styles.iter().map(|s| (s.id.to_string(), s.name.as_str())));
    let role = before.and_then(role_named).unwrap_or_else(|| role_of(size(style.get("fontSize")), weight(style.get("fontWeight"))));
    let own: Vec<TextStylePreset> = to.text_styles.iter().filter(|s| !to.saved_styles.contains(&s.id)).cloned().collect();
    let Some(preset) = style_for(role, &own) else { return };
    set_opt(style, "fontFamily", preset.font_family.clone().map(Value::from));
    set_opt(style, "fontWeight", preset.font_weight.map(|w| serde_json::to_value(w).unwrap_or(Value::Null)));
    set_opt(style, "lineHeight", preset.line_height.map(Value::from));
    set_opt(style, "letterSpacing", preset.letter_spacing.map(Value::from));
    style.insert("preset".into(), json!(preset.id));
}

fn button_style(obj: &mut Map<String, Value>, from: &Theme, to: &Theme) {
    let keeps = obj.get("style").and_then(Value::as_object).and_then(|s| saved(s, to)).and_then(|id| to.button_styles.iter().find(|p| &p.id == id));
    if let Some(p) = keeps {
        set_opt(obj, "fill", p.fill.as_ref().map(|c| json!(c)));
        if let Some(style) = obj.get_mut("style").and_then(Value::as_object_mut) {
            set_opt(style, "color", p.color.as_ref().map(|c| json!(c)));
            set_opt(style, "fontFamily", p.font_family.clone().map(Value::from));
        }
        return;
    }
    let before = obj
        .get("style")
        .and_then(Value::as_object)
        .and_then(|s| followed(s, from.button_styles.iter().map(|b| (b.id.to_string(), b.name.as_str()))))
        .map(str::to_lowercase);
    let own = || to.button_styles.iter().filter(|b| !to.saved_styles.contains(&b.id));
    let named = |n: &str| own().find(|b| b.name.to_lowercase() == n);
    let Some(preset) = before.as_deref().and_then(named).or_else(|| named("primary")).or_else(|| own().next()) else { return };
    set_opt(obj, "fill", preset.fill.as_ref().map(|c| json!(c)));
    if let Some(r) = preset.corner_radius {
        match obj.get_mut("border").and_then(Value::as_object_mut) {
            Some(border) => {
                border.insert("radius".into(), json!(r));
                border.remove("radii");
            }
            None => {
                let border = Border { width: 0.0, radius: r, ..Border::default() };
                obj.insert("border".into(), serde_json::to_value(border).unwrap_or(Value::Null));
            }
        }
    }
    let style = obj.entry("style").or_insert_with(|| json!({}));
    if style.is_null() {
        *style = json!({});
    }
    let Some(style) = style.as_object_mut() else { return };
    set_opt(style, "color", preset.color.as_ref().map(|c| json!(c)));
    set_opt(style, "fontFamily", preset.font_family.clone().map(Value::from));
    set_opt(style, "fontWeight", preset.font_weight.map(|w| serde_json::to_value(w).unwrap_or(Value::Null)));
    style.insert("preset".into(), json!(preset.id));
}

// ---------------------------------------------------------------------------
// Picking a style
// ---------------------------------------------------------------------------

/// Give text the theme style `preset`, as the author picks it: everything
/// the style sets, size and colour included.
pub fn pick_text_style(style: &mut TextStyle, preset: &TextStylePreset) {
    if let Some(f) = &preset.font_family {
        style.font_family = f.clone();
    }
    if let Some(v) = preset.font_size {
        style.font_size = v;
    }
    if let Some(v) = preset.font_weight {
        style.font_weight = v;
    }
    if let Some(v) = preset.line_height {
        style.line_height = v;
    }
    if let Some(v) = preset.letter_spacing {
        style.letter_spacing = v;
    }
    if let Some(c) = &preset.color {
        style.color = c.clone();
    }
    if let Some(v) = preset.vertical_align {
        style.vertical_align = v;
    }
    style.preset = Some(preset.id.clone());
}

/// Give a button the theme style `preset`: its fill and corners, and its
/// label's colour and type.
pub fn pick_button_style(block: &mut Block, preset: &ButtonStylePreset) {
    if let Some(f) = &preset.fill {
        block.base.fill = Some(f.clone());
    }
    if let Some(r) = preset.corner_radius {
        let border = block.base.border.get_or_insert_with(|| Border { width: 0.0, ..Border::default() });
        border.radius = r;
        border.radii = None;
    }
    let BlockKind::Button { style, .. } = &mut block.kind else { return };
    let style = style.get_or_insert_with(TextStyle::default);
    if let Some(c) = &preset.color {
        style.color = c.clone();
    }
    if let Some(f) = &preset.font_family {
        style.font_family = f.clone();
    }
    if let Some(v) = preset.font_size {
        style.font_size = v;
    }
    if let Some(v) = preset.font_weight {
        style.font_weight = v;
    }
    style.preset = Some(preset.id.clone());
}

#[cfg(test)]
mod tests {
    use super::*;
    use scormcraft_core::schema::Course;

    fn theme(extra: Value) -> Theme {
        let mut t = json!({
            "id": "t", "name": "T",
            "colors": { "primary": "#1d4ed8", "secondary": "#475569", "accent": "#f59e0b", "background": "#ffffff",
                        "surface": "#f8fafc", "text": "#111827", "textLight": "#6b7280", "success": "#16a34a",
                        "error": "#dc2626", "warning": "#f59e0b" },
            "fonts": { "heading": "Oswald", "body": "Inter" }
        });
        if let (Value::Object(t), Value::Object(e)) = (&mut t, extra) {
            t.extend(e);
        }
        serde_json::from_value(t).unwrap()
    }

    fn slide(blocks: Value) -> Slide {
        let id = |n: u32| format!("{n:08x}-0000-4000-8000-000000000000");
        let course: Course = serde_json::from_value(json!({
            "id": id(1), "metadata": { "title": { "en": "T" } },
            "scenes": [{ "id": id(2), "name": "S", "slides": [
                { "id": id(3), "name": "One", "type": "content", "blocks": blocks }
            ]}]
        }))
        .unwrap();
        course.scenes[0].slides[0].clone()
    }

    #[test]
    fn a_saved_style_stays_when_the_design_changes() {
        let sid = "000000aa-0000-4000-8000-000000000000";
        let from = theme(json!({ "textStyles": [{ "id": sid, "name": "Quote", "fontSize": 20, "color": "#1d4ed8" }], "savedStyles": [sid] }));
        let mut to = theme(json!({ "textStyles": [{ "id": "000000bb-0000-4000-8000-000000000000", "name": "Body", "fontSize": 18, "fontFamily": "Lora" }] }));
        keep_saved_styles(&from, &mut to);
        assert_eq!((to.text_styles.len(), to.saved_styles.len()), (2, 1));
        let s = slide(json!([
            block(10, json!({ "type": "text", "content": { "en": "a" }, "style": { "fontSize": 20, "color": "#1d4ed8", "fontFamily": "Courier", "preset": sid } })),
            block(11, json!({ "type": "text", "content": { "en": "b" }, "style": { "fontSize": 20 } })),
        ]));
        let out = restyle_slide(&s, &from, &to);
        assert_eq!(text(&out, 0).preset.as_ref().unwrap().as_str(), sid);
        assert_eq!(text(&out, 0).color.as_str(), "#1d4ed8");
        // Other text takes the new design's styles, never the author's.
        assert_eq!(text(&out, 1).font_family, "Lora");
    }

    fn block(n: u32, kind: Value) -> Value {
        let mut b = json!({ "id": format!("{n:08x}-0000-4000-8000-0000000000aa"), "position": { "x": 0, "y": 0 }, "size": { "width": 400, "height": 80 } });
        if let (Value::Object(b), Value::Object(k)) = (&mut b, kind) {
            b.extend(k);
        }
        b
    }

    fn text(s: &Slide, i: usize) -> &scormcraft_core::schema::TextStyle {
        match &s.base.blocks[i].kind {
            BlockKind::Text { style, .. } => style,
            other => panic!("not text: {other:?}"),
        }
    }

    #[test]
    fn fixed_colours_and_fonts_become_the_themes() {
        let t = theme(json!({}));
        let s = slide(json!([
            block(1, json!({ "type": "text", "content": { "en": "<p>Hi <span style=\"color: #1e4fd6\">there</span></p>" },
                             "style": { "fontFamily": "Oswald", "fontSize": 54, "fontWeight": "800", "color": "#101828" } })),
            block(2, json!({ "type": "text", "content": { "en": "<p>Body</p>" }, "style": { "fontFamily": "Georgia", "fontSize": 18, "color": "#777777" } })),
            block(3, json!({ "type": "shape", "shape": "rectangle", "fill": "#2563eb" })),
            block(4, json!({ "type": "shape", "shape": "rectangle", "fill": "#c2185b" })),
            block(5, json!({ "type": "shape", "shape": "rectangle", "fill": "#fefefe" })),
        ]));
        let out = restyle_slide(&s, &t, &t);
        let heading = text(&out, 0);
        assert_eq!((heading.font_family.as_str(), heading.color.as_str()), ("var(--pd-font-heading)", "var(--pd-text)"));
        let BlockKind::Text { content, .. } = &out.base.blocks[0].kind else { panic!() };
        assert!(content.get("en").unwrap().contains("color:var(--pd-primary)"), "{content:?}");
        let body = text(&out, 1);
        assert_eq!((body.font_family.as_str(), body.color.as_str()), ("var(--pd-font-body)", "var(--pd-text-light)"));
        let fills: Vec<_> = out.base.blocks[2..].iter().map(|b| b.base.fill.as_ref().unwrap().as_str().to_owned()).collect();
        // A near brand blue is the primary; a red that isn't the error colour
        // goes to a brand colour, never to `error`; near-white is the
        // background.
        assert_eq!(fills[0], "var(--pd-primary)");
        assert_ne!(fills[1], "var(--pd-error)");
        assert_eq!(fills[2], "var(--pd-background)");
    }

    #[test]
    fn text_and_buttons_take_the_new_themes_styles_but_keep_their_sizes() {
        let from = theme(json!({}));
        let to = theme(json!({
            "textStyles": [
                { "id": "00000000-0000-4000-8000-0000000000d1", "name": "Display", "fontFamily": "Archivo Cond 68", "fontSize": 112, "fontWeight": "900", "lineHeight": 0.86 },
                { "id": "00000000-0000-4000-8000-0000000000d2", "name": "Body", "fontFamily": "Archivo", "fontSize": 20, "fontWeight": "400", "lineHeight": 1.55 }
            ],
            "buttonStyles": [
                { "id": "00000000-0000-4000-8000-0000000000b1", "name": "Primary", "fill": "var(--pd-text)", "color": "var(--pd-background)", "fontFamily": "Archivo", "fontWeight": "800", "cornerRadius": 0 }
            ]
        }));
        let s = slide(json!([
            block(1, json!({ "type": "text", "content": { "en": "<p>Big</p>" }, "style": { "fontFamily": "Inter", "fontSize": 64, "fontWeight": "700" } })),
            block(2, json!({ "type": "text", "content": { "en": "<p>Small</p>" }, "style": { "fontFamily": "Inter", "fontSize": 17 } })),
            block(3, json!({ "type": "button", "label": { "en": "Go" }, "fill": "#1d4ed8", "border": { "width": 0, "color": "#000000", "style": "solid", "radius": 12 } })),
        ]));
        let out = restyle_slide(&s, &from, &to);
        let big = text(&out, 0);
        assert_eq!((big.font_family.as_str(), big.font_size, big.line_height), ("Archivo Cond 68", 64.0, 0.86));
        assert_eq!(big.preset.as_ref().unwrap().as_str(), "00000000-0000-4000-8000-0000000000d1");
        assert_eq!(text(&out, 1).font_family, "Archivo");
        let button = &out.base.blocks[2];
        assert_eq!(button.base.fill.as_ref().unwrap().as_str(), "var(--pd-text)");
        assert_eq!(button.base.border.as_ref().unwrap().radius, 0.0);
        let BlockKind::Button { style: Some(label), .. } = &button.kind else { panic!() };
        assert_eq!(label.color.as_str(), "var(--pd-background)");

        // Applied again, the text keeps the role it was given.
        let again = restyle_slide(&out, &to, &to);
        assert_eq!(text(&again, 0).preset, big.preset);
    }

    #[test]
    fn translucent_colours_and_duotones_are_kept() {
        assert_eq!(parse_color("#00000080"), None);
        assert_eq!(parse_color("rgba(0,0,0,.5)"), None);
        assert_eq!(parse_color("rgb(255, 0, 0)"), Some([255.0, 0.0, 0.0]));
        assert_eq!(parse_color("#fff"), Some([255.0, 255.0, 255.0]));
        let t = theme(json!({}));
        let mut v = json!({ "filter": { "duotone": { "shadow": "#112233", "highlight": "#ffeedd" } } });
        adopt(&mut v, &Palette::of(&t), &t);
        assert_eq!(v["filter"]["duotone"]["shadow"], "#112233");
    }
}
