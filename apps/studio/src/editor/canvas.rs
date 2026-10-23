//! The slide canvas: the player's own renderer in editing mode, with an
//! overlay that handles selection, moving and resizing.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use podium_core::schema::{Block, Position, Size};
use podium_core::Id;
use podium_edit::{find_block, with_fresh_ids, Op, Parent};
use podium_render::components::{Env, Stage, View};
use podium_render::css::BaseUrl;

use super::Doc;

/// Smallest size a resize can produce, in stage pixels.
const MIN_SIZE: f64 = 4.0;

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

/// Blocks copied with Cmd+C, pasted with Cmd+V.
#[derive(Clone, Copy)]
struct Clipboard(Signal<Vec<Block>>);

fn moved(b: &Block, dx: f64, dy: f64) -> Block {
    let mut b = b.clone();
    b.base.position = Position { x: (b.base.position.x + dx).round(), y: (b.base.position.y + dy).round() };
    b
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

#[component]
pub fn Canvas() -> Element {
    let doc = use_context::<Doc>();
    let tenant = doc.tenant.read().clone();
    let view = use_signal(View::default);
    use_context_provider(|| Env {
        course: doc.course,
        assets: BaseUrl(crate::api::media_base(&tenant)),
        locale: doc.course.peek().metadata.language.to_string(),
        view,
        emit: Callback::new(|_| {}),
        editing: true,
    });
    let clipboard = use_context_provider(|| Clipboard(Signal::new(Vec::new())));
    let mut scale = use_signal(|| 1.0f64);
    let mut drag = use_signal(|| None::<Drag>);

    let Some(slide) = doc.current_slide() else {
        return rsx! { main { class: "studio-canvas", "No slide selected." } };
    };
    let stage = doc.course.read().stage_size;
    let selection: BTreeSet<Id> = doc.selection.read().iter().cloned().collect();
    let single = (selection.len() == 1)
        .then(|| slide.base.blocks.iter().find(|b| selection.contains(b.id())).cloned())
        .flatten();

    let on_move = move |e: PointerEvent| {
        let Some(d) = drag.peek().clone() else { return };
        let p = e.client_coordinates();
        let s = *scale.peek();
        let (dx, dy) = ((p.x - d.start.0) / s, (p.y - d.start.1) / s);
        let updated: Vec<Block> = d
            .originals
            .iter()
            .map(|b| match d.kind {
                DragKind::Move => moved(b, dx, dy),
                DragKind::Resize(h) => resized(b, h, dx, dy),
            })
            .collect();
        let course = doc.course.peek().clone();
        let changed = updated.iter().any(|u| find_block(&course, u.id()) != Some(u));
        if changed {
            let ops = updated.into_iter().map(|block| Op::ReplaceBlock { block }).collect();
            doc.edit(Op::Batch { ops }, Some(&d.key));
        }
    };
    let end_drag = move |_| {
        if drag.peek().is_some() {
            drag.set(None);
            doc.seal();
        }
    };

    let slide_id = slide.id().clone();
    let on_key = move |e: KeyboardEvent| canvas_keys(doc, clipboard, &slide_id, e);

    rsx! {
        main {
            class: "studio-canvas",
            tabindex: "0",
            "aria-label": "Slide canvas",
            onkeydown: on_key,
            onresize: move |e| {
                if let Ok(size) = e.get_content_box_size() {
                    let s = ((size.width - 48.0) / stage.width as f64).min((size.height - 48.0) / stage.height as f64);
                    scale.set(s.clamp(0.1, 2.0));
                }
            },
            onpointermove: on_move,
            onpointerup: end_drag,
            onpointerleave: end_drag,
            div {
                class: "studio-scaler",
                style: "width:{stage.width as f64 * scale()}px;height:{stage.height as f64 * scale()}px;",
                div {
                    style: "position:relative;transform:scale({scale()});transform-origin:0 0;width:{stage.width}px;height:{stage.height}px;",
                    div { style: "pointer-events:none;", Stage { slide_id: slide.id().clone() } }
                    if let Some(prompt) = question_prompt(&slide) {
                        div { class: "studio-question-hint",
                            strong { "Question" }
                            span { "{prompt}" }
                            span { class: "studio-muted", "Learners answer in the player's question panel. Edit it in the inspector." }
                        }
                    }
                    div {
                        class: "studio-overlay",
                        onpointerdown: move |_| doc.select(vec![]),
                        for block in slide.base.blocks.iter() {
                            HitBox { key: "{block.id()}", block: block.clone(), selected: selection.contains(block.id()), drag, scale }
                        }
                        if let Some(b) = single {
                            for h in Handle::ALL {
                                div {
                                    key: "{h.class()}",
                                    class: "studio-handle {h.class()}",
                                    style: "{handle_style(&b, h, scale())}",
                                    onpointerdown: {
                                        let b = b.clone();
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
                }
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
    let size = 10.0 / scale;
    let (x0, y0) = (b.base.position.x, b.base.position.y);
    let (w, hh) = (b.base.size.width, b.base.size.height);
    let (l, t, r, btm) = h.edges();
    let x = if l { x0 } else if r { x0 + w } else { x0 + w / 2.0 };
    let y = if t { y0 } else if btm { y0 + hh } else { y0 + hh / 2.0 };
    format!("left:{}px;top:{}px;width:{size}px;height:{size}px;", x - size / 2.0, y - size / 2.0)
}

#[component]
fn HitBox(block: Block, selected: bool, drag: Signal<Option<Drag>>, scale: Signal<f64>) -> Element {
    let doc = use_context::<Doc>();
    let b = &block.base;
    let style = format!(
        "left:{}px;top:{}px;width:{}px;height:{}px;transform:rotate({}deg);outline-width:{}px;",
        b.position.x, b.position.y, b.size.width, b.size.height, b.rotation, 2.0 / scale()
    );
    let label = b.name.clone().unwrap_or_else(|| block.kind.type_name().to_owned());
    let locked = b.locked;
    rsx! {
        div {
            class: if selected { "studio-hit selected" } else { "studio-hit" },
            style: "{style}",
            title: "{label}",
            onpointerdown: move |e: PointerEvent| {
                e.stop_propagation();
                let id = block.id().clone();
                let mut sel = doc.selection.peek().clone();
                if e.modifiers().shift() {
                    if let Some(i) = sel.iter().position(|x| x == &id) { sel.remove(i); } else { sel.push(id.clone()); }
                } else if !sel.contains(&id) {
                    sel = vec![id.clone()];
                }
                doc.select(sel.clone());
                if locked { return; }
                let course = doc.course.peek().clone();
                let originals: Vec<Block> = sel.iter().filter_map(|i| find_block(&course, i).cloned()).filter(|b| !b.base.locked).collect();
                let p = e.client_coordinates();
                let key = format!("move-{}", sel.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","));
                drag.set(Some(Drag { kind: DragKind::Move, start: (p.x, p.y), originals, key }));
            },
        }
    }
}

fn canvas_keys(doc: Doc, clipboard: Clipboard, slide: &Id, e: KeyboardEvent) {
    let cmd = e.modifiers().meta() || e.modifiers().ctrl();
    let selected = doc.selection.peek().clone();
    let course = doc.course.peek().clone();
    let blocks: Vec<Block> = selected.iter().filter_map(|id| find_block(&course, id).cloned()).collect();
    let step = if e.modifiers().shift() { 10.0 } else { 1.0 };
    let nudge = |dx: f64, dy: f64| {
        let ops = blocks.iter().filter(|b| !b.base.locked).map(|b| Op::ReplaceBlock { block: moved(b, dx, dy) }).collect();
        // Keyed by the blocks moved: nudging a different selection is a
        // different undo step.
        let key = format!("nudge-{}", selected.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","));
        doc.edit(Op::Batch { ops }, Some(&key));
    };
    match e.key() {
        Key::Delete | Key::Backspace if !blocks.is_empty() => {
            e.prevent_default();
            let ops = selected.iter().map(|id| Op::RemoveBlock { id: id.clone() }).collect();
            if doc.edit(Op::Batch { ops }, None) {
                doc.select(vec![]);
            }
        }
        Key::ArrowLeft if !blocks.is_empty() => { e.prevent_default(); nudge(-step, 0.0) }
        Key::ArrowRight if !blocks.is_empty() => { e.prevent_default(); nudge(step, 0.0) }
        Key::ArrowUp if !blocks.is_empty() => { e.prevent_default(); nudge(0.0, -step) }
        Key::ArrowDown if !blocks.is_empty() => { e.prevent_default(); nudge(0.0, step) }
        Key::Escape => doc.select(vec![]),
        Key::Character(c) if cmd && c.eq_ignore_ascii_case("c") && !blocks.is_empty() => {
            let mut clip = clipboard.0;
            clip.set(blocks);
        }
        Key::Character(c) if cmd && (c.eq_ignore_ascii_case("v") || c.eq_ignore_ascii_case("d")) => {
            e.prevent_default();
            let source = if c.eq_ignore_ascii_case("d") { blocks } else { clipboard.0.peek().clone() };
            paste(doc, slide, &source);
        }
        _ => {}
    }
}

/// Insert copies of `blocks`, offset so they don't sit exactly on top.
fn paste(doc: Doc, slide: &Id, blocks: &[Block]) {
    if blocks.is_empty() {
        return;
    }
    let count = doc.course.peek().find_slide(slide).map(|s| s.base.blocks.len()).unwrap_or(0);
    let copies: Vec<Block> = blocks.iter().map(|b| moved(&with_fresh_ids(b), 16.0, 16.0)).collect();
    let ids = copies.iter().map(|b| b.id().clone()).collect();
    let ops = copies
        .into_iter()
        .enumerate()
        .map(|(i, block)| Op::InsertBlock { parent: Parent::Slide(slide.clone()), index: count + i, block })
        .collect();
    if doc.edit(Op::Batch { ops }, None) {
        doc.select(ids);
    }
}
