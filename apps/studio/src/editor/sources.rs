//! Editing what slides share: a component, or a slide master.
//!
//! The original opens in the canvas on its own, as the only slide of a
//! scratch course with its own undo. Nothing reaches the real course until
//! Done, which puts the change everywhere the original is used as one undo
//! step. Cancel leaves the course as it was.

use std::sync::Arc;

use dioxus::prelude::*;
use scormcraft_core::schema::{Background, Block, BlockKind, Component, ContainerLayout, Course, Position, Slide};
use scormcraft_core::{Color, Id, Validate};
use scormcraft_edit::{History, Op};

use super::dialog::Dialog;
use super::inspector::{ColorField, Inspector};
use super::ribbon::{insert_picture, MenuItem, Popover, Tool, ToolUpload, SHAPES};
use super::ui::Ui;
use super::{actions, canvas, masters, shortcuts, Doc, SaveState};
use crate::i18n::tr;
use crate::trf;

/// What is being edited on its own.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Component(Id),
    Master(Id),
}

/// [`Source`] without saying which, for the panes to fit themselves to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Component,
    Master,
}

impl Source {
    fn kind(&self) -> SourceKind {
        match self {
            Source::Component(_) => SourceKind::Component,
            Source::Master(_) => SourceKind::Master,
        }
    }
}

/// Where a component's corner sits on the scratch slide: in the middle.
fn origin(course: &Course, c: &Component) -> Position {
    let stage = course.stage_size;
    Position { x: ((stage.width as f64 - c.width) / 2.0).round().max(0.0), y: ((stage.height as f64 - c.height) / 2.0).round().max(0.0) }
}

/// The scratch course `source` is edited in, and the original's name. A
/// component is shown on the background of `on`, the slide it was opened
/// from: light words need a dark slide behind them.
fn scratch(course: &Course, source: &Source, on: Option<&Slide>) -> Option<(Course, String)> {
    let mut out = course.clone();
    let (name, blocks, background) = match source {
        Source::Component(id) => {
            let c = course.components.iter().find(|c| &c.id == id)?;
            let at = origin(course, c);
            let mut blocks = c.blocks.clone();
            for b in &mut blocks {
                b.base.position.x += at.x;
                b.base.position.y += at.y;
            }
            let behind = on.and_then(|s| {
                let master = || course.slide_masters.iter().find(|m| Some(&m.id) == s.base.slide_master_id.as_ref());
                s.base.background.clone().or_else(|| master()?.background.clone())
            });
            (c.name.clone(), blocks, behind)
        }
        Source::Master(id) => {
            let m = course.slide_masters.iter().find(|m| &m.id == id)?;
            // Its blocks are the slide's while it is edited.
            out.slide_masters.retain(|m| &m.id != id);
            (m.name.clone(), m.blocks.clone(), m.background.clone())
        }
    };
    // Not this course: nothing may save it over the real one.
    out.id = Id::new();
    out.branching_paths.clear();
    out.question_pools.clear();
    let mut scene = course.scenes.first()?.clone();
    let mut slide = super::thumbnails::new_slide(&name);
    slide.base.blocks = blocks;
    slide.base.background = background;
    if matches!(source, Source::Component(_)) {
        slide.base.background_stack = on.and_then(|s| s.base.background_stack.clone());
    }
    scene.slides = vec![slide];
    out.scenes = vec![scene];
    Some((out, name))
}

/// Change every instance of `old` so that what it draws stays where it was
/// and keeps its scale, now that the component is `new` and its corner has
/// moved by `dx`, `dy`.
fn refit(course: &mut Course, old: &Component, new: &Component, dx: f64, dy: f64) {
    let mut kept = std::collections::HashSet::new();
    new.blocks.iter().for_each(|b| b.walk(&mut |b| { kept.insert(b.id()); }));
    let fit = |b: &mut Block| {
        if !matches!(&b.kind, BlockKind::ComponentInstance { component_id, .. } if component_id == &old.id) {
            return;
        }
        let (sx, sy) = (b.base.size.width / old.width, b.base.size.height / old.height);
        b.base.position.x += dx * sx;
        b.base.position.y += dy * sy;
        b.base.size.width = (new.width * sx).max(1.0);
        b.base.size.height = (new.height * sy).max(1.0);
        if let BlockKind::ComponentInstance { changes, .. } = &mut b.kind {
            changes.retain(|id, _| kept.contains(id));
        }
    };
    scormcraft_edit::for_each_block_mut(course, &mut |b| fit(b));
}

