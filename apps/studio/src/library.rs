//! The course library: list, create, import (PowerPoint, SCORM, Storyline or
//! SCORMCraft files) and delete courses.

use dioxus::prelude::*;
use scormcraft_core::schema::Course;
use scormcraft_core::Id;

use crate::editor::{Dialog, Icon, MenuItem, PopoverMenu};
use crate::import_review::{needs_review, ImportReview};
use crate::i18n::tr;
use crate::trf;
use crate::{api, Route, Session};

/// A new course with one scene and one empty slide.
pub fn blank_course(title: &str, locale: &str) -> Course {
    let course: Course = serde_json::from_value(serde_json::json!({
        "id": Id::new().to_string(),
        "metadata": { "title": { (locale): title }, "language": locale, "supportedLocales": [locale] },
        "scenes": [{
            "id": Id::new().to_string(),
            "name": "Scene 1",
            "slides": [{ "id": Id::new().to_string(), "name": "Slide 1", "type": "content" }]
        }]
    }))
    .expect("blank course template is valid");
    course
}

/// The full date and time, for a tooltip.
fn updated(c: &scormcraft_api::CourseSummary) -> String {
    c.updated_at.format("%Y-%m-%d %H:%M UTC").to_string()
}

/// Milliseconds since the Unix epoch, in the browser and natively.
fn now_ms() -> i64 {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window().and_then(|w| w.performance()).map(|p| (p.time_origin() + p.now()) as i64).unwrap_or(0)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        scormcraft_core::now().timestamp_millis()
    }
}

/// "just now", "5 minutes ago", "2 days ago", from an age in seconds.
pub fn ago(secs: i64) -> String {
    match secs {
        s if s < 60 => tr("just now").to_owned(),
        s if s < 3_600 => match s / 60 {
            1 => tr("1 minute ago").to_owned(),
            count => trf!("{count} minutes ago", count = count),
        },
        s if s < 86_400 => match s / 3_600 {
            1 => tr("1 hour ago").to_owned(),
            count => trf!("{count} hours ago", count = count),
        },
        s if s < 30 * 86_400 => match s / 86_400 {
            1 => tr("1 day ago").to_owned(),
            count => trf!("{count} days ago", count = count),
        },
        s if s < 365 * 86_400 => match s / (30 * 86_400) {
            1 => tr("1 month ago").to_owned(),
            count => trf!("{count} months ago", count = count),
        },
        s => match s / (365 * 86_400) {
            1 => tr("1 year ago").to_owned(),
            count => trf!("{count} years ago", count = count),
        },
    }
}

/// "Edited 2 days ago".
fn edited(c: &scormcraft_api::CourseSummary) -> String {
    let secs = (now_ms() - c.updated_at.timestamp_millis()).max(0) / 1000;
    if secs < 60 {
        tr("Edited just now").to_owned()
    } else {
        trf!("Edited {when}", when = ago(secs))
    }
}

/// A course waiting on a delete confirmation, and the menu button that
/// asked, which gets focus back when the dialog closes.
#[derive(Clone)]
struct Pending {
    id: Id,
    name: String,
    opener: Option<std::rc::Rc<MountedData>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Recent,
    Title,
    Oldest,
}

/// `list` narrowed to titles containing `query` and put in `sort` order.
fn arranged(list: &[scormcraft_api::CourseSummary], query: &str, sort: Sort) -> Vec<scormcraft_api::CourseSummary> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<_> = list.iter().filter(|c| q.is_empty() || c.title.to_lowercase().contains(&q)).cloned().collect();
    match sort {
        Sort::Recent => out.sort_by_key(|c| std::cmp::Reverse(c.updated_at)),
        Sort::Oldest => out.sort_by_key(|c| c.updated_at),
        Sort::Title => out.sort_by_key(|c| c.title.to_lowercase()),
    }
    out
}

/// Create a blank course titled `title` (or "Untitled course") and return
/// its id.
async fn create_blank(tenant: &Id, title: &str) -> Result<Id, String> {
    let course = blank_course(if title.is_empty() { "Untitled course" } else { title }, "en");
    api::create_course(tenant, &course).await.map(|c| c.id).map_err(|e| e.describe())
}

