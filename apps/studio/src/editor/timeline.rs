//! The timeline: when each block on the slide (or on the layer being edited)
//! is on screen, its effects
//! (coloured by entrance, emphasis and exit) and motion paths, and the
//! slide's cue points, on a scrubbable ruler.
//!
//! A block's bar runs from `startSec` to `startSec + durationSec` (or to the
//! slide's end). Dragging the bar moves the block in time, taking its
//! animations with it; dragging an edge changes when it appears or how long
//! it stays. Clicking or dragging on the ruler moves the playhead, and the
//! canvas shows the slide at that moment.
//!
//! From the keyboard: Tab to a ruler or a bar; on the ruler the arrow keys
//! move the playhead, on a bar they move it in time, with Shift they change
//! when it ends and with Alt when it starts (Ctrl or ⌘ for whole seconds).

use dioxus::prelude::*;
use scormcraft_core::schema::{Block, Slide, Timeline, TimelineMode};
use scormcraft_core::Id;
use scormcraft_edit::Op;

use super::cues::{CueLabel, CueRow};
use super::effects::{category_of, effect_name, path_name};
use super::icons::Icon;
use super::layers::{edit_blocks, edit_length, edit_timeline, patch_scope, scope_mut};
use super::splitter::Splitter;
use super::ui::Ui;
use super::Doc;
use crate::i18n::tr;
use crate::trf;

/// The timeline can't be dragged shorter than this, in px.
const MIN_HEIGHT: f64 = 120.0;
/// The ruler always shows at least this much time, in ms.
const MIN_VISIBLE_MS: f64 = 5_000.0;
/// Extra ruler past the slide's end, in ms, so bars can be dragged longer.
const TAIL_MS: f64 = 3_000.0;
/// Zoom: screen pixels per second of timeline.
const DEFAULT_PX_PER_SEC: f64 = 60.0;
const MIN_PX_PER_SEC: f64 = 15.0;
const MAX_PX_PER_SEC: f64 = 240.0;
/// Drags and times snap to tenths of a second.
const SNAP_MS: f64 = 100.0;
/// Width of the grab zone at each end of a bar, in screen pixels.
const EDGE_PX: f64 = 6.0;

fn snap(ms: f64) -> f64 {
    (ms / SNAP_MS).round() * SNAP_MS
}

