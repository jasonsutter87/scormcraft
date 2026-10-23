//! Scenes and slides: select, add, duplicate, reorder, rename, delete.

use dioxus::prelude::*;
use podium_core::schema::{Scene, Slide, SlideKind};
use podium_core::Id;
use podium_edit::{slide_with_fresh_ids, Op};

use super::Doc;

fn new_slide(name: &str) -> Slide {
    serde_json::from_value(serde_json::json!({ "id": Id::new().to_string(), "name": name, "type": "content" }))
        .expect("slide template")
}

/// A multiple-choice question slide, ready to edit.
fn new_quiz_slide(locale: &str) -> Slide {
    serde_json::from_value(serde_json::json!({
        "id": Id::new().to_string(), "name": "Question", "type": "quiz",
        "question": {
            "id": Id::new().to_string(), "type": "multiple-choice",
            "prompt": { (locale): "New question" },
            "choices": [
                { "id": Id::new().to_string(), "text": { (locale): "Correct answer" }, "correct": true },
                { "id": Id::new().to_string(), "text": { (locale): "Wrong answer" } }
            ]
        }
    }))
    .expect("quiz template")
}

/// Insert `slide` after the selected one and select it.
fn add(mut doc: Doc, slide: Slide) {
    let Some((scene, index)) = after_current(&doc) else { return };
    let id = slide.id().clone();
    if doc.edit(Op::InsertSlide { scene, index, slide }, None) {
        doc.slide.set(id);
        doc.select(vec![]);
    }
}

/// (scene id, index) just after the selected slide.
fn after_current(doc: &Doc) -> Option<(Id, usize)> {
    let course = doc.course.read();
    let current = doc.slide.read();
    course.scenes.iter().find_map(|s| {
        s.slides.iter().position(|sl| sl.id() == &*current).map(|i| (s.id.clone(), i + 1))
    })
}

/// A new scene after the last one, holding one empty slide.
fn new_scene(number: usize) -> Scene {
    Scene {
        id: Id::new(),
        name: format!("Scene {number}"),
        description: None,
        slides: vec![new_slide("Slide 1")],
        transition: None,
        background: None,
        locked: false,
        position: None,
    }
}

/// Append a scene and open its slide.
fn add_scene(mut doc: Doc) {
    let n = doc.course.read().scenes.len();
    let scene = new_scene(n + 1);
    let first = scene.slides[0].id().clone();
    if doc.edit(Op::InsertScene { index: n, scene }, None) {
        doc.slide.set(first);
    }
}

fn open_slide(mut doc: Doc, id: Id) {
    doc.slide.set(id);
    doc.select(vec![]);
}

/// Insert a copy with fresh ids after the original, and open it.
fn duplicate_slide(mut doc: Doc, slide: &Slide, scene: Id, index: usize) {
    let mut copy = slide_with_fresh_ids(slide);
    copy.base.name = format!("{} copy", slide.base.name);
    let new_id = copy.id().clone();
    if doc.edit(Op::InsertSlide { scene, index: index + 1, slide: copy }, None) {
        doc.slide.set(new_id);
    }
}

fn delete_slide(doc: Doc, id: Id) {
    if doc.edit(Op::RemoveSlide { id }, None) {
        doc.fix_selection();
    }
}

fn rename_slide(doc: Doc, slide: &Slide, name: String) {
    let mut s = slide.clone();
    s.base.name = name;
    doc.edit(Op::ReplaceSlide { slide: s }, None);
}

/// The letter shown next to a slide's number for its type; none for content.
fn kind_badge(kind: &SlideKind) -> &'static str {
    match kind {
        SlideKind::Content => "",
        SlideKind::Quiz { .. } => "Q",
        SlideKind::QuizPool { .. } => "P",
        SlideKind::Results { .. } => "R",
    }
}

