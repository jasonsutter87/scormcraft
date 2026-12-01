//! The status bar: slide position and problems on the left;
//! view toggles and zoom on the right.

use dioxus::prelude::*;

use super::icons::Icon;
use super::ui::{Ui, Zoom};
use super::{Doc, SaveState};

#[component]
pub fn StatusBar(on_issues: EventHandler<()>) -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let course = doc.course.read().clone();
    let current = doc.slide.read().clone();
    let total = course.slides().count();
    let position = course.slides().position(|s| s.id() == &current).map(|i| i + 1).unwrap_or(1);
    let issues = doc.issues().len();
    let zoom = ((ui.painted_zoom)() * 100.0).round() as u32;
    let fit = (ui.zoom)() == Zoom::Fit;
    let phone = (ui.phone_view)();

    rsx! {
        footer { class: "statusbar",
            span { "Slide {position} of {total}" }
            if issues > 0 {
                button { r#type: "button", class: "statusbar-issues", onclick: move |_| on_issues.call(()),
                    "⚠ {issues} problem(s) to fix before saving"
                }
            }
            if let Some(e) = doc.last_error.read().clone() {
                span { class: "statusbar-error", title: "{e}", "Couldn't apply that change" }
            }
            span { class: "studio-spacer" }
            button { r#type: "button", class: if (ui.notes)() { "statusbar-toggle on" } else { "statusbar-toggle" }, "aria-pressed": if (ui.notes)() { "true" } else { "false" }, onclick: move |_| ui.notes.toggle(),
                Icon { name: "notes" } span { "Notes" }
            }
            button { r#type: "button", class: if (ui.story)() { "statusbar-toggle on" } else { "statusbar-toggle" }, "aria-pressed": if (ui.story)() { "true" } else { "false" }, title: "Story View", onclick: move |_| ui.story.toggle(),
                Icon { name: "story" } span { "Story" }
            }
            button { r#type: "button", class: if (ui.layers_pane)() { "statusbar-toggle on" } else { "statusbar-toggle" }, "aria-pressed": if (ui.layers_pane)() { "true" } else { "false" }, onclick: move |_| ui.layers_pane.toggle(),
                Icon { name: "layers" } span { "Layers" }
            }
            button { r#type: "button", class: if (ui.timeline)() { "statusbar-toggle on" } else { "statusbar-toggle" }, "aria-pressed": if (ui.timeline)() { "true" } else { "false" }, onclick: move |_| ui.timeline.toggle(),
                Icon { name: "timeline" } span { "Timeline" }
            }
            button { r#type: "button", class: if (ui.format_pane)() { "statusbar-toggle on" } else { "statusbar-toggle" }, "aria-pressed": if (ui.format_pane)() { "true" } else { "false" }, onclick: move |_| ui.format_pane.toggle(),
                Icon { name: "format-pane" } span { "Format" }
            }
            // The Classic layout also has icons beside the view tabs.
            span { class: "statusbar-device", role: "group", "aria-label": "Show the slide on",
                button { r#type: "button", class: if phone { "statusbar-toggle" } else { "statusbar-toggle on" }, "aria-pressed": if phone { "false" } else { "true" }, title: "Desktop", onclick: move |_| ui.phone_view.set(false),
                    Icon { name: "desktop" } span { "Desktop" }
                }
                button { r#type: "button", class: if phone { "statusbar-toggle on" } else { "statusbar-toggle" }, "aria-pressed": if phone { "true" } else { "false" }, title: "Phone, held upright", onclick: move |_| ui.phone_view.set(true),
                    Icon { name: "phone" } span { "Phone" }
                }
            }
            span { class: "statusbar-zoom",
                button { r#type: "button", "aria-label": "Zoom out", onclick: move |_| ui.step_zoom(false), "−" }
                input {
                    r#type: "range",
                    min: "25",
                    max: "200",
                    value: "{zoom}",
                    "aria-label": "Zoom",
                    oninput: move |e| if let Ok(z) = e.value().parse::<u32>() { ui.zoom.set(Zoom::Percent(z)) },
                }
                button { r#type: "button", "aria-label": "Zoom in", onclick: move |_| ui.step_zoom(true), "+" }
                span { class: "statusbar-percent", "{zoom}%" }
                button { r#type: "button", class: if fit { "statusbar-toggle on" } else { "statusbar-toggle" }, title: "Fit slide to window", "aria-label": "Fit slide to window", "aria-pressed": if fit { "true" } else { "false" },
                    onclick: move |_| ui.zoom.set(Zoom::Fit), Icon { name: "fit" } }
            }
        }
    }
}

/// Where saving stands, for the top bar; a conflict offers to reload the
/// newer revision, and problems that block saving link to the problem list.
#[component]
pub(super) fn SaveText() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let save = doc.save.read().clone();
    match save {
        SaveState::Saved => rsx! { span { class: "statusbar-save", "Saved" } },
        SaveState::Unsaved => rsx! { span { class: "statusbar-save", "Unsaved changes" } },
        SaveState::Saving => rsx! { span { class: "statusbar-save", "Saving…" } },
        SaveState::Blocked => {
            let n = doc.issues().len();
            rsx! {
                button { r#type: "button", class: "statusbar-save bad", title: "Show the problems", onclick: move |_| ui.backstage.set(true),
                    "Can't save: {n} problem(s)"
                }
            }
        }
        SaveState::Failed(e) => rsx! { span { class: "statusbar-save bad", title: "{e}", "Save failed" } },
        SaveState::Conflict { current } => rsx! {
            span { class: "statusbar-save bad", "Someone else saved revision {current}." }
            button { r#type: "button", class: "statusbar-issues", onclick: move |_| {
                crate::page::reload();
            }, "Reload" }
        },
    }
}

#[cfg(test)]
mod tests {
    /// The labelled Desktop | Phone toggle is in the status bar in every
    /// layout, Classic included (its icons in the view tabs are extra).
    #[test]
    fn the_device_toggle_is_not_hidden_in_the_classic_layout() {
        let source = include_str!("statusbar.rs");
        let code = source.split("#[cfg(test)]").next().unwrap();
        assert!(!code.contains(&["Layout", "Ribbon"].join("::")), "the status bar must not branch on the ribbon layout");
        assert!(code.contains("\"Show the slide on\"") && code.contains("span { \"Desktop\" }") && code.contains("span { \"Phone\" }"));
    }
}
