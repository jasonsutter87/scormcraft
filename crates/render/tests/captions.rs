//! The subtitle overlay: placement, escaping and the live region.

use dioxus::prelude::*;
use scormcraft_core::schema::{CaptionPosition, CaptionStyle};
use scormcraft_render::components::Captions;

#[component]
fn Harness(text: Option<String>, style: CaptionStyle) -> Element {
    rsx! { Captions { text, style } }
}

fn render(text: Option<&str>, style: CaptionStyle) -> String {
    let mut dom = VirtualDom::new_with_props(Harness, HarnessProps { text: text.map(String::from), style });
    dom.rebuild_in_place();
    dioxus_ssr::render(&dom)
}

#[test]
fn shows_the_cue_in_a_polite_live_region() {
    let html = render(Some("Hello there"), CaptionStyle::default());
    assert!(html.contains(r#"aria-live="polite""#), "{html}");
    assert!(html.contains("Hello there"), "{html}");
    assert!(html.contains("scormcraft-captions-bottom") && html.contains("bottom:4%"), "{html}");
}

#[test]
fn keeps_the_live_region_between_cues() {
    for text in [None, Some("")] {
        let html = render(text, CaptionStyle::default());
        assert!(html.contains(r#"aria-live="polite""#), "{html}");
        assert!(!html.contains("scormcraft-caption\""), "{html}");
    }
}

#[test]
fn follows_the_caption_style() {
    let style = CaptionStyle {
        position: CaptionPosition::Top,
        font_size_px: 28,
        font_family: Some("Georgia, serif".into()),
        background_opacity: 0.5,
        ..CaptionStyle::default()
    };
    let html = render(Some("Hi"), style);
    assert!(html.contains("scormcraft-captions-top") && html.contains("top:4%"), "{html}");
    assert!(!html.contains("bottom:4%"), "{html}");
    assert!(html.contains("font-size:28px"), "{html}");
    assert!(html.contains("font-family:Georgia, serif"), "{html}");
    assert!(html.contains("color-mix(in srgb, #000000 50%, transparent)"), "{html}");
    assert!(html.contains("color:#ffffff"), "{html}");
}

#[test]
fn escapes_cue_text_and_drops_a_bad_font() {
    let style = CaptionStyle { font_family: Some("x;} body{display:none".into()), ..CaptionStyle::default() };
    let html = render(Some("<img src=x onerror=alert(1)>"), style);
    assert!(!html.contains("<img"), "{html}");
    assert!(html.contains("&#60;img"), "{html}");
    assert!(!html.contains("display:none"), "{html}");
}
