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
    let mut title = use_signal(String::new);
    let mut message = use_signal(|| None::<String>);
    // One row at a time asks to confirm a delete.
    let confirm_delete = use_signal(|| None::<Id>);

    let tid = tenant.id.clone();
    let create = move |e: FormEvent| {
        let tid = tid.clone();
        async move {
            e.prevent_default();
            match create_blank(&tid, title().trim()).await {
                Ok(id) => {
                    nav.push(Route::Editor { id: id.to_string() });
                }
                Err(e) => message.set(Some(e)),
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
        main { class: "studio-library",
            for other in session.me.read().as_ref().map(|m| m.tenants.clone()).unwrap_or_default().into_iter().filter(|t| t.suspended) {
                p { key: "{other.id}", class: "studio-notice", role: "status",
                    "An admin of {other.name} has turned off your access to it. Ask them to turn it back on."
                }
            }
            crate::billing::BillingNotice {}
            div { class: "studio-library-head",
                h1 { "Courses" }
                form { class: "studio-inline", onsubmit: create,
                    input { r#type: "text", placeholder: "New course title", "aria-label": "New course title", value: "{title}", oninput: move |e| title.set(e.value()) }
                    button { r#type: "submit", class: "studio-button", "New course" }
                }
                label { class: "studio-button ghost studio-file",
                    "Import course"
                    input { r#type: "file", accept: ".pptx,.story,.zip,.json,application/vnd.openxmlformats-officedocument.presentationml.presentation,application/zip,application/json", title: "A PowerPoint deck (.pptx), a Storyline file (.story), a SCORM package (.zip) or a SCORMCraft or Lectern course (.json)", onchange: import }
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
                Some(Ok(list)) if list.is_empty() => rsx! { p { class: "studio-muted", "No courses yet. Create one above." } },
                Some(Ok(list)) => rsx! {
                    ul { class: "studio-course-list",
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
    rsx! {
        li {
            Link { class: "studio-course", to: Route::Editor { id: c.id.to_string() },
                strong { "{c.title}" }
                span { class: "studio-muted", "{c.slide_count} slides · revision {c.revision} · {updated(&c)}" }
                match comments {
                    Some(n) if n.unseen > 0 => rsx! { span { class: "review-badge new", "{n.unseen} new comment{plural(n.unseen)}" } },
                    Some(n) if n.open > 0 => rsx! { span { class: "review-badge", "{n.open} open comment{plural(n.open)}" } },
                    _ => rsx! {},
                }
            }
            if confirm_delete() == Some(c.id.clone()) {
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
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| confirm_delete.set(None), "Keep" }
            } else {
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
