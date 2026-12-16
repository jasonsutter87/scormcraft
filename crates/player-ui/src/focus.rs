//! Moving keyboard focus: into a dialog, around inside it and back out.
//! In the browser the DOM does it, never script text, which the page's
//! security policy forbids. The Mac app has its own way (`crate::native`).

use dioxus::prelude::*;
#[cfg(target_arch = "wasm32")]
use web_sys::wasm_bindgen::JsCast;
#[cfg(target_arch = "wasm32")]
use web_sys::HtmlElement;

/// Something that can be given focus back: an element in the browser, a
/// token for one in the Mac app.
#[cfg(target_arch = "wasm32")]
pub type Focusable = HtmlElement;
#[cfg(not(target_arch = "wasm32"))]
pub type Focusable = crate::native::FocusToken;

/// What can take a Tab.
const FOCUSABLE: &str = "button:not([disabled]), a[href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex=\"-1\"])";

#[cfg(target_arch = "wasm32")]
fn document() -> Option<web_sys::Document> {
    web_sys::window().and_then(|w| w.document())
}

/// The element that has focus now.
pub fn active() -> Option<Focusable> {
    #[cfg(target_arch = "wasm32")]
    return document()?.active_element()?.dyn_into().ok();
    #[cfg(not(target_arch = "wasm32"))]
    return crate::native::active();
}

/// Focus `el` once the page has caught up with the render that is under
/// way: an element that was inert or not yet there can't take it yet.
pub fn focus_later(el: Option<Focusable>) {
    let Some(el) = el else { return };
    // Not a task of the component that asks: a dialog asks as it goes away,
    // and its tasks go with it.
    #[cfg(target_arch = "wasm32")]
    scormcraft_platform::after(0, move || {
        let _ = el.focus();
    });
    #[cfg(not(target_arch = "wasm32"))]
    crate::native::focus_later(el);
}

/// Focus the element with `id`, after the render in progress.
pub fn focus_id_later(id: &str) {
    #[cfg(target_arch = "wasm32")]
    focus_later(document().and_then(|d| d.get_element_by_id(id)).and_then(|e| e.dyn_into::<HtmlElement>().ok()));
    #[cfg(not(target_arch = "wasm32"))]
    crate::native::focus_id_later(id);
}

/// Focus the first control inside the element `id`, or the element itself.
/// In the Mac app this also keeps Tab inside it (see [`trap_tab`]).
pub fn focus_first(id: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(root) = document().and_then(|d| d.get_element_by_id(id)) else { return };
        let first = root.query_selector(FOCUSABLE).ok().flatten().unwrap_or(root);
        if let Ok(el) = first.dyn_into::<HtmlElement>() {
            let _ = el.focus();
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    crate::native::focus_first(id, FOCUSABLE);
}

/// Keep Tab inside the element `id`: from its last control it goes to the
/// first, and Shift+Tab the other way. Call from `onkeydown`. The Mac app's
/// window does this itself, from [`focus_first`].
#[cfg(not(target_arch = "wasm32"))]
pub fn trap_tab(_id: &str, _e: &KeyboardEvent) {}

/// Keep Tab inside the element `id`: from its last control it goes to the
/// first, and Shift+Tab the other way. Call from `onkeydown`.
#[cfg(target_arch = "wasm32")]
pub fn trap_tab(id: &str, e: &KeyboardEvent) {
    if e.key() != Key::Tab {
        return;
    }
    let Some(doc) = document() else { return };
    let Some(root) = doc.get_element_by_id(id) else { return };
    let Ok(list) = root.query_selector_all(FOCUSABLE) else { return };
    let items: Vec<HtmlElement> = (0..list.length()).filter_map(|i| list.item(i)?.dyn_into().ok()).collect();
    let (Some(first), Some(last)) = (items.first(), items.last()) else {
        e.prevent_default();
        return;
    };
    let here = doc.active_element();
    let at = |el: &HtmlElement| here.as_ref().is_some_and(|h| h == el.as_ref() as &web_sys::Element);
    let inside = here.as_ref().is_some_and(|h| root.contains(Some(h)));
    if e.modifiers().shift() {
        if at(first) || !inside {
            e.prevent_default();
            let _ = last.focus();
        }
    } else if at(last) || !inside {
        e.prevent_default();
        let _ = first.focus();
    }
}

/// Scroll the element `id` into view inside its scrolling parent, without
/// moving the page.
#[cfg(not(target_arch = "wasm32"))]
pub fn scroll_into_view(id: &str) {
    crate::native::scroll_into_view(id);
}

/// Scroll the element `id` into view inside its scrolling parent, without
/// moving the page.
#[cfg(target_arch = "wasm32")]
pub fn scroll_into_view(id: &str) {
    let Some(el) = document().and_then(|d| d.get_element_by_id(id)) else { return };
    let opts = web_sys::ScrollIntoViewOptions::new();
    opts.set_block(web_sys::ScrollLogicalPosition::Nearest);
    el.scroll_into_view_with_scroll_into_view_options(&opts);
}

/// Focus the first element matching `selector`.
#[cfg(not(target_arch = "wasm32"))]
pub fn focus_selector(selector: &str) {
    crate::native::focus_selector(selector);
}

/// Focus the first element matching `selector`.
#[cfg(target_arch = "wasm32")]
pub fn focus_selector(selector: &str) {
    let el = document().and_then(|d| d.query_selector(selector).ok().flatten()).and_then(|e| e.dyn_into::<HtmlElement>().ok());
    if let Some(el) = el {
        let _ = el.focus();
    }
}