/// The one course bundled with the app, for the welcome screen's example.
const EXAMPLE_COURSE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/workplace-safety.json"));

/// A lesson of skill cards to change (docs/skill-cards.md).
const SKILL_CARDS: &[u8] = include_bytes!("skill-cards.json");

/// Longest course title shown on a card; the full title is in the tooltip.
const CARD_TITLE_CHARS: usize = 80;

/// The first letter of a title, for the card thumbnail.
fn initial(title: &str) -> String {
    title.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "C".into())
}

/// A title cut to `CARD_TITLE_CHARS` characters.
fn clip(title: &str) -> String {
    if title.chars().count() <= CARD_TITLE_CHARS {
        return title.to_owned();
    }
    let mut t: String = title.chars().take(CARD_TITLE_CHARS - 1).collect();
    t.push('…');
    t
}

/// `course` with its title (in the course's own language) set to `title`.
pub fn retitled(course: &Course, title: &str) -> Result<Course, String> {
    let mut v = serde_json::to_value(course).map_err(|e| e.to_string())?;
    let lang = v["metadata"]["language"].as_str().unwrap_or("en").to_owned();
    v["metadata"]["title"][lang.as_str()] = serde_json::Value::String(title.to_owned());
    serde_json::from_value(v).map_err(|e| e.to_string())
}

/// Rename a course: fetch its latest revision, change the title, save.
async fn rename_course(tenant: &Id, id: &Id, title: &str) -> Result<(), String> {
    let current = api::get_course(tenant, id).await.map_err(|e| e.describe())?;
    let course = retitled(&current.course, title)?;
    api::save_course(tenant, id, current.revision, &course, None).await.map(|_| ()).map_err(|e| e.describe())
}

/// Most importer notes shown after an import; the rest are counted.
const SHOWN_NOTES: usize = 6;

/// Import a course file; the message says what happened either way.
async fn import_file(tenant: &Id, file: dioxus::html::FileData, language: Option<&str>) -> (Option<scormcraft_api::ImportResponse>, String) {
    let bytes = match file.read_bytes().await {
        Ok(b) => b.to_vec(),
        Err(err) => return (None, trf!("Couldn't read {file}: {err}", file = file.name(), err = err)),
    };
    match api::import_course(tenant, bytes, language).await {
        Ok(r) => {
            let summary = import_summary(&file.name(), &r);
            (Some(r), summary)
        }
        Err(e) => (None, trf!("Couldn't import {file}: {reason}", file = file.name(), reason = e.describe())),
    }
}

/// Import a theme pack; the message says what happened either way.
async fn import_theme(tenant: &Id, file: dioxus::html::FileData) -> String {
    let bytes = match file.read_bytes().await {
        Ok(b) => b.to_vec(),
        Err(err) => return trf!("Couldn't read {file}: {err}", file = file.name(), err = err),
    };
    match api::import_theme_pack(tenant, bytes).await {
        Ok(r) => theme_summary(&r),
        Err(e) => trf!("Couldn't import {file}: {reason}", file = file.name(), reason = e.describe()),
    }
}

/// What a theme import did, for the notice under the library heading.
fn theme_summary(r: &scormcraft_api::ThemePackResponse) -> String {
    let p = &r.pack;
    let (name, version, colorways) = (&p.name, &p.version, p.colorways.len());
    match p.templates.len() {
        0 => trf!("Imported the theme {name} v{version} ({colorways} colourway(s)). Apply it from Design > Theme Library in a course.", name = name, version = version, colorways = colorways),
        1 => trf!("Imported the theme {name} v{version} ({colorways} colourway(s), 1 slide template). Apply it from Design > Theme Library in a course.", name = name, version = version, colorways = colorways),
        templates => trf!("Imported the theme {name} v{version} ({colorways} colourway(s), {templates} slide templates). Apply it from Design > Theme Library in a course.", name = name, version = version, colorways = colorways, templates = templates),
    }
}

