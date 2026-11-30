//! The course library: list, create, import (SCORM, Storyline, SCORMCraft or
//! Lectern files) and delete courses.

use dioxus::prelude::*;
use scormcraft_core::schema::Course;
use scormcraft_core::Id;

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

fn updated(c: &scormcraft_api::CourseSummary) -> String {
    c.updated_at.format("%Y-%m-%d %H:%M").to_string()
}

/// Create a blank course titled `title` (or "Untitled course") and return
/// its id.
async fn create_blank(tenant: &Id, title: &str) -> Result<Id, String> {
    let course = blank_course(if title.is_empty() { "Untitled course" } else { title }, "en");
    api::create_course(tenant, &course).await.map(|c| c.id).map_err(|e| e.describe())
}

/// The one course bundled with the app, for the welcome screen's example.
const EXAMPLE_COURSE: &[u8] = include_bytes!("../../../examples/courses/workplace-safety.json");

/// Longest course title shown on a card; the full title is in the tooltip.
const CARD_TITLE_CHARS: usize = 80;

/// The first letter of a title, for the card thumbnail.
fn initial(title: &str) -> String {
    title.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "C".into())
}

/// A stable hue (0-359) for a course, so each card keeps its colour.
fn hue(id: &Id) -> u32 {
    id.to_string().bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b))) % 360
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
    api::save_course(tenant, id, current.revision, &course).await.map(|_| ()).map_err(|e| e.describe())
}

/// Most importer notes shown after an import; the rest are counted.
const SHOWN_NOTES: usize = 6;

/// Import a course file; the message says what happened either way.
async fn import_file(tenant: &Id, file: dioxus::html::FileData) -> (bool, String) {
    let bytes = match file.read_bytes().await {
        Ok(b) => b.to_vec(),
        Err(err) => return (false, format!("Couldn't read {}: {err}", file.name())),
    };
    match api::import_course(tenant, bytes).await {
        Ok(r) => (true, import_summary(&file.name(), &r)),
        Err(e) => (false, format!("Couldn't import {}: {}", file.name(), e.describe())),
    }
}

/// Import a theme pack; the message says what happened either way.
async fn import_theme(tenant: &Id, file: dioxus::html::FileData) -> String {
    let bytes = match file.read_bytes().await {
        Ok(b) => b.to_vec(),
        Err(err) => return format!("Couldn't read {}: {err}", file.name()),
    };
    match api::import_theme_pack(tenant, bytes).await {
        Ok(r) => theme_summary(&r),
        Err(e) => format!("Couldn't import {}: {}", file.name(), e.describe()),
    }
}

/// What a theme import did, for the notice under the library heading.
fn theme_summary(r: &scormcraft_api::ThemePackResponse) -> String {
    let p = &r.pack;
    let templates = match p.templates.len() {
        0 => String::new(),
        1 => ", 1 slide template".to_owned(),
        n => format!(", {n} slide templates"),
    };
    format!("Imported the theme {} v{} ({} colourway(s){templates}). Apply it from Design > Theme Library in a course.", p.name, p.version, p.colorways.len())
}

/// What an import did, for the notice under the library heading.
fn import_summary(name: &str, r: &scormcraft_api::ImportResponse) -> String {
    let kind = match r.format.as_str() {
        "scormcraft" => "SCORMCraft course".to_owned(),
        "lectern" => "Lectern course".to_owned(),
        "storyline" => "Storyline course".to_owned(),
        "pptx" => "PowerPoint deck".to_owned(),
        other if other.starts_with("scorm") => other.replacen("scorm", "SCORM", 1),
        _ => "course".to_owned(),
    };
    let mut msg = format!("Imported {name} ({kind}).");
    if r.pending_assets > 0 {
        msg.push_str(&format!(" {} file(s) couldn't be kept.", r.pending_assets));
    }
    for n in r.notes.iter().take(SHOWN_NOTES) {
        msg.push_str(&format!("\n• {n}"));
    }
    if r.notes.len() > SHOWN_NOTES {
        msg.push_str(&format!("\n…and {} more notes.", r.notes.len() - SHOWN_NOTES));
    }
    msg
}

