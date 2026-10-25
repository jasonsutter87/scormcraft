//! The File backstage: course info, settings, export (for an LMS or the web), save, and
//! close, in the full-window view Office opens from its File tab.

use dioxus::prelude::*;
use web_sys::wasm_bindgen::JsCast;

use super::a11y;
use super::icons::Icon;
use super::inspector::CourseSettings;
use super::player_page::PlayerPage;
use super::ui::Ui;
use super::{Doc, SaveState};
use crate::{api, Route};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Info,
    Settings,
    Player,
    History,
    Export,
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
                button { r#type: "button", class: if page() == Page::Player { "active" } else { "" }, "aria-current": if page() == Page::Player { "page" } else { "false" }, onclick: move |_| page.set(Page::Player), "Player" }
                button { r#type: "button", class: if page() == Page::History { "active" } else { "" }, "aria-current": if page() == Page::History { "page" } else { "false" }, onclick: move |_| page.set(Page::History), "History" }
                button { r#type: "button", class: if page() == Page::Export { "active" } else { "" }, "aria-current": if page() == Page::Export { "page" } else { "false" }, onclick: move |_| page.set(Page::Export), "Export" }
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
                        div { class: "backstage-card", super::accessibility::AccessibilitySettings {} }
                    },
                    Page::Player => rsx! { PlayerPage {} },
                    Page::History => rsx! { super::history::HistoryPage {} },
                    Page::Export => rsx! { ExportPage {} },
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
        super::accessibility::AccessibilityCard {}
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

/// Packages to export: SCORM or xAPI for an LMS, or a website. The API's
/// `format`, and what to call it.
const FORMATS: [(&str, &str, &str); 4] = [
    ("scorm12", "SCORM 1.2", "The most widely supported. Choose this if you are not sure."),
    ("scorm2004", "SCORM 2004 (4th edition)", "For an LMS that asks for SCORM 2004."),
    ("xapi", "xAPI (Tin Can)", "For an LMS or Learning Record Store that uses xAPI. Records each slide the learner reaches, completion, and pass or fail with the score."),
    ("web", "Website (HTML)", "Unzip onto any web host to share the course with a link. No LMS, so nothing is tracked."),
];

#[component]
fn ExportPage() -> Element {
    let doc = use_context::<Doc>();
    let mut format = use_signal(|| FORMATS[0].0);
    let mut busy = use_signal(|| false);
    let mut message = use_signal(|| None::<(bool, String)>);

    let export = move |_| {
        if busy() {
            return;
        }
        busy.set(true);
        message.set(None);
        spawn(async move {
            message.set(Some(run_export(doc, format()).await));
            busy.set(false);
        });
    };

    rsx! {
        h1 { "Export" }
        div { class: "backstage-card",
            h2 { "Package" }
            p { "Make a package your LMS can play and track, or a website to put on any web host. Either holds this course, so Podium can import it again." }
            fieldset { class: "backstage-formats",
                legend { "Format" }
                for (value, label, hint) in FORMATS {
                    label { key: "{value}",
                        input { r#type: "radio", name: "export-format", value, checked: format() == value, onchange: move |_| format.set(value) }
                        span { strong { "{label}" } small { "{hint}" } }
                    }
                }
            }
            p { class: "backstage-note", "Unsaved changes are saved first, so the package is always the course as shown here." }
            button { r#type: "button", class: "studio-button", disabled: busy(), "aria-busy": busy(), onclick: export,
                if busy() { "Preparing…" } else { "Download package" }
            }
            if let Some((ok, text)) = message() {
                p { class: if ok { "backstage-result" } else { "backstage-result bad" }, role: "status", "{text}" }
            }
        }
    }
}

/// Save if needed, fetch the package and hand it to the browser. The
/// message says what happened, and whether that went well.
async fn run_export(doc: Doc, format: &str) -> (bool, String) {
    let state = doc.save.peek().clone();
    match state {
        SaveState::Saving => return (false, "The course is still saving. Try again in a moment.".into()),
        SaveState::Conflict { current } => {
            return (false, format!("Not exported: someone else saved revision {current}. Reload to continue."));
        }
        SaveState::Saved => {}
        SaveState::Unsaved | SaveState::Blocked | SaveState::Failed(_) => {
            doc.save_now().await;
            if !matches!(*doc.save.peek(), SaveState::Saved) {
                return (false, "Not exported: the course could not be saved, and the package is made from the saved course. Fix what the Info page lists, then try again.".into());
            }
        }
    }
    let (tenant, id) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
    match api::export_course(&tenant, &id, format).await {
        Ok((name, bytes)) => {
            if save_bytes(&name, "application/zip", &bytes) {
                (true, format!("Downloaded {name}."))
            } else {
                (false, "The browser would not start the download.".into())
            }
        }
        Err(e) => (false, format!("Not exported: {}", e.describe())),
    }
}

/// Offer `bytes` to the user as a file called `name`.
fn save_bytes(name: &str, mime: &str, bytes: &[u8]) -> bool {
    let parts = web_sys::js_sys::Array::of1(&web_sys::js_sys::Uint8Array::from(bytes));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(mime);
    let Ok(blob) = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts) else { return false };
    let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else { return false };
    let link = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.create_element("a").ok())
        .and_then(|a| a.dyn_into::<web_sys::HtmlAnchorElement>().ok());
    let started = link.is_some_and(|a| {
        a.set_href(&url);
        a.set_download(name);
        a.click();
        true
    });
    let _ = web_sys::Url::revoke_object_url(&url);
    started
}
