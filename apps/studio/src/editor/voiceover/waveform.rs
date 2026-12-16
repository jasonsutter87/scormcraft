//! The waveform. Click to move the playhead; drag across it to highlight
//! a range; drag a subtitle to move it, or its edges to fit it to the
//! words. Space plays, Enter makes the highlight a subtitle, Delete removes
//! the chosen one.

use dioxus::prelude::*;
use scormcraft_core::schema::CaptionCue;
use scormcraft_core::Id;

use super::model::{self, clock, Edge};
use super::peaks::Peaks;
use super::{edit_cues, Vo, MAX_PPS, MIN_PPS};
use crate::editor::icons::Icon;
use crate::editor::Doc;
use crate::i18n::tr;
use crate::trf;

/// Height of the drawn waveform, in px.
const WAVE_H: f64 = 112.0;

/// One bar every this many px.
const BAR_STEP: f64 = 3.0;

/// How near a subtitle's edge the pointer must be to grab it, in px.
const EDGE_PX: f64 = 6.0;

/// A drag shorter than this is a click, in px.
const CLICK_PX: f64 = 3.0;

#[derive(Debug, Clone, PartialEq)]
enum Drag {
    Select { anchor: f64 },
    Edge { id: Id, edge: Edge },
    Move { id: Id, offset: f64 },
}

#[derive(Debug, Clone, PartialEq)]
struct Grab {
    drag: Drag,
    start_x: f64,
    moved: bool,
}

/// What is under the pointer at `x` px.
fn hit(cues: &[CaptionCue], x: f64, pps: f64) -> Option<Drag> {
    let px = |ms: f64| ms / 1000.0 * pps;
    let t = x / pps * 1000.0;
    for c in cues {
        if (x - px(c.start)).abs() <= EDGE_PX {
            return Some(Drag::Edge { id: c.id.clone(), edge: Edge::Start });
        }
        if (x - px(c.end)).abs() <= EDGE_PX {
            return Some(Drag::Edge { id: c.id.clone(), edge: Edge::End });
        }
    }
    cues.iter().find(|c| c.start <= t && t < c.end).map(|c| Drag::Move { id: c.id.clone(), offset: t - c.start })
}

/// Seconds between ruler marks at `pps`, so they sit at least 60 px apart.
fn ruler_step(pps: f64) -> f64 {
    [0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0].into_iter().find(|s| s * pps >= 60.0).unwrap_or(120.0)
}

fn bars_path(bars: &[f32]) -> String {
    let mid = WAVE_H / 2.0;
    let mut d = String::with_capacity(bars.len() * 16);
    for (i, v) in bars.iter().enumerate() {
        let x = i as f64 * BAR_STEP + BAR_STEP / 2.0;
        let h = (*v as f64 * (mid - 6.0)).max(0.75);
        d.push_str(&format!("M{x:.1} {:.1}V{:.1}", mid - h, mid + h));
    }
    d
}

