//! Keyboard helpers shared by the editor's dialogs, menus and custom
//! controls: remembering where focus was so it can go back, keeping Tab
//! inside a modal, arrow-key movement in a menu, and the Enter/Space test
//! for controls that are not real buttons.
//!
//! These talk to the DOM directly. The server's content security policy
//! forbids evaluating script text, so nothing here may build JavaScript.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use dioxus::prelude::*;
use web_sys::wasm_bindgen::closure::Closure;
use web_sys::wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement};

/// What Tab can reach.
const FOCUSABLE: &str = r#"a[href],button:not([disabled]),input:not([disabled]):not([type=hidden]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])"#;

/// Marks an element whose keyboard handling is already attached.
const HANDLED: &str = "data-podium-keys";

thread_local! {
    /// Where focus goes back to, by the token [`use_return_focus`] gave.
    static RETURN: RefCell<HashMap<String, Element>> = RefCell::new(HashMap::new());
    /// What opened each open menu, by the menu's DOM id.
    static OPENERS: RefCell<HashMap<String, Element>> = RefCell::new(HashMap::new());
}

/// A DOM id that is unique for the page's lifetime, for finding an element
/// again.
pub fn next_id(prefix: &str) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{prefix}-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Enter or Space: what a button treats as a click.
pub fn activates(e: &KeyboardEvent) -> bool {
    matches!(e.key(), Key::Enter) || matches!(e.key(), Key::Character(ref c) if c == " ")
}

fn document() -> Option<web_sys::Document> {
    web_sys::window()?.document()
}

fn by_id(id: &str) -> Option<Element> {
    document()?.get_element_by_id(id)
}

fn focus(el: &Element) {
    if let Some(h) = el.dyn_ref::<HtmlElement>() {
        let _ = h.focus();
    }
}

