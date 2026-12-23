//! The Mac app's version: the helpers it installs in its windows
//! (`desktop/dom.js`) and macOS's own dialogs.

use scormcraft_platform::{eval, js_str, run};

use super::{Found, Rect};

/// The window's inner width and height, in points.
pub fn window_size() -> (f64, f64) {
    #[cfg(feature = "desktop")]
    {
        let w = dioxus::desktop::window();
        let s = w.window.inner_size().to_logical::<f64>(w.window.scale_factor());
        (s.width, s.height)
    }
    #[cfg(not(feature = "desktop"))]
    {
        (1024.0, 800.0)
    }
}

/// The box of the first element matching `selector`.
pub async fn rect(selector: &str) -> Option<Rect> {
    eval::<Option<Rect>>(&format!("return scormcraft.rect({});", js_str(selector))).await.flatten()
}

/// Every element matching `selector`, with its `attr` and box.
pub async fn boxes(selector: &str, attr: &str) -> Vec<Found> {
    #[derive(serde::Deserialize)]
    struct Raw {
        attrs: std::collections::HashMap<String, Option<String>>,
        left: f64,
        top: f64,
        width: f64,
        height: f64,
    }
    let raw: Vec<Raw> = eval(&format!("return scormcraft.boxes({}, [{}]);", js_str(selector), js_str(attr))).await.unwrap_or_default();
    raw.into_iter()
        .map(|r| Found { value: r.attrs.get(attr).cloned().flatten(), rect: Rect { left: r.left, top: r.top, width: r.width, height: r.height } })
        .collect()
}

/// Give `class` to the elements matching `selector` whose `attr` is one of
/// `values`, and take it from the others.
pub fn mark(selector: &str, attr: &str, values: &[String], class: &str) {
    let values = serde_json::to_string(values).unwrap_or_else(|_| "[]".into());
    run(&format!(
        "const v = {values}; for (const el of document.querySelectorAll({})) el.classList.toggle({}, v.includes(el.getAttribute({})));",
        js_str(selector),
        js_str(class),
        js_str(attr)
    ));
}

/// Focus the field matching `selector` and select its text.
pub fn select_text(selector: &str) {
    run(&format!("const el = document.querySelector({}); if (el) {{ el.focus(); if (el.select) el.select(); }}", js_str(selector)));
}

/// Put `text` on the clipboard; whether it got there. The system is asked, not
/// the web view, which has no clipboard where the app's page doesn't count as
/// a secure one (Windows).
pub fn copy_text(text: &str) -> impl std::future::Future<Output = bool> + 'static {
    std::future::ready(copy(text))
}

#[cfg(feature = "desktop")]
fn copy(text: &str) -> bool {
    // Kept open: on Linux the program that copied is asked for the text when
    // it is pasted.
    thread_local! {
        static CLIPBOARD: std::cell::RefCell<Option<arboard::Clipboard>> = const { std::cell::RefCell::new(None) };
    }
    CLIPBOARD.with_borrow_mut(|c| {
        if c.is_none() {
            *c = arboard::Clipboard::new().ok();
        }
        c.as_mut().is_some_and(|c| c.set_text(text).is_ok())
    })
}

#[cfg(not(feature = "desktop"))]
fn copy(_: &str) -> bool {
    false
}

/// Ask where to save a file called `name` that is still to be made; `None`
/// when the person changed their mind.
#[cfg(feature = "desktop")]
pub async fn save_path(name: &str) -> Option<std::path::PathBuf> {
    // Development builds under test save without asking.
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("SCORMCRAFT_SAVE_DIR") {
        let safe: String = name.chars().filter(|c| !matches!(c, '/' | '\\')).collect();
        return Some(std::path::Path::new(&dir).join(safe));
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_owned());
    let mut dialog = rfd::AsyncFileDialog::new().set_file_name(name);
    if let Some(ext) = &ext {
        dialog = dialog.add_filter(ext.to_uppercase(), &[ext.as_str()]);
    }
    dialog.save_file().await.map(|f| f.path().to_path_buf())
}

/// Ask where to save `bytes` as `name`, and save it there; whether it was
/// saved.
pub async fn save_file(name: &str, mime: &str, bytes: Vec<u8>) -> bool {
    let _ = mime;
    #[cfg(feature = "desktop")]
    {
        match save_path(name).await {
            Some(path) => std::fs::write(path, &bytes).is_ok(),
            None => false,
        }
    }
    #[cfg(not(feature = "desktop"))]
    {
        let _ = (name, bytes);
        false
    }
}

/// Bumped to start the studio over: the app keys its whole tree on it.
pub static RELOADS: dioxus::prelude::GlobalSignal<u32> = dioxus::prelude::Signal::global(|| 0);

/// Show the latest of everything: the studio starts over, as a page does
/// when it loads again (a web view reload keeps the app's state).
pub fn reload() {
    *RELOADS.write() += 1;
}

/// A value kept in the web view's local storage (`None` when there is none,
/// or storage is blocked).
pub async fn storage_get(key: &str) -> Option<String> {
    eval::<Option<String>>(&format!("try {{ return localStorage.getItem({}); }} catch (e) {{ return null; }}", js_str(key))).await.flatten()
}

/// Keep `value` under `key` in the web view's local storage, if it allows it.
pub fn storage_set(key: &str, value: &str) {
    run(&format!("try {{ localStorage.setItem({}, {}); }} catch (e) {{}}", js_str(key), js_str(value)));
}

/// The web view's language, such as `es-MX`.
pub async fn system_language() -> Option<String> {
    eval::<Option<String>>("try { return navigator.language || null; } catch (e) { return null; }").await.flatten()
}

/// Set an attribute on the page's root element.
pub fn set_root_attr(name: &str, value: &str) {
    run(&format!("document.documentElement.setAttribute({}, {});", js_str(name), js_str(value)));
}
