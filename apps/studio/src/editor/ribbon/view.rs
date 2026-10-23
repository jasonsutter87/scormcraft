//! View: which panes are shown, and zoom.

use dioxus::prelude::*;

use super::{Big, Group, Small, Stack};
use crate::editor::ui::{Ui, Zoom};

#[component]
pub fn ViewTab() -> Element {
    let mut ui = use_context::<Ui>();
    let (notes, timeline, pane) = ((ui.notes)(), (ui.timeline)(), (ui.format_pane)());
    let zoom = (ui.zoom)();
    rsx! {
        Group { label: "Show",
            Big { icon: "notes", label: "Notes", active: notes, onclick: move |_| ui.notes.toggle() }
            Big { icon: "timeline", label: "Timeline", active: timeline, onclick: move |_| ui.timeline.toggle() }
            Big { icon: "format-pane", label: "Format Pane", active: pane, onclick: move |_| ui.format_pane.toggle() }
        }
        Group { label: "Zoom",
            Big { icon: "fit", label: "Fit to Window", active: zoom == Zoom::Fit, onclick: move |_| ui.zoom.set(Zoom::Fit) }
            Big { icon: "zoom", label: "100%", active: zoom == Zoom::Percent(100), onclick: move |_| ui.zoom.set(Zoom::Percent(100)) }
            Stack {
                Small { icon: "zoom", label: "Zoom In", onclick: move |_| ui.step_zoom(true) }
                Small { icon: "zoom", label: "Zoom Out", onclick: move |_| ui.step_zoom(false) }
            }
        }
    }
}
