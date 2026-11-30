//! The Mac app's version: the same behaviour, done by the helpers the app
//! installs in its windows (`desktop/dom.js`, as `window.scormcraft`).

use dioxus::prelude::*;
use scormcraft_platform::{eval, js_str, run};

use super::next_id;

/// Remember the focused element now and give focus back to it when the
/// calling component goes away (see the browser version).
pub fn use_return_focus() -> String {
    let token = use_hook(|| {
        let token = next_id("return");
        run(&format!("scormcraft.remember({})", js_str(&token)));
        token
    });
    let owned = token.clone();
    use_drop(move || run(&format!("setTimeout(() => scormcraft.restore({}), 0)", js_str(&owned))));
    token
}

/// Keep Tab and Shift+Tab inside element `id`, wrapping at the ends.
pub fn trap_focus(id: &str) {
    run(&format!("scormcraft.trap({})", js_str(id)));
}

/// Make element `id` a keyboard menu (see the browser version).
pub fn menu_keys(id: &str, opener: &str) {
    run(&format!("scormcraft.menu({}, {})", js_str(id), js_str(opener)));
}

/// If element `id` has focus, move it to the first `fallback` match once
/// `id` is gone.
pub fn refocus_if_lost(id: &str, fallback: &'static str) {
    run(&format!("scormcraft.refocus({}, {})", js_str(id), js_str(fallback)));
}

/// Focus element `id` and select everything in it.
pub fn focus_and_select_all(id: &str) {
    run(&format!("scormcraft.selectAll({})", js_str(id)));
}

/// Take focus away from element `id`.
pub fn blur(id: &str) {
    run(&format!("scormcraft.blur({})", js_str(id)));
}

/// The HTML inside element `id`, if it is on the page.
pub async fn inner_html(id: &str) -> Option<String> {
    eval::<Option<String>>(&format!("return scormcraft.html({});", js_str(id))).await.flatten()
}

/// The top-left of element `id` in client coordinates, or the page's middle.
pub async fn anchor_of(id: &str) -> (f64, f64) {
    eval::<(f64, f64)>(&format!("return scormcraft.anchor({});", js_str(id))).await.unwrap_or((80.0, 80.0))
}

/// Send the pointer's events to the element until it is released.
pub fn capture_pointer(id: &str, pointer_id: i32) {
    run(&format!("scormcraft.capture({}, {pointer_id})", js_str(id)));
}

/// Whether the element runs past the right edge of the window.
pub async fn overflows_right(id: &str) -> bool {
    eval::<bool>(&format!("return scormcraft.overflowsRight({});", js_str(id))).await.unwrap_or(false)
}
