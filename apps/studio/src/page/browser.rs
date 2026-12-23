//! The browser's version: the DOM, through web-sys.

use web_sys::wasm_bindgen::JsCast;

use super::{Found, Rect};

fn document() -> Option<web_sys::Document> {
    web_sys::window()?.document()
}

fn rect_of(el: &web_sys::Element) -> Rect {
    let r = el.get_bounding_client_rect();
    Rect { left: r.left(), top: r.top(), width: r.width(), height: r.height() }
}

/// The window's inner width and height, in CSS pixels.
pub fn window_size() -> (f64, f64) {
    let w = web_sys::window();
    let get = |v: Option<Result<web_sys::wasm_bindgen::JsValue, web_sys::wasm_bindgen::JsValue>>| v.and_then(|v| v.ok()).and_then(|v| v.as_f64());
    (get(w.as_ref().map(|w| w.inner_width())).unwrap_or(1024.0), get(w.as_ref().map(|w| w.inner_height())).unwrap_or(800.0))
}

/// The box of the first element matching `selector`.
pub async fn rect(selector: &str) -> Option<Rect> {
    Some(rect_of(&document()?.query_selector(selector).ok()??))
}

/// Every element matching `selector`, with its `attr` and box.
pub async fn boxes(selector: &str, attr: &str) -> Vec<Found> {
    let Some(list) = document().and_then(|d| d.query_selector_all(selector).ok()) else { return Vec::new() };
    (0..list.length())
        .filter_map(|i| list.item(i)?.dyn_into::<web_sys::Element>().ok())
        .map(|el| Found { value: el.get_attribute(attr), rect: rect_of(&el) })
        .collect()
}

/// Give `class` to the elements matching `selector` whose `attr` is one of
/// `values`, and take it from the others.
pub fn mark(selector: &str, attr: &str, values: &[String], class: &str) {
    let Some(list) = document().and_then(|d| d.query_selector_all(selector).ok()) else { return };
    for i in 0..list.length() {
        let Some(el) = list.item(i).and_then(|n| n.dyn_into::<web_sys::Element>().ok()) else { continue };
        let on = el.get_attribute(attr).is_some_and(|v| values.contains(&v));
        let _ = el.class_list().toggle_with_force(class, on);
    }
}

/// Focus the field matching `selector` and select its text.
pub fn select_text(selector: &str) {
    let Some(el) = document().and_then(|d| d.query_selector(selector).ok().flatten()) else { return };
    if let Some(i) = el.dyn_ref::<web_sys::HtmlInputElement>() {
        let _ = i.focus();
        i.select();
    } else if let Some(t) = el.dyn_ref::<web_sys::HtmlTextAreaElement>() {
        let _ = t.focus();
        t.select();
    }
}

/// Put `text` on the clipboard; whether it got there. The browser is asked
/// at once, while the click that wants it still counts.
pub fn copy_text(text: &str) -> impl std::future::Future<Output = bool> + 'static {
    // Over plain HTTP a page has no clipboard at all.
    let asked = web_sys::window().filter(|w| w.is_secure_context()).map(|w| w.navigator().clipboard().write_text(text));
    async move {
        match asked {
            Some(p) => wasm_bindgen_futures::JsFuture::from(p).await.is_ok(),
            None => false,
        }
    }
}

/// Offer `bytes` to the user as a file called `name`; whether it started.
pub async fn save_file(name: &str, mime: &str, bytes: Vec<u8>) -> bool {
    let parts = web_sys::js_sys::Array::of1(&web_sys::js_sys::Uint8Array::from(bytes.as_slice()));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(mime);
    let Ok(blob) = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts) else { return false };
    let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else { return false };
    let link = document().and_then(|d| d.create_element("a").ok()).and_then(|a| a.dyn_into::<web_sys::HtmlAnchorElement>().ok());
    let started = link.is_some_and(|a| {
        a.set_href(&url);
        a.set_download(name);
        a.click();
        true
    });
    let _ = web_sys::Url::revoke_object_url(&url);
    started
}

/// Load the page again, for the latest of everything.
pub fn reload() {
    if let Some(w) = web_sys::window() {
        let _ = w.location().reload();
    }
}

/// A value kept in the page's local storage (`None` when there is none, or
/// storage is blocked).
pub async fn storage_get(key: &str) -> Option<String> {
    web_sys::window()?.local_storage().ok()??.get_item(key).ok()?
}

/// Keep `value` under `key` in the page's local storage, if it allows it.
pub fn storage_set(key: &str, value: &str) {
    if let Some(s) = web_sys::window().and_then(|w| w.local_storage().ok()).flatten() {
        let _ = s.set_item(key, value);
    }
}

/// The browser's language, such as `es-MX`.
pub async fn system_language() -> Option<String> {
    web_sys::window()?.navigator().language()
}

/// Set an attribute on the page's root element.
pub fn set_root_attr(name: &str, value: &str) {
    if let Some(d) = document().and_then(|d| d.document_element()) {
        let _ = d.set_attribute(name, value);
    }
}