/// When `block` appears and leaves, in ms, on a slide `length` ms long.
fn span(block: &Block, length: f64) -> (f64, f64) {
    let start = block.base.start_sec.unwrap_or(0.0) * 1000.0;
    let end = match (block.base.timeline_mode, block.base.duration_sec) {
        (Some(TimelineMode::Always), _) => return (0.0, length),
        (Some(TimelineMode::UntilEnd), _) | (_, None) => length,
        (_, Some(d)) => start + d * 1000.0,
    };
    (start, end.max(start))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Grab {
    /// Move the whole bar.
    Bar,
    /// Change when it appears, keeping when it leaves.
    StartEdge,
    /// Change how long it stays.
    EndEdge,
}

#[derive(Debug, Clone, PartialEq)]
struct Drag {
    grab: Grab,
    block: Id,
    start_x: f64,
    /// The layer being edited when the drag began.
    layer: Option<Id>,
    /// The slide as it was when the drag began.
    slide: Slide,
}

/// The slide with `id`'s bar (in the base layer, or in `layer`) dragged by
/// `dms` ms, its animations following.
fn dragged(slide: &Slide, layer: Option<&Id>, id: &Id, grab: Grab, dms: f64, length: f64) -> Slide {
    let mut s = slide.clone();
    let scope = scope_mut(&mut s, layer);
    let Some(block) = scope.blocks.iter_mut().find(|b| b.id() == id) else { return slide.clone() };
    let (start, end) = span(block, length);
    let open_ended = !matches!((block.base.timeline_mode, block.base.duration_sec), (None | Some(TimelineMode::Windowed), Some(_)));
    let (new_start, new_end) = match grab {
        Grab::Bar => (snap((start + dms).max(0.0)), snap((end + dms).max(0.0))),
        Grab::StartEdge => (snap((start + dms).clamp(0.0, end - SNAP_MS)), end),
        Grab::EndEdge => (start, snap((end + dms).max(start + SNAP_MS))),
    };
    let shift = new_start - start;
    block.base.start_sec = (new_start > 0.0).then_some(new_start / 1000.0);
    // Moving an open-ended bar keeps it open-ended; resizing its end fixes it.
    if !(open_ended && grab != Grab::EndEdge) {
        block.base.duration_sec = Some((new_end - new_start) / 1000.0);
        block.base.timeline_mode = None;
    }
    if let Some(t) = scope.timeline {
        for e in t.entries.iter_mut().filter(|e| &e.object_id == id) {
            if category_of(e.animation) == super::effects::Category::Exit && grab == Grab::EndEdge {
                e.start_time = (new_end - e.duration).max(new_start);
            } else if grab != Grab::EndEdge {
                e.start_time = (e.start_time + shift).max(0.0);
            }
        }
    }
    s
}

#[component]
pub fn TimelinePane() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let mut px_per_sec = use_signal(|| DEFAULT_PX_PER_SEC);
    let mut drag = use_signal(|| None::<Drag>);
    let Some(slide) = doc.current_slide() else { return rsx! {} };

    let layer = doc.active_layer();
    let blocks = edit_blocks(&slide, layer.as_ref()).to_vec();
    let timeline = edit_timeline(&slide, layer.as_ref()).cloned();
    let length = edit_length(&slide, layer.as_ref());
    let visible_ms = length.max(MIN_VISIBLE_MS) + TAIL_MS;
    let pps = px_per_sec();
    let width = visible_ms / 1000.0 * pps;
    let playhead = (ui.playhead)();
    let playing = (ui.playing)();
    let authored = timeline.as_ref().map(|t| t.duration).unwrap_or(0.0);
    let selection = doc.selection.read().clone();
    // What a theme drew (contour rings, rules, ticks) folds into one row, so
    // the slide's own objects aren't lost among dozens of shapes. It opens
    // by itself when one of them is selected.
    let mut theme_open = use_signal(|| false);
    let marked = blocks.iter().any(|b| b.id().as_str().starts_with("theme-"));
    let laid_out = blocks.iter().any(is_layout_root);
    let (decoration, own): (Vec<Block>, Vec<Block>) = blocks.into_iter().partition(|b| drawn_by_theme(b, marked, laid_out));
    let open = theme_open() || decoration.iter().any(|b| selection.contains(b.id()));
    let shown_decoration: Vec<Block> = if open { decoration.clone() } else { Vec::new() };

    let on_move = move |e: PointerEvent| {
        let Some(d) = drag.peek().clone() else { return };
        let x = e.client_coordinates().x;
        let dms = (x - d.start_x) / *px_per_sec.peek() * 1000.0;
        let length = edit_length(&d.slide, d.layer.as_ref());
        let next = dragged(&d.slide, d.layer.as_ref(), &d.block, d.grab, dms, length);
        if Some(&next) != doc.current_slide().as_ref() {
            doc.edit(Op::ReplaceSlide { slide: next }, Some(&format!("timeline-{}", d.block)));
        }
    };
    let end_drag = move |_| {
        if drag.peek().is_some() {
            drag.set(None);
            doc.seal();
        }
    };

    rsx! {
        Splitter { size: ui.timeline_height, min: MIN_HEIGHT, label: tr("Timeline height") }
        section { class: "timeline", "aria-label": tr("Timeline"), style: "height:{(ui.timeline_height)()}px;",
            onpointermove: on_move,
            onpointerup: end_drag,
            onpointerleave: end_drag,
            div { class: "timeline-bar",
                button { r#type: "button", class: "ribbon-small", title: if playing { tr("Pause") } else { tr("Play") },
                    "aria-label": if playing { tr("Pause") } else { tr("Play") },
                    onclick: move |_| {
                        if playing {
                            ui.playing.set(false);
                        } else {
                            if ui.playhead.peek().is_none_or(|p| p >= length) { ui.playhead.set(Some(0.0)); }
                            ui.playing.set(true);
                        }
                    },
                    Icon { name: if playing { "pause" } else { "play" } }
                }
                span { class: "timeline-time", "{seconds(playhead.unwrap_or(0.0))} / {seconds(length)}" }
                if playhead.is_some() {
                    button { r#type: "button", class: "ribbon-small", title: tr("Back to editing every block"), onclick: move |_| ui.stop_scrubbing(), {tr("Stop")} }
                }
                label { class: "ribbon-number",
                    span { {tr("Slide length")} }
                    input {
                        r#type: "number",
                        step: "0.5",
                        min: "0",
                        placeholder: tr("auto"),
                        value: if authored > 0.0 { format!("{}", authored / 1000.0) } else { String::new() },
                        title: tr("Leave empty to end when the last block or animation does"),
                        oninput: move |e| {
                            let secs = e.value().parse::<f64>().unwrap_or(0.0).max(0.0);
                            patch_scope(doc, "timeline.duration", |scope| scope.timeline.get_or_insert_with(Timeline::default).duration = (secs * 1000.0).min(86_400_000.0));
                        },
                        onblur: move |_| doc.seal(),
                        onkeydown: move |e| e.stop_propagation(),
                    }
                    span { class: "ribbon-unit", "s" }
                }
                span { class: "studio-spacer" }
                button { r#type: "button", class: "ribbon-small", title: tr("Zoom out"), onclick: move |_| px_per_sec.set((pps / 1.5).max(MIN_PX_PER_SEC)), "−" }
                button { r#type: "button", class: "ribbon-small", title: tr("Zoom in"), onclick: move |_| px_per_sec.set((pps * 1.5).min(MAX_PX_PER_SEC)), "+" }
                super::popout::PopOutButton { which: super::ui::Popout::Timeline }
                button { r#type: "button", class: "ribbon-small", title: tr("Close the timeline"), "aria-label": tr("Close timeline"),
                    onclick: move |_| { ui.stop_scrubbing(); ui.timeline.set(false); }, "✕" }
            }
            div { class: "timeline-grid",
                div { class: "timeline-names",
                    div { class: "timeline-ruler-spacer" }
                    CueLabel { count: timeline.as_ref().map(|t| t.cue_points.len()).unwrap_or(0), visible_ms }
                    for block in own.iter().rev() {
                        NameCell { key: "{block.id()}", block: block.clone(), selected: selection.contains(block.id()) }
                    }
                    if !decoration.is_empty() {
                        div { class: "timeline-name timeline-fold",
                            button { r#type: "button", class: "timeline-name-label", "aria-expanded": "{open}",
                                onclick: move |_| theme_open.set(!open),
                                span { class: "timeline-fold-mark", if open { "▾" } else { "▸" } }
                                span { {trf!("Theme decoration ({count})", count = decoration.len())} }
                            }
                        }
                    }
                    for block in shown_decoration.iter().rev() {
                        NameCell { key: "{block.id()}", block: block.clone(), selected: selection.contains(block.id()) }
                    }
                }
                div { class: "timeline-tracks",
                    div { class: "timeline-inner", style: "width:{width}px;",
                        Ruler { visible_ms, pps, length }
                        CueRow { cues: timeline.as_ref().map(|t| t.cue_points.clone()).unwrap_or_default(), pps, visible_ms }
                        for block in own.iter().rev() {
                            Track { key: "{block.id()}", block: block.clone(), timeline: timeline.clone(), length, visible_ms, pps, selected: selection.contains(block.id()), drag }
                        }
                        if !decoration.is_empty() {
                            div { class: "timeline-track timeline-fold" }
                        }
                        for block in shown_decoration.iter().rev() {
                            Track { key: "{block.id()}", block: block.clone(), timeline: timeline.clone(), length, visible_ms, pps, selected: selection.contains(block.id()), drag }
                        }
                        if let Some(p) = playhead {
                            div { class: "timeline-playhead", style: "left:{p / 1000.0 * pps}px;" }
                        }
                        div { class: "timeline-end", style: "left:{length / 1000.0 * pps}px;", title: tr("Slide ends") }
                    }
                }
            }
        }
    }
}

fn is_layout_root(b: &Block) -> bool {
    b.base.name.as_deref().is_some_and(|n| n.starts_with(scormcraft_theme_packs::layout::LAYOUT_PREFIX))
}

/// A block a theme's layout drew on the slide: decoration, not the slide's
/// content (see `scormcraft_designs::layout`). What a layout draws has ids that
/// start `theme-` (`marked`); on a slide laid out before that, the shapes and
/// labels beside the layout's container are its decoration. The container
/// holds the content, so it stays a row of its own.
fn drawn_by_theme(b: &Block, marked: bool, laid_out: bool) -> bool {
    if is_layout_root(b) {
        return false;
    }
    if marked {
        return b.id().as_str().starts_with("theme-");
    }
    laid_out
        && (matches!(b.kind, scormcraft_core::schema::BlockKind::Shape { .. }) || b.base.name.as_deref() == Some(scormcraft_theme_packs::layout::Slot::Label.name().as_str()))
}

fn seconds(ms: f64) -> String {
    format!("{:.1}s", ms / 1000.0)
}

/// Second marks; clicking or dragging along it moves the playhead.
#[component]
fn Ruler(visible_ms: f64, pps: f64, length: f64) -> Element {
    let mut ui = use_context::<Ui>();
    let mut scrubbing = use_signal(|| false);
    let marks: Vec<u32> = (0..=(visible_ms / 1000.0) as u32).collect();
    let mut seek = move |e: &PointerEvent| {
        let x = e.element_coordinates().x.max(0.0);
        ui.playing.set(false);
        ui.playhead.set(Some(snap(x / pps * 1000.0).min(visible_ms)));
    };
    let now = (ui.playhead)().unwrap_or(0.0);
    let on_key = move |e: KeyboardEvent| {
        let step = if e.modifiers().shift() { 1000.0 } else { SNAP_MS };
        let now = ui.playhead.peek().unwrap_or(0.0);
        let to = match e.key() {
            Key::ArrowLeft | Key::ArrowDown => now - step,
            Key::ArrowRight | Key::ArrowUp => now + step,
            Key::Home => 0.0,
            Key::End => visible_ms,
            _ => return,
        };
        e.prevent_default();
        ui.playing.set(false);
        ui.playhead.set(Some(snap(to).clamp(0.0, visible_ms)));
    };
    rsx! {
        div {
            class: "timeline-ruler",
            role: "slider",
            tabindex: "0",
            "aria-label": tr("Playhead"),
            "aria-orientation": "horizontal",
            "aria-valuemin": "0",
            "aria-valuemax": "{visible_ms / 1000.0}",
            "aria-valuenow": "{now / 1000.0}",
            "aria-valuetext": "{seconds(now)}",
            onkeydown: on_key,
            onpointerdown: move |e| { scrubbing.set(true); seek(&e); },
            onpointermove: move |e| if scrubbing() { seek(&e) },
            onpointerup: move |_| scrubbing.set(false),
            onpointerleave: move |_| scrubbing.set(false),
            for s in marks {
                span { key: "{s}", class: "timeline-mark", style: "left:{s as f64 * pps}px;", "{s}s" }
            }
            div { class: "timeline-ruler-end", style: "left:{length / 1000.0 * pps}px;" }
        }
    }
}

#[component]
fn NameCell(block: Block, selected: bool) -> Element {
    let doc = use_context::<Doc>();
    let id = block.id().clone();
    let label = super::effects::block_label(&block);
    let icon = super::effects::block_icon(&block);
    let (visible, locked) = (block.base.visible, block.base.locked);
    let (b1, b2) = (block.clone(), block.clone());
    rsx! {
        div { class: if selected { "timeline-name selected" } else { "timeline-name" },
            button { r#type: "button", class: "timeline-name-label", onclick: move |_| doc.select(vec![id.clone()]),
                Icon { name: icon }
                span { "{label}" }
            }
            button { r#type: "button", class: "timeline-toggle", title: if visible { tr("Hide") } else { tr("Show") },
                "aria-label": if visible { tr("Hide block") } else { tr("Show block") },
                onclick: move |_| { let mut b = b1.clone(); b.base.visible = !visible; doc.edit(Op::ReplaceBlock { block: b }, None); },
                if visible { "👁" } else { "⦸" }
            }
            button { r#type: "button", class: "timeline-toggle", title: if locked { tr("Unlock") } else { tr("Lock") },
                "aria-label": if locked { tr("Unlock block") } else { tr("Lock block") },
                onclick: move |_| { let mut b = b2.clone(); b.base.locked = !locked; doc.edit(Op::ReplaceBlock { block: b }, None); },
                if locked { "🔒" } else { "🔓" }
            }
        }
    }
}

#[component]
fn Track(block: Block, timeline: Option<Timeline>, length: f64, visible_ms: f64, pps: f64, selected: bool, drag: Signal<Option<Drag>>) -> Element {
    let doc = use_context::<Doc>();
    let (start, end) = span(&block, length);
    // A block with no set duration stays until the slide ends, however long
    // the learner lingers; draw it to the end of the ruler.
    let open_ended = !matches!((block.base.timeline_mode, block.base.duration_sec), (None | Some(TimelineMode::Windowed), Some(_)));
    let shown_end = if open_ended { end.max(visible_ms) } else { end };
    let block_name = super::effects::block_label(&block);
    let span_text = if open_ended { trf!("from {start} until the slide ends", start = seconds(start)) } else { format!("{} to {}", seconds(start), seconds(end)) };
    let px = |ms: f64| ms / 1000.0 * pps;
    let entries: Vec<_> = timeline.iter().flat_map(|t| &t.entries).filter(|e| &e.object_id == block.id()).cloned().collect();
    let id = block.id().clone();
    let locked = block.base.locked;
    let (focus_id, key_id) = (id.clone(), id.clone());
    let begin = move |e: PointerEvent, grab: Grab| {
        e.stop_propagation();
        doc.select(vec![id.clone()]);
        if locked {
            return;
        }
        let Some(current) = doc.current_slide() else { return };
        let mut drag = drag;
        let layer = doc.active_layer();
        drag.set(Some(Drag { grab, block: id.clone(), start_x: e.client_coordinates().x, layer, slide: current }));
    };
    let (b_bar, b_start, b_end) = (begin.clone(), begin.clone(), begin);
    // The bar from the keyboard: the same edit as dragging it.
    let on_key = move |e: KeyboardEvent| {
        let sign = match e.key() {
            Key::ArrowLeft => -1.0,
            Key::ArrowRight => 1.0,
            _ => return,
        };
        e.prevent_default();
        if locked {
            return;
        }
        let step = if e.modifiers().meta() || e.modifiers().ctrl() { 1000.0 } else { SNAP_MS };
        let grab = if e.modifiers().shift() {
            Grab::EndEdge
        } else if e.modifiers().alt() {
            Grab::StartEdge
        } else {
            Grab::Bar
        };
        let Some(current) = doc.current_slide() else { return };
        let layer = doc.active_layer();
        let length = edit_length(&current, layer.as_ref());
        let next = dragged(&current, layer.as_ref(), &key_id, grab, sign * step, length);
        if next != current {
            doc.edit(Op::ReplaceSlide { slide: next }, Some(&format!("timeline-key-{key_id}")));
        }
    };
    rsx! {
        div { class: if selected { "timeline-track selected" } else { "timeline-track" },
            div {
                class: match (locked, open_ended) { (true, _) => "timeline-span locked", (_, true) => "timeline-span open", _ => "timeline-span" },
                style: "left:{px(start)}px;width:{(px(shown_end) - px(start)).max(EDGE_PX * 2.0)}px;",
                tabindex: "0",
                role: "group",
                "aria-label": trf!("{name} on the timeline, {span}. Left and right arrows move it, with Shift they change when it ends, with Alt when it starts.", name = block_name, span = span_text),
                onfocus: move |_| {
                    if !doc.selection.peek().contains(&focus_id) {
                        doc.select(vec![focus_id.clone()]);
                    }
                },
                onkeydown: on_key,
                onblur: move |_| doc.seal(),
                title: if open_ended { trf!("From {start} until the slide ends", start = seconds(start)) } else { format!("{} – {}", seconds(start), seconds(end)) },
                onpointerdown: move |e| b_bar(e, Grab::Bar),
                for (i, e) in entries.iter().enumerate() {
                    div {
                        key: "e{i}",
                        class: "timeline-anim {category_of(e.animation).class()}",
                        style: "left:{px(e.start_time) - px(start)}px;width:{px(e.total_duration()).max(2.0)}px;",
                        title: trf!("{name}, {length}", name = effect_name(e.animation), length = seconds(e.total_duration())),
                    }
                }
                for m in block.base.motion_paths.iter() {
                    div {
                        key: "p{m.id}",
                        class: "timeline-anim path",
                        style: "left:{px(m.start_time.unwrap_or(start)) - px(start)}px;width:{px(m.duration).max(2.0)}px;",
                        title: trf!("{kind} path, {length}", kind = path_name(m.kind), length = seconds(m.duration)),
                    }
                }
                div { class: "timeline-edge start", onpointerdown: move |e| b_start(e, Grab::StartEdge) }
                div { class: "timeline-edge end", onpointerdown: move |e| b_end(e, Grab::EndEdge) }
            }
        }
    }
}
