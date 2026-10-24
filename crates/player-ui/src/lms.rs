//! The player's connection to an LMS, when it runs inside one.
//!
//! The LMS offers a SCORM API object (`API` for 1.2, `API_1484_11` for
//! 2004) on a window above the player's, or on the window that opened it.
//! It is reached through reflection (`Reflect::get`, `Function::call`):
//! script text is never evaluated, which the security policy forbids. What
//! is reported, and the resume format, are in [`podium_player::lms`].

use std::cell::Cell;
use std::rc::Rc;

use js_sys::{Function, Reflect};
use podium_player::lms::{self, Api, Progress};
use podium_player::PlayerState;
use web_sys::wasm_bindgen::closure::Closure;
use web_sys::wasm_bindgen::{JsCast, JsValue};

/// How many windows up to look, as the SCORM standard's search does.
const MAX_DEPTH: usize = 500;

/// A live session with an LMS.
#[derive(Clone)]
pub struct Lms {
    api: Api,
    object: JsValue,
    started_ms: f64,
    finished: Rc<Cell<bool>>,
}

/// Where the learner was, from an earlier launch.
#[derive(Clone, Default)]
pub struct Resume {
    pub state: Option<PlayerState>,
    /// The slide id the LMS has as the learner's location.
    pub location: Option<String>,
}

impl Lms {
    /// Find the LMS's API and start a session, or `None` when the player
    /// is not inside an LMS (or the LMS refuses).
    pub fn connect() -> Option<Lms> {
        let window = web_sys::window()?;
        let (api, object) = find_in(&window).or_else(|| {
            let opener = window.opener().ok()?.dyn_into::<web_sys::Window>().ok()?;
            find_in(&opener)
        })?;
        let started_ms = window.performance().map(|p| p.now()).unwrap_or(0.0);
        let lms = Lms { api, object, started_ms, finished: Rc::new(Cell::new(false)) };
        let [init, ..] = lms::api_calls(api);
        if lms.call(init, &[""]).as_deref() != Some("true") {
            web_sys::console::warn_1(&"podium: the LMS refused to start the session".into());
            return None;
        }
        Some(lms)
    }

    pub fn api(&self) -> Api {
        self.api
    }

    /// Milliseconds since the session started.
    pub fn session_ms(&self) -> f64 {
        let now = web_sys::window().and_then(|w| w.performance()).map(|p| p.now()).unwrap_or(0.0);
        (now - self.started_ms).max(0.0)
    }

    /// What the LMS kept from the last launch.
    pub fn resume(&self) -> Resume {
        let (location, suspend) = lms::resume_elements(self.api);
        let [_, _, get, ..] = lms::api_calls(self.api);
        let read = |element: &str| self.call(get, &[element]).filter(|v| !v.is_empty());
        Resume { state: read(suspend).and_then(|text| lms::decode_state(&text)), location: read(location) }
    }

    /// Tell the LMS where the learner stands, and save it.
    pub fn report(&self, progress: &Progress) {
        if self.finished.get() {
            return;
        }
        let [_, _, _, set, commit] = lms::api_calls(self.api);
        for (element, value) in lms::cmi_values(self.api, progress) {
            if self.call(set, &[element, &value]).as_deref() != Some("true") {
                web_sys::console::warn_1(&format!("podium: the LMS did not accept {element}").into());
            }
        }
        self.call(commit, &[""]);
    }

    /// Report one last time and end the session. Later calls do nothing.
    pub fn finish(&self, progress: &Progress) {
        if self.finished.get() {
            return;
        }
        self.report(progress);
        self.finished.set(true);
        let [_, finish, ..] = lms::api_calls(self.api);
        self.call(finish, &[""]);
    }

    /// Call an API function with string arguments; its string result.
    fn call(&self, name: &str, args: &[&str]) -> Option<String> {
        let function = Reflect::get(&self.object, &name.into()).ok()?.dyn_into::<Function>().ok()?;
        let result = match args {
            [a] => function.call1(&self.object, &(*a).into()),
            [a, b] => function.call2(&self.object, &(*a).into(), &(*b).into()),
            _ => function.call0(&self.object),
        };
        result.ok()?.as_string()
    }
}

/// Look for the API on `start` and each window above it. A window of
/// another origin can't be read, so it is passed over.
fn find_in(start: &web_sys::Window) -> Option<(Api, JsValue)> {
    let mut window = start.clone();
    for _ in 0..MAX_DEPTH {
        for api in [Api::Scorm2004, Api::Scorm12] {
            if let Ok(found) = Reflect::get(&window, &lms::api_object(api).into()) {
                if found.is_object() {
                    return Some((api, found));
                }
            }
        }
        let parent = window.parent().ok().flatten()?;
        if js_sys::Object::is(&parent, &window) {
            return None;
        }
        window = parent;
    }
    None
}

/// Run `f` when the page is going away.
pub fn on_exit(f: impl Fn() + 'static) {
    let Some(window) = web_sys::window() else { return };
    let f = Rc::new(f);
    for event in ["pagehide", "unload"] {
        let f = f.clone();
        let handler = Closure::<dyn FnMut()>::new(move || f());
        let _ = window.add_event_listener_with_callback(event, handler.as_ref().unchecked_ref());
        // Lives as long as the page.
        handler.forget();
    }
}
