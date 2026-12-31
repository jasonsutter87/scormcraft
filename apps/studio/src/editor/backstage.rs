//! The File backstage: course info, settings, export (for an LMS or the web), save, and
//! close, in the full-window view Office opens from its File tab.

use dioxus::prelude::*;

use super::a11y;
use super::icons::Icon;
use super::inspector::CourseSettings;
use super::player_page::PlayerPage;
use super::ui::Ui;
use super::{Doc, SaveState};
use crate::i18n::{mark, tr};
use crate::trf;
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
        div { id: "{dom_id}", class: "backstage", role: "dialog", "aria-modal": "true", "aria-label": tr("File"), tabindex: "-1",
            onmounted: {
                let dom_id = dom_id.clone();
                move |e| {
                    a11y::trap_focus(&dom_id);
                    spawn(async move { let _ = e.set_focus(true).await; });
                }
            },
            onkeydown: move |e| if e.key() == Key::Escape { ui.backstage.set(false) },
            nav { class: "backstage-menu",
                button { r#type: "button", class: "backstage-back", "aria-label": tr("Back to the course"), onclick: move |_| close(), "←" }
                button { r#type: "button", class: if page() == Page::Info { "active" } else { "" }, "aria-current": if page() == Page::Info { "page" } else { "false" }, onclick: move |_| page.set(Page::Info), {tr("Info")} }
                if office {
                    // Starting or finding another course happens in the library.
                    button { r#type: "button", onclick: move |_| { nav.push(Route::Library {}); }, {tr("New")} }
                    button { r#type: "button", onclick: move |_| { nav.push(Route::Library {}); }, {tr("Open")} }
                    button { r#type: "button", onclick: move |_| { nav.push(Route::Library {}); }, {tr("Import")} }
                    button { r#type: "button", class: if page() == Page::Recent { "active" } else { "" }, "aria-current": if page() == Page::Recent { "page" } else { "false" }, onclick: move |_| page.set(Page::Recent), {tr("Recent")} }
                    hr {}
                }
                button { r#type: "button", class: if page() == Page::Settings { "active" } else { "" }, "aria-current": if page() == Page::Settings { "page" } else { "false" }, onclick: move |_| page.set(Page::Settings), {tr("Settings")} }
                button { r#type: "button", class: if page() == Page::Player { "active" } else { "" }, "aria-current": if page() == Page::Player { "page" } else { "false" }, onclick: move |_| page.set(Page::Player), {tr("Player")} }
                button { r#type: "button", class: if page() == Page::History { "active" } else { "" }, "aria-current": if page() == Page::History { "page" } else { "false" }, onclick: move |_| page.set(Page::History), {tr("History")} }
                button { r#type: "button", class: if page() == Page::Export { "active" } else { "" }, "aria-current": if page() == Page::Export { "page" } else { "false" }, onclick: move |_| page.set(Page::Export), if office { {tr("Export / Publish")} } else { {tr("Export")} } }
                button { r#type: "button", onclick: move |_| { spawn(doc.save_now()); }, {tr("Save")} }
                hr {}
                button { r#type: "button", onclick: move |_| { nav.push(Route::Library {}); }, {tr("Close")} }
            }
            div { class: "backstage-page",
                match page() {
                    Page::Info => rsx! { InfoPage {} },
                    Page::Settings => rsx! {
                        h1 { {tr("Settings")} }
                        div { class: "backstage-card", CourseSettings {} }
                        div { class: "backstage-card", super::accessibility::AccessibilitySettings {} }
                        div { class: "backstage-card",
                            h2 { {tr("Language")} }
                            p { class: "studio-muted", {tr("The language SCORMCraft's menus and panels are shown in. Your courses keep their own language.")} }
                            crate::i18n::LanguagePicker {}
                        }
                        div { class: "backstage-card",
                            h2 { {tr("Interface")} }
                            p { class: "studio-muted", {tr("Simple shows what you need to edit text, check questions, preview and publish. Advanced shows every tool. Nothing is removed: switch any time.")} }
                            super::interface::InterfacePicker {}
                        }
                        div { class: "backstage-card",
                            h2 { {tr("Appearance")} }
                            p { class: "studio-muted", {tr("Skins change how SCORMCraft looks: colours, corners, font and where the toolbar lives.")} }
                            button { r#type: "button", class: "studio-button ghost", onclick: move |_| crate::skin::store::open_appearance(), {tr("Appearance\u{2026}")} }
                        }
                        if cfg!(feature = "desktop") {
                            div { class: "backstage-card", crate::VoiceSettings {} }
                            div { class: "backstage-card", crate::ListenerSettings {} }
                            div { class: "backstage-card",
                                h2 { {tr("AI assistants")} }
                                p { class: "studio-muted", {tr("Let an assistant such as Claude build and change your courses in this app.")} }
                                button { r#type: "button", class: "studio-button ghost", onclick: move |_| crate::open_assistants(), {tr("AI assistants\u{2026}")} }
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
        h1 { {tr("Recent")} }
        div { class: "backstage-card",
            match &*list.read_unchecked() {
                None => rsx! { p { {tr("Loading…")} } },
                Some(Err(e)) => rsx! { p { class: "backstage-result bad", role: "alert", {trf!("Couldn't list your courses: {error}", error = e.describe())} } },
                Some(Ok(courses)) => {
                    let mut courses = courses.clone();
                    courses.sort_by_key(|c| std::cmp::Reverse(c.updated_at));
                    rsx! {
                        ul { class: "backstage-recent",
                            for c in courses.into_iter().take(10) {
                                li { key: "{c.id}",
                                    Link { to: Route::Editor { id: c.id.to_string() }, "{c.title}" }
                                    span { class: "studio-muted", " · " {trf!("{count} slides", count = c.slide_count)} }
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
    let title = course.metadata.title.resolve(&locale, "en").unwrap_or(tr("Untitled")).to_owned();
    let slides = course.slides().count();
    let issues = doc.issues();
    let revision = *doc.revision.read();
    let state = match doc.save.read().clone() {
        SaveState::Saved => tr("All changes saved").to_owned(),
        SaveState::Unsaved => tr("Unsaved changes").to_owned(),
        SaveState::Saving => tr("Saving…").to_owned(),
        SaveState::Blocked => tr("Not saved: fix the problems below first").to_owned(),
        SaveState::Failed(e) => trf!("Save failed: {error}", error = e),
        SaveState::Conflict { current } => trf!("Someone else saved revision {revision}; reload to continue", revision = current),
    };
    rsx! {
        h1 { {tr("Info")} }
        div { class: "backstage-card",
            div { class: "backstage-title", Icon { name: "info", size: 32 } h2 { "{title}" } }
            dl { class: "backstage-props",
                dt { {tr("Slides")} } dd { "{slides}" }
                dt { {tr("Scenes")} } dd { "{course.scenes.len()}" }
                dt { {tr("Revision")} } dd { "{revision}" }
                dt { {tr("Status")} } dd { "{state}" }
                dt { {tr("Language")} } dd { "{locale}" }
            }
        }
        super::accessibility::AccessibilityCard {}
        super::accessibility::TriggerLoopCard {}
        div { class: "backstage-card",
            h2 { {tr("Check for problems")} }
            if issues.is_empty() {
                p { {tr("No problems found. This course can be saved and played.")} }
            } else {
                p { {trf!("{count} problem(s) must be fixed before this course can be saved:", count = issues.len())} }
                ul { class: "backstage-issues",
                    for (i, issue) in issues.iter().enumerate().take(50) {
                        li { key: "{i}", code { "{issue.path}" } " {issue.message}" }
                    }
                }
            }
        }
    }
}

/// Packages to export: SCORM, xAPI, cmi5 or a cartridge for an LMS, a website,
/// or a project for another tool. The API's `format`, and what to call it.
const FORMATS: [(&str, &str, &str); 9] = [
    ("scorm12", "SCORM 1.2", mark("The most widely supported. Choose this if you are not sure.")),
    ("scorm2004", mark("SCORM 2004 (4th edition)"), mark("For an LMS that asks for SCORM 2004.")),
    ("xapi", "xAPI (Tin Can)", mark("For an LMS or Learning Record Store that uses xAPI. Records each slide the learner reaches, completion, and pass or fail with the score.")),
    ("cmi5", "cmi5", mark("For an LMS that asks for cmi5. Records the same as xAPI, by stricter rules: the LMS sets the score to pass, and a course is completed and passed once per enrolment.")),
    ("imscc", "Common Cartridge", mark("For bringing the course into Canvas, Moodle, Blackboard and others as pages and quizzes of their own. Animations, triggers, branching and questions built on the slide itself are left out, and every question of a pool is asked. It holds one language: the course's own, unless you pick another.")),
    ("web", mark("Website (HTML)"), mark("Unzip onto any web host to share the course with a link. No LMS, so nothing is tracked.")),
    ("embed", mark("For your own app (embed)"), mark("The course with everything to open it in a dialog inside your own web app, and a page to try it. No LMS: your app keeps the learner's place and gets the result. For developers.")),
    ("pptx", mark("PowerPoint or Adobe Captivate (.pptx)"), mark("A deck to go on with in PowerPoint: text, pictures, shapes, sound, video, notes, links and animations. Layers become hidden slides and questions become plain text. Variables and most triggers are left out. Adobe Captivate imports it too, with text and shapes you can edit.")),
    ("story", mark("Articulate Storyline (.story, experimental)"), mark("A project to go on with in Storyline: scenes, slides, layers, states, variables and most triggers. Questions become plain text, and videos have to be put in again. Articulate doesn't publish this format, so keep your course here too.")),
];

/// The formats that can be made here. The ones for other tools need a server
/// or the app: what draws their pictures would make the page much larger.
fn formats() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    FORMATS.into_iter().filter(|(f, ..)| !cfg!(feature = "try") || !is_project(f))
}

/// Whether a format is a project for another tool, not a package.
fn is_project(format: &str) -> bool {
    matches!(format, "pptx" | "story")
}

#[component]
fn ExportPage() -> Element {
    let doc = use_context::<Doc>();
    let mut format = use_signal(|| FORMATS[0].0);
    let mut busy = use_signal(|| false);
    let mut message = use_signal(|| None::<(bool, String)>);
    // What a project for another tool couldn't hold.
    let mut notes = use_signal(Vec::<String>::new);
    // One package per language: empty is the whole course, every language.
    let mut language = use_signal(String::new);

    let export = move |_| {
        if busy() {
            return;
        }
        busy.set(true);
        message.set(None);
        notes.set(Vec::new());
        spawn(async move {
            let (ok, text, left_out) = run_export(doc, format(), Some(language()).filter(|l| !l.is_empty()).as_deref()).await;
            message.set(Some((ok, text)));
            notes.set(left_out);
            busy.set(false);
        });
    };

    rsx! {
        h1 { {tr("Export")} }
        div { class: "backstage-card",
            h2 { {tr("Package")} }
            p { {tr("Make a package your LMS can play and track, or a website to put on any web host. Each holds this course, so SCORMCraft can import it again; only a Common Cartridge doesn't. Or take the course to another tool.")} }
            fieldset { class: "backstage-formats",
                legend { {tr("Format")} }
                for (value, label, hint) in formats() {
                    label { key: "{value}",
                        input { r#type: "radio", name: "export-format", value, checked: format() == value, onchange: move |_| format.set(value) }
                        span { strong { {tr(label)} } small { {tr(hint)} } }
                    }
                }
            }
            if doc.course.read().metadata.supported_locales.len() > 1 {
                label { class: "studio-field",
                    span { {tr("Language")} }
                    select { "aria-label": tr("Language of the package"), onchange: move |e| language.set(e.value()),
                        option { value: "", {tr("All languages in one package")} }
                        for l in doc.course.read().metadata.supported_locales.iter().map(|l| l.to_string()) {
                            option { key: "{l}", value: "{l}", lang: "{l}", {scormcraft_translate::language_name(&l).map_or_else(|| l.clone(), |n| format!("{n} ({l})"))} }
                        }
                    }
                }
            }
            p { class: "backstage-note", {tr("Unsaved changes are saved first, so the package is always the course as shown here.")} }
            button { r#type: "button", class: "studio-button", disabled: busy(), "aria-busy": busy(), onclick: export,
                if busy() { {tr("Preparing…")} } else { {tr("Download package")} }
            }
            if let Some((ok, text)) = message() {
                p { class: if ok { "backstage-result" } else { "backstage-result bad" }, role: "status", "{text}" }
            }
            if !notes.read().is_empty() {
                details { class: "import-notes", open: true,
                    summary { {trf!("What changed on the way out ({count})", count = notes.read().len())} }
                    ul {
                        for (i, n) in notes.read().iter().enumerate() {
                            li { key: "{i}", "{n}" }
                        }
                    }
                }
            }
        }
        {link_card()}
        super::translate::TranslationCard {}
        super::translate::SideBySide {}
        // A video, and a handout for reviewers (PDF or Word); they need this computer's browser to draw the slides.
        {desktop_cards()}
    }
}

#[cfg(not(any(feature = "desktop", feature = "try")))]
fn link_card() -> Element {
    rsx! { super::publish::PublishCard {} }
}

/// Sharing by link needs a server that others can reach.
#[cfg(any(feature = "desktop", feature = "try"))]
fn link_card() -> Element {
    rsx! {}
}

#[cfg(feature = "desktop")]
fn desktop_cards() -> Element {
    rsx! {
        super::video::VideoCard {}
        super::review_document::ReviewDocumentCard {}
    }
}

#[cfg(not(feature = "desktop"))]
fn desktop_cards() -> Element {
    rsx! {}
}

/// Save the course if it needs it, so what is shared or packaged is the
/// course as shown. `what` names the thing made, for the message when it
/// can't be.
pub(super) async fn save_first(doc: Doc, what: &str) -> Result<(), String> {
    let state = doc.save.peek().clone();
    match state {
        SaveState::Saving => return Err(tr("The course is still saving. Try again in a moment.").into()),
        SaveState::Conflict { current } => {
            return Err(trf!("Not exported: someone else saved revision {revision}. Reload to continue.", revision = current));
        }
        SaveState::Saved => {}
        SaveState::Unsaved | SaveState::Blocked | SaveState::Failed(_) => {
            doc.save_now().await;
            if !matches!(*doc.save.peek(), SaveState::Saved) {
                return Err(trf!("Not exported: the course could not be saved, and {what} is made from the saved course. Fix what the Info page lists, then try again.", what = what));
            }
        }
    }
    Ok(())
}

/// Save if needed, fetch the package and hand it to the browser. The
/// message says what happened, and whether that went well; the list is what
/// a project for another tool couldn't hold.
async fn run_export(doc: Doc, format: &str, language: Option<&str>) -> (bool, String, Vec<String>) {
    if let Err(e) = save_first(doc, tr("the package")).await {
        return (false, e, Vec::new());
    }
    let (tenant, id) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
    match api::export_course(&tenant, &id, format, language).await {
        Ok((name, bytes, notes)) => {
            let mime = if format == "pptx" { "application/vnd.openxmlformats-officedocument.presentationml.presentation" } else { "application/zip" };
            match (crate::page::save_file(&name, mime, bytes).await, cfg!(feature = "desktop")) {
                (true, true) => (true, trf!("Saved {name}.", name = name), notes),
                (true, false) => (true, trf!("Downloaded {name}.", name = name), notes),
                (false, true) => (false, tr("Not saved.").into(), Vec::new()),
                (false, false) => (false, tr("The browser would not start the download.").into(), Vec::new()),
            }
        }
        Err(e) => (false, trf!("Not exported: {error}", error = e.describe()), Vec::new()),
    }
}

