//! Theme colours and fonts as CSS.
//!
//! Any colour in a course may be `var(--pd-<name>)`. The stage root defines
//! those custom properties from the course theme, so a slide recolours when
//! the theme's palette changes. Fonts the course registers are declared with
//! `@font-face`, from files served next to the course's media: no stylesheet
//! is ever fetched from another site.

use std::fmt::Write;

use scormcraft_core::schema::{Course, FontEntry, FontSource};

use crate::css::{css_url, font_family, Assets};

/// Custom properties for the theme: one per colour (`--pd-primary`,
/// `--pd-text-light`, `--pd-<palette name>`) and the two font stacks
/// (`--pd-font-heading`, `--pd-font-body`). Ready for a `style` attribute.
pub fn theme_vars(course: &Course) -> String {
    let theme = &course.theme;
    let mut s = String::new();
    for (name, color) in theme.colors.vars() {
        let _ = write!(s, "--pd-{name}:{color};");
    }
    let _ = write!(
        s,
        "--pd-font-heading:{};--pd-font-body:{};",
        font_stack(course, &theme.fonts.heading),
        font_stack(course, &theme.fonts.body)
    );
    s
}

/// `style` with every `var(--pd-<colour>)` naming a theme colour replaced by
/// that colour. A block's inline style needs this: when Dioxus updates a
/// `style` attribute it saves each longhand property and puts back the ones
/// the new style leaves empty, and the longhands of a shorthand written with
/// a variable (`background:var(--pd-dk1)`, `border:1px solid var(--pd-text)`)
/// read as empty, so putting them back wipes the shorthand: a theme-coloured
/// button lost its fill as soon as the player animated it. The style is
/// rebuilt from the course theme on every draw, so a theme change still
/// recolours the slide. Fonts and names the theme doesn't have are left as
/// they are.
pub fn resolve_colors(style: &str, course: &Course) -> String {
    if !style.contains("var(--pd-") {
        return style.to_owned();
    }
    let vars = course.theme.colors.vars();
    let mut out = String::with_capacity(style.len());
    let mut rest = style;
    while let Some(i) = rest.find("var(--pd-") {
        out.push_str(&rest[..i]);
        let after = &rest[i + "var(--pd-".len()..];
        let color = after.find(')').and_then(|end| {
            let name = &after[..end];
            vars.iter().find(|(n, _)| n == name).map(|(_, c)| (end, c.to_string()))
        });
        match color {
            Some((end, c)) => {
                out.push_str(&c);
                rest = &after[end + 1..];
            }
            None => {
                out.push_str("var(--pd-");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A font-family value for `family`: its name, then the fallback its
/// registry entry asks for, else a generic one.
pub fn font_stack(course: &Course, family: &str) -> String {
    let fallback = course
        .fonts
        .values()
        .find(|f| f.family == family)
        .map(|f| generic_fallback(&f.fallback))
        .unwrap_or("sans-serif");
    let name = font_family(family);
    // `font_family` ends in its own `sans-serif`; swap in the entry's.
    match name.strip_suffix(", sans-serif") {
        Some(quoted) => format!("{quoted}, {fallback}"),
        None => name,
    }
}

/// Only generic families are accepted as a fallback, so the value can't carry anything else.
fn generic_fallback(f: &str) -> &'static str {
    match f.trim() {
        "serif" => "serif",
        "monospace" => "monospace",
        "cursive" => "cursive",
        "system-ui" => "system-ui",
        _ => "sans-serif",
    }
}

/// `@font-face` rules for the course's uploaded fonts. Fonts from other
/// sources (system, Google) need none: system fonts are already there, and
/// Google's stylesheet is never loaded. Empty when there is nothing to declare.
pub fn font_face_css(course: &Course, assets: &dyn Assets) -> String {
    course.fonts.values().filter_map(|f| font_face(f, assets)).collect::<Vec<_>>().join("\n")
}

fn font_face(f: &FontEntry, assets: &dyn Assets) -> Option<String> {
    if f.source != FontSource::Uploaded {
        return None;
    }
    let src = f.url.as_deref()?;
    let family: String = f.family.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).collect();
    let family = family.trim();
    if family.is_empty() {
        return None;
    }
    // The URL ends up inside a `<style>` element, so `<` can't go through.
    let url = css_url(src, assets)?.replace('<', "%3C");
    let format = match src.rsplit('.').next().map(str::to_ascii_lowercase).as_deref() {
        Some("woff2") => "woff2",
        Some("woff") => "woff",
        Some("otf") => "opentype",
        Some("ttf") => "truetype",
        _ => return None,
    };
    // More than one weight means a variable font covering that range.
    let weights: Vec<u16> = f.weights.iter().filter_map(|w| serde_json::to_value(w).ok()?.as_str()?.parse().ok()).collect();
    let (lo, hi) = (weights.iter().min().copied().unwrap_or(400), weights.iter().max().copied().unwrap_or(400));
    let weight = if lo == hi { lo.to_string() } else { format!("{lo} {hi}") };
    let style = if f.italic { "italic" } else { "normal" };
    Some(format!(
        "@font-face{{font-family:\"{family}\";src:{url} format(\"{format}\");font-weight:{weight};font-style:{style};font-display:swap}}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::css::BaseUrl;
    use serde_json::json;

    fn course(extra: serde_json::Value) -> Course {
        let mut v = json!({
            "id": "00000001-0000-4000-8000-000000000000",
            "metadata": { "title": { "en": "T" } },
            "scenes": [{ "id": "00000002-0000-4000-8000-000000000000", "name": "S", "slides": [
                { "id": "00000003-0000-4000-8000-000000000000", "name": "One", "type": "content" } ] }]
        });
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(v).unwrap()
    }

    fn font(family: &str, url: &str, weights: serde_json::Value) -> serde_json::Value {
        json!({ "id": "00000009-0000-4000-8000-000000000000", "family": family, "source": "uploaded", "url": url, "weights": weights })
    }

    #[test]
    fn vars_cover_roles_palette_and_fonts() {
        let c = course(json!({ "theme": { "id": "t", "name": "T",
            "colors": { "accent": "#f4a259", "palette": { "tint": "#fff1e6", "accent": "#112233" } },
            "fonts": { "heading": "Archivo", "body": "Inter" } },
            "fonts": { "a": font("Archivo", "media/x.woff2", json!(["400"])) } }));
        let v = theme_vars(&c);
        assert!(v.contains("--pd-primary:#0066cc;"), "{v}");
        assert!(v.contains("--pd-text-light:#666666;"), "{v}");
        assert!(v.contains("--pd-tint:#fff1e6;"), "{v}");
        assert_eq!(v.matches("--pd-accent:").count(), 1, "a palette entry replaces the role, not repeats it: {v}");
        assert!(v.contains("--pd-accent:#112233;"), "{v}");
        assert!(v.contains("--pd-font-heading:\"Archivo\", sans-serif;--pd-font-body:\"Inter\", sans-serif;"), "{v}");
    }

    #[test]
    fn theme_colours_in_a_style_become_their_values() {
        let c = course(json!({ "theme": { "id": "t", "name": "T",
            "colors": { "text": "#101010", "palette": { "dk1": "#000000" } } } }));
        assert_eq!(
            resolve_colors("background:var(--pd-dk1);border:1px solid var(--pd-text);", &c),
            "background:#000000;border:1px solid #101010;"
        );
        // Fonts, unknown names and a fallback form stay as written.
        let keep = "font-family:var(--pd-font-body);color:var(--pd-nope);fill:var(--pd-dk1, red);";
        assert_eq!(resolve_colors(keep, &c), keep);
        assert_eq!(resolve_colors("opacity:1;", &c), "opacity:1;");
    }

    #[test]
    fn font_stacks_use_the_registry_fallback_only_if_generic() {
        let c = course(json!({ "fonts": {
            "a": { "id": "00000009-0000-4000-8000-000000000000", "family": "Lora", "source": "uploaded", "url": "media/l.woff2", "fallback": "serif" },
            "b": { "id": "0000000a-0000-4000-8000-000000000000", "family": "Evil", "source": "uploaded", "url": "media/e.woff2", "fallback": "red;} body{display:none" } } }));
        assert_eq!(font_stack(&c, "Lora"), "\"Lora\", serif");
        assert_eq!(font_stack(&c, "Evil"), "\"Evil\", sans-serif");
        assert_eq!(font_stack(&c, "Unknown"), "\"Unknown\", sans-serif");
    }

    #[test]
    fn font_faces_for_uploaded_fonts_only() {
        let assets = BaseUrl("/api/v1/tenants/t".into());
        let c = course(json!({ "fonts": {
            "a": font("Archivo", "media/aaa.woff2", json!(["100", "900"])),
            "b": { "id": "0000000a-0000-4000-8000-000000000000", "family": "Lora", "source": "uploaded", "url": "media/lora.ttf", "italic": true, "weights": ["700"] },
            "c": { "id": "0000000b-0000-4000-8000-000000000000", "family": "Roboto", "source": "google", "googleFamily": "Roboto" },
            "d": { "id": "0000000c-0000-4000-8000-000000000000", "family": "Arial", "source": "system" },
            "e": font("Odd", "media/odd.exe", json!(["400"])),
            "f": font("Cdn", "https://cdn.example.com/f.woff2", json!(["400"])) } }));
        let css = font_face_css(&c, &assets);
        assert!(css.contains("@font-face{font-family:\"Archivo\";src:url(\"/api/v1/tenants/t/media/aaa.woff2\") format(\"woff2\");font-weight:100 900;font-style:normal;font-display:swap}"), "{css}");
        assert!(css.contains("font-family:\"Lora\"") && css.contains("format(\"truetype\")") && css.contains("font-weight:700;font-style:italic"), "{css}");
        assert!(css.contains("url(\"https://cdn.example.com/f.woff2\")"), "{css}");
        assert!(!css.contains("Roboto") && !css.contains("Arial") && !css.contains("Odd"), "{css}");
        assert!(!css.contains("googleapis"), "{css}");
        assert_eq!(css.matches("@font-face").count(), 3);
    }

    #[test]
    fn font_urls_cannot_close_the_style_element() {
        let assets = BaseUrl("/b".into());
        let c = course(json!({ "fonts": { "a": font("X", "media/</style><script>.woff2", json!(["400"])) } }));
        let css = font_face_css(&c, &assets);
        assert!(!css.contains('<'), "{css}");
    }
}
