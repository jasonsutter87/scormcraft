//! Slide show: the real player, playing the course as currently edited.

use std::sync::Arc;

use dioxus::prelude::*;
use scormcraft_core::schema::{Course, NavigationMode};

use super::ui::Ui;
use super::Doc;
use crate::i18n::tr;

/// Let a preview start on any slide: neither the course's navigation rules
/// nor a locked scene may refuse the jump, or the slides after it.
pub(super) fn open_every_slide(course: &mut Course) {
    course.navigation.mode = NavigationMode::Free;
    for scene in &mut course.scenes {
        scene.locked = false;
    }
}

#[component]
pub fn Preview() -> Element {
    let mut doc = use_context::<Doc>();
    let ui = use_context::<Ui>();
    let start_at = (ui.preview_from)();
    let mut course = (*doc.course.read()).as_ref().clone();
    // Starting mid-course is the author's choice. Playing from the beginning
    // keeps the learner's rules.
    if start_at.is_some() {
        open_every_slide(&mut course);
    }
    let base = crate::api::media_base(&doc.tenant.read());
    // The studio's page runs no script of a course: the server has a page for them.
    #[cfg(not(any(feature = "desktop", feature = "try")))]
    use_context_provider(|| scormcraft_player_ui::ScriptFrame(scormcraft_api::SCRIPT_FRAME_PATH.to_owned()));
    rsx! {
        div { class: "slideshow", role: "dialog", "aria-label": tr("Slide show"),
            onkeydown: move |e| if e.key() == Key::Escape { doc.previewing.set(false) },
            div { class: "slideshow-bar",
                strong { {tr("Slide Show")} }
                span { class: "studio-muted", {tr("Plays your unsaved changes. Progress isn't recorded. Esc to end.")} }
                button { r#type: "button", class: "studio-button small", onclick: move |_| doc.previewing.set(false), {tr("End Show")} }
            }
            div { class: "slideshow-body",
                scormcraft_player_ui::Player { course: Arc::new(course), base, start_at }
            }
        }
    }
}
