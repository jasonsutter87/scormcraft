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

/// The browser's service workers. A page that isn't on https has none, and in
/// a sandboxed one only asking is an error.
fn workers() -> Option<web_sys::ServiceWorkerContainer> {
    let c = js_sys::Reflect::get(&web_sys::window()?.navigator(), &"serviceWorker".into()).ok()?;
    (!c.is_undefined()).then(|| c.unchecked_into())
}

/// Start the worker. What it says later arrives in [`KEPT`].
async fn start(path: &str) -> Option<()> {
    let workers = workers()?;
    let heard = Closure::<dyn FnMut(MessageEvent)>::new(|e: MessageEvent| {
        match e.data().as_string().as_deref() {
            Some("scormcraft-kept") => KEPT.set(true),
            Some("scormcraft-not-kept") => {
                web_sys::console::warn_1(&"scormcraft: not every file could be kept for offline use; the host may be changing the course's files".into());
            }
            _ => {}
        }
    });
    workers.add_event_listener_with_callback("message", heard.as_ref().unchecked_ref()).ok()?;
    // Lives as long as the page.
    heard.forget();
    // A new version of the course brings a new worker, with nothing kept yet.
    let changed = Closure::<dyn FnMut()>::new(|| {
        wasm_bindgen_futures::spawn_local(async {
            keep().await;
        });
    });
    workers.add_event_listener_with_callback("controllerchange", changed.as_ref().unchecked_ref()).ok()?;
    changed.forget();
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

/// Whether a worker keeps this course. One that can't be read may.
async fn serves(registration: &web_sys::ServiceWorkerRegistration, course: &str) -> bool {
    let script = async {
        let worker = registration.active().or_else(|| registration.waiting()).or_else(|| registration.installing())?;
        let res = wasm_bindgen_futures::JsFuture::from(web_sys::window()?.fetch_with_str(&worker.script_url())).await.ok()?;
        let res = res.dyn_into::<web_sys::Response>().ok().filter(web_sys::Response::ok)?;
        wasm_bindgen_futures::JsFuture::from(res.text().ok()?).await.ok()?.as_string()
    };
    script.await.is_none_or(|s| !s.contains("scormcraft-offline:") || s.contains(course))
}

/// The course no longer works offline: an earlier version may have, and its
/// worker and copy would stay in this browser for good.
async fn forget(course: &str) -> Option<()> {
    let found = wasm_bindgen_futures::JsFuture::from(workers()?.get_registrations()).await.ok()?;
    let is_ours = |w: Option<web_sys::ServiceWorker>| w.is_some_and(|w| w.script_url().ends_with("/scormcraft-offline.js"));
    let found = js_sys::Array::from(&found);
    let ours = found
        .iter()
        .filter_map(|r| r.dyn_into::<web_sys::ServiceWorkerRegistration>().ok())
        .filter(|r| is_ours(r.active()) || is_ours(r.waiting()) || is_ours(r.installing()));
    // Only the one for this page's own folder: a course in a folder above, or
    // beside this one, looks after itself.
    let page = web_sys::window()?.location();
    let (origin, path) = (page.origin().ok()?, page.pathname().ok()?);
    let home = format!("{origin}{}", &path[..=path.rfind('/')?]);
    let (here, elsewhere): (Vec<_>, Vec<_>) = ours.partition(|r| r.scope() == home);
    let registration = here.into_iter().next()?;
    if let Ok(gone) = registration.unregister() {
        let _ = wasm_bindgen_futures::JsFuture::from(gone).await;
    }
    // The same course in another folder shares the copy.
    for r in elsewhere {
        if serves(&r, course).await {
            return Some(());
        }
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
            // A try that takes its time is neither over nor a success.
            if now && ctl.busy() {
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
