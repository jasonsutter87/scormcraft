//! The slide canvas: the player's own renderer in editing mode, with an
//! overlay that handles selection, moving and resizing. While the
//! timeline's playhead is set, it shows the slide at that moment.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use podium_core::schema::{Block, Position, Size, StageSize};
use podium_core::Id;
use podium_edit::{find_block, Op};
use podium_render::components::{Env, Stage, View};
use podium_render::css::BaseUrl;

use super::actions::{self, Arrange};
use super::icons::Icon;
use super::layers;
use super::ui::{Ui, Zoom};
use super::Doc;

/// Smallest size a resize can produce, in stage pixels.
const MIN_SIZE: f64 = 4.0;
/// Arrow-key nudge, and with Shift, in stage pixels.
const NUDGE: f64 = 1.0;
const NUDGE_FAR: f64 = 10.0;
/// Margin kept around the stage when fitting it to the canvas, in screen
/// pixels, and the zoom range.
const FIT_MARGIN: f64 = 48.0;
const MIN_ZOOM: f64 = 0.1;
const MAX_ZOOM: f64 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Handle {
    N,
    S,
    E,
    W,
    Ne,
    Nw,
    Se,
    Sw,
}

impl Handle {
    const ALL: [Handle; 8] = [Handle::Nw, Handle::N, Handle::Ne, Handle::E, Handle::Se, Handle::S, Handle::Sw, Handle::W];