#[component]
pub fn Waveform(peaks: Peaks, cues: Vec<CaptionCue>, duration: f64) -> Element {
    let doc = use_context::<Doc>();
    let mut vo = use_context::<Vo>();
    let mut grab = use_signal(|| None::<Grab>);
    let mut hover = use_signal(|| "seek");
    let pps = (vo.pps)();
    let width = (duration / 1000.0 * pps).ceil().max(1.0);
    let peaks_for_bars = peaks.clone();
    let path = use_memo(use_reactive!(|pps| bars_path(&peaks_for_bars.bars(pps / 1000.0, BAR_STEP))));
    let step = ruler_step(pps);
    let marks: Vec<f64> = (0..).map(|i| i as f64 * step).take_while(|s| s * 1000.0 <= duration).collect();
    let chosen = (vo.chosen)();
    let locale = vo.locale.peek().clone();

    let (down_cues, move_cues) = (cues.clone(), cues.clone());
    let on_down = move |e: PointerEvent| {
        let x = e.element_coordinates().x;
        let drag = hit(&down_cues, x, pps).unwrap_or(Drag::Select { anchor: (x / pps * 1000.0).clamp(0.0, duration) });
        if let Drag::Edge { id, .. } | Drag::Move { id, .. } = &drag {
            vo.chosen.set(Some(id.clone()));
            vo.selection.set(None);
        }
        grab.set(Some(Grab { drag, start_x: x, moved: false }));
    };
    let loc = locale.clone();
    let on_move = move |e: PointerEvent| {
        let x = e.element_coordinates().x;
        let t = (x / pps * 1000.0).clamp(0.0, duration);
        let Some(mut g) = grab.peek().clone() else {
            let over = match hit(&move_cues, x, pps) {
                Some(Drag::Edge { .. }) => "edge",
                Some(Drag::Move { .. }) => "move",
                _ => "seek",
            };
            if *hover.peek() != over {
                hover.set(over);
            }
            return;
        };
        if !g.moved && (x - g.start_x).abs() < CLICK_PX {
            return;
        }
        g.moved = true;
        match &g.drag {
            Drag::Select { anchor } => vo.selection.set(Some((anchor.min(t), anchor.max(t)))),
            Drag::Edge { id, edge } => {
                let (id, edge) = (id.clone(), *edge);
                edit_cues(doc, &loc, &format!("cue{id}.edge"), |cues| model::set_edge(cues, &id, edge, t, duration));
            }
            Drag::Move { id, offset } => {
                let (id, to) = (id.clone(), t - offset);
                edit_cues(doc, &loc, &format!("cue{id}.move"), |cues| model::move_cue(cues, &id, to, duration));
            }
        }
        grab.set(Some(g));
    };
    let mut release = move |x: Option<f64>| {
        let Some(g) = grab.peek().clone() else { return };
        grab.set(None);
        if g.moved {
            doc.seal();
            return;
        }
        // A click: move the playhead there, and drop any highlight.
        if let Some(x) = x {
            if matches!(g.drag, Drag::Select { .. }) {
                vo.selection.set(None);
                vo.chosen.set(None);
            }
            vo.seek((x / pps * 1000.0).clamp(0.0, duration));
        }
    };

    let loc = locale.clone();
    let on_key = move |e: KeyboardEvent| match e.key() {
        Key::Character(c) if c == " " => {
            e.prevent_default();
            vo.toggle();
        }
        // Left and right move the playhead; with Shift they stretch a
        // highlight from where it started (Ctrl or ⌘ for 5 s steps).
        Key::ArrowLeft | Key::ArrowRight => {
            e.prevent_default();
            let step = if e.modifiers().meta() || e.modifiers().ctrl() { 5000.0 } else { 500.0 };
            let now = *vo.time.peek();
            let to = (if e.key() == Key::ArrowLeft { now - step } else { now + step }).clamp(0.0, duration);
            if e.modifiers().shift() {
                let anchor = match *vo.selection.peek() {
                    Some((a, b)) => if (now - a).abs() < 1e-6 { b } else { a },
                    None => now,
                };
                vo.selection.set(Some((anchor.min(to), anchor.max(to))));
            } else {
                vo.selection.set(None);
            }
            vo.seek(to);
        }
        Key::Enter => {
            let selection = *vo.selection.peek();
            if let Some((a, b)) = selection {
                add_from_selection(doc, vo, &loc, a, b, duration);
            }
        }
        Key::Delete | Key::Backspace => {
            let chosen = vo.chosen.peek().clone();
            if let Some(id) = chosen {
                edit_cues(doc, &loc, "cue.remove", |cues| cues.retain(|c| c.id != id));
                doc.seal();
                vo.chosen.set(None);
            }
        }
        _ => {}
    };

    let selection = (vo.selection)();
    rsx! {
        div { class: "vo-transport",
            PlayButton {}
            TimeReadout { duration }
            span { class: "studio-spacer" }
            if let Some((a, b)) = selection {
                span { class: "vo-sel-label", {trf!("Highlighted {from} – {to}", from = clock(a), to = clock(b))} }
                button { r#type: "button", class: "studio-button ghost small", onclick: move |_| vo.play(a, Some(b)),
                    Icon { name: "play", size: 12 } {tr("Play")}
                }
                button { r#type: "button", class: "studio-button small", title: tr("Make the highlighted part a subtitle (Enter)"),
                    onclick: { let loc = locale.clone(); move |_| add_from_selection(doc, vo, &loc, a, b, duration) },
                    Icon { name: "captions", size: 14 } {tr("Add subtitle")}
                }
            } else {
                span { class: "vo-hint", {tr("Drag across the waveform, or Shift+arrows in it, to highlight a part, then add it as a subtitle")} }
            }
            span { class: "vo-zoom",
                button { r#type: "button", class: "tool", title: tr("Zoom out"), "aria-label": tr("Zoom out"), onclick: move |_| { let z = (*vo.pps.peek() / 1.5).max(MIN_PPS); vo.pps.set(z) }, Icon { name: "zoom-out", size: 16 } }
                input { r#type: "range", min: "{MIN_PPS}", max: "{MAX_PPS}", step: "1", value: "{pps}", "aria-label": tr("Zoom"),
                    oninput: move |e| if let Ok(v) = e.value().parse::<f64>() { vo.pps.set(v) } }
                button { r#type: "button", class: "tool", title: tr("Zoom in"), "aria-label": tr("Zoom in"), onclick: move |_| { let z = (*vo.pps.peek() * 1.5).min(MAX_PPS); vo.pps.set(z) }, Icon { name: "zoom", size: 16 } }
            }
        }
        div { class: "vo-wave-scroll", tabindex: "0", "aria-label": tr("Waveform. Space plays. Left and right arrows move the playhead; with Shift they highlight. Enter adds the highlight as a subtitle. Delete removes the chosen subtitle."), onkeydown: on_key,
            div { class: "vo-wave", style: "width:{width}px;",
                div { class: "vo-ruler",
                    for s in marks {
                        span { key: "{s}", style: "left:{s * pps}px;", "{clock(s * 1000.0).trim_end_matches(\".0\")}" }
                    }
                }
                svg { class: "vo-bars", width: "{width}", height: "{WAVE_H}", view_box: "0 0 {width} {WAVE_H}", "aria-hidden": "true",
                    path { d: "{path}", stroke_width: "{BAR_STEP * 0.62}" }
                }
                for c in cues.iter() {
                    div {
                        key: "{c.id}",
                        class: if chosen.as_ref() == Some(&c.id) { "vo-region chosen" } else { "vo-region" },
                        style: "left:{c.start / 1000.0 * pps}px;width:{(c.end - c.start) / 1000.0 * pps}px;",
                        span { "{c.text}" }
                    }
                }
                if let Some((a, b)) = selection {
                    div { class: "vo-selection", style: "left:{a / 1000.0 * pps}px;width:{(b - a) / 1000.0 * pps}px;" }
                }
                Playhead {}
                div {
                    class: "vo-hit {hover}",
                    onpointerdown: on_down,
                    onpointermove: on_move,
                    onpointerup: move |e| release(Some(e.element_coordinates().x)),
                    onpointerleave: move |_| release(None),
                }
            }
        }
    }
}

/// Add the highlight as a subtitle, choose it, and put the cursor in its text.
fn add_from_selection(doc: Doc, mut vo: Vo, locale: &scormcraft_core::LocaleKey, a: f64, b: f64, duration: f64) {
    let mut added = None;
    edit_cues(doc, locale, "cue.add", |cues| added = model::add_cue(cues, a, b, "Subtitle", duration));
    doc.seal();
    match added {
        Some(id) => {
            vo.selection.set(None);
            vo.chosen.set(Some(id.clone()));
            super::subtitles::focus_text(&id);
        }
        None => vo.fail(tr("That part is already covered by a subtitle. Highlight a part with no subtitle yet.")),
    }
}

/// Reads the playhead on its own, so the waveform isn't redrawn each tick.
#[component]
fn Playhead() -> Element {
    let vo = use_context::<Vo>();
    let left = (vo.time)() / 1000.0 * (vo.pps)();
    rsx! { div { class: "vo-playhead", style: "transform:translateX({left}px);" } }
}

#[component]
fn PlayButton() -> Element {
    let vo = use_context::<Vo>();
    let playing = (vo.playing)();
    rsx! {
        button { r#type: "button", class: "vo-play", title: if playing { tr("Pause (Space)") } else { tr("Play (Space)") },
            "aria-label": if playing { tr("Pause") } else { tr("Play") }, onclick: move |_| vo.toggle(),
            Icon { name: if playing { "pause" } else { "play" }, size: 16 }
        }
    }
}

#[component]
fn TimeReadout(duration: f64) -> Element {
    let vo = use_context::<Vo>();
    rsx! { span { class: "vo-time", "{clock((vo.time)())} / {clock(duration)}" } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_grabs_edges_before_bodies() {
        let cues = vec![CaptionCue { id: Id::new(), start: 1000.0, end: 2000.0, text: "a".into() }];
        // 100 px per second: the cue spans 100..200 px.
        assert!(matches!(hit(&cues, 96.0, 100.0), Some(Drag::Edge { edge: Edge::Start, .. })));
        assert!(matches!(hit(&cues, 205.0, 100.0), Some(Drag::Edge { edge: Edge::End, .. })));
        assert!(matches!(hit(&cues, 150.0, 100.0), Some(Drag::Move { offset, .. }) if offset == 500.0));
        assert!(hit(&cues, 300.0, 100.0).is_none());
    }

    #[test]
    fn ruler_marks_stay_apart() {
        assert_eq!(ruler_step(400.0), 0.5);
        assert_eq!(ruler_step(100.0), 1.0);
        assert_eq!(ruler_step(20.0), 5.0);
        assert_eq!(ruler_step(0.5), 120.0);
    }

    #[test]
    fn bars_draw_from_the_middle() {
        assert_eq!(bars_path(&[1.0, 0.0]), "M1.5 6.0V106.0M4.5 55.2V56.8");
    }
}