/// The element in focus, or what opened the menu it is in, since a menu
/// item is gone by the time a dialog it opened closes.
fn focus_origin() -> Option<Element> {
    let el = document()?.active_element()?;
    let menu = el.closest(r#"[role="menu"]"#).ok().flatten();
    let opener = menu.and_then(|m| OPENERS.with(|o| o.borrow().get(&m.id()).cloned()));
    Some(opener.unwrap_or(el))
}

/// Remember the focused element now and give focus back to it when the
/// calling component goes away. Call it from a component that is mounted
/// when a dialog or menu opens: the element in focus is still the one that
/// opened it, because the new markup is not on the page yet. Returns a
/// token that [`menu_keys`] takes for a menu.
pub fn use_return_focus() -> String {
    let token = use_hook(|| {
        let token = next_id("return");
        if let Some(el) = focus_origin() {
            RETURN.with(|r| r.borrow_mut().insert(token.clone(), el));
        }
        token
    });
    let owned = token.clone();
    use_drop(move || {
        let Some(el) = RETURN.with(|r| r.borrow_mut().remove(&owned)) else { return };
        // After the closing markup is gone, or focus would land on it.
        gloo_timers::callback::Timeout::new(0, move || {
            if el.is_connected() {
                focus(&el);
            }
        })
        .forget();
    });
    token
}

/// Elements Tab can reach inside `root`, in order, that are on screen.
fn focusables(root: &Element, selector: &str) -> Vec<HtmlElement> {
    let Ok(list) = root.query_selector_all(selector) else { return Vec::new() };
    (0..list.length())
        .filter_map(|i| list.item(i))
        .filter_map(|n| n.dyn_into::<HtmlElement>().ok())
        .filter(|h| h.get_client_rects().length() > 0)
        .collect()
}

/// Attach `handler` to `root`'s key presses once, however often it mounts.
fn on_keys(root: &Element, handler: impl FnMut(web_sys::KeyboardEvent) + 'static) {
    if root.has_attribute(HANDLED) {
        return;
    }
    let _ = root.set_attribute(HANDLED, "");
    let cb = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(handler);
    let _ = root.add_event_listener_with_callback("keydown", cb.as_ref().unchecked_ref());
    // The listener lives as long as the element; the browser drops both.
    cb.forget();
}

/// Keep Tab and Shift+Tab inside element `id`, wrapping at the ends. Call it
/// from the element's `onmounted`.
pub fn trap_focus(id: &str) {
    let Some(root) = by_id(id) else { return };
    let inner = root.clone();
    on_keys(&root, move |e| {
        if e.key() != "Tab" {
            return;
        }
        let all = focusables(&inner, FOCUSABLE);
        let (Some(first), Some(last)) = (all.first(), all.last()) else {
            e.prevent_default();
            focus(&inner);
            return;
        };
        let at = document().and_then(|d| d.active_element());
        let is = |h: &HtmlElement| at.as_ref().is_some_and(|a| a == h.unchecked_ref::<Element>());
        let at_root = at.as_ref() == Some(&inner);
        if e.shift_key() && (is(first) || at_root) {
            e.prevent_default();
            let _ = last.focus();
        } else if !e.shift_key() && is(last) {
            e.prevent_default();
            let _ = first.focus();
        }
    });
}

/// Make element `id` a keyboard menu: focus its first item, move between
/// items with the arrow keys, Home and End, and keep Tab among them. Call it
/// from the menu's `onmounted`; `opener` is the token [`use_return_focus`]
/// gave, so a dialog a menu item opens knows where to return.
pub fn menu_keys(id: &str, opener: &str) {
    let Some(root) = by_id(id) else { return };
    OPENERS.with(|o| {
        let mut o = o.borrow_mut();
        // Menus that have closed since.
        o.retain(|menu, _| by_id(menu).is_some());
        if let Some(el) = RETURN.with(|r| r.borrow().get(opener).cloned()) {
            o.insert(id.to_owned(), el);
        }
    });
    const ITEMS: &str = r#"[role="menuitem"]:not([disabled])"#;
    if let Some(first) = focusables(&root, ITEMS).first() {
        let _ = first.focus();
    }
    let inner = root.clone();
    on_keys(&root, move |e| {
        let all = focusables(&inner, ITEMS);
        let n = all.len();
        if n == 0 {
            return;
        }
        let active = document().and_then(|d| d.active_element());
        let at = all.iter().position(|h| active.as_ref().is_some_and(|a| a == h.unchecked_ref::<Element>()));
        let next = |step: isize| at.map_or(if step > 0 { 0 } else { n - 1 }, |i| (i as isize + step).rem_euclid(n as isize) as usize);
        let to = match (e.key().as_str(), e.shift_key()) {
            ("ArrowDown", _) | ("Tab", false) => next(1),
            ("ArrowUp", _) | ("Tab", true) => next(-1),
            ("Home", _) => 0,
            ("End", _) => n - 1,
            _ => return,
        };
        e.prevent_default();
        let _ = all[to].focus();
    });
}

/// If element `id` has focus, move it to the first `fallback` match once
/// `id` is gone, so the keyboard isn't stranded on the page.
pub fn refocus_if_lost(id: &str, fallback: &'static str) {
    let focused = document().and_then(|d| d.active_element()).is_some_and(|a| a.id() == id);
    if !focused {
        return;
    }
    gloo_timers::callback::Timeout::new(0, move || {
        if let Some(el) = document().and_then(|d| d.query_selector(fallback).ok().flatten()) {
            focus(&el);
        }
    })
    .forget();
}

/// Focus element `id` and select everything in it, for editing text in place.
pub fn focus_and_select_all(id: &str) {
    let Some(el) = by_id(id) else { return };
    focus(&el);
    let Some(doc) = document() else { return };
    if let (Ok(range), Ok(Some(sel))) = (doc.create_range(), web_sys::window().map_or(Ok(None), |w| w.get_selection())) {
        if range.select_node_contents(&el).is_ok() {
            let _ = sel.remove_all_ranges();
            let _ = sel.add_range(&range);
        }
    }
}

/// Take focus away from element `id`.
pub fn blur(id: &str) {
    if let Some(h) = by_id(id).and_then(|el| el.dyn_into::<HtmlElement>().ok()) {
        let _ = h.blur();
    }
}

/// The HTML inside element `id`, if it is on the page.
pub fn inner_html(id: &str) -> Option<String> {
    by_id(id).map(|el| el.inner_html())
}

/// The top-left of element `id` in client coordinates, or the page's middle
/// if it is not there. Where a keyboard-opened context menu appears.
pub async fn anchor_of(id: &str) -> (f64, f64) {
    if let Some(r) = by_id(id).map(|el| el.get_bounding_client_rect()) {
        return (r.left() + 8.0, r.top() + 8.0);
    }
    let size = web_sys::window().map(|w| (w.inner_width(), w.inner_height()));
    match size {
        Some((Ok(w), Ok(h))) => (w.as_f64().unwrap_or(160.0) / 2.0, h.as_f64().unwrap_or(160.0) / 2.0),
        _ => (80.0, 80.0),
    }
}

/// Send the pointer's events to the element until it is released, so a drag
/// carries on outside it.
pub fn capture_pointer(id: &str, pointer_id: i32) {
    if let Some(el) = by_id(id) {
        let _ = el.set_pointer_capture(pointer_id);
    }
}

/// Whether the element runs past the right edge of the window.
pub fn overflows_right(id: &str) -> bool {
    let width = web_sys::window().and_then(|w| w.inner_width().ok()).and_then(|w| w.as_f64());
    match (by_id(id), width) {
        (Some(el), Some(w)) => el.get_bounding_client_rect().right() > w,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The server's content security policy blocks evaluated script, and a
    /// blocked call panics the app; the browser UIs must use the DOM.
    #[test]
    fn no_browser_code_evaluates_script_text() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let mut found = Vec::new();
        for dir in ["apps/studio/src", "crates/player-ui/src", "crates/render/src"] {
            let mut stack = vec![std::path::PathBuf::from(format!("{root}/{dir}"))];
            while let Some(path) = stack.pop() {
                for entry in std::fs::read_dir(&path).unwrap().flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        stack.push(p);
                    } else if p.extension().is_some_and(|e| e == "rs") && p.file_name().is_some_and(|n| n != "a11y.rs") {
                        let text = std::fs::read_to_string(&p).unwrap();
                        let code = text.lines().filter(|l| !l.trim_start().starts_with("//"));
                        if code.into_iter().any(|l| l.contains("document::eval") || l.contains("eval(") || l.contains("Function::new")) {
                            found.push(p.display().to_string());
                        }
                    }
                }
            }
        }
        assert!(found.is_empty(), "these evaluate script text: {found:?}");
    }

    #[test]
    fn ids_do_not_repeat() {
        assert_ne!(next_id("a"), next_id("a"));
        assert!(next_id("pop").starts_with("pop-"));
    }
}
