//! A handle that resizes the panel below it, such as the timeline: drag it
//! up to make the panel taller, or focus it and use the arrow keys.
//!
//! The handle sits in the gap above the panel. While dragging it captures
//! the pointer, so the drag carries on when the pointer leaves the handle.

use dioxus::prelude::*;

use super::a11y;

/// How far one arrow key press moves the handle, in px.
const KEY_STEP: f64 = 16.0;

/// Height kept for everything above and beside the panel when it grows: the
/// top bar, toolbar, a canvas big enough to work on, the notes and the status
/// bar.
const KEEP: f64 = 480.0;

fn window_height() -> f64 {
    web_sys::window().and_then(|w| w.inner_height().ok()).and_then(|h| h.as_f64()).unwrap_or(800.0)
}

fn clamp(size: f64, min: f64) -> f64 {
    size.min(window_height() - KEEP).max(min)
}

/// Resizes `size` (the panel's height in px), never below `min`.
#[component]
pub fn Splitter(size: Signal<f64>, min: f64, label: String) -> Element {
    let dom_id = use_hook(|| a11y::next_id("splitter"));
    // Where the drag started: the pointer's y and the size then.
    let mut drag = use_signal(|| None::<(f64, f64)>);
    let now = size();
    rsx! {
        div {
            id: "{dom_id}",
            class: if drag().is_some() { "splitter dragging" } else { "splitter" },
            role: "separator",
            tabindex: "0",
            "aria-orientation": "horizontal",
            "aria-label": "{label}",
            "aria-valuenow": "{now.round()}",
            "aria-valuemin": "{min}",
            title: "Drag to resize",
            onpointerdown: {
                let dom_id = dom_id.clone();
                move |e: PointerEvent| {
                    e.prevent_default();
                    a11y::capture_pointer(&dom_id, e.data().pointer_id());
                    drag.set(Some((e.client_coordinates().y, *size.peek())));
                }
            },
            onpointermove: move |e: PointerEvent| {
                let Some((start_y, start)) = *drag.peek() else { return };
                size.set(clamp(start + (start_y - e.client_coordinates().y), min));
            },
            onpointerup: move |_| drag.set(None),
            onlostpointercapture: move |_| drag.set(None),
            onkeydown: move |e: KeyboardEvent| {
                let step = match e.key() {
                    Key::ArrowUp => KEY_STEP,
                    Key::ArrowDown => -KEY_STEP,
                    _ => return,
                };
                e.prevent_default();
                e.stop_propagation();
                let next = clamp(*size.peek() + step, min);
                size.set(next);
            },
        }
    }
}
