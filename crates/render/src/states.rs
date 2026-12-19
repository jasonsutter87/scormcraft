//! Object states, applied.
//!
//! A block's [`ObjectState`] holds sparse overrides keyed by the block's own
//! property names (the keys the studio's States editor writes). [`resolve`]
//! returns the block as it looks in a state, so the renderer paints it like
//! any other block. Values come from a stored document and are untrusted:
//! each is checked for type and range, and one that doesn't fit is ignored
//! rather than painted.

use std::borrow::Cow;

use scormcraft_core::schema::{Block, BlockKind, Border, Fill, StateExtras, TextStyle};
use scormcraft_core::Validate;
use scormcraft_core::{Color, LocaleKey, MediaSrc};
use serde_json::Value;

/// Largest position or size an override may set, in stage pixels.
const MAX_EXTENT: f64 = 100_000.0;
/// Widest border an override may set (the border's own validation limit).
const MAX_BORDER: f64 = 100.0;

/// `block` as it looks in `state`: its overrides applied, or the block
/// itself when the state is `normal`, unknown, or overrides nothing.
/// `locale` is where text overrides go.
pub fn resolve<'a>(block: &'a Block, state: &str, locale: &str) -> Cow<'a, Block> {
    let overrides = block
        .base
        .states
        .iter()
        .find(|s| s.name == state)
        .and_then(|s| s.overrides.as_ref())
        .filter(|o| !o.is_empty());
    let Some(overrides) = overrides else { return Cow::Borrowed(block) };
    let mut b = block.clone();
    // A background goes last: a fill override clears the block's own
    // background, and must not clear the one its state asked for.
    for (key, value) in overrides.iter().filter(|(k, _)| k.as_str() != "background") {
        apply(&mut b, key, value, locale);
    }
    if let Some(value) = overrides.get("background") {
        apply(&mut b, "background", value, locale);
    }
    Cow::Owned(b)
}

/// What `state` draws over the block: each object with the CSS that places it.
/// Places are shares of the block's box, so they hold at any size of it.
pub fn extras(block: &Block, state: &str, assets: &dyn crate::css::Assets) -> Vec<(Block, String)> {
    let Some(x) = block.base.states.iter().find(|s| s.name == state).and_then(StateExtras::of) else { return Vec::new() };
    x.blocks
        .into_iter()
        .map(|b| {
            let mut css = crate::css::block_box_in(&b, assets, None, false);
            let pct = |v: f64, of: f64| (v / of * 1e4).round() / 100.0;
            let (p, s) = (b.base.position, b.base.size);
            css.push_str(&format!(
                "left:{}%;top:{}%;width:{}%;height:{}%;",
                pct(p.x, x.width),
                pct(p.y, x.height),
                pct(s.width, x.width),
                pct(s.height, x.height)
            ));
            (b, css)
        })
        .collect()
}

fn apply(b: &mut Block, key: &str, value: &Value, locale: &str) {
    match key {
        "fill" => {
            if let Some(c) = color(value) {
                b.base.fill = Some(c);
                // A background paint supersedes the fill; the state asked for this colour.
                b.base.background = None;
            }
        }
        // A picture or gradient the state is drawn with, over the fill.
        "background" => {
            if let Some(fill) = serde_json::from_value::<Fill>(value.clone()).ok().filter(|f| f.check().is_ok()) {
                b.base.background = Some(fill);
            }
        }
        // Another picture in a picture's place, whole: the crop was the first one's.
        "src" => {
            if let (BlockKind::Image { src, crop, .. }, Some(s)) = (&mut b.kind, value.as_str().and_then(|s| MediaSrc::try_from(s).ok())) {
                *src = s;
                *crop = None;
            }
        }
        "opacity" => b.base.opacity = number(value, 0.0, 1.0).unwrap_or(b.base.opacity),
        "x" => b.base.position.x = number(value, -MAX_EXTENT, MAX_EXTENT).unwrap_or(b.base.position.x),
        "y" => b.base.position.y = number(value, -MAX_EXTENT, MAX_EXTENT).unwrap_or(b.base.position.y),
        "width" => b.base.size.width = number(value, 0.0, MAX_EXTENT).unwrap_or(b.base.size.width),
        "height" => b.base.size.height = number(value, 0.0, MAX_EXTENT).unwrap_or(b.base.size.height),
        "borderColor" => {
            if let Some(c) = color(value) {
                b.base.border.get_or_insert_with(visible_border).color = c;
            }
        }
        "borderWidth" => {
            if let Some(w) = number(value, 0.0, MAX_BORDER) {
                b.base.border.get_or_insert_with(visible_border).width = w;
            }
        }
        "textColor" => {
            if let (Some(c), Some(style)) = (color(value), text_style(&mut b.kind)) {
                style.color = c;
            }
        }
        "text" => {
            if let (BlockKind::Text { content, .. }, Some(html), Ok(key)) =
                (&mut b.kind, value.as_str(), LocaleKey::try_from(locale))
            {
                content.0.insert(key, html.to_owned());
            }
        }
        "label" => {
            if let (BlockKind::Button { label, .. }, Some(text), Ok(key)) =
                (&mut b.kind, value.as_str(), LocaleKey::try_from(locale))
            {
                label.0.insert(key, text.to_owned());
            }
        }
        // The screen-reader text while in this state; an empty one leaves the
        // block's own (base) alt text in place.
        "altText" => {
            if let (Some(text), Ok(key)) = (value.as_str().filter(|s| !s.trim().is_empty()), LocaleKey::try_from(locale)) {
                b.base.a11y.get_or_insert_with(Default::default).alt_text.get_or_insert_with(Default::default).0.insert(key, text.to_owned());
            }
        }
        _ => {}
    }
}

