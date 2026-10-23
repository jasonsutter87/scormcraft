//! The timeline: when each block on the slide is on screen, and its
//! entrance and exit animations, on a scrubbable ruler.
//!
//! A block's bar runs from `startSec` to `startSec + durationSec` (or to the
//! slide's end). Dragging the bar moves the block in time, taking its
//! animations with it; dragging an edge changes when it appears or how long
//! it stays. Clicking or dragging on the ruler moves the playhead, and the
//! canvas shows the slide at that moment.

use dioxus::prelude::*;
use podium_core::schema::{Block, Slide, Timeline, TimelineMode};
use podium_core::Id;
use podium_edit::Op;
use podium_player::Player;

use super::actions::{self, is_exit};
use super::icons::Icon;
use super::ui::Ui;
use super::Doc;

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
/// How often the playhead advances while playing, in ms.
const PLAY_TICK_MS: u32 = 33;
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
    /// The slide as it was when the drag began.
    slide: Slide,
}

/// The slide with `id`'s bar dragged by `dms` ms, its animations following.
fn dragged(slide: &Slide, id: &Id, grab: Grab, dms: f64, length: f64) -> Slide {
    let mut s = slide.clone();
    let Some(block) = s.base.blocks.iter_mut().find(|b| b.id() == id) else { return s };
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
    if let Some(t) = &mut s.base.timeline {
        for e in t.entries.iter_mut().filter(|e| &e.object_id == id) {
            if is_exit(e.animation) && grab == Grab::EndEdge {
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

    let length = Player::timeline_length(&slide);
    let visible_ms = length.max(MIN_VISIBLE_MS) + TAIL_MS;
    let pps = px_per_sec();
    let width = visible_ms / 1000.0 * pps;
    let playhead = (ui.playhead)();
    let playing = (ui.playing)();
    let authored = slide.base.timeline.as_ref().map(|t| t.duration).unwrap_or(0.0);
    let selection = doc.selection.read().clone();

    // Advance the playhead while playing; stop at the slide's end.
    use_future(move || async move {
        let mut last = now_ms();
        loop {
            gloo_timers::future::TimeoutFuture::new(PLAY_TICK_MS).await;
            let t = now_ms();
            let step = t - last;
            last = t;
            if !*ui.playing.peek() {
                continue;
            }
            let Some(slide) = doc.current_slide() else { continue };
            let end = Player::timeline_length(&slide).max(SNAP_MS);
            let next = ui.playhead.peek().unwrap_or(0.0) + step;
            if next >= end {
                ui.playhead.set(Some(end));
                ui.playing.set(false);
            } else {
                ui.playhead.set(Some(next));
            }
        }
    });

    let on_move = move |e: PointerEvent| {
        let Some(d) = drag.peek().clone() else { return };
        let x = e.client_coordinates().x;
        let dms = (x - d.start_x) / *px_per_sec.peek() * 1000.0;
        let length = Player::timeline_length(&d.slide);
        let next = dragged(&d.slide, &d.block, d.grab, dms, length);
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
        section { class: "timeline", "aria-label": "Timeline",
            onpointermove: on_move,
            onpointerup: end_drag,
            onpointerleave: end_drag,
            div { class: "timeline-bar",
                button { r#type: "button", class: "ribbon-small", title: if playing { "Pause" } else { "Play" },
                    "aria-label": if playing { "Pause" } else { "Play" },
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
                    button { r#type: "button", class: "ribbon-small", title: "Back to editing every block", onclick: move |_| ui.stop_scrubbing(), "Stop" }
                }
                label { class: "ribbon-number",
                    span { "Slide length" }
                    input {
                        r#type: "number",
                        step: "0.5",
                        min: "0",
                        placeholder: "auto",
                        value: if authored > 0.0 { format!("{}", authored / 1000.0) } else { String::new() },
                        title: "Leave empty to end when the last block or animation does",
                        oninput: move |e| {
                            let secs = e.value().parse::<f64>().unwrap_or(0.0).max(0.0);
                            actions::patch_slide(doc, "timeline.duration", |s| s.base.timeline.get_or_insert_with(Timeline::default).duration = (secs * 1000.0).min(86_400_000.0));
                        },
                        onblur: move |_| doc.seal(),
                        onkeydown: move |e| e.stop_propagation(),
                    }
                    span { class: "ribbon-unit", "s" }
                }
                span { class: "studio-spacer" }
                button { r#type: "button", class: "ribbon-small", title: "Zoom out", onclick: move |_| px_per_sec.set((pps / 1.5).max(MIN_PX_PER_SEC)), "−" }
                button { r#type: "button", class: "ribbon-small", title: "Zoom in", onclick: move |_| px_per_sec.set((pps * 1.5).min(MAX_PX_PER_SEC)), "+" }
                button { r#type: "button", class: "ribbon-small", title: "Close the timeline", "aria-label": "Close timeline",
                    onclick: move |_| { ui.stop_scrubbing(); ui.timeline.set(false); }, "✕" }
            }
            div { class: "timeline-grid",
                div { class: "timeline-names",
                    div { class: "timeline-ruler-spacer" }
                    for block in slide.base.blocks.iter().rev() {
                        NameCell { key: "{block.id()}", block: block.clone(), selected: selection.contains(block.id()) }
                    }
                }
                div { class: "timeline-tracks",
                    div { class: "timeline-inner", style: "width:{width}px;",
                        Ruler { visible_ms, pps, length }
                        for block in slide.base.blocks.iter().rev() {
                            Track { key: "{block.id()}", block: block.clone(), slide: slide.clone(), length, visible_ms, pps, selected: selection.contains(block.id()), drag }
                        }
                        if let Some(p) = playhead {
                            div { class: "timeline-playhead", style: "left:{p / 1000.0 * pps}px;" }
                        }
                        div { class: "timeline-end", style: "left:{length / 1000.0 * pps}px;", title: "Slide ends" }
                    }
                }
            }
        }
    }
}

fn seconds(ms: f64) -> String {
    format!("{:.1}s", ms / 1000.0)
}

fn now_ms() -> f64 {
    web_sys::window().and_then(|w| w.performance()).map(|p| p.now()).unwrap_or(0.0)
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
    rsx! {
        div {
            class: "timeline-ruler",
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
    let label = block.base.name.clone().unwrap_or_else(|| block.kind.type_name().replace('-', " "));
    let icon = match block.kind.type_name() {
        "text" => "text",
        "image" => "picture",
        "video" => "video",
        "audio" => "audio",
        "button" => "button",
        "hotspot" => "hotspot",
        _ => "shape",
    };
    let (visible, locked) = (block.base.visible, block.base.locked);
    let (b1, b2) = (block.clone(), block.clone());
    rsx! {
        div { class: if selected { "timeline-name selected" } else { "timeline-name" },
            button { r#type: "button", class: "timeline-name-label", onclick: move |_| doc.select(vec![id.clone()]),
                Icon { name: icon }
                span { "{label}" }
            }
            button { r#type: "button", class: "timeline-toggle", title: if visible { "Hide" } else { "Show" },
                "aria-label": if visible { "Hide block" } else { "Show block" },
                onclick: move |_| { let mut b = b1.clone(); b.base.visible = !visible; doc.edit(Op::ReplaceBlock { block: b }, None); },
                if visible { "👁" } else { "⦸" }
            }
            button { r#type: "button", class: "timeline-toggle", title: if locked { "Unlock" } else { "Lock" },
                "aria-label": if locked { "Unlock block" } else { "Lock block" },
                onclick: move |_| { let mut b = b2.clone(); b.base.locked = !locked; doc.edit(Op::ReplaceBlock { block: b }, None); },
                if locked { "🔒" } else { "🔓" }
            }
        }
    }
}

#[component]
fn Track(block: Block, slide: Slide, length: f64, visible_ms: f64, pps: f64, selected: bool, drag: Signal<Option<Drag>>) -> Element {
    let doc = use_context::<Doc>();
    let (start, end) = span(&block, length);
    // A block with no set duration stays until the slide ends, however long
    // the learner lingers; draw it to the end of the ruler.
    let open_ended = !matches!((block.base.timeline_mode, block.base.duration_sec), (None | Some(TimelineMode::Windowed), Some(_)));
    let shown_end = if open_ended { end.max(visible_ms) } else { end };
    let px = |ms: f64| ms / 1000.0 * pps;
    let entries: Vec<_> = slide.base.timeline.iter().flat_map(|t| &t.entries).filter(|e| &e.object_id == block.id()).cloned().collect();
    let id = block.id().clone();
    let locked = block.base.locked;
    let begin = move |e: PointerEvent, grab: Grab| {
        e.stop_propagation();
        doc.select(vec![id.clone()]);
        if locked {
            return;
        }
        let Some(current) = doc.current_slide() else { return };
        let mut drag = drag;
        drag.set(Some(Drag { grab, block: id.clone(), start_x: e.client_coordinates().x, slide: current }));
    };
    let (b_bar, b_start, b_end) = (begin.clone(), begin.clone(), begin);
    rsx! {
        div { class: if selected { "timeline-track selected" } else { "timeline-track" },
            div {
                class: match (locked, open_ended) { (true, _) => "timeline-span locked", (_, true) => "timeline-span open", _ => "timeline-span" },
                style: "left:{px(start)}px;width:{(px(shown_end) - px(start)).max(EDGE_PX * 2.0)}px;",
                title: if open_ended { format!("From {} until the slide ends", seconds(start)) } else { format!("{} – {}", seconds(start), seconds(end)) },
                onpointerdown: move |e| b_bar(e, Grab::Bar),
                for (i, e) in entries.iter().enumerate() {
                    div {
                        key: "{i}",
                        class: if is_exit(e.animation) { "timeline-anim exit" } else { "timeline-anim" },
                        style: "left:{px(e.start_time) - px(start)}px;width:{px(e.duration).max(2.0)}px;",
                        title: "{e.animation:?}, {seconds(e.duration)}",
                    }
                }
                div { class: "timeline-edge start", onpointerdown: move |e| b_start(e, Grab::StartEdge) }
                div { class: "timeline-edge end", onpointerdown: move |e| b_end(e, Grab::EndEdge) }
            }
        }
    }
}
