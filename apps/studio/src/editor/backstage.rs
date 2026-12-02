//! The File backstage: course info, settings, export (for an LMS or the web), save, and
//! close, in the full-window view Office opens from its File tab.

use dioxus::prelude::*;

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
    Recent,
}

impl Page {
    fn from_key(k: &str) -> Page {
        match k {
            "export" => Page::Export,
            "settings" => Page::Settings,
            _ => Page::Info,
        }
    }
}

#[component]
pub fn Backstage() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let nav = navigator();
    let mut page = use_signal(|| Page::from_key(*ui.backstage_page.peek()));
    let office = super::ribbon::is_office();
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
                if office {
                    // Starting or finding another course happens in the library.
                    button { r#type: "button", onclick: move |_| { nav.push(Route::Library {}); }, "New" }
                    button { r#type: "button", onclick: move |_| { nav.push(Route::Library {}); }, "Open" }
                    button { r#type: "button", onclick: move |_| { nav.push(Route::Library {}); }, "Import" }
                    button { r#type: "button", class: if page() == Page::Recent { "active" } else { "" }, "aria-current": if page() == Page::Recent { "page" } else { "false" }, onclick: move |_| page.set(Page::Recent), "Recent" }
                    hr {}
                }
                button { r#type: "button", class: if page() == Page::Settings { "active" } else { "" }, "aria-current": if page() == Page::Settings { "page" } else { "false" }, onclick: move |_| page.set(Page::Settings), "Settings" }
                button { r#type: "button", class: if page() == Page::Player { "active" } else { "" }, "aria-current": if page() == Page::Player { "page" } else { "false" }, onclick: move |_| page.set(Page::Player), "Player" }
                button { r#type: "button", class: if page() == Page::History { "active" } else { "" }, "aria-current": if page() == Page::History { "page" } else { "false" }, onclick: move |_| page.set(Page::History), "History" }
                button { r#type: "button", class: if page() == Page::Export { "active" } else { "" }, "aria-current": if page() == Page::Export { "page" } else { "false" }, onclick: move |_| page.set(Page::Export), if office { "Export / Publish" } else { "Export" } }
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
                        div { class: "backstage-card",
                            h2 { "Appearance" }
                            p { class: "studio-muted", "Skins change how SCORMCraft looks: colours, corners, font and where the toolbar lives." }
                            button { r#type: "button", class: "studio-button ghost", onclick: move |_| crate::skin::store::open_appearance(), "Appearance\u{2026}" }
                        }
                        if cfg!(feature = "desktop") {
                            div { class: "backstage-card",
                                h2 { "AI assistants" }
                                p { class: "studio-muted", "Let an assistant such as Claude build and change your courses in this app." }
                                button { r#type: "button", class: "studio-button ghost", onclick: move |_| crate::open_assistants(), "AI assistants\u{2026}" }
                            }
                        }
                    },
                    Page::Player => rsx! { PlayerPage {} },
                    Page::History => rsx! { super::history::HistoryPage {} },
                    Page::Export => rsx! { ExportPage {} },
                    Page::Recent => rsx! { RecentPage {} },
                }
            }
        }
    }
}

/// The courses opened most recently, newest first.
#[component]
fn RecentPage() -> Element {
    let doc = use_context::<Doc>();
    let tenant = doc.tenant.peek().clone();
    let list = use_resource(move || {
        let tenant = tenant.clone();
        async move { api::list_courses(&tenant).await }
    });
    rsx! {
        h1 { "Recent" }
        div { class: "backstage-card",
            match &*list.read_unchecked() {
                None => rsx! { p { "Loading…" } },
                Some(Err(e)) => rsx! { p { class: "backstage-result bad", role: "alert", "Couldn't list your courses: {e.describe()}" } },
                Some(Ok(courses)) => {
                    let mut courses = courses.clone();
                    courses.sort_by_key(|c| std::cmp::Reverse(c.updated_at));
                    rsx! {
                        ul { class: "backstage-recent",
                            for c in courses.into_iter().take(10) {
                                li { key: "{c.id}",
                                    Link { to: Route::Editor { id: c.id.to_string() }, "{c.title}" }
                                    span { class: "studio-muted", " · {c.slide_count} slides" }
                                }
                            }
                        }
                    }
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
        super::accessibility::TriggerLoopCard {}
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
            p { "Make a package your LMS can play and track, or a website to put on any web host. Either holds this course, so SCORMCraft can import it again." }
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

/// Save the course if it needs it, so what is shared or packaged is the
/// course as shown. `what` names the thing made, for the message when it
/// can't be.
pub(super) async fn save_first(doc: Doc, what: &str) -> Result<(), String> {
    let state = doc.save.peek().clone();
    match state {
        SaveState::Saving => return Err("The course is still saving. Try again in a moment.".into()),
        SaveState::Conflict { current } => {
            return Err(format!("Not exported: someone else saved revision {current}. Reload to continue."));
        }
        SaveState::Saved => {}
        SaveState::Unsaved | SaveState::Blocked | SaveState::Failed(_) => {
            doc.save_now().await;
            if !matches!(*doc.save.peek(), SaveState::Saved) {
                return Err(format!("Not exported: the course could not be saved, and {what} is made from the saved course. Fix what the Info page lists, then try again."));
            }
        }
    }
    Ok(())
}

/// Save if needed, fetch the package and hand it to the browser. The
/// message says what happened, and whether that went well.
async fn run_export(doc: Doc, format: &str) -> (bool, String) {
    if let Err(e) = save_first(doc, "the package").await {
        return (false, e);
    }
    let (tenant, id) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
    match api::export_course(&tenant, &id, format).await {
        Ok((name, bytes)) => {
            match (crate::page::save_file(&name, "application/zip", bytes).await, cfg!(feature = "desktop")) {
                (true, true) => (true, format!("Saved {name}.")),
                (true, false) => (true, format!("Downloaded {name}.")),
                (false, true) => (false, "Not saved.".into()),
                (false, false) => (false, "The browser would not start the download.".into()),
            }
        }
        Err(e) => (false, format!("Not exported: {}", e.describe())),
    }
}

