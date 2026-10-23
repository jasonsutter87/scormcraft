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
    let mut confirm_delete = use_signal(|| None::<Id>);

    let tid = tenant.id.clone();
    let create = move |e: FormEvent| {
        let tid = tid.clone();
        async move {
            e.prevent_default();
            let name = title().trim().to_owned();
            let course = blank_course(if name.is_empty() { "Untitled course" } else { &name }, "en");
            match api::create_course(&tid, &course).await {
                Ok(c) => {
                    nav.push(Route::Editor { id: c.id.to_string() });
                }
                Err(e) => message.set(Some(e.describe())),
            }
        }
    };

    let tid = tenant.id.clone();
    let import = move |e: FormEvent| {
        let tid = tid.clone();
        async move {
            let Some(file) = e.files().into_iter().next() else { return };
            let text = match file.read_string().await {
                Ok(t) => t,
                Err(err) => return message.set(Some(format!("Couldn't read {}: {err}", file.name()))),
            };
            match api::import_lectern(&tid, text).await {
                Ok(r) => {
                    message.set(Some(format!("Imported with {} changes. {} media files still need uploading.", r.notes.len(), r.pending_assets)));
                    courses.restart();
                }
                Err(e) => message.set(Some(format!("Import failed: {}", e.describe()))),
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
                            li { key: "{c.id}",
                                Link { class: "studio-course", to: Route::Editor { id: c.id.to_string() },
                                    strong { "{c.title}" }
                                    span { class: "studio-muted", "{c.slide_count} slides · revision {c.revision} · {updated(&c)}" }
                                }
                                if confirm_delete() == Some(c.id.clone()) {
                                    button {
                                        r#type: "button",
                                        class: "studio-button danger",
                                        onclick: {
                                            let (tid, id) = (tenant.id.clone(), c.id.clone());
                                            move |_| {
                                                let (tid, id) = (tid.clone(), id.clone());
                                                async move {
                                                    if let Err(e) = api::delete_course(&tid, &id).await {
                                                        message.set(Some(e.describe()));
                                                    }
                                                    confirm_delete.set(None);
                                                    courses.restart();
                                                }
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
                                        onclick: { let id = c.id.clone(); move |_| confirm_delete.set(Some(id.clone())) },
                                        "Delete"
                                    }
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}