#[component]
pub fn LibraryPage() -> Element {
    let session = use_context::<Session>();
    let nav = navigator();
    let tenant = session.tenant.read().clone();
    let Some(tenant) = tenant else {
        return rsx! { div { class: "studio-empty", "You aren't a member of any organisation yet." } };
    };
    if tenant.suspended {
        return rsx! {
            div { class: "studio-empty", role: "alert",
                "An admin of {tenant.name} has turned off your access. Ask them to turn it back on."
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
    // One row at a time asks to confirm a delete.
    let confirm_delete = use_signal(|| None::<Id>);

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
    let open_example = move |_| {
        let tid = tid.clone();
        async move {
            match api::import_course(&tid, EXAMPLE_COURSE.to_vec()).await {
                Ok(r) => {
                    nav.push(Route::Editor { id: r.course.id.to_string() });
                }
                Err(e) => message.set(Some(format!("Couldn't open the example: {}", e.describe()))),
            }
        }
    };

    let tid = tenant.id.clone();
    let import = move |e: FormEvent| {
        let tid = tid.clone();
        async move {
            let Some(file) = e.files().into_iter().next() else { return };
            let (imported, note) = import_file(&tid, file).await;
            message.set(Some(note));
            if imported {
                courses.restart();
            }
        }
    };

    let tid = tenant.id.clone();
    let import_theme_file = move |e: FormEvent| {
        let tid = tid.clone();
        async move {
            let Some(file) = e.files().into_iter().next() else { return };
            message.set(Some(import_theme(&tid, file).await));
        }
    };

    rsx! {
        main { class: "studio-library", "aria-label": "Course library",
            for other in session.me.read().as_ref().map(|m| m.tenants.clone()).unwrap_or_default().into_iter().filter(|t| t.suspended) {
                p { key: "{other.id}", class: "studio-notice", role: "status",
                    "An admin of {other.name} has turned off your access to it. Ask them to turn it back on."
                }
            }
            div { class: "studio-library-head",
                h1 { "Courses" }
                button { r#type: "button", class: "studio-button", onclick: create.clone(), "New course" }
                label { class: "studio-button ghost studio-file",
                    "Import course"
                    input { r#type: "file", accept: ".pptx,.story,.zip,.json,application/vnd.openxmlformats-officedocument.presentationml.presentation,application/zip,application/json", title: "A PowerPoint deck (.pptx), a Storyline file (.story), a SCORM package (.zip) or a SCORMCraft or Lectern course (.json)", onchange: import.clone() }
                }
                label { class: "studio-button ghost studio-file",
                    "Import theme"
                    input { r#type: "file", accept: ".scormcrafttheme,.podiumtheme,.zip,application/zip", title: "A SCORMCraft theme pack (.scormcrafttheme): colours, fonts and slide templates for your courses", onchange: import_theme_file }
                }
            }
            if let Some(m) = message() {
                p { class: "studio-notice", role: "status", "{m}" }
            }
            match &*courses.read_unchecked() {
                None => rsx! { p { class: "studio-muted", "Loading…" } },
                Some(Err(e)) => rsx! { p { class: "studio-error", "{e.describe()}" } },
                Some(Ok(list)) if list.is_empty() => rsx! {
                    section { class: "studio-welcome", "aria-label": "Welcome",
                        h2 { "Welcome to SCORMCraft" }
                        p { class: "studio-muted", "Build interactive courses and export them to any LMS. Pick a place to start." }
                        div { class: "studio-welcome-cards",
                            button { r#type: "button", class: "studio-welcome-card", onclick: create.clone(),
                                strong { "Start a blank course" }
                                span { class: "studio-muted", "One empty slide, ready to fill." }
                            }
                            button { r#type: "button", class: "studio-welcome-card", onclick: open_example,
                                strong { "Open an example course" }
                                span { class: "studio-muted", "Workplace safety, with quizzes and scenarios. Edit it freely." }
                            }
                            label { class: "studio-welcome-card studio-file",
                                strong { "Import a file" }
                                span { class: "studio-muted", "PowerPoint, Storyline, SCORM or a SCORMCraft course." }
                                input { r#type: "file", accept: ".pptx,.story,.zip,.json", onchange: import.clone() }
                            }
                        }
                    }
                },
                Some(Ok(list)) => rsx! {
                    ul { class: "studio-course-list studio-course-grid",
                        for c in list.clone() {
                            CourseRow {
                                key: "{c.id}",
                                comments: counts.read().as_ref().and_then(|all| all.iter().find(|n| n.course_id == c.id).cloned()),
                                course: c,
                                tenant: tenant.id.clone(),
                                confirm_delete,
                                on_error: move |e: String| message.set(Some(e)),
                                on_deleted: move |_| courses.restart(),
                            }
                        }
                    }
                },
            }
        }
    }
}

fn plural(n: u64) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// One course: a link into the editor, and a delete button that asks first.
#[component]
fn CourseRow(
    course: scormcraft_api::CourseSummary,
    comments: Option<scormcraft_api::CommentCountsInfo>,
    tenant: Id,
    confirm_delete: Signal<Option<Id>>,
    on_error: EventHandler<String>,
    on_deleted: EventHandler<()>,
) -> Element {
    let c = course;
    let id = c.id.clone();
    let mut renaming = use_signal(|| None::<String>);
    let shown = clip(&c.title);
    let letter = initial(&c.title);
    let h = hue(&c.id);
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
            on_deleted.call(());
        }
    };
    rsx! {
        li {
            if renaming().is_some() {
                form { class: "studio-inline studio-rename", onsubmit: rename_confirm,
                    input { r#type: "text", "aria-label": "Course title", value: "{renaming().unwrap_or_default()}", oninput: move |e| renaming.set(Some(e.value())) }
                    button { r#type: "submit", class: "studio-button small", "Save" }
                    button { r#type: "button", class: "studio-button ghost small", onclick: move |_| renaming.set(None), "Cancel" }
                }
            } else {
            Link { class: "studio-course", "aria-label": "{c.title}", to: Route::Editor { id: c.id.to_string() },
                div { class: "studio-thumb", style: "background: linear-gradient(135deg, hsl({h} 45% 42%), hsl({(h + 40) % 360} 50% 30%))", "aria-hidden": "true", "{letter}" }
                strong { title: "{c.title}", "{shown}" }
                span { class: "studio-muted", "{c.slide_count} slides · revision {c.revision} · {updated(&c)}" }
                match comments {
                    Some(n) if n.unseen > 0 => rsx! { span { class: "review-badge new", "{n.unseen} new comment{plural(n.unseen)}" } },
                    Some(n) if n.open > 0 => rsx! { span { class: "review-badge", "{n.open} open comment{plural(n.open)}" } },
                    _ => rsx! {},
                }
            }
            }
            div { class: "studio-course-actions",
            if renaming().is_some() {
            } else if confirm_delete() == Some(c.id.clone()) {
                button {
                    r#type: "button",
                    class: "studio-button danger",
                    onclick: move |_| {
                        let (tenant, id) = (tenant.clone(), id.clone());
                        async move {
                            if let Err(e) = api::delete_course(&tenant, &id).await {
                                on_error.call(e.describe());
                            }
                            confirm_delete.set(None);
                            on_deleted.call(());
                        }
                    },
                    "Yes, delete"
                }
                p { class: "studio-muted", "This permanently deletes \"{shown}\" and can't be undone." }
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| confirm_delete.set(None), "Keep" }
            } else {
                button {
                    r#type: "button",
                    class: "studio-button ghost",
                    "aria-label": "Rename {c.title}",
                    onclick: { let t = c.title.clone(); move |_| renaming.set(Some(t.clone())) },
                    "Rename"
                }
                button {
                    r#type: "button",
                    class: "studio-button ghost",
                    "aria-label": "Delete {c.title}",
                    onclick: move |_| confirm_delete.set(Some(id.clone())),
                    "Delete"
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
        assert!(import_summary("a.json", &response("lectern", &[])).contains("(Lectern course)"));
    }
}