    fn class(self) -> &'static str {
        match self {
            Handle::N => "n",
            Handle::S => "s",
            Handle::E => "e",
            Handle::W => "w",
            Handle::Ne => "ne",
            Handle::Nw => "nw",
            Handle::Se => "se",
            Handle::Sw => "sw",
        }
    }

    /// Which edges this handle moves: (left, top, right, bottom).
    fn edges(self) -> (bool, bool, bool, bool) {
        match self {
            Handle::N => (false, true, false, false),
            Handle::S => (false, false, false, true),
            Handle::E => (false, false, true, false),
            Handle::W => (true, false, false, false),
            Handle::Ne => (false, true, true, false),
            Handle::Nw => (true, true, false, false),
            Handle::Se => (false, false, true, true),
            Handle::Sw => (true, false, false, true),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum DragKind {
    Move,
    Resize(Handle),
}

#[derive(Debug, Clone, PartialEq)]
struct Drag {
    kind: DragKind,
    start: (f64, f64),
    originals: Vec<Block>,
    key: String,
}

fn resized(b: &Block, h: Handle, dx: f64, dy: f64) -> Block {
    let (l, t, r, btm) = h.edges();
    let (mut x0, mut y0) = (b.base.position.x, b.base.position.y);
    let (mut x1, mut y1) = (x0 + b.base.size.width, y0 + b.base.size.height);
    if l { x0 = (x0 + dx).min(x1 - MIN_SIZE); }
    if r { x1 = (x1 + dx).max(x0 + MIN_SIZE); }
    if t { y0 = (y0 + dy).min(y1 - MIN_SIZE); }
    if btm { y1 = (y1 + dy).max(y0 + MIN_SIZE); }
    let mut b = b.clone();
    b.base.position = Position { x: x0.round(), y: y0.round() };
    b.base.size = Size { width: (x1 - x0).round().max(MIN_SIZE), height: (y1 - y0).round().max(MIN_SIZE) };
    b
}

/// The zoom that fits the stage in a canvas of `width` x `height`.
fn fit_scale(width: f64, height: f64, stage: StageSize) -> f64 {
    let s = ((width - FIT_MARGIN) / stage.width as f64).min((height - FIT_MARGIN) / stage.height as f64);
    s.clamp(MIN_ZOOM, MAX_ZOOM)
}

/// Whether any of `updated` differs from that block as it is now.
fn changed(doc: Doc, updated: &[Block]) -> bool {
    let course = doc.course.peek();
    updated.iter().any(|u| find_block(&course, u.id()) != Some(u))
}

/// Apply a drag that has moved `(dx, dy)` stage pixels from where it began.
fn drag_to(doc: Doc, d: &Drag, dx: f64, dy: f64) {
    let updated: Vec<Block> = d
        .originals
        .iter()
        .map(|b| match d.kind {
            DragKind::Move => actions::moved(b, dx, dy),
            DragKind::Resize(h) => resized(b, h, dx, dy),
        })
        .collect();
    if changed(doc, &updated) {
        let ops = updated.into_iter().map(|block| Op::ReplaceBlock { block }).collect();
        doc.edit(Op::Batch { ops }, Some(&d.key));
    }
}

#[component]
pub fn Canvas() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let tenant = doc.tenant.read().clone();
    let mut view = use_signal(View::default);
    use_context_provider(|| Env {
        course: doc.course,
        assets: BaseUrl(crate::api::media_base(&tenant)),
        locale: doc.course.peek().metadata.language.to_string(),
        view,
        emit: Callback::new(|_| {}),
        editing: true,
    });
    // Follow the timeline's playhead: the slide at that moment, or at rest.
    // Paint the layer being edited and any others whose eye is on; a layer
    // being edited shares the playhead with its own timeline.
    use_effect(move || {
        let p = (ui.playhead)();
        let active = doc.active_layer();
        let shown = doc.current_slide().map(|s| layers::shown_layers(&s, active.as_ref(), &(ui.layer_eyes)())).unwrap_or_default();
        let layer_ms = p.zip(active).into_iter().map(|(t, l)| (l, t)).collect();
        let next = View { slide_ms: p.unwrap_or(0.0), timed: p.is_some(), layers: shown, layer_ms, ..View::default() };
        if *view.peek() != next {
            view.set(next);
        }
    });
    // Forget a layer that is no longer the slide's, so coming back to a
    // slide doesn't resume editing a layer from long ago.
    use_effect(move || {
        let mut layer = doc.layer;
        if layer.read().is_some() && doc.active_layer().is_none() {
            layer.set(None);
        }
    });
    let mut area = use_signal(|| (0.0f64, 0.0f64));
    let mut drag = use_signal(|| None::<Drag>);
    let mut menu = use_signal(|| None::<(f64, f64)>);
    let stage = doc.course.read().stage_size;
    let (w, h) = area();
    let scale = match (ui.zoom)() {
        Zoom::Fit => fit_scale(w, h, stage),
        Zoom::Percent(p) => (p as f64 / 100.0).clamp(MIN_ZOOM, MAX_ZOOM),
    };
    // Every hook runs before any early return, so their order never changes.
    use_effect(use_reactive!(|scale| ui.painted_zoom.set(scale)));

    let Some(slide) = doc.current_slide() else {
        return rsx! { main { class: "canvas", "No slide selected." } };
    };
    let selection: BTreeSet<Id> = doc.selection.read().iter().cloned().collect();
    // The blocks being edited: the slide's, or those of the active layer.
    let active = doc.active_layer();
    let blocks = layers::edit_blocks(&slide, active.as_ref());
    let single = (selection.len() == 1).then(|| blocks.iter().find(|b| selection.contains(b.id())).cloned()).flatten();
    let layer_name = active.as_ref().and_then(|id| slide.base.layers.iter().find(|l| &l.id == id)).map(|l| l.name.clone());

    let on_move = move |e: PointerEvent| {
        let Some(d) = drag.peek().clone() else { return };
        let p = e.client_coordinates();
        drag_to(doc, &d, (p.x - d.start.0) / scale, (p.y - d.start.1) / scale);
    };
    let end_drag = move |_| {
        if drag.peek().is_some() {
            drag.set(None);
            doc.seal();
        }
    };

    rsx! {
        main {
            class: "canvas",
            tabindex: "0",
            "aria-label": "Slide canvas",
            onkeydown: move |e: KeyboardEvent| canvas_keys(ui, doc, e),
            onresize: move |e| {
                if let Ok(size) = e.get_content_box_size() {
                    area.set((size.width, size.height));
                }
            },
            onpointermove: on_move,
            onpointerup: end_drag,
            onpointerleave: end_drag,
            onclick: move |_| menu.set(None),
            div {
                class: "canvas-scaler",
                style: "width:{stage.width as f64 * scale}px;height:{stage.height as f64 * scale}px;",
                div {
                    style: "position:relative;transform:scale({scale});transform-origin:0 0;width:{stage.width}px;height:{stage.height}px;",
                    div { class: if layer_name.is_some() { "canvas-stage editing-layer" } else { "canvas-stage" }, style: "pointer-events:none;",
                        Stage { slide_id: slide.id().clone() }
                    }
                    if let Some(prompt) = question_prompt(&slide) {
                        div { class: "canvas-question",
                            strong { "Question" }
                            span { "{prompt}" }
                            span { class: "studio-muted", "Learners answer in the player's question panel. Edit it in the Format pane." }
                        }
                    }
                    div {
                        class: "canvas-overlay",
                        onpointerdown: move |_| { menu.set(None); doc.select(vec![]) },
                        for block in blocks.iter() {
                            HitBox { key: "{block.id()}", block: block.clone(), selected: selection.contains(block.id()), drag, scale, menu }
                        }
                        if let Some(b) = single {
                            ResizeHandles { block: b, drag, scale }
                        }
                    }
                }
            }
            if let Some(name) = &layer_name {
                div { class: "canvas-layer-bar",
                    Icon { name: "layers", size: 16 }
                    span { "Editing layer " strong { "{name}" } }
                    button { r#type: "button", onclick: move |_| doc.edit_layer(None), "Back to base layer" }
                }
            }
            if let Some((x, y)) = menu() {
                BlockMenu { x, y, on_close: move |_| menu.set(None) }
            }
        }
    }
}

/// The eight resize handles of the one selected block.
#[component]
fn ResizeHandles(block: Block, drag: Signal<Option<Drag>>, scale: f64) -> Element {
    rsx! {
        for h in Handle::ALL {
            div {
                key: "{h.class()}",
                class: "canvas-handle {h.class()}",
                style: "{handle_style(&block, h, scale)}",
                onpointerdown: {
                    let b = block.clone();
                    move |e: PointerEvent| {
                        e.stop_propagation();
                        let p = e.client_coordinates();
                        drag.set(Some(Drag { kind: DragKind::Resize(h), start: (p.x, p.y), originals: vec![b.clone()], key: format!("resize-{}", b.id()) }));
                    }
                },
            }
        }
    }
}

/// The prompt of a question slide, shown on the canvas so the slide
/// isn't blank while editing.
fn question_prompt(slide: &podium_core::schema::Slide) -> Option<String> {
    match &slide.kind {
        podium_core::schema::SlideKind::Quiz { question } => {
            Some(podium_render::html::plain(question.base.prompt.0.values().next().map(String::as_str).unwrap_or("")))
        }
        podium_core::schema::SlideKind::QuizPool { .. } => Some("Drawn from a question pool".into()),
        _ => None,
    }
}

/// Handles stay the same size on screen at any zoom.
fn handle_style(b: &Block, h: Handle, scale: f64) -> String {
    let size = 8.0 / scale;
    let (x0, y0) = (b.base.position.x, b.base.position.y);
    let (w, hh) = (b.base.size.width, b.base.size.height);
    let (l, t, r, btm) = h.edges();
    let x = if l { x0 } else if r { x0 + w } else { x0 + w / 2.0 };
    let y = if t { y0 } else if btm { y0 + hh } else { y0 + hh / 2.0 };
    format!("left:{}px;top:{}px;width:{size}px;height:{size}px;border-width:{}px;", x - size / 2.0, y - size / 2.0, 1.0 / scale)
}

/// The selection after pressing on `id`: shift toggles it, a plain press
/// selects only it unless it is already part of the selection.
fn select_on_press(current: &[Id], id: &Id, shift: bool) -> Vec<Id> {
    let mut sel = current.to_vec();
    if shift {
        if let Some(i) = sel.iter().position(|x| x == id) { sel.remove(i); } else { sel.push(id.clone()); }
    } else if !sel.contains(id) {
        sel = vec![id.clone()];
    }
    sel
}

/// Undo key for one drag or nudge of `ids`: moving a different selection
/// is a different undo step.
fn selection_key(prefix: &str, ids: &[Id]) -> String {
    format!("{prefix}-{}", ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","))
}

#[component]
fn HitBox(block: Block, selected: bool, drag: Signal<Option<Drag>>, scale: f64, menu: Signal<Option<(f64, f64)>>) -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let b = &block.base;
    let style = format!(
        "left:{}px;top:{}px;width:{}px;height:{}px;transform:rotate({}deg);outline-width:{}px;",
        b.position.x, b.position.y, b.size.width, b.size.height, b.rotation, 1.5 / scale
    );
    let label = b.name.clone().unwrap_or_else(|| block.kind.type_name().to_owned());
    let locked = b.locked;
    let id = block.id().clone();
    let menu_id = id.clone();
    rsx! {
        div {
            class: if selected { "canvas-hit selected" } else { "canvas-hit" },
            style: "{style}",
            title: "{label}",
            onpointerdown: move |e: PointerEvent| {
                e.stop_propagation();
                let mut menu = menu;
                menu.set(None);
                if e.trigger_button() == Some(dioxus::html::input_data::MouseButton::Secondary) {
                    return;
                }
                let sel = select_on_press(&doc.selection.peek(), &id, e.modifiers().shift());
                doc.select(sel.clone());
                if locked { return; }
                // Locked blocks in the selection stay put.
                let originals = actions::selected_blocks(doc).into_iter().filter(|b| !b.base.locked).collect();
                let p = e.client_coordinates();
                drag.set(Some(Drag { kind: DragKind::Move, start: (p.x, p.y), originals, key: selection_key("move", &sel) }));
            },
            ondoubleclick: move |_| ui.format_pane.set(true),
            oncontextmenu: move |e: MouseEvent| {
                e.prevent_default();
                e.stop_propagation();
                if !doc.selection.peek().contains(&menu_id) {
                    doc.select(vec![menu_id.clone()]);
                }
                let p = e.client_coordinates();
                let mut menu = menu;
                menu.set(Some((p.x, p.y)));
            },
        }
    }
}

