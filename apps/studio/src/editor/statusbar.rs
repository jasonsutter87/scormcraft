//! The status bar: slide position and problems on the left;
//! view toggles and zoom on the right.

use dioxus::prelude::*;

use super::icons::Icon;
use super::ui::{Ui, Zoom};
use super::{Doc, SaveState};
use crate::i18n::tr;
use crate::trf;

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
    let simple = super::interface::simple();

    rsx! {
        footer { class: "statusbar",
            span { {trf!("Slide {position} of {total}", position = position, total = total)} }
            if issues > 0 {
                button { r#type: "button", class: "statusbar-issues", onclick: move |_| on_issues.call(()),
                    {trf!("⚠ {issues} problem(s) to fix before saving", issues = issues)}
                }
            }
            if let Some(name) = doc.live.and_then(|l| l.in_the_way()) {
                span { class: "statusbar-error", role: "alert", {trf!("{name} is working on that", name = name)} }
            }
            if let Some(e) = doc.last_error.read().clone() {
                span { class: "statusbar-error", title: "{e}", {tr("Couldn't apply that change")} }
            }
            span { class: "studio-spacer" }
            super::translate::LanguageSwitch {}
            super::interface::InterfaceSwitch {}
            button { r#type: "button", class: if (ui.slides_pane)() { "statusbar-toggle on" } else { "statusbar-toggle" }, "aria-pressed": if (ui.slides_pane)() { "true" } else { "false" }, onclick: move |_| ui.toggle(super::dock::PanelId::Slides),
                Icon { name: "slide" } span { {tr("Slides")} }
            }
            button { r#type: "button", class: if (ui.notes)() { "statusbar-toggle on" } else { "statusbar-toggle" }, "aria-pressed": if (ui.notes)() { "true" } else { "false" }, onclick: move |_| ui.toggle(crate::editor::dock::PanelId::Notes),
                Icon { name: "notes" } span { {tr("Notes")} }
            }
            if !simple {
                button { r#type: "button", class: if (ui.story)() { "statusbar-toggle on" } else { "statusbar-toggle" }, "aria-pressed": if (ui.story)() { "true" } else { "false" }, title: tr("Story View"), onclick: move |_| ui.story.toggle(),
                    Icon { name: "story" } span { {tr("Story")} }
                }
                button { r#type: "button", class: if (ui.layers_pane)() { "statusbar-toggle on" } else { "statusbar-toggle" }, "aria-pressed": if (ui.layers_pane)() { "true" } else { "false" }, onclick: move |_| ui.toggle(crate::editor::dock::PanelId::Layers),
                    Icon { name: "layers" } span { {tr("Layers")} }
                }
                button { r#type: "button", class: if (ui.timeline)() { "statusbar-toggle on" } else { "statusbar-toggle" }, "aria-pressed": if (ui.timeline)() { "true" } else { "false" }, onclick: move |_| ui.toggle(crate::editor::dock::PanelId::Timeline),
                    Icon { name: "timeline" } span { {tr("Timeline")} }
                }
            }
            button { r#type: "button", class: if (ui.format_pane)() { "statusbar-toggle on" } else { "statusbar-toggle" }, "aria-pressed": if (ui.format_pane)() { "true" } else { "false" }, onclick: move |_| ui.toggle(crate::editor::dock::PanelId::Format),
                Icon { name: "format-pane" } span { {tr("Format")} }
            }
            // The Classic layout also has icons beside the view tabs.
            span { class: "statusbar-device", role: "group", "aria-label": tr("Show the slide on"),
                button { r#type: "button", class: if phone { "statusbar-toggle" } else { "statusbar-toggle on" }, "aria-pressed": if phone { "false" } else { "true" }, title: tr("Desktop"), onclick: move |_| ui.phone_view.set(false),
                    Icon { name: "desktop" } span { {tr("Desktop")} }
                }
                button { r#type: "button", class: if phone { "statusbar-toggle on" } else { "statusbar-toggle" }, "aria-pressed": if phone { "true" } else { "false" }, title: tr("Phone, held upright"), onclick: move |_| ui.phone_view.set(true),
                    Icon { name: "phone" } span { {tr("Phone")} }
                }
            }
            span { class: "statusbar-zoom",
                button { r#type: "button", "aria-label": tr("Zoom out"), onclick: move |_| ui.step_zoom(false), "−" }
                input {
                    r#type: "range",
                    min: "25",
                    max: "200",
                    value: "{zoom}",
                    "aria-label": tr("Zoom"),
                    oninput: move |e| if let Ok(z) = e.value().parse::<u32>() { ui.zoom.set(Zoom::Percent(z)) },
                }
                button { r#type: "button", "aria-label": tr("Zoom in"), onclick: move |_| ui.step_zoom(true), "+" }
                span { class: "statusbar-percent", "{zoom}%" }
                button { r#type: "button", class: if fit { "statusbar-toggle on" } else { "statusbar-toggle" }, title: tr("Fit slide to window"), "aria-label": tr("Fit slide to window"), "aria-pressed": if fit { "true" } else { "false" },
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
        SaveState::Saved => rsx! { span { class: "statusbar-save", {tr("Saved")} } },
        SaveState::Unsaved => rsx! { span { class: "statusbar-save", {tr("Unsaved changes")} } },
        SaveState::Saving => rsx! { span { class: "statusbar-save", {tr("Saving…")} } },
        SaveState::Blocked => {
            let n = doc.issues().len();
            rsx! {
                button { r#type: "button", class: "statusbar-save bad", title: tr("Show the problems"), onclick: move |_| ui.backstage.set(true),
                    {trf!("Can't save: {n} problem(s)", n = n)}
                }
            }
        }
        SaveState::Failed(e) => rsx! { span { class: "statusbar-save bad", title: "{e}", {tr("Save failed")} } },
        SaveState::Conflict { current } => rsx! {
            span { class: "statusbar-save bad", {trf!("Someone else saved revision {current}.", current = current)} }
            button { r#type: "button", class: "statusbar-issues", onclick: move |_| {
                crate::page::reload();
            }, {tr("Reload")} }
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
        assert!(code.contains("tr(\"Show the slide on\")") && code.contains("tr(\"Desktop\")") && code.contains("tr(\"Phone\")"));
    }
}
