//! Running the JavaScript of a course.
//!
//! A script in a course may be someone else's: courses are imported, shared
//! and edited together. So none runs in the player's page. They run in a
//! frame with an origin of its own (`scormcraft_core::SCRIPT_FRAME`), which
//! has no way to the page, its storage, the LMS or the network, and gets and
//! gives nothing but messages. What it asks for is a [`Call`], which the engine
//! turns into the kind of thing a trigger does, or refuses.

use dioxus::prelude::*;
use scormcraft_core::Id;
use scormcraft_player::script::{Call, World};
use scormcraft_player::Input;
use serde::{Deserialize, Serialize};

use crate::app::Ctl;

const FRAME_ID: &str = "scormcraft-scripts";
/// Longest message taken from the frame, which cuts them far shorter itself.
const MAX_MESSAGE: usize = 2_000_000;
/// Most scripts that wait for the frame.
const MOST_WAITING: usize = 200;

/// Where the frame's page is served, for a host whose own policy runs no
/// inline script, as the studio's. Without it the page is part of the player.
#[derive(Clone, PartialEq)]
pub struct ScriptFrame(pub String);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Job {
    #[serde(rename = "where")]
    place: String,
    code: String,
}

/// What waits to go to the frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Queue {
    pub on: bool,
    jobs: Vec<Job>,
    /// The course changed since the frame was told how it is.
    stale: bool,
    ready: bool,
}

impl Queue {
    pub fn new(on: bool) -> Self {
        Self { on, ..Self::default() }
    }

    pub fn push(&mut self, place: &str, code: &str) {
        if self.on && self.jobs.len() < MOST_WAITING && !code.trim().is_empty() {
            self.jobs.push(Job { place: place.to_owned(), code: code.to_owned() });
        }
    }

    pub fn changed(&mut self) {
        self.stale |= self.on;
    }

    /// Whether there is something to send, and a frame to send it to.
    fn waits(&self) -> bool {
        self.ready && (self.stale || !self.jobs.is_empty())
    }

    fn take(&mut self) -> Option<Vec<Job>> {
        if !self.waits() {
            return None;
        }
        self.stale = false;
        Some(std::mem::take(&mut self.jobs))
    }
}

#[derive(Serialize)]
struct Message<'a> {
    at: &'a Id,
    course: Option<&'a str>,
    world: World,
    run: Vec<Job>,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub(crate) enum Said {
    Ready(String),
    Asked { at: Id, calls: Vec<Call> },
    Problem { problem: String },
}

/// The frame, for a course that has scripts.
#[component]
pub(crate) fn Scripts() -> Element {
    let ctl = use_context::<Ctl>();
    let served = use_hook(try_consume_context::<ScriptFrame>);
    let heard = move |text: String| {
        let mut queue = ctl.scripts;
        if text.len() > MAX_MESSAGE {
            return;
        }
        match serde_json::from_str::<Said>(&text) {
            Ok(Said::Ready(_)) => queue.write().ready = true,
            Ok(Said::Asked { at, calls }) => ctl.send(Input::Script { slide_id: at, calls }),
            Ok(Said::Problem { problem }) => ctl.script_problem(&problem),
            Err(_) => {}
        }
    };
    use_hearing(heard);
    use_effect(move || {
        let mut queue = ctl.scripts;
        // Written to only when there is something to send: a write runs this again.
        if !queue.read().waits() {
            return;
        }
        let Some(run) = queue.write().take() else { return };
        let engine = ctl.engine.peek();
        let message = Message { at: engine.current_slide().id(), course: engine.course().script.as_deref(), world: engine.script_world(), run };
        if let Ok(text) = serde_json::to_string(&message) {
            post(&text);
        }
    });
    let (src, srcdoc) = match served {
        Some(ScriptFrame(url)) => (Some(url), None),
        None => (None, Some(scormcraft_core::SCRIPT_FRAME)),
    };
    rsx! {
        // `allow-scripts` alone: no origin, no windows, no forms.
        iframe { id: FRAME_ID, src, srcdoc, "sandbox": "allow-scripts", title: "Scripts", "aria-hidden": "true", tabindex: "-1", style: "display:none;" }
    }
}

#[cfg(target_arch = "wasm32")]
fn frame_window() -> Option<web_sys::Window> {
    let el = web_sys::window()?.document()?.get_element_by_id(FRAME_ID)?;
    web_sys::wasm_bindgen::JsCast::dyn_into::<web_sys::HtmlIFrameElement>(el).ok()?.content_window()
}

/// To the frame. Its origin has no name, so any is allowed: the message goes
/// to that window alone.
fn post(text: &str) {
    #[cfg(target_arch = "wasm32")]
    if let Some(w) = frame_window() {
        let _ = w.post_message(&text.into(), "*");
    }
    #[cfg(not(target_arch = "wasm32"))]
    crate::native::scripts::post(FRAME_ID, text);
}

/// Hear what the frame says, and only the frame: other pages, such as an
/// embed on the slide, can send messages here too.
#[cfg(target_arch = "wasm32")]
fn use_hearing(heard: impl FnMut(String) + 'static) {
    use web_sys::wasm_bindgen::closure::Closure;
    use web_sys::wasm_bindgen::JsCast;

    let mut heard = heard;
    let call = use_callback(move |text: String| heard(text));
    let listener = use_hook(|| {
        let f = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {
            let from: Option<js_sys::Object> = e.source();
            let ours = frame_window().is_some_and(|w| from.is_some_and(|s| js_sys::Object::is(&s, &w)));
            if let (true, Some(text)) = (ours, e.data().as_string()) {
                call.call(text);
            }
        });
        if let Some(w) = web_sys::window() {
            let _ = w.add_event_listener_with_callback("message", f.as_ref().unchecked_ref());
        }
        std::rc::Rc::new(f)
    });
    use_drop(move || {
        if let Some(w) = web_sys::window() {
            let _ = w.remove_event_listener_with_callback("message", (*listener).as_ref().unchecked_ref());
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn use_hearing(heard: impl FnMut(String) + 'static) {
    let mut heard = heard;
    let call = use_callback(move |text: String| heard(text));
    use_future(move || async move {
        while let Some(text) = crate::native::scripts::next(FRAME_ID).await {
            call.call(text);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_frame_says_is_read_and_anything_else_is_not() {
        let id = "00000000-0000-4000-8000-000000000001";
        assert_eq!(serde_json::from_str::<Said>("\"ready\"").unwrap(), Said::Ready("ready".into()));
        let asked = serde_json::from_str::<Said>(&format!(r#"{{"at":"{id}","calls":[{{"do":"set","name":"n","value":2}},{{"do":"next"}}]}}"#)).unwrap();
        assert!(matches!(asked, Said::Asked { calls, .. } if calls.len() == 2));
        assert!(serde_json::from_str::<Said>(&format!(r#"{{"at":"{id}","calls":[{{"do":"openUrl","url":"https://x.test"}}]}}"#)).is_err());
    }

    #[test]
    fn scripts_wait_for_the_frame_and_go_in_order() {
        let mut q = Queue { on: true, ..Queue::default() };
        q.push("Course", "a()");
        q.push("Slide", "  ");
        q.push("Slide", "b()");
        assert_eq!(q.take(), None);
        q.ready = true;
        assert_eq!(q.take().unwrap().iter().map(|j| j.code.as_str()).collect::<Vec<_>>(), ["a()", "b()"]);
        assert_eq!(q.take(), None);
        q.changed();
        assert_eq!(q.take(), Some(vec![]));
        let mut off = Queue::default();
        off.push("Course", "a()");
        assert!(off.jobs.is_empty());
    }
}