/// Right-click commands for the selection.
#[component]
fn BlockMenu(x: f64, y: f64, on_close: EventHandler<()>) -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let one = doc.selection.read().len() == 1;
    let can_paste = !ui.clipboard.read().is_empty();
    let run = move |f: &dyn Fn()| {
        f();
        on_close.call(());
    };
    rsx! {
        div { class: "context-menu", role: "menu", style: "position:fixed;left:{x}px;top:{y}px;",
            onpointerdown: move |e| e.stop_propagation(),
            onclick: move |e| e.stop_propagation(),
            button { r#type: "button", role: "menuitem", onclick: move |_| run(&|| actions::cut(ui, doc)), "Cut" }
            button { r#type: "button", role: "menuitem", onclick: move |_| run(&|| actions::copy(ui, doc)), "Copy" }
            button { r#type: "button", role: "menuitem", disabled: !can_paste, onclick: move |_| run(&|| actions::paste(ui, doc)), "Paste" }
            button { r#type: "button", role: "menuitem", onclick: move |_| run(&|| actions::duplicate(doc)), "Duplicate" }
            button { r#type: "button", role: "menuitem", onclick: move |_| run(&|| actions::delete_selected(doc)), "Delete" }
            hr {}
            button { r#type: "button", role: "menuitem", disabled: !one, onclick: move |_| run(&|| actions::arrange(doc, Arrange::Front)), "Bring to Front" }
            button { r#type: "button", role: "menuitem", disabled: !one, onclick: move |_| run(&|| actions::arrange(doc, Arrange::Back)), "Send to Back" }
            hr {}
            button { r#type: "button", role: "menuitem", onclick: move |_| { ui.format_pane.set(true); on_close.call(()); }, "Format…" }
        }
    }
}

fn canvas_keys(ui: Ui, doc: Doc, e: KeyboardEvent) {
    let cmd = e.modifiers().meta() || e.modifiers().ctrl();
    let selected = doc.selection.peek().clone();
    let any = !selected.is_empty();
    let step = if e.modifiers().shift() { NUDGE_FAR } else { NUDGE };
    let nudge = |dx: f64, dy: f64| {
        let ops = actions::selected_blocks(doc).iter().filter(|b| !b.base.locked).map(|b| Op::ReplaceBlock { block: actions::moved(b, dx, dy) }).collect();
        doc.edit(Op::Batch { ops }, Some(&selection_key("nudge", &selected)));
    };
    let letter = |c: &str| matches!(e.key(), Key::Character(ref k) if cmd && k.eq_ignore_ascii_case(c));
    match e.key() {
        Key::Delete | Key::Backspace if any => {
            e.prevent_default();
            actions::delete_selected(doc);
        }
        Key::ArrowLeft if any => { e.prevent_default(); nudge(-step, 0.0) }
        Key::ArrowRight if any => { e.prevent_default(); nudge(step, 0.0) }
        Key::ArrowUp if any => { e.prevent_default(); nudge(0.0, -step) }
        Key::ArrowDown if any => { e.prevent_default(); nudge(0.0, step) }
        Key::Escape => doc.select(vec![]),
        _ if letter("c") => actions::copy(ui, doc),
        _ if letter("x") => { e.prevent_default(); actions::cut(ui, doc) }
        _ if letter("v") => { e.prevent_default(); actions::paste(ui, doc) }
        _ if letter("d") => { e.prevent_default(); actions::duplicate(doc) }
        _ if letter("a") => { e.prevent_default(); actions::select_all(doc) }
        _ => {}
    }
}