/// A border that is there to be recoloured: one pixel, since a border an
/// override only recolours must still show.
fn visible_border() -> Border {
    Border { width: 1.0, ..Border::default() }
}

fn text_style(kind: &mut BlockKind) -> Option<&mut TextStyle> {
    match kind {
        BlockKind::Text { style, .. } => Some(style),
        BlockKind::Button { style, .. } => Some(style.get_or_insert_with(TextStyle::default)),
        _ => None,
    }
}

fn color(v: &Value) -> Option<Color> {
    v.as_str().and_then(|s| Color::try_from(s).ok())
}

/// A finite number within `lo..=hi`.
fn number(v: &Value, lo: f64, hi: f64) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite() && (lo..=hi).contains(n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id(n: u32) -> String {
        format!("{n:08x}-0000-4000-8000-000000000000")
    }

    fn block(kind: Value, states: Value) -> Block {
        let mut b = json!({ "id": id(1), "position": { "x": 5, "y": 6 }, "size": { "width": 100, "height": 50 },
                            "states": states });
        b.as_object_mut().unwrap().extend(kind.as_object().unwrap().clone());
        serde_json::from_value(b).unwrap()
    }

    fn hover(overrides: Value) -> Value {
        json!([{ "name": "hover", "overrides": overrides }])
    }

    #[test]
    fn normal_and_unknown_states_are_the_block_itself() {
        let b = block(json!({ "type": "shape", "shape": "star" }), hover(json!({ "x": 50 })));
        assert!(matches!(resolve(&b, "normal", "en"), Cow::Borrowed(_)));
        assert!(matches!(resolve(&b, "missing", "en"), Cow::Borrowed(_)));
        assert!(matches!(resolve(&block(json!({ "type": "shape", "shape": "star" }), json!([{ "name": "hover" }])), "hover", "en"), Cow::Borrowed(_)));
    }

    #[test]
    fn extras_keep_their_place_at_any_size_and_bad_ones_are_dropped() {
        let assets = crate::css::BaseUrl(String::new());
        let bar = json!({ "id": id(2), "type": "shape", "shape": "rectangle", "position": { "x": 0, "y": 25 }, "size": { "width": 10, "height": 25 } });
        let mut embed = bar.clone();
        embed["type"] = json!("embed");
        embed["html"] = json!("<b>no</b>");
        let of = |blocks: Value| block(json!({ "type": "shape", "shape": "rectangle" }), hover(json!({ "extras": { "width": 100, "height": 50, "blocks": blocks } })));
        let got = extras(&of(json!([bar, embed])), "hover", &assets);
        assert_eq!(got.len(), 1, "only looks are drawn");
        assert!(got[0].1.ends_with("left:0%;top:50%;width:10%;height:50%;"), "{}", got[0].1);
        assert!(extras(&of(json!([bar])), "normal", &assets).is_empty());
        assert!(extras(&of(json!("nonsense")), "hover", &assets).is_empty());
        assert_eq!(extras(&of(json!(vec![bar; 50])), "hover", &assets).len(), scormcraft_core::schema::MAX_STATE_EXTRAS);
    }

    #[test]
    fn geometry_paint_and_border_overrides_apply() {
        let b = block(
            json!({ "type": "shape", "shape": "star", "background": { "kind": "solid", "color": "#111111" } }),
            hover(json!({ "fill": "#ff0000", "opacity": 0.5, "x": 10, "y": -4, "width": 120, "height": 60,
                          "borderColor": "#00ff00", "borderWidth": 3 })),
        );
        let r = resolve(&b, "hover", "en");
        assert_eq!(r.base.fill.as_ref().map(|c| c.to_string()), Some("#ff0000".into()));
        assert!(r.base.background.is_none(), "the fill override must show");
        assert_eq!((r.base.opacity, r.base.position.x, r.base.position.y), (0.5, 10.0, -4.0));
        assert_eq!((r.base.size.width, r.base.size.height), (120.0, 60.0));
        let border = r.base.border.as_ref().unwrap();
        assert_eq!((border.color.to_string(), border.width), ("#00ff00".into(), 3.0));
        assert_eq!(b.base.position.x, 5.0, "the block itself is untouched");
    }

    #[test]
    fn text_and_label_overrides_replace_the_current_locale() {
        let t = block(
            json!({ "type": "text", "content": { "en": "<p>a</p>", "fr": "<p>b</p>" } }),
            hover(json!({ "text": "<p>hover</p>", "textColor": "#abcdef" })),
        );
        let r = resolve(&t, "hover", "en");
        let BlockKind::Text { content, style } = &r.kind else { panic!() };
        assert_eq!((content.get("en"), content.get("fr")), (Some("<p>hover</p>"), Some("<p>b</p>")));
        assert_eq!(style.color.to_string(), "#abcdef");

        let button = block(json!({ "type": "button", "label": { "en": "Go" } }), hover(json!({ "label": "Going", "textColor": "#fff" })));
        let r = resolve(&button, "hover", "en");
        let BlockKind::Button { label, style, .. } = &r.kind else { panic!() };
        assert_eq!(label.get("en"), Some("Going"));
        assert_eq!(style.as_ref().map(|s| s.color.to_string()), Some("#fff".into()));
    }

    #[test]
    fn an_alt_text_override_sets_the_state_screen_reader_text() {
        let b = block(json!({ "type": "shape", "shape": "rectangle" }), hover(json!({ "altText": "Selected tile" })));
        let r = resolve(&b, "hover", "en");
        let alt = r.base.a11y.as_ref().and_then(|a| a.alt_text.as_ref()).and_then(|t| t.get("en"));
        assert_eq!(alt, Some("Selected tile"));
        // An empty override leaves the block untouched (no a11y invented).
        let b2 = block(json!({ "type": "shape", "shape": "rectangle" }), hover(json!({ "altText": "  " })));
        assert!(resolve(&b2, "hover", "en").base.a11y.is_none());
    }

    #[test]
    fn bad_values_are_ignored() {
        let b = block(
            json!({ "type": "shape", "shape": "star" }),
            hover(json!({ "fill": "url(javascript:x)", "opacity": 7, "x": "far", "width": -1, "height": 1e300,
                         "borderColor": 4, "borderWidth": 1000, "textColor": "#fff", "text": "t", "label": "l", "mystery": 1 })),
        );
        assert_eq!(*resolve(&b, "hover", "en"), b);
    }

    #[test]
    fn a_background_override_draws_the_state_with_a_picture_even_with_a_fill() {
        let pic = json!({ "kind": "image", "src": "media/a/photo.jpg", "fit": "cover", "position": "center" });
        let b = block(json!({ "type": "shape", "shape": "rectangle" }), hover(json!({ "fill": "#112233", "background": pic })));
        let r = resolve(&b, "hover", "en");
        assert!(matches!(&r.base.background, Some(Fill::Image { src, .. }) if src == "media/a/photo.jpg"), "{:?}", r.base.background);
        // Not a fill, or too long to keep: ignored.
        let bad = block(json!({ "type": "shape", "shape": "rectangle" }), hover(json!({ "background": { "kind": "image", "src": "x".repeat(10_000) } })));
        assert!(resolve(&bad, "hover", "en").base.background.is_none());
        let junk = block(json!({ "type": "shape", "shape": "rectangle" }), hover(json!({ "background": 7 })));
        assert!(resolve(&junk, "hover", "en").base.background.is_none());
    }
}
