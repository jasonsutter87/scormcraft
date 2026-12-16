//! The learner's subtitle settings: how large they are, their colours and
//! where they sit, with a sample that shows the result.

use dioxus::prelude::*;
use scormcraft_core::schema::CaptionPosition;

use crate::app::{course_captions, Ctl};
use crate::dialog::Dialog;
use crate::i18n::tr;
use crate::prefs::{CaptionLook, CaptionPrefs, CaptionSize};
use crate::shell::Shell;

/// The sample stops growing here, so the dialog stays on the screen.
const MAX_SAMPLE_PX: u32 = 40;

#[component]
pub fn CaptionSettings() -> Element {
    let ctl = use_context::<Ctl>();
    let mut shell = use_context::<Shell>();
    let now = *ctl.caption.read();
    let phone = *shell.phone.read();
    let engine = ctl.engine.read();
    let style = now.over(course_captions(&engine));
    // Only the slide's own subtitles can be moved, and on a phone they sit below it.
    let movable = engine.has_captions() && !phone;
    drop(engine);
    let fill = (style.background_opacity.clamp(0.0, 1.0) * 100.0).round();
    let sample = format!(
        "padding:0.2em 0.6em;border-radius:0.25em;font-size:{}px;color:{};background:color-mix(in srgb, {} {fill}%, transparent);",
        style.font_size_px.min(MAX_SAMPLE_PX), style.color, style.background_color
    );
    rsx! {
        div { class: "scormcraft-scrim", onclick: move |_| shell.captions.set(false) }
        Dialog { label: tr("Subtitle size and colours"), class: "scormcraft-modal", on_close: move |_| shell.captions.set(false),
            h2 { {tr("Subtitle size and colours")} }
            div { class: "scormcraft-caption-sample", "aria-hidden": "true",
                span { style: "{sample}", {tr("Subtitles will look like this")} }
            }
            fieldset { class: "scormcraft-picks",
                legend { {tr("Size")} }
                for (size , label) in CaptionSize::ALL {
                    Choice { key: "{label}", label: tr(label), on: now.size == size, pick: move |_| ctl.set_caption_look(CaptionPrefs { size, ..now }) }
                }
            }
            fieldset { class: "scormcraft-picks",
                legend { {tr("Colours")} }
                for (look , label) in CaptionLook::ALL {
                    Choice { key: "{label}", label: tr(label), on: now.look == look, pick: move |_| ctl.set_caption_look(CaptionPrefs { look, ..now }) }
                }
            }
            if movable {
                fieldset { class: "scormcraft-picks",
                    legend { {tr("Position")} }
                    for (position , label) in [(CaptionPosition::Bottom, tr("Bottom")), (CaptionPosition::Top, tr("Top"))] {
                        Choice { key: "{label}", label, on: style.position == position, pick: move |_| ctl.set_caption_look(CaptionPrefs { position: Some(position), ..now }) }
                    }
                }
            }
            div { class: "scormcraft-modal-actions",
                button {
                    r#type: "button",
                    class: "scormcraft-button secondary",
                    disabled: now == CaptionPrefs::default(),
                    onclick: move |_| ctl.set_caption_look(CaptionPrefs::default()),
                    {tr("Reset")}
                }
                button { r#type: "button", class: "scormcraft-button", onclick: move |_| shell.captions.set(false), {tr("Done")} }
            }
        }
    }
}

#[component]
fn Choice(label: &'static str, on: bool, pick: EventHandler<()>) -> Element {
    rsx! {
        button { r#type: "button", class: "scormcraft-pick", "aria-pressed": "{on}", onclick: move |_| pick.call(()), "{label}" }
    }
}
