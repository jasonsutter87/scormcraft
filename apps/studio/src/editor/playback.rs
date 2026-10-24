//! Playing the slide on the canvas: the playhead advances while `playing`,
//! whether or not the timeline is open, and stops at the slide's end or at
//! `play_until` (set when previewing one effect).

use dioxus::prelude::*;

use super::ui::Ui;
use super::Doc;

/// How often the playhead advances while playing, in ms.
const PLAY_TICK_MS: u32 = 33;

/// Shortest slide length the playhead runs to, in ms.
const MIN_PLAY_MS: f64 = 100.0;

fn now_ms() -> f64 {
    web_sys::window().and_then(|w| w.performance()).map(|p| p.now()).unwrap_or(0.0)
}

/// Run the playhead for the editor. Call once, from the workspace.
pub fn use_playback(doc: Doc, mut ui: Ui) {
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
            let slide_end = super::layers::edit_length(&slide, doc.active_layer().as_ref()).max(MIN_PLAY_MS);
            let end = ui.play_until.peek().map_or(slide_end, |u| u.min(slide_end));
            let next = ui.playhead.peek().unwrap_or(0.0) + step;
            if next >= end {
                ui.playhead.set(Some(end));
                ui.playing.set(false);
                ui.play_until.set(None);
            } else {
                ui.playhead.set(Some(next));
            }
        }
    });
}

/// Play the slide on the canvas from `from` ms, to `until` or the end.
pub fn play(mut ui: Ui, from: f64, until: Option<f64>) {
    ui.play_until.set(until);
    ui.playhead.set(Some(from.max(0.0)));
    ui.playing.set(true);
}
