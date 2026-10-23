//! Preview: the real player, playing the course as currently edited.

use dioxus::prelude::*;

use super::Doc;

#[component]
pub fn Preview() -> Element {
    let mut doc = use_context::<Doc>();
    let course = doc.course.read().clone();
    let base = crate::api::media_base(&doc.tenant.read());
    rsx! {
        div { class: "studio-preview", role: "dialog", "aria-label": "Preview",
            onkeydown: move |e| if e.key() == Key::Escape { doc.previewing.set(false) },
            div { class: "studio-preview-bar",
                strong { "Preview" }
                span { class: "studio-muted", "Plays your unsaved changes. Progress isn't recorded." }
                button { r#type: "button", class: "studio-button small", onclick: move |_| doc.previewing.set(false), "Close" }
            }
            div { class: "studio-preview-body",
                podium_player_ui::Player { course, base }
            }
        }
    }
}