/// What an import did, for the notice under the library heading.
fn import_summary(name: &str, r: &scormcraft_api::ImportResponse) -> String {
    let kind = match r.format.as_str() {
        "scormcraft" => tr("SCORMCraft course").to_owned(),
        "storyline" => tr("Storyline course").to_owned(),
        "pptx" => tr("PowerPoint deck").to_owned(),
        other if other.starts_with("scorm") => other.replacen("scorm", "SCORM", 1),
        _ => tr("course").to_owned(),
    };
    let mut msg = trf!("Imported {name} ({kind}).", name = name, kind = kind);
    if r.pending_assets > 0 {
        msg.push(' ');
        msg.push_str(&trf!("{count} file(s) couldn't be kept.", count = r.pending_assets));
    }
    for n in r.notes.iter().take(SHOWN_NOTES) {
        msg.push_str(&format!("\n• {n}"));
    }
    if r.notes.len() > SHOWN_NOTES {
        msg.push('\n');
        msg.push_str(&trf!("…and {count} more notes.", count = r.notes.len() - SHOWN_NOTES));
    }
    msg
}

#[component]
pub fn LibraryPage() -> Element {
    let session = use_context::<Session>();
    let nav = navigator();
    let tenant = session.tenant.read().clone();
    let Some(tenant) = tenant else {
        return rsx! { div { class: "studio-empty", {tr("You aren't a member of any organisation yet.")} } };
    };
    if tenant.suspended {
        return rsx! {
            div { class: "studio-empty", role: "alert",
                {trf!("An admin of {name} has turned off your access. Ask them to turn it back on.", name = tenant.name)}
            }
        };
    }
    let tid = tenant.id.clone();
    let mut courses = use_resource(move || {
        let tid = tid.clone();
        async move { api::list_courses(&tid).await }
    });
    // Comment counts per course; a course without comments isn't listed.
    let tid = tenant.id.clone();
    let counts = use_resource(move || {
        let tid = tid.clone();
        async move { api::comment_counts(&tid).await.unwrap_or_default() }
    });
    let mut message = use_signal(|| None::<String>);
    // One course at a time asks to confirm a delete.
    let confirm_delete = use_signal(|| None::<Pending>);
    let mut query = use_signal(String::new);
    let mut sort = use_signal(|| Sort::Recent);
    let mut more_open = use_signal(|| false);
    // The import whose colours are waiting for a decision.
    let mut review = use_signal(|| None::<(String, scormcraft_api::ImportResponse)>);
    // "" is automatic: the file's own language.
    let mut import_lang = use_signal(String::new);

    let tid = tenant.id.clone();
    let create = move |_| {
        let tid = tid.clone();
        async move {
            match create_blank(&tid, "").await {
                Ok(id) => {
                    nav.push(Route::Editor { id: id.to_string() });
                }
                Err(e) => message.set(Some(e)),
            }
        }
    };

    let tid = tenant.id.clone();
    let skill_cards = move |_| {
        let tid = tid.clone();
        async move {
            match api::import_course(&tid, SKILL_CARDS.to_vec(), None).await {
                Ok(r) => {
                    nav.push(Route::Editor { id: r.course.id.to_string() });
                }
                Err(e) => message.set(Some(e.describe())),
            }
        }
    };

    let tid = tenant.id.clone();
    let open_example = move |_| {
        let tid = tid.clone();
        async move {
            match api::import_course(&tid, EXAMPLE_COURSE.to_vec(), None).await {
                Ok(r) => {
                    nav.push(Route::Editor { id: r.course.id.to_string() });
                }
                Err(e) => message.set(Some(trf!("Couldn't open the example: {reason}", reason = e.describe()))),
            }
        }
    };

    let tid = tenant.id.clone();
    let import = move |e: FormEvent| {
        let tid = tid.clone();
        async move {
            let Some(file) = e.files().into_iter().next() else { return };
            let name = file.name();
            let (imported, note) = import_file(&tid, file, Some(import_lang()).filter(|l| !l.is_empty()).as_deref()).await;
            message.set(Some(note));
            if let Some(r) = imported {
                courses.restart();
                if needs_review(&r) {
                    review.set(Some((name, r)));
                }
            }
        }
    };

    let tid = tenant.id.clone();
    let import_theme_file = move |e: FormEvent| {
        let tid = tid.clone();
        async move {
            let Some(file) = e.files().into_iter().next() else { return };
            more_open.set(false);
            message.set(Some(import_theme(&tid, file).await));
        }
    };

    let import_title = tr("A PowerPoint deck (.pptx), a Storyline file (.story), a SCORM package (.zip), or a SCORMCraft course or skill cards (.json)");
    let accept = ".pptx,.story,.zip,.json,application/vnd.openxmlformats-officedocument.presentationml.presentation,application/zip,application/json";

    rsx! {
        main { class: "studio-library", "aria-label": tr("Course library"),
            for other in session.me.read().as_ref().map(|m| m.tenants.clone()).unwrap_or_default().into_iter().filter(|t| t.suspended) {
                p { key: "{other.id}", class: "studio-notice", role: "status",
                    {trf!("An admin of {name} has turned off your access to it. Ask them to turn it back on.", name = other.name)}
                }
            }
            if cfg!(feature = "try") {
                TryNotice {}
            }
            div { class: "studio-library-head",
                h1 { {tr("Courses")} }
                button { r#type: "button", class: "studio-button", onclick: create.clone(), {tr("New course")} }
                button { r#type: "button", class: "studio-button ghost", title: tr("A short lesson in a phone's shape: a hook, a few cards and a quiz"), onclick: skill_cards, {tr("New skill cards")} }
                label { class: "studio-button ghost studio-file",
                    {tr("Import course")}
                    input { r#type: "file", accept: "{accept}", title: "{import_title}", onchange: import.clone() }
                }
                label { class: "studio-sort",
                    span { {tr("Course language")} }
                    select {
                        "aria-label": tr("Language of the imported course"),
                        onchange: move |e| import_lang.set(e.value()),
                        option { value: "", selected: import_lang().is_empty(), {tr("Automatic (from the file)")} }
                        for l in crate::i18n::Lang::ALL {
                            option { key: "{l.tag()}", value: l.tag(), lang: l.tag(), selected: import_lang() == l.tag(), {l.name()} }
                        }
                    }
                }
                div { class: "tool-pop",
                    button {
                        r#type: "button",
                        class: "studio-button ghost studio-more",
                        "aria-label": tr("More"),
                        "aria-haspopup": "true",
                        "aria-expanded": if more_open() { "true" } else { "false" },
                        onclick: move |_| more_open.toggle(),
                        Icon { name: "more".to_owned(), size: 18 }
                    }
                    if more_open() {
                        div { class: "popover-backdrop", "aria-hidden": "true", onclick: move |_| more_open.set(false) }
                        div {
                            class: "popover right",
                            role: "group",
                            "aria-label": tr("More"),
                            onkeydown: move |e| if e.key() == Key::Escape { more_open.set(false) },
                            button { r#type: "button", class: "popover-item", onclick: move |_| { more_open.set(false); crate::skin::store::open_appearance(); }, {tr("Appearance\u{2026}")} }
                            if cfg!(feature = "desktop") {
                                button { r#type: "button", class: "popover-item", onclick: move |_| { more_open.set(false); crate::open_assistants(); }, {tr("AI assistants\u{2026}")} }
                            }
                            label { class: "popover-item studio-file", title: tr("A SCORMCraft theme pack (.scormcrafttheme): colours, fonts and slide templates for your courses"),
                                {tr("Import theme")}
                                input { r#type: "file", accept: ".scormcrafttheme,.podiumtheme,.zip,application/zip", onchange: import_theme_file }
                            }
                        }
                    }
                }
            }
            if let Some(m) = message() {
                p { class: "studio-notice", role: "status", "{m}" }
            }
            if let Some((file, import)) = review() {
                ImportReview { key: "{import.course.id}", tenant: tenant.id.clone(), file, import,
                    on_close: move |done: Option<String>| {
                        review.set(None);
                        if let Some(d) = done {
                            let before = message.peek().clone().unwrap_or_default();
                            message.set(Some(format!("{d}\n{before}")));
                            courses.restart();
                        }
                    },
                }
            }
            match &*courses.read_unchecked() {
                None => rsx! { p { class: "studio-muted", {tr("Loading…")} } },
                Some(Err(e)) => rsx! { p { class: "studio-error", "{e.describe()}" } },
                Some(Ok(list)) if list.is_empty() => rsx! {
                    section { class: "studio-welcome", "aria-label": tr("Welcome"),
                        span { class: "brand-mark studio-welcome-koala", role: "img", "aria-label": tr("SCORMCraft koala") }
                        h2 { {tr("Welcome to SCORMCraft")} }
                        p { class: "studio-muted", {tr("Build interactive courses and export them to any LMS. Pick a place to start.")} }
                        div { class: "studio-welcome-cards",
                            button { r#type: "button", class: "studio-welcome-card", onclick: create.clone(),
                                strong { {tr("New course")} }
                                span { class: "studio-muted", {tr("One empty slide, ready to fill.")} }
                            }
                            button { r#type: "button", class: "studio-welcome-card", onclick: open_example,
                                strong { {tr("Open an example course")} }
                                span { class: "studio-muted", {tr("Workplace safety, with quizzes and scenarios. Edit it freely.")} }
                            }
                            label { class: "studio-welcome-card studio-file",
                                strong { {tr("Import course")} }
                                span { class: "studio-muted", {tr("PowerPoint, Storyline, SCORM or a SCORMCraft course.")} }
                                input { r#type: "file", accept: "{accept}", title: "{import_title}", onchange: import.clone() }
                            }
                        }
                    }
                },
                Some(Ok(list)) => {
                    let shown = arranged(list, &query(), sort());
                    rsx! {
                        if list.len() >= 2 {
                            div { class: "studio-library-tools", role: "search",
                                input {
                                    r#type: "search",
                                    class: "studio-search",
                                    placeholder: tr("Search courses"),
                                    "aria-label": tr("Search courses"),
                                    value: "{query}",
                                    oninput: move |e| query.set(e.value()),
                                }
                                label { class: "studio-sort",
                                    span { {tr("Sort by")} }
                                    select {
                                        "aria-label": tr("Sort courses"),
                                        onchange: move |e| sort.set(match e.value().as_str() { "title" => Sort::Title, "oldest" => Sort::Oldest, _ => Sort::Recent }),
                                        option { value: "recent", selected: sort() == Sort::Recent, {tr("Recently edited")} }
                                        option { value: "title", selected: sort() == Sort::Title, {tr("Title (A to Z)")} }
                                        option { value: "oldest", selected: sort() == Sort::Oldest, {tr("Least recently edited")} }
                                    }
                                }
                            }
                        }
                        crate::review_queue::ReviewQueue { tenant: tenant.id.clone() }
                        if shown.is_empty() {
                            p { class: "studio-muted", {trf!("No course matches \u{201c}{query}\u{201d}.", query = query())} }
                        }
                        ul { class: "studio-course-list studio-course-grid",
                            for c in shown {
                                CourseRow {
                                    key: "{c.id}",
                                    comments: counts.read().as_ref().and_then(|all| all.iter().find(|n| n.course_id == c.id).cloned()),
                                    course: c,
                                    tenant: tenant.id.clone(),
                                    confirm_delete,
                                    on_error: move |e: String| message.set(Some(e)),
                                    on_changed: move |_| courses.restart(),
                                }
                            }
                        }
                        if let Some(Pending { id, name, .. }) = confirm_delete() {
                            DeleteDialog {
                                tenant: tenant.id.clone(),
                                id,
                                name,
                                confirm_delete,
                                on_error: move |e: String| message.set(Some(e)),
                                on_changed: move |_| courses.restart(),
                            }
                        }
                    }
                }
            }
        }
    }
}

/// "1 new comment", "3 open comments".
fn comment_count(n: u64, new: bool) -> String {
    match (n, new) {
        (1, true) => tr("1 new comment").to_owned(),
        (_, true) => trf!("{count} new comments", count = n),
        (1, false) => tr("1 open comment").to_owned(),
        (_, false) => trf!("{count} open comments", count = n),
    }
}

/// Close the delete dialog and put focus back on the card's menu button.
fn close_dialog(mut confirm_delete: Signal<Option<Pending>>) {
    let opener = confirm_delete.peek().as_ref().and_then(|p| p.opener.clone());
    confirm_delete.set(None);
    if let Some(m) = opener {
        // Not `spawn`: this must outlive the dialog that starts it.
        dioxus::core::spawn_forever(async move {
            let _ = m.set_focus(true).await;
        });
    }
}

/// The modal that asks before a course is deleted for good.
#[component]
fn DeleteDialog(
    tenant: Id,
    id: Id,
    name: String,
    confirm_delete: Signal<Option<Pending>>,
    on_error: EventHandler<String>,
    on_changed: EventHandler<()>,
) -> Element {
    let title = trf!("Delete \u{201c}{name}\u{201d}?", name = clip(&name));
    rsx! {
        Dialog { title, on_close: move |_| close_dialog(confirm_delete),
            p { class: "studio-delete-body", {tr("This permanently deletes the course and can't be undone.")} }
            div { class: "dialog-actions",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| close_dialog(confirm_delete), {tr("Cancel")} }
                button {
                    r#type: "button",
                    class: "studio-button danger",
                    onclick: move |_| {
                        let (tenant, id) = (tenant.clone(), id.clone());
                        async move {
                            if let Err(e) = api::delete_course(&tenant, &id).await {
                                on_error.call(e.describe());
                            }
                            close_dialog(confirm_delete);
                            on_changed.call(());
                        }
                    },
                    {tr("Delete course")}
                }
            }
        }
    }
}

/// The card's picture: the course's first slide, as the slide rail draws it.
/// The title's first letter stands in while it loads, or if it can't.
#[component]
fn CardCover(tenant: Id, id: Id, letter: String) -> Element {
    let tenant_for_stage = tenant.clone();
    let cover = use_resource(move || {
        let (tenant, id) = (tenant.clone(), id.clone());
        async move { api::course_cover(&tenant, &id).await.ok() }
    });
    let course = cover.read().clone().flatten();
    rsx! {
        // A picture of the slide: its buttons and fields are not the card's,
        // so none of them can take focus or a click inside the card's link.
        div { class: "studio-thumb", "aria-hidden": "true", "inert": "true",
            match course {
                Some(c) if c.slides().next().is_some() => rsx! { CoverStage { tenant: tenant_for_stage.clone(), course: std::sync::Arc::new(c) } },
                _ => rsx! { "{letter}" },
            }
        }
    }
}

/// Height of a card's picture, in CSS pixels (`.studio-thumb`).
const COVER_HEIGHT: f64 = 108.0;

#[component]
fn CoverStage(tenant: Id, course: std::sync::Arc<Course>) -> Element {
    use scormcraft_render::components::{Env, Stage, View};
    use scormcraft_render::css::BaseUrl;
    let stage = course.stage_size;
    let slide = course.slides().next().map(|s| s.id().clone());
    let locale = course.metadata.language.to_string();
    let signal = use_signal(|| course.clone());
    let view = use_signal(View::default);
    use_context_provider(|| Env {
        course: signal,
        assets: BaseUrl(api::media_base(&tenant)),
        locale,
        view,
        emit: Callback::new(|_| {}),
        editing: true,
    });
    let scale = COVER_HEIGHT / stage.height as f64;
    let width = stage.width as f64 * scale;
    rsx! {
        div { class: "studio-cover", style: "width:{width}px;height:{COVER_HEIGHT}px;",
            div { class: "thumb-stage", style: "transform:scale({scale});width:{stage.width}px;height:{stage.height}px;",
                if let Some(id) = slide { Stage { slide_id: id } }
            }
        }
    }
}

/// One course card: a link into the editor and a menu to rename or delete.
#[component]
fn CourseRow(
    course: scormcraft_api::CourseSummary,
    comments: Option<scormcraft_api::CommentCountsInfo>,
    tenant: Id,
    confirm_delete: Signal<Option<Pending>>,
    on_error: EventHandler<String>,
    on_changed: EventHandler<()>,
) -> Element {
    let c = course;
    let mut renaming = use_signal(|| None::<String>);
    let mut menu = use_signal(|| false);
    let mut opener = use_signal(|| None::<std::rc::Rc<MountedData>>);
    let shown = clip(&c.title);
    let letter = initial(&c.title);
    let slides = match c.slide_count {
        1 => tr("1 slide").to_owned(),
        count => trf!("{count} slides", count = count),
    };
    let meta = trf!("{slides} \u{b7} {edited}", slides = slides, edited = edited(&c));
    let full_date = updated(&c);
    let (rt, rid) = (tenant.clone(), c.id.clone());
    let rename_confirm = move |e: FormEvent| {
        let (tenant, id) = (rt.clone(), rid.clone());
        async move {
            e.prevent_default();
            let Some(new) = renaming() else { return };
            let new = new.trim().to_owned();
            if new.is_empty() {
                return;
            }
            if let Err(e) = rename_course(&tenant, &id, &new).await {
                on_error.call(e);
            }
            renaming.set(None);
            on_changed.call(());
        }
    };
    let (title_for_rename, title_for_delete, id_for_delete) = (c.title.clone(), c.title.clone(), c.id.clone());
    rsx! {
        li { class: "studio-card-item",
            if renaming().is_some() {
                form { class: "studio-inline studio-rename", onsubmit: rename_confirm,
                    input { r#type: "text", "aria-label": tr("Course title"), value: "{renaming().unwrap_or_default()}", oninput: move |e| renaming.set(Some(e.value())) }
                    button { r#type: "submit", class: "studio-button small", {tr("Save")} }
                    button { r#type: "button", class: "studio-button ghost small", onclick: move |_| renaming.set(None), {tr("Cancel")} }
                }
            } else {
                Link { class: "studio-course", "aria-label": "{c.title}", to: Route::Editor { id: c.id.to_string() },
                    CardCover { key: "{c.id}:{c.revision}", tenant: tenant.clone(), id: c.id.clone(), letter }
                    strong { title: "{c.title}", "{shown}" }
                    span { class: "studio-muted", title: "{full_date}", "{meta}" }
                    match comments {
                        Some(n) if n.unseen > 0 => rsx! { span { class: "review-badge new", {comment_count(n.unseen, true)} } },
                        Some(n) if n.open > 0 => rsx! { span { class: "review-badge", {comment_count(n.open, false)} } },
                        _ => rsx! {},
                    }
                }
                div { class: "tool-pop studio-card-menu",
                    button {
                        r#type: "button",
                        class: "tool",
                        title: tr("Actions"),
                        "aria-label": trf!("Actions for {title}", title = c.title),
                        "aria-haspopup": "menu",
                        onmounted: move |e| opener.set(Some(e.data())),
                        "aria-expanded": if menu() { "true" } else { "false" },
                        onclick: move |_| menu.toggle(),
                        Icon { name: "more".to_owned(), size: 18 }
                    }
                    if menu() {
                        PopoverMenu { class: "popover right", label: tr("Course actions"), open: menu,
                            MenuItem { icon: "edit".to_owned(), label: tr("Rename").to_owned(), onclick: move |_| renaming.set(Some(title_for_rename.clone())) }
                            MenuItem {
                                icon: "delete".to_owned(),
                                label: tr("Delete\u{2026}").to_owned(),
                                onclick: move |_| confirm_delete.set(Some(Pending { id: id_for_delete.clone(), name: title_for_delete.clone(), opener: opener() })),
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(format: &str, notes: &[&str]) -> scormcraft_api::ImportResponse {
        let now = scormcraft_core::now();
        scormcraft_api::ImportResponse {
            course: scormcraft_api::CourseResponse { id: Id::new(), revision: 1, course: blank_course("Imported", "en"), created_at: now, updated_at: now },
            notes: notes.iter().map(|n| (*n).to_owned()).collect(),
            pending_assets: 0,
            format: format.to_owned(),
        }
    }

    #[test]
    fn the_bundled_example_is_a_valid_course() {
        let course: Course = serde_json::from_slice(EXAMPLE_COURSE).expect("example parses");
        assert!(!course.scenes.is_empty());
    }

    #[test]
    fn renaming_changes_only_the_title() {
        let c = blank_course("Old", "en");
        let r = retitled(&c, "New name").unwrap();
        assert_eq!(serde_json::to_value(&r).unwrap()["metadata"]["title"]["en"], "New name");
        assert_eq!(r.scenes.len(), c.scenes.len());
    }

    #[test]
    fn ages_read_as_relative_time() {
        assert_eq!(ago(5), "just now");
        assert_eq!(ago(60), "1 minute ago");
        assert_eq!(ago(3 * 3600), "3 hours ago");
        assert_eq!(ago(2 * 86_400), "2 days ago");
        assert_eq!(ago(65 * 86_400), "2 months ago");
        assert_eq!(ago(400 * 86_400), "1 year ago");
    }

    fn summary(title: &str, secs_ago: i64) -> scormcraft_api::CourseSummary {
        scormcraft_api::CourseSummary { id: Id::new(), title: title.into(), revision: 1, slide_count: 3, updated_at: scormcraft_core::Timestamp::from_timestamp(scormcraft_core::now().timestamp() - secs_ago, 0).unwrap() }
    }

    #[test]
    fn search_and_sort_arrange_the_cards() {
        let l = vec![summary("Beta", 100), summary("alpha", 300), summary("Gamma", 10)];
        let t = |v: Vec<scormcraft_api::CourseSummary>| v.into_iter().map(|c| c.title).collect::<Vec<_>>();
        assert_eq!(t(arranged(&l, "", Sort::Recent)), ["Gamma", "Beta", "alpha"]);
        assert_eq!(t(arranged(&l, "", Sort::Oldest)), ["alpha", "Beta", "Gamma"]);
        assert_eq!(t(arranged(&l, "", Sort::Title)), ["alpha", "Beta", "Gamma"]);
        assert_eq!(t(arranged(&l, " ET", Sort::Recent)), ["Beta"]);
    }

    #[test]
    fn card_titles_are_capped_and_initials_found() {
        assert_eq!(clip("Short"), "Short");
        assert_eq!(clip(&"x".repeat(200)).chars().count(), CARD_TITLE_CHARS);
        assert_eq!(initial("  \"hello"), "H");
        assert_eq!(initial("!!!"), "C");
    }

    #[test]
    fn the_theme_notice_names_the_pack_and_what_it_holds() {
        let now = scormcraft_core::now();
        let pack = serde_json::from_value(serde_json::json!({
            "scormcraftThemePack": 1, "id": "field-manual", "name": "Field Manual", "version": "1.2.0",
            "theme": { "id": "fm", "name": "Field Manual" },
            "colorways": [{ "id": "a", "name": "A", "palette": { "accent": "#fff" } }],
            "templates": []
        }))
        .unwrap();
        let r = scormcraft_api::ThemePackResponse { pack, builtin: false, created_at: now, updated_at: now };
        let msg = theme_summary(&r);
        assert!(msg.starts_with("Imported the theme Field Manual v1.2.0 (1 colourway(s))."), "{msg}");
    }

    #[test]
    fn the_notice_names_the_kind_of_file_and_lists_notes() {
        let msg = import_summary("Safety.story", &response("storyline", &["Slide masters were not imported."]));
        assert_eq!(msg, "Imported Safety.story (Storyline course).\n• Slide masters were not imported.");
        assert!(import_summary("a.zip", &response("scorm 1.2", &[])).contains("(SCORM 1.2)"));
    }
}

/// In /try: where the visitor's work is kept, and a way to start again.
#[component]
fn TryNotice() -> Element {
    let mut confirm = use_signal(|| false);
    rsx! {
        div { class: "studio-notice try-notice", role: "note",
            p {
                {tr("You're trying SCORMCraft in your browser. Your courses and files are kept in this browser only; ")}
                a { href: "https://tryscormcraft.com/download/", {tr("download the free app")} }
                {tr(" to keep working on them for good.")}
            }
            if confirm() {
                p {
                    {tr("Delete everything here and start again with the samples? ")}
                    button {
                        r#type: "button",
                        class: "studio-button small",
                        onclick: move |_| async move {
                            #[cfg(feature = "try")]
                            crate::try_mode::start_over().await;
                            crate::page::reload();
                        },
                        {tr("Delete and start over")}
                    }
                    " "
                    button { r#type: "button", class: "studio-button ghost small", onclick: move |_| confirm.set(false), {tr("Cancel")} }
                }
            } else {
                button { r#type: "button", class: "studio-button ghost small", onclick: move |_| confirm.set(true), {tr("Start over")} }
            }
        }
    }
}
