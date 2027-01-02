//! The player's connection to an LMS, when it runs inside one: through a
//! SCORM API, an xAPI Learning Record Store (see `crate::xapi`), or the
//! SCORMCraft server an LMS sent the learner to (see `crate::hosted`).
//!
//! The LMS offers a SCORM API object (`API` for 1.2, `API_1484_11` for
//! 2004) on a window above the player's, or on the window that opened it.
//! It is reached through reflection (`Reflect::get`, `Function::call`):
//! script text is never evaluated, which the security policy forbids. What
//! is reported, and the resume format, are in [`scormcraft_player::lms`].

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use js_sys::{Function, Reflect};
use scormcraft_player::lms::{self, Api, Progress, Standing};
use scormcraft_core::schema::Course;
use scormcraft_player::{Learner, PlayerState};
use web_sys::wasm_bindgen::closure::Closure;
use web_sys::wasm_bindgen::{JsCast, JsValue};

/// How many windows up to look, as the SCORM standard's search does.
const MAX_DEPTH: usize = 500;

use crate::hosted::{self, HostedStart};
use crate::xapi::{Link, XapiStart};

/// A live session with an LMS.
#[derive(Clone)]
pub struct Lms {
    backend: Backend,
    started_ms: f64,
    finished: Rc<Cell<bool>>,
    /// The LMS didn't save the last report.
    unsaved: Rc<Cell<bool>>,
    /// What a SCORM LMS had recorded when the session started: reports
    /// never go below it.
    before: Rc<Cell<Standing>>,
}

#[derive(Clone)]
enum Backend {
    Scorm { api: Api, object: JsValue },
    Xapi(Rc<Link>),
    Hosted(Rc<hosted::Link>),
}

fn now_ms() -> f64 {
    scormcraft_platform::now_ms()
}