#[component]
pub fn Outline() -> Element {
    let doc = use_context::<Doc>();
    let course = doc.course.read().clone();
    let current = doc.slide.read().clone();
    let locale = course.metadata.language.to_string();

    rsx! {
        nav { class: "studio-outline", "aria-label": "Slides",
            div { class: "studio-outline-actions",
                button { r#type: "button", class: "studio-button small", onclick: move |_| add(doc, new_slide("New slide")), "+ Slide" }
                button { r#type: "button", class: "studio-button small ghost", onclick: move |_| add(doc, new_quiz_slide(&locale)), "+ Question" }
                button { r#type: "button", class: "studio-button small ghost", onclick: move |_| add_scene(doc), "+ Scene" }
            }
            for scene in course.scenes.iter() {
                SceneSection { key: "{scene.id}", scene: scene.clone(), current: current.clone() }
            }
        }
    }
}

/// A scene's name (double-click to rename) and its slides.
#[component]
fn SceneSection(scene: Scene, current: Id) -> Element {
    let doc = use_context::<Doc>();
    let mut renaming = use_signal(|| false);
    let id = scene.id.clone();
    rsx! {
        section { class: "studio-scene",
            if renaming() {
                RenameField {
                    value: scene.name.clone(),
                    on_done: move |name: Option<String>| {
                        if let Some(name) = name { doc.edit(Op::RenameScene { id: id.clone(), name }, None); }
                        renaming.set(false);
                    },
                }
            } else {
                h2 { ondoubleclick: move |_| renaming.set(true), title: "Double-click to rename", "{scene.name}" }
            }
            ol {
                for (i, slide) in scene.slides.iter().enumerate() {
                    SlideRow {
                        key: "{slide.id()}",
                        slide: slide.clone(),
                        scene: scene.id.clone(),
                        index: i,
                        count: scene.slides.len(),
                        selected: slide.id() == &current,
                    }
                }
            }
        }
    }
}

#[component]
fn SlideRow(slide: Slide, scene: Id, index: usize, count: usize, selected: bool) -> Element {
    let doc = use_context::<Doc>();
    let mut renaming = use_signal(|| false);
    let id = slide.id().clone();
    let kind = kind_badge(&slide.kind);

    rsx! {
        li { class: if selected { "studio-slide selected" } else { "studio-slide" },
            if renaming() {
                RenameField {
                    value: slide.base.name.clone(),
                    on_done: { let slide = slide.clone(); move |name: Option<String>| {
                        if let Some(name) = name { rename_slide(doc, &slide, name) }
                        renaming.set(false);
                    } },
                }
            } else {
                button {
                    r#type: "button",
                    class: "studio-slide-name",
                    "aria-current": if selected { "true" } else { "false" },
                    onclick: move |_| open_slide(doc, id.clone()),
                    ondoubleclick: move |_| renaming.set(true),
                    span { class: "studio-slide-num", "{index + 1}" }
                    if !kind.is_empty() { span { class: "studio-slide-kind", "{kind}" } }
                    "{slide.base.name}"
                }
            }
            if selected {
                SlideTools { slide: slide.clone(), scene, index, count }
            }
        }
    }
}

/// Move, duplicate and delete buttons for the selected slide.
#[component]
fn SlideTools(slide: Slide, scene: Id, index: usize, count: usize) -> Element {
    let doc = use_context::<Doc>();
    let id = slide.id().clone();
    let mv = {
        let (id, scene) = (id.clone(), scene.clone());
        move |to: usize| {
            doc.edit(Op::MoveSlide { id: id.clone(), scene: scene.clone(), index: to }, None);
        }
    };
    let (mv_up, mv_down) = (mv.clone(), mv);
    rsx! {
        div { class: "studio-slide-tools",
            button { r#type: "button", title: "Move up", "aria-label": "Move slide up", disabled: index == 0, onclick: move |_| mv_up(index - 1), "↑" }
            button { r#type: "button", title: "Move down", "aria-label": "Move slide down", disabled: index + 1 >= count, onclick: move |_| mv_down(index + 1), "↓" }
            button {
                r#type: "button", title: "Duplicate", "aria-label": "Duplicate slide",
                onclick: move |_| duplicate_slide(doc, &slide, scene.clone(), index),
                "⧉"
            }
            button {
                r#type: "button", title: "Delete", "aria-label": "Delete slide",
                disabled: count <= 1,
                onclick: move |_| delete_slide(doc, id.clone()),
                "✕"
            }
        }
    }
}

/// An inline text field: Enter or blur commits, Escape cancels.
#[component]
pub fn RenameField(value: String, on_done: EventHandler<Option<String>>) -> Element {
    let mut text = use_signal(|| value.clone());
    let commit = move || {
        let t = text().trim().to_owned();
        on_done.call(if t.is_empty() { None } else { Some(t) });
    };
    rsx! {
        input {
            class: "studio-rename",
            r#type: "text",
            value: "{text}",
            autofocus: true,
            "aria-label": "Name",
            oninput: move |e| text.set(e.value()),
            onkeydown: move |e| {
                e.stop_propagation();
                match e.key() {
                    Key::Enter => commit(),
                    Key::Escape => on_done.call(None),
                    _ => {}
                }
            },
            onblur: move |_| commit(),
        }
    }
}