/// `course` with the edited original from `edited` (a [`scratch`] course) in
/// it, named `name`. `None` when a component has nothing left in it.
fn commit(course: &Course, edited: &Course, source: &Source, name: &str) -> Option<Course> {
    let slide = edited.slides().next()?;
    let mut out = course.clone();
    // Components made while editing come along, and so does a changed theme.
    for c in &edited.components {
        if !out.components.iter().any(|o| o.id == c.id) {
            out.components.push(c.clone());
        }
    }
    let name = name.trim();
    match source {
        Source::Component(id) => {
            let i = out.components.iter().position(|c| &c.id == id)?;
            let old = out.components[i].clone();
            let mut blocks = slide.base.blocks.clone();
            let (left, top, width, height) = super::components::bounds(blocks.iter())?;
            for b in &mut blocks {
                b.base.position.x -= left;
                b.base.position.y -= top;
            }
            let new = Component { id: id.clone(), name: if name.is_empty() { old.name.clone() } else { name.to_owned() }, width, height, blocks };
            let at = origin(course, &old);
            refit(&mut out, &old, &new, left - at.x, top - at.y);
            out.components[i] = new;
        }
        Source::Master(id) => {
            let m = out.slide_masters.iter_mut().find(|m| &m.id == id)?;
            m.blocks = slide.base.blocks.clone();
            m.background = slide.base.background.clone();
            if !name.is_empty() {
                m.name = name.to_owned();
            }
        }
    }
    Some(out)
}

/// Where the original is used, in words.
fn used(course: &Course, source: &Source) -> usize {
    match source {
        Source::Component(id) => super::components::uses(course, id),
        Source::Master(id) => masters::uses(course, id),
    }
}

/// The editor for one component or master, in place of the course's.
#[component]
pub fn SourceEditor(source: Source) -> Element {
    let outer = use_context::<Doc>();
    let mut outer_ui = use_context::<Ui>();
    let start = use_hook(|| scratch(&outer.course.peek(), &source, outer.current_slide().as_ref()));
    let Some((course, name)) = start else {
        // Gone since: back to the course.
        use_effect(move || outer_ui.source.set(None));
        return rsx! {};
    };
    rsx! { SourceCanvas { source, course: Arc::new(course), name } }
}

