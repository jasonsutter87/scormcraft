//! The course library: list, create, import and delete courses.

use dioxus::prelude::*;
use podium_core::schema::Course;
use podium_core::Id;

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

fn updated(c: &podium_api::CourseSummary) -> String {
    c.updated_at.format("%Y-%m-%d %H:%M").to_string()
}

/// Create a blank course titled `title` (or "Untitled course") and return
/// its id.
async fn create_blank(tenant: &Id, title: &str) -> Result<Id, String> {
    let course = blank_course(if title.is_empty() { "Untitled course" } else { title }, "en");
    api::create_course(tenant, &course).await.map(|c| c.id).map_err(|e| e.describe())
}

/// Import a Lectern file; the message says what happened either way.
async fn import_file(tenant: &Id, file: dioxus::html::FileData) -> (bool, String) {
    let text = match file.read_string().await {
        Ok(t) => t,
        Err(err) => return (false, format!("Couldn't read {}: {err}", file.name())),
    };
    match api::import_lectern(tenant, text).await {
        Ok(r) => (true, format!("Imported with {} changes. {} media files still need uploading.", r.notes.len(), r.pending_assets)),
        Err(e) => (false, format!("Import failed: {}", e.describe())),
    }
}

#[component]
pub fn LibraryPage() -> Element {
    let session = use_context::<Session>();
    let nav = navigator();
    let tenant = session.tenant.read().clone();
    let Some(tenant) = tenant else {
        return rsx! { div { class: "studio-empty", "You aren't a member of any organisation yet." } };
    };
    let tid = tenant.id.clone();
    let mut courses = use_resource(move || {
        let tid = tid.clone();
        async move { api::list_courses(&tid).await }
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

    rsx! {
        main { class: "studio-library",
            div { class: "studio-library-head",
                h1 { "Courses" }
                form { class: "studio-inline", onsubmit: create,
                    input { r#type: "text", placeholder: "New course title", "aria-label": "New course title", value: "{title}", oninput: move |e| title.set(e.value()) }
                    button { r#type: "submit", class: "studio-button", "New course" }
                }
                label { class: "studio-button ghost studio-file",
                    "Import Lectern file"
                    input { r#type: "file", accept: ".json,application/json", onchange: import }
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

/// One course: a link into the editor, and a delete button that asks first.
#[component]
fn CourseRow(
    course: podium_api::CourseSummary,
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
