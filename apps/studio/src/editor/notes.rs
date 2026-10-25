//! The notes pane under the canvas: the current slide's speaker notes.

use dioxus::prelude::*;

use super::{actions, Doc};

#[component]
pub fn NotesPane() -> Element {
    let doc = use_context::<Doc>();
    let Some(slide) = doc.current_slide() else { return rsx! {} };
    let notes = slide.base.notes.clone().unwrap_or_default();
    rsx! {
        div { class: "notes",
            super::popout::PopOutButton { which: super::ui::Popout::Notes }
            textarea {
                key: "{slide.id()}",
                class: "notes-text",
                "aria-label": "Slide notes",
                placeholder: "Click to add notes",
                value: "{notes}",
                oninput: move |e| {
                    let v = e.value();
                    actions::patch_slide(doc, "notes", |s| s.base.notes = (!v.is_empty()).then_some(v));
                },
                onblur: move |_| doc.seal(),
                onkeydown: move |e| e.stop_propagation(),
            }
        }
    }
}
