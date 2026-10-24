//! The File backstage: course info and settings, save, and close, in the
//! full-window view Office opens from its File tab.

use dioxus::prelude::*;

use super::a11y;
use super::icons::Icon;
use super::inspector::CourseSettings;
use super::ui::Ui;
use super::{Doc, SaveState};
use crate::Route;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Info,
    Settings,
}

#[component]
pub fn Backstage() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let nav = navigator();
    let mut page = use_signal(|| Page::Info);
    let mut close = move || ui.backstage.set(false);
    let dom_id = use_hook(|| a11y::next_id("backstage"));
    a11y::use_return_focus();

    rsx! {
        div { id: "{dom_id}", class: "backstage", role: "dialog", "aria-modal": "true", "aria-label": "File", tabindex: "-1",
            onmounted: {
                let dom_id = dom_id.clone();
                move |e| {
                    a11y::trap_focus(&dom_id);
                    spawn(async move { let _ = e.set_focus(true).await; });
                }
            },
            onkeydown: move |e| if e.key() == Key::Escape { ui.backstage.set(false) },
            nav { class: "backstage-menu",
                button { r#type: "button", class: "backstage-back", "aria-label": "Back to the course", onclick: move |_| close(), "←" }
                button { r#type: "button", class: if page() == Page::Info { "active" } else { "" }, "aria-current": if page() == Page::Info { "page" } else { "false" }, onclick: move |_| page.set(Page::Info), "Info" }
                button { r#type: "button", class: if page() == Page::Settings { "active" } else { "" }, "aria-current": if page() == Page::Settings { "page" } else { "false" }, onclick: move |_| page.set(Page::Settings), "Settings" }
                button { r#type: "button", onclick: move |_| { spawn(doc.save_now()); }, "Save" }
                hr {}
                button { r#type: "button", onclick: move |_| { nav.push(Route::Library {}); }, "Close" }
            }
            div { class: "backstage-page",
                match page() {
                    Page::Info => rsx! { InfoPage {} },
                    Page::Settings => rsx! {
                        h1 { "Settings" }
                        div { class: "backstage-card", CourseSettings {} }
                    },
                }
            }
        }
    }
}

#[component]
fn InfoPage() -> Element {
    let doc = use_context::<Doc>();
    let course = doc.course.read().clone();
    let locale = course.metadata.language.to_string();
    let title = course.metadata.title.resolve(&locale, "en").unwrap_or("Untitled").to_owned();
    let slides = course.slides().count();
    let issues = doc.issues();
    let revision = *doc.revision.read();
    let state = match doc.save.read().clone() {
        SaveState::Saved => "All changes saved".to_owned(),
        SaveState::Unsaved => "Unsaved changes".to_owned(),
        SaveState::Saving => "Saving…".to_owned(),
        SaveState::Blocked => "Not saved: fix the problems below first".to_owned(),
        SaveState::Failed(e) => format!("Save failed: {e}"),
        SaveState::Conflict { current } => format!("Someone else saved revision {current}; reload to continue"),
    };
    rsx! {
        h1 { "Info" }
        div { class: "backstage-card",
            div { class: "backstage-title", Icon { name: "info", size: 32 } h2 { "{title}" } }
            dl { class: "backstage-props",
                dt { "Slides" } dd { "{slides}" }
                dt { "Scenes" } dd { "{course.scenes.len()}" }
                dt { "Revision" } dd { "{revision}" }
                dt { "Status" } dd { "{state}" }
                dt { "Language" } dd { "{locale}" }
            }
        }
        div { class: "backstage-card",
            h2 { "Check for problems" }
            if issues.is_empty() {
                p { "No problems found. This course can be saved and played." }
            } else {
                p { "{issues.len()} problem(s) must be fixed before this course can be saved:" }
                ul { class: "backstage-issues",
                    for (i, issue) in issues.iter().enumerate().take(50) {
                        li { key: "{i}", code { "{issue.path}" } " {issue.message}" }
                    }
                }
            }
        }
    }
}