/// How what was reported to the LMS stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// On its way.
    Sending,
    Saved,
    /// Not taken yet. It is sent again for as long as the window is open.
    Waiting,
    /// The LMS won't take it.
    Lost,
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
            // Not `dyn_into`: another window's objects are never instances of
            // this one's `Window`, so it would say that there is no opener.
            let opener = window.opener().ok().filter(JsValue::is_object)?;
            find_in(opener.unchecked_ref())
        })?;
        let lms = Lms { backend: Backend::Scorm { api, object }, started_ms: now_ms(), finished: Rc::default(), unsaved: Rc::default(), before: Rc::default() };
        let [init, ..] = lms::api_calls(api);
        if lms.call(init, &[""]).as_deref() != Some("true") {
            web_sys::console::warn_1(&"scormcraft: the LMS refused to start the session".into());
            return None;
        }
        let [_, _, get, ..] = lms::api_calls(api);
        lms.before.set(Standing::read(api, |element| lms.call(get, &[element])));
        Some(lms)
    }

    /// A session with the LRS an xAPI launch named, and where the learner was.
    pub fn from_xapi(start: XapiStart, course: Arc<Course>) -> (Lms, Resume) {
        let state = start.saved_state().and_then(lms::decode_state);
        let link = Link::open(start, course);
        let lms = Lms { backend: Backend::Xapi(link), started_ms: now_ms(), finished: Rc::default(), unsaved: Rc::default(), before: Rc::default() };
        (lms, Resume { state, location: None })
    }

    /// A session with the SCORMCraft server this page came from, and where the
    /// learner was.
    pub fn from_hosted(start: HostedStart) -> (Lms, Resume) {
        let (link, state) = hosted::Link::open(start);
        let lms = Lms { backend: Backend::Hosted(link), started_ms: now_ms(), finished: Rc::default(), unsaved: Rc::default(), before: Rc::default() };
        (lms, Resume { state: state.as_deref().and_then(lms::decode_state), location: None })
    }

    /// How many characters of resume data the LMS keeps.
    pub fn suspend_limit(&self) -> usize {
        match &self.backend {
            Backend::Scorm { api, .. } => api.suspend_limit(),
            Backend::Xapi(_) => scormcraft_player::xapi::STATE_LIMIT,
            Backend::Hosted(_) => hosted::STATE_LIMIT,
        }
    }

    /// Milliseconds since the session started.
    pub fn session_ms(&self) -> f64 {
        (now_ms() - self.started_ms).max(0.0)
    }

    /// What the LMS kept from the last launch. (An xAPI session reads it
    /// before the player starts: see [`Lms::from_xapi`].)
    pub fn resume(&self) -> Resume {
        let Backend::Scorm { api, .. } = &self.backend else { return Resume::default() };
        let (location, suspend) = lms::resume_elements(*api);
        let [_, _, get, ..] = lms::api_calls(*api);
        let read = |element: &str| self.call(get, &[element]).filter(|v| !v.is_empty());
        Resume { state: read(suspend).and_then(|text| lms::decode_state(&text)), location: read(location) }
    }

    /// Who the LMS says is learning.
    pub fn learner(&self) -> Option<Learner> {
        let name = match &self.backend {
            Backend::Scorm { api, .. } => {
                let [_, _, get, ..] = lms::api_calls(*api);
                self.call(get, &[lms::name_element(*api)])
            }
            Backend::Xapi(link) => link.learner_name().map(str::to_owned),
            Backend::Hosted(link) => link.learner_name().map(str::to_owned),
        };
        Learner::from_lms(&name?)
    }

    /// Tell the LMS where the learner stands, and save it.
    pub fn report(&self, progress: &Progress) {
        if self.finished.get() {
            return;
        }
        match &self.backend {
            Backend::Scorm { api, .. } => {
                let [_, _, _, set, commit] = lms::api_calls(*api);
                let progress = progress.clone().at_least(self.before.get());
                for (element, value) in lms::cmi_values(*api, &progress) {
                    if self.call(set, &[element, &value]).as_deref() != Some("true") {
                        web_sys::console::warn_1(&format!("scormcraft: the LMS did not accept {element}").into());
                    }
                }
                self.unsaved.set(self.agreed(commit) == Some(false));
            }
            Backend::Xapi(link) => link.report(progress),
            Backend::Hosted(link) => link.report(progress, false),
        }
    }

    /// How what was reported stands, once the learner has left.
    pub fn delivery(&self) -> Delivery {
        match &self.backend {
            Backend::Scorm { .. } if self.unsaved.get() => Delivery::Lost,
            Backend::Scorm { .. } => Delivery::Saved,
            Backend::Xapi(link) => link.delivery(),
            Backend::Hosted(link) => link.delivery(),
        }
    }

    /// Where the LMS wants the learner to go once they have left, if it says.
    pub fn return_url(&self) -> Option<String> {
        match &self.backend {
            Backend::Scorm { .. } | Backend::Hosted(_) => None,
            Backend::Xapi(link) => link.return_url().map(str::to_owned),
        }
    }

    /// Whether something reported hasn't arrived, and is worth sending again.
    #[cfg(target_arch = "wasm32")]
    pub fn unsent(&self) -> bool {
        match &self.backend {
            Backend::Scorm { .. } => self.unsaved.get() && !self.finished.get(),
            Backend::Xapi(link) => link.unsent(),
            Backend::Hosted(link) => link.unsent(),
        }
    }

    /// Whether a report is on its way, with no answer yet.
    #[cfg(target_arch = "wasm32")]
    pub fn busy(&self) -> bool {
        match &self.backend {
            Backend::Scorm { .. } => false,
            Backend::Xapi(link) => link.busy(),
            Backend::Hosted(link) => link.busy(),
        }
    }

    pub fn finished(&self) -> bool {
        self.finished.get()
    }

    /// Send again what didn't arrive, even once the session is over. False
    /// for a SCORM LMS, which keeps no list: a new report tells it all.
    #[cfg(target_arch = "wasm32")]
    pub fn send_again(&self) -> bool {
        match &self.backend {
            Backend::Scorm { .. } => return false,
            Backend::Xapi(link) => link.send_again(),
            Backend::Hosted(link) => link.send_again(),
        }
        true
    }

    /// A question was answered and graded. An xAPI LRS is told; SCORM
    /// keeps no per-question record here.
    pub fn answered(&self, question: &scormcraft_core::schema::Question, answer: &scormcraft_player::Answer, grade: &scormcraft_player::Grade, attempts: u32) {
        if self.finished.get() {
            return;
        }
        if let Backend::Xapi(link) = &self.backend {
            link.answered(question, answer, grade, attempts);
        }
    }

    /// Tell an app that shows the course itself (`sdk/embed`) how its questions
    /// went: SCORM has no word for "right at the first try". An LMS has no such
    /// call, and isn't told.
    pub fn questions(&self, answered: usize, right_first: usize, retries: u32) {
        if !self.finished.get() {
            self.call("ScormcraftQuestions", &[&serde_json::json!({ "answered": answered, "rightFirst": right_first, "retries": retries }).to_string()]);
        }
    }

    /// Report one last time and end the session. Later calls do nothing.
    pub fn finish(&self, progress: &Progress) {
        if self.finished.get() {
            return;
        }
        match &self.backend {
            Backend::Scorm { api, .. } => {
                self.report(progress);
                self.finished.set(true);
                let [_, finish, ..] = lms::api_calls(*api);
                // Ending the session saves as well.
                if let Some(saved) = self.agreed(finish) {
                    self.unsaved.set(!saved);
                }
            }
            Backend::Xapi(link) => {
                self.finished.set(true);
                link.finish(progress);
            }
            Backend::Hosted(link) => {
                self.finished.set(true);
                link.report(progress, true);
            }
        }
    }

    /// Whether the LMS says that `name` (a commit, or the end) went well.
    /// `None` when it doesn't say: some answer nothing and save all the same.
    fn agreed(&self, name: &str) -> Option<bool> {
        match self.ask(name, &[""])? {
            Err(_) => Some(false),
            Ok(v) => v.as_bool().or_else(|| match v.as_string()?.as_str() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            }),
        }
    }

    /// Call a SCORM API function with string arguments; its string result.
    fn call(&self, name: &str, args: &[&str]) -> Option<String> {
        self.ask(name, args)?.ok()?.as_string()
    }

    /// What a SCORM API function returns or throws, if the LMS has it.
    fn ask(&self, name: &str, args: &[&str]) -> Option<Result<JsValue, JsValue>> {
        let Backend::Scorm { object, .. } = &self.backend else { return None };
        let function = Reflect::get(object, &name.into()).ok()?.dyn_into::<Function>().ok()?;
        Some(match args {
            [a] => function.call1(object, &(*a).into()),
            [a, b] => function.call2(object, &(*a).into(), &(*b).into()),
            _ => function.call0(object),
        })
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
