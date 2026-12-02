//! Text a learner can read, whatever the theme. Designs pair theme colours
//! (accent labels, numbers on accent badges, text on accent cards) that
//! work in some themes and not others: a light theme's pale accent is 2.1:1
//! as text on white, and a dark theme's light text is hard to read on its
//! orange badges. After a design lays a slide out, any text whose colour
//! fails WCAG AA against what it sits on (3:1 for large text, 4.5:1
//! otherwise) takes whichever of the theme's text or background colour
//! reads best there. Fills, rules and badges keep their colours.

use scormcraft_core::schema::{Slide, Theme};
use serde_json::Value;

const INK: &str = "var(--pd-text)";
const PAPER: &str = "var(--pd-background)";

type Rgb = [f64; 3];

pub(crate) fn accents(slide: Slide, theme: &Theme) -> Slide {
    let c = &theme.colors;
    let vars: Vec<(&str, Rgb)> = [
        ("var(--pd-accent)", c.accent.as_ref()),
        (INK, c.text.as_ref()),
        ("var(--pd-text-light)", c.text_light.as_ref()),
        (PAPER, c.background.as_ref()),
        ("var(--pd-surface)", c.surface.as_ref()),
        ("var(--pd-primary)", c.primary.as_ref()),
        ("var(--pd-secondary)", c.secondary.as_ref()),
    ]
    .into_iter()
    .filter_map(|(k, v)| Some((k, rgb(v)?)))
    .collect();
    let colour = |s: &str| vars.iter().find(|(k, _)| *k == s).map(|(_, v)| *v).or_else(|| rgb(s));
    let Ok(mut v) = serde_json::to_value(&slide) else { return slide };
    let mut changed = false;
    if let Some(blocks) = v.get_mut("blocks").and_then(Value::as_array_mut) {
        for b in blocks.iter_mut() {
            walk(b, PAPER, &colour, &mut changed);
        }
    }
    if !changed {
        return slide;
    }
    serde_json::from_value(v).unwrap_or(slide)
}

/// `ground` is the colour the block sits on.
fn walk(b: &mut Value, ground: &str, colour: &dyn Fn(&str) -> Option<Rgb>, changed: &mut bool) {
    let own = b
        .get("fill")
        .and_then(Value::as_str)
        .or_else(|| b.pointer("/background/color").and_then(Value::as_str))
        .map(str::to_owned);
    let here = own.unwrap_or_else(|| ground.to_owned());
    if b.get("type").and_then(Value::as_str) == Some("text") {
        let text = b.pointer("/style/color").and_then(Value::as_str).map(str::to_owned);
        if let (Some(t), Some(g)) = (text.as_deref().and_then(colour), colour(&here)) {
            if contrast(t, g) < needed(b) {
                // The better of the theme's two text colours on this ground.
                let pick = [INK, PAPER].into_iter().filter_map(|k| Some((k, contrast(colour(k)?, g)))).max_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((k, ratio)) = pick {
                    if ratio > contrast(t, g) {
                        b["style"]["color"] = Value::from(k);
                        *changed = true;
                    }
                }
            }
        }
    }
    if let Some(kids) = b.get_mut("children").and_then(Value::as_array_mut) {
        for k in kids.iter_mut() {
            walk(k, &here, colour, changed);
        }
    }
}

/// WCAG AA: 3:1 for large text (24px, or 18.66px bold), else 4.5:1.
fn needed(b: &Value) -> f64 {
    let size = b.pointer("/style/fontSize").and_then(Value::as_f64).unwrap_or(16.0);
    let weight = b.pointer("/style/fontWeight").and_then(|w| w.as_str().and_then(|s| s.parse::<u64>().ok()).or_else(|| w.as_u64())).unwrap_or(400);
    if size >= 24.0 || (weight >= 700 && size >= 18.66) { 3.0 } else { 4.5 }
}

fn rgb(hex: &str) -> Option<Rgb> {
    let h = hex.trim().strip_prefix('#')?;
    let h = match h.len() {
        3 => h.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 | 8 => h[..6].to_owned(),
        _ => return None,
    };
    let n = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|v| f64::from(v) / 255.0);
    Some([n(0)?, n(2)?, n(4)?])
}

fn luminance([r, g, b]: Rgb) -> f64 {
    let f = |c: f64| if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
}

fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCENT: &str = "var(--pd-accent)";

    fn colours(accent: &str, text: &str, paper: &str) -> impl Fn(&str) -> Option<Rgb> {
        let (a, t, p) = (rgb(accent).unwrap(), rgb(text).unwrap(), rgb(paper).unwrap());
        move |s: &str| match s {
            ACCENT => Some(a),
            INK => Some(t),
            PAPER => Some(p),
            _ => None,
        }
    }

    #[test]
    fn contrast_matches_wcag() {
        assert!((contrast(rgb("#000").unwrap(), rgb("#fff").unwrap()) - 21.0).abs() < 0.01);
        assert!((contrast(rgb("#F4A259").unwrap(), rgb("#FFFFFF").unwrap()) - 2.1).abs() < 0.1);
    }

    #[test]
    fn a_pale_accent_label_on_white_takes_the_text_colour() {
        // Field Manual: orange accent, near-black text, white page.
        let c = colours("#F4A259", "#111111", "#FFFFFF");
        let mut v = serde_json::json!({ "type": "container", "fill": PAPER, "children": [
            { "type": "text", "style": { "color": ACCENT, "fontSize": 14 } },
            { "type": "container", "fill": ACCENT, "children": [{ "type": "text", "style": { "color": ACCENT } }] }
        ]});
        let mut changed = false;
        walk(&mut v, PAPER, &c, &mut changed);
        assert_eq!(v.pointer("/children/0/style/color").unwrap(), INK);
        assert_eq!(v.pointer("/children/1/children/0/style/color").unwrap(), INK, "accent on an accent card");
        assert_eq!(v.pointer("/children/1/fill").unwrap(), ACCENT, "fills keep their colour");
    }

    #[test]
    fn light_text_on_a_dark_themes_orange_badge_takes_the_page_colour() {
        // Trail Guide: orange accent, light text, dark green page.
        let c = colours("#F2A541", "#EEF3EE", "#0F1F1A");
        let mut v = serde_json::json!({ "type": "container", "fill": ACCENT, "children": [{ "type": "text", "style": { "color": INK, "fontSize": 14 } }] });
        let mut changed = false;
        walk(&mut v, PAPER, &c, &mut changed);
        assert_eq!(v.pointer("/children/0/style/color").unwrap(), PAPER);
        // And an accent label on its dark page reads, so it stays.
        let mut ok = serde_json::json!({ "type": "text", "style": { "color": ACCENT, "fontSize": 14 } });
        walk(&mut ok, PAPER, &c, &mut changed);
        assert_eq!(ok.pointer("/style/color").unwrap(), ACCENT);
    }

    #[test]
    fn large_text_needs_three_to_one() {
        assert_eq!(needed(&serde_json::json!({ "style": { "fontSize": 30 } })), 3.0);
        assert_eq!(needed(&serde_json::json!({ "style": { "fontSize": 20, "fontWeight": "700" } })), 3.0);
        assert_eq!(needed(&serde_json::json!({ "style": { "fontSize": 14, "fontWeight": "700" } })), 4.5);
    }
}
