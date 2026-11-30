//! The subtitle overlay for a slide's voiceover.

use dioxus::prelude::*;
use scormcraft_core::schema::{is_font_stack, CaptionPosition, CaptionStyle};

/// The subtitle showing now, over the bottom or top of the stage as
/// `style` says. The live region is always in the page, empty between
/// cues, so a screen reader announces each cue as it appears. Place it
/// inside the stage; sizes are in stage pixels.
#[component]
pub fn Captions(text: Option<String>, style: CaptionStyle) -> Element {
    let (pos, edge) = match style.position {
        CaptionPosition::Bottom => ("bottom", "bottom:4%;"),
        CaptionPosition::Top => ("top", "top:4%;"),
    };
    let font = style.font_family.as_deref().filter(|f| is_font_stack(f)).map(|f| format!("font-family:{f};")).unwrap_or_default();
    let fill = (style.background_opacity.clamp(0.0, 1.0) * 100.0).round();
    let cue_style = format!(
        "display:inline-block;padding:0.2em 0.6em;border-radius:0.25em;white-space:pre-line;\
         font-size:{}px;color:{};background:color-mix(in srgb, {} {fill}%, transparent);{font}",
        style.font_size_px, style.color, style.background_color,
    );
    rsx! {
        div {
            class: "scormcraft-captions scormcraft-captions-{pos}",
            style: "position:absolute;left:5%;right:5%;{edge}text-align:center;pointer-events:none;z-index:10;",
            "aria-live": "polite",
            "aria-atomic": "true",
            if let Some(text) = text.filter(|t| !t.is_empty()) {
                span { class: "scormcraft-caption", style: "{cue_style}", "{text}" }
            }
        }
    }
}