#[component]
fn SourceCanvas(source: Source, course: Arc<Course>, name: String) -> Element {
    let outer = use_context::<Doc>();
    let mut outer_ui = use_context::<Ui>();
    let slide = course.slides().next().map(|s| s.id().clone()).expect("the scratch course has a slide");
    let kind = source.kind();
    let doc = Doc {
        course: use_signal(|| course.clone()),
        history: use_signal(History::default),
        revision: use_signal(|| 0),
        saved_version: use_signal(|| 0),
        save: use_signal(|| SaveState::Saved),
        slide: use_signal(|| slide),
        layer: use_signal(|| None),
        selection: use_signal(Vec::new),
        tenant: outer.tenant,
        last_error: use_signal(|| None),
        previewing: use_signal(|| false),
        edit_locale: use_signal(|| None),
        source: Some(kind),
        live: None,
    };
    use_context_provider(|| doc);
    let ui = use_context_provider(|| Ui { clipboard: outer_ui.clipboard, spelling: outer_ui.spelling, snap_guides: outer_ui.snap_guides, focus_canvas: Signal::new(true), ..Ui::new() });
    use_context_provider(|| scormcraft_render::components::StatePreview(ui.state_preview));

    let mut name = use_signal(|| name);
    let mut asking = use_signal(|| false);
    let renamed = use_hook(|| name.peek().clone());
    let changed = move || doc.dirty() || *name.peek() != renamed;
    let mut leave = move || {
        outer_ui.focus_canvas.set(true);
        outer_ui.source.set(None);
    };
    let done = {
        let source = source.clone();
        move || {
            let mut last_error = doc.last_error;
            let next = commit(&outer.course.peek(), &doc.course.peek(), &source, &name.peek());
            let Some(next) = next else {
                last_error.set(Some(tr("A component needs at least one object.").into()));
                return;
            };
            if let Err(problems) = next.check() {
                last_error.set(problems.0.first().map(|p| p.to_string()));
                return;
            }
            if next != **outer.course.peek() {
                outer.edit(Op::ReplaceCourse { course: Box::new(next) }, None);
                outer.seal();
            }
            leave();
        }
    };
    let (mut done_key, mut done_click) = (done.clone(), done);
    let uses = used(&outer.course.read(), &source);
    let locale = doc.course.peek().metadata.language.to_string();
    let (l1, l2) = (locale.clone(), locale);
    let empty = doc.current_slide().is_none_or(|s| s.base.blocks.is_empty());
    let can_wrap = !doc.selection.read().is_empty();

    rsx! {
        div {
            class: if super::ribbon::is_office() { "editor office source-editor" } else { "editor source-editor" },
            onkeydown: move |e| {
                let cmd = e.modifiers().meta() || e.modifiers().ctrl();
                match e.key() {
                    Key::Character(c) if cmd && c.eq_ignore_ascii_case("s") => {
                        e.prevent_default();
                        done_key();
                    }
                    // There is no slide show, search or trigger here.
                    Key::F5 | Key::F7 => e.prevent_default(),
                    Key::Character(c) if cmd && ["f", "h", "t"].iter().any(|k| c.eq_ignore_ascii_case(k)) => e.prevent_default(),
                    _ => shortcuts(doc, ui, e),
                }
            },
            header { class: "source-bar",
                div { class: "source-title",
                    label {
                        span { if kind == SourceKind::Component { {tr("Component")} } else { {tr("Slide master")} } }
                        input { r#type: "text", value: "{name}", maxlength: "100", oninput: move |e| name.set(e.value()), onkeydown: move |e| e.stop_propagation() }
                    }
                    small { class: "studio-muted",
                        if kind == SourceKind::Component {
                            {trf!("Done changes every copy in the course ({count}).", count = uses)}
                        } else {
                            {trf!("Done changes every slide that uses it ({count}).", count = uses)}
                        }
                    }
                }
                div { class: "tool-cluster", role: "toolbar", "aria-label": tr("Insert"),
                    Tool { icon: "undo", title: tr("Undo"), disabled: !doc.history.read().can_undo(), onclick: move |_| doc.undo() }
                    Tool { icon: "redo", title: tr("Redo"), disabled: !doc.history.read().can_redo(), onclick: move |_| doc.redo() }
                    Tool { icon: "text", title: tr("Add a text box"), onclick: move |_| actions::insert_block(doc, actions::new_text(&l1, "<p>New text</p>", actions::TEXT_FONT_SIZE), actions::TEXT_SIZE) }
                    Popover { icon: "shapes", title: tr("Add a shape"),
                        div { class: "popover-grid",
                            for (shape , icon , label) in SHAPES {
                                MenuItem { key: "{icon}", icon, label: tr(label), onclick: move |_| actions::insert_block(doc, actions::new_shape(shape), actions::SHAPE_SIZE) }
                            }
                        }
                    }
                    ToolUpload { icon: "picture", title: tr("Add a picture"), accept: "image/*", on_pick: move |e| insert_picture(doc, e) }
                    Tool { icon: "button", title: tr("Add a button"), onclick: move |_| actions::insert_block(doc, actions::new_button(&l2), actions::BUTTON_SIZE) }
                    Popover { icon: "layout-row", title: tr("Add a row, column or grid, or wrap the selection in one"),
                        MenuItem { icon: "layout-row", label: tr("Row"), onclick: move |_| actions::insert_container(doc, ContainerLayout::Row) }
                        MenuItem { icon: "layout-column", label: tr("Column"), onclick: move |_| actions::insert_container(doc, ContainerLayout::Column) }
                        MenuItem { icon: "layout-grid", label: tr("Grid"), onclick: move |_| actions::insert_container(doc, ContainerLayout::Grid) }
                        MenuItem { icon: "layout-row", label: tr("Wrap selection in row"), disabled: !can_wrap, onclick: move |_| actions::wrap_selection(doc, ContainerLayout::Row) }
                        MenuItem { icon: "layout-column", label: tr("Wrap selection in column"), disabled: !can_wrap, onclick: move |_| actions::wrap_selection(doc, ContainerLayout::Column) }
                    }
                }
                span { class: "studio-spacer" }
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| if changed() { asking.set(true) } else { leave() }, {tr("Cancel")} }
                button { r#type: "button", class: "studio-button", disabled: empty && kind == SourceKind::Component, onclick: move |_| done_click(), {tr("Done")} }
            }
            if let Some(m) = (doc.last_error)() {
                p { class: "studio-error source-error", role: "alert", "{m}" }
            }
            div { class: "editor-main",
                div { class: "editor-center", canvas::Canvas {} }
                div { class: "source-format", Inspector {} }
            }
            if asking() {
                Dialog { title: tr("Discard your changes?"), on_close: move |_| asking.set(false),
                    p { {tr("The changes you made here won’t reach the course.")} }
                    div { class: "dialog-actions",
                        button { r#type: "button", class: "studio-button ghost", onclick: move |_| asking.set(false), {tr("Keep editing")} }
                        button { r#type: "button", class: "studio-button danger", onclick: move |_| leave(), {tr("Discard")} }
                    }
                }
            }
        }
    }
}

/// The Format pane with nothing selected: what the original itself has.
#[component]
pub fn SourcePanel(kind: SourceKind, slide: Slide) -> Element {
    let doc = use_context::<Doc>();
    match kind {
        SourceKind::Component => rsx! { p { class: "studio-muted", {tr("Select an object to change it. The component is as big as what is in it.")} } },
        SourceKind::Master => rsx! {
            h2 { class: "studio-panel-title", {tr("Slide master")} }
            section { class: "studio-section",
                ColorField {
                    label: tr("Background"),
                    value: slide.base.background.as_ref().and_then(|b| b.color.clone()),
                    on_change: move |c: Option<Color>| actions::patch_slide(doc, "background.color", |s| s.base.background.get_or_insert_with(Background::default).color = c),
                    on_done: move |_| doc.seal(),
                }
                p { class: "studio-muted", {tr("A slide with a background of its own keeps it.")} }
            }
        },
    }
}

/// Slides > Slide Master: the course's masters, what uses them, and a new
/// one from the slide on screen or from nothing.
#[component]
pub fn MastersDialog() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let course = doc.course.read().clone();
    let Some(slide) = doc.current_slide() else { return rsx! {} };
    let on_slide = slide.base.slide_master_id.clone();
    let mut edit = move |id: Id| {
        ui.masters_dialog.set(false);
        ui.source.set(Some(Source::Master(id)));
    };
    let sid = slide.id().clone();
    rsx! {
        Dialog { title: tr("Slide masters"), wide: true, on_close: move |_| ui.masters_dialog.set(false),
            p { class: "studio-muted", {tr("A master draws its blocks (a logo, a footer) and background behind every slide that uses it.")} }
            if course.slide_masters.is_empty() {
                p { {tr("This course has no masters yet.")} }
            }
            ul { class: "masters-list",
                for m in course.slide_masters.iter().cloned() {
                    li { key: "{m.id}",
                        div {
                            strong { "{m.name}" }
                            small { class: "studio-muted", {trf!("Slides using it: {count}", count = masters::uses(&course, &m.id))} }
                        }
                        label { class: "studio-check",
                            input { r#type: "checkbox", checked: on_slide.as_ref() == Some(&m.id),
                                onchange: { let id = m.id.clone(); move |e: FormEvent| {
                                    let master = e.checked().then(|| id.clone());
                                    actions::patch_slide(doc, "slideMasterId", |s| s.base.slide_master_id = master);
                                    doc.seal();
                                } } }
                            {tr("On this slide")}
                        }
                        button { r#type: "button", class: "studio-button small ghost", "aria-label": trf!("Edit {name}", name = m.name), onclick: { let id = m.id.clone(); move |_| edit(id.clone()) }, {tr("Edit")} }
                        button { r#type: "button", class: "studio-button small ghost", onclick: { let id = m.id.clone(); move |_| masters::use_everywhere(doc, &id) }, {tr("Use on every slide")} }
                        button { r#type: "button", class: "studio-button small ghost", "aria-label": trf!("Delete {name}", name = m.name), onclick: { let id = m.id.clone(); move |_| masters::delete_master(doc, &id) }, {tr("Delete")} }
                    }
                }
            }
            div { class: "dialog-actions",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| if let Some(id) = masters::make_master(doc, None) { edit(id) }, {tr("New blank master")} }
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| if let Some(id) = masters::make_master(doc, Some(&sid)) { edit(id) }, {tr("New master from this slide")} }
                button { r#type: "button", class: "studio-button", onclick: move |_| ui.masters_dialog.set(false), {tr("Close")} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id(n: u8) -> Id {
        Id::try_from(format!("{n:08x}-0000-4000-8000-000000000000")).unwrap()
    }

    fn shape(n: u8, x: f64, y: f64, w: f64) -> serde_json::Value {
        json!({ "id": id(n), "type": "shape", "shape": "rectangle", "position": { "x": x, "y": y }, "size": { "width": w, "height": 100 } })
    }

    fn course() -> Course {
        serde_json::from_value(json!({
            "id": id(1), "metadata": { "title": { "en": "T" }, "language": "en" },
            "components": [{ "id": id(5), "name": "Card", "width": 200, "height": 100, "blocks": [shape(6, 0.0, 0.0, 200.0)] }],
            "slideMasters": [{ "id": id(7), "name": "Frame", "blocks": [shape(8, 0.0, 0.0, 50.0)] }],
            "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "One", "type": "content", "slideMasterId": id(7),
                "blocks": [{ "id": id(4), "type": "component-instance", "componentId": id(5), "position": { "x": 300, "y": 50 }, "size": { "width": 400, "height": 200 } }] }] }]
        }))
        .unwrap()
    }

    #[test]
    fn nothing_changes_when_nothing_is_edited() {
        let c = course();
        for (s, name) in [(Source::Component(id(5)), "Card"), (Source::Master(id(7)), "Frame")] {
            let (tmp, n) = scratch(&c, &s, c.slides().next()).unwrap();
            assert_eq!(n, name);
            assert!(tmp.check().is_ok(), "{:?}", tmp.check());
            assert_ne!(tmp.id, c.id);
            assert_eq!(commit(&c, &tmp, &s, &n).unwrap(), c);
        }
    }

    #[test]
    fn a_bigger_component_grows_its_instances_around_what_they_drew() {
        let c = course();
        let s = Source::Component(id(5));
        let (mut tmp, _) = scratch(&c, &s, c.slides().next()).unwrap();
        // A second shape, 50 to the left of the first and as wide.
        let mut left = tmp.slides().next().unwrap().base.blocks[0].clone();
        left.base.id = id(9);
        left.base.position.x -= 50.0;
        tmp.scenes[0].slides[0].base.blocks.push(left);
        let next = commit(&c, &tmp, &s, " Wide card ").unwrap();
        let card = &next.components[0];
        assert_eq!((card.name.as_str(), card.width, card.height), ("Wide card", 250.0, 100.0));
        assert_eq!(card.blocks[0].base.position.x, 50.0);
        // Drawn at twice the size: the first shape is still at 300.
        let inst = &next.scenes[0].slides[0].base.blocks[0].base;
        assert_eq!((inst.position.x, inst.position.y, inst.size.width, inst.size.height), (200.0, 50.0, 500.0, 200.0));
        assert!(next.check().is_ok());
    }

    #[test]
    fn a_component_cannot_be_emptied_or_hold_itself() {
        let c = course();
        let s = Source::Component(id(5));
        let (mut tmp, name) = scratch(&c, &s, c.slides().next()).unwrap();
        let mut inside = c.scenes[0].slides[0].base.blocks[0].clone();
        inside.base.id = id(9);
        tmp.scenes[0].slides[0].base.blocks.push(inside);
        assert!(commit(&c, &tmp, &s, &name).unwrap().check().is_err());
        tmp.scenes[0].slides[0].base.blocks.clear();
        assert!(commit(&c, &tmp, &s, &name).is_none());
    }

    #[test]
    fn a_master_takes_its_blocks_and_background() {
        let c = course();
        let s = Source::Master(id(7));
        let (mut tmp, name) = scratch(&c, &s, c.slides().next()).unwrap();
        let slide = &mut tmp.scenes[0].slides[0].base;
        slide.blocks[0].base.position.x = 40.0;
        slide.background = serde_json::from_value(json!({ "color": "#112233" })).unwrap();
        let next = commit(&c, &tmp, &s, &name).unwrap();
        let m = &next.slide_masters[0];
        assert_eq!(m.blocks[0].base.position.x, 40.0);
        assert_eq!(m.background.as_ref().unwrap().color.as_ref().unwrap().as_str(), "#112233");
        assert_eq!(next.scenes, c.scenes);
    }
}
