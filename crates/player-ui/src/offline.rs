//! When the connection drops. The learner is told, what the LMS missed is
//! sent once it is back, and a course exported to work offline has its files
//! kept in the browser by the service worker the export put beside the page.

use std::cell::Cell;

use dioxus::prelude::*;
use web_sys::wasm_bindgen::closure::Closure;
use web_sys::wasm_bindgen::JsCast;
use web_sys::MessageEvent;

use crate::app::Ctl;

thread_local! {
    /// Every file of the course is kept in this browser.
    static KEPT: Cell<bool> = const { Cell::new(false) };
}

const TICK_MS: u32 = 1000;
/// Waits between tries to send what is unsent, in ticks.
const FIRST_WAIT: u32 = 5;
const LONGEST_WAIT: u32 = 60;

/// Whether the browser has a connection, as far as it knows.
pub fn online() -> bool {
    web_sys::window().is_none_or(|w| w.navigator().on_line())
}

/// The service worker the page names, if it has one.
fn worker_path() -> Option<String> {
    let doc = web_sys::window()?.document()?;
    let tag = doc.query_selector("meta[name=\"scormcraft-offline\"]").ok()??;
    tag.get_attribute("content").filter(|p| scormcraft_core::is_safe_asset_path(p) && !p.contains(':'))
}

/// The browser's service workers. A page that isn't on https has none.
fn workers() -> Option<web_sys::ServiceWorkerContainer> {
    let c = web_sys::window()?.navigator().service_worker();
    (!c.is_undefined()).then_some(c)
}

/// Start the worker. What it says later arrives in [`KEPT`].
async fn start(path: &str) -> Option<()> {
    let workers = workers()?;
    let heard = Closure::<dyn FnMut(MessageEvent)>::new(|e: MessageEvent| {
        if e.data().as_string().as_deref() == Some("scormcraft-kept") {
            KEPT.set(true);
        }
    });
    workers.add_event_listener_with_callback("message", heard.as_ref().unchecked_ref()).ok()?;
    // Lives as long as the page.
    heard.forget();
    // A browser may refuse (private windows, a sandboxed frame): the course
    // then plays as any other does.
    if wasm_bindgen_futures::JsFuture::from(workers.register(path)).await.is_err() {
        web_sys::console::warn_1(&"scormcraft: this browser won't keep the course for offline use".into());
        return None;
    }
    keep().await
}

/// Ask the worker to keep the course's files.
async fn keep() -> Option<()> {
    let ready = wasm_bindgen_futures::JsFuture::from(workers()?.ready().ok()?).await.ok()?;
    let registration: web_sys::ServiceWorkerRegistration = ready.dyn_into().ok()?;
    registration.active()?.post_message(&"scormcraft-keep".into()).ok()
}

/// The course no longer works offline: an earlier version may have, and its
/// worker and copy would stay in this browser for good.
async fn forget(course: &str) -> Option<()> {
    let found = wasm_bindgen_futures::JsFuture::from(workers()?.get_registration()).await.ok()?;
    let registration: web_sys::ServiceWorkerRegistration = found.dyn_into().ok()?;
    let ours = |w: Option<web_sys::ServiceWorker>| w.is_some_and(|w| w.script_url().ends_with("/scormcraft-offline.js"));
    if !ours(registration.active()) && !ours(registration.waiting()) {
        return None;
    }
    if let Ok(gone) = registration.unregister() {
        let _ = wasm_bindgen_futures::JsFuture::from(gone).await;
    }
    let caches = web_sys::window()?.caches().ok()?;
    let names = wasm_bindgen_futures::JsFuture::from(caches.keys()).await.ok()?;
    for name in js_sys::Array::from(&names).iter().filter_map(|n| n.as_string()) {
        if name.starts_with(&format!("scormcraft-offline:{course}:")) {
            let _ = wasm_bindgen_futures::JsFuture::from(caches.delete(&name)).await;
        }
    }
    Some(())
}

/// Watch the connection for as long as the player is up.
pub fn use_connection(ctl: Ctl) {
    use_future(move || async move {
        let worker = worker_path();
        if worker.is_none() {
            let id = ctl.engine.peek().course().id.to_string();
            let _ = forget(&id).await;
        }
        let started = match &worker {
            Some(path) => start(path).await.is_some(),
            None => false,
        };
        if worker.is_none() && !ctl.in_lms() {
            return;
        }
        let mut was_online = true;
        let (mut wait, mut ticks) = (FIRST_WAIT, 0);
        loop {
            scormcraft_platform::sleep(TICK_MS).await;
            ctl.settle();
            let now = online();
            if now != was_online {
                was_online = now;
                (wait, ticks) = (FIRST_WAIT, 0);
                ctl.connection_changed(now, KEPT.get());
                if now && started && !KEPT.get() {
                    keep().await;
                }
                continue;
            }
            if !now || !ctl.unsent() {
                (wait, ticks) = (FIRST_WAIT, 0);
                continue;
            }
            ticks += 1;
            if ticks >= wait {
                (wait, ticks) = ((wait * 2).min(LONGEST_WAIT), 0);
                ctl.send_again();
            }
        }
    });
}
