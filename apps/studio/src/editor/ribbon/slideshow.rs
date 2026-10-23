//! Slide Show: play the course as a learner sees it.

use dioxus::prelude::*;

use super::{Big, Group};
use crate::editor::ui::Ui;
use crate::editor::Doc;

#[component]
pub fn SlideShowTab() -> Element {
    let mut doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    rsx! {
        Group { label: "Start Slide Show",
            Big { icon: "play", label: "From Beginning", title: "Play the course from the first slide (F5)", onclick: move |_| {
                ui.preview_from.set(None);
                doc.previewing.set(true);
            } }
            Big { icon: "play-here", label: "From Current Slide", title: "Play from the slide you're on", onclick: move |_| {
                ui.preview_from.set(Some(doc.slide.peek().clone()));
                doc.previewing.set(true);
            } }
        }
    }
}
