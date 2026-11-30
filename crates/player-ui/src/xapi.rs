//! The player's connection to an xAPI Learning Record Store, when an LMS
//! launched it that way (see [`scormcraft_player::xapi`] for what is sent).
//!
//! Requests go out with `fetch` and nothing waits on them, except reading
//! the learner's saved place before the course starts. They are sent with
//! `keepalive`, so the last ones still go when the page is closing.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use scormcraft_core::schema::Course;
use scormcraft_player::xapi::{self, Launch, Now, Object, Outcome, Sent, Verb};
use web_sys::wasm_bindgen::{JsCast, JsValue};
use web_sys::{Headers, RequestInit, Response};

/// An xAPI launch and the learner's saved place, read before the player
/// starts, so it can open where they left off.
#[derive(Clone, PartialEq)]
pub struct XapiStart {
    launch: Launch,
    /// The saved resume state, if the LRS has one.
    state: Option<String>,
}

/// The launch in this page's URL and the learner's saved place, or `None`
/// when the page wasn't launched for xAPI. `course` supplies the activity id
/// when the launch names none.
pub async fn xapi_start(course: &scormcraft_core::schema::Course) -> Option<XapiStart> {
    let query = web_sys::window()?.location().search().ok()?;
    let launch = xapi::parse_launch(&query, Some(&course.activity_id()))?;
    let state = fetch_text(&launch, "GET", &xapi::state_url(&launch)).await;
    Some(XapiStart { launch, state })
}

impl XapiStart {
    pub(crate) fn saved_state(&self) -> Option<&str> {
        self.state.as_deref().filter(|s| !s.is_empty())
    }
}

/// A live xAPI session.
pub(crate) struct Link {
    launch: Launch,
    course: Arc<Course>,
    sent: RefCell<Sent>,
}

impl Link {
    pub(crate) fn open(start: XapiStart, course: Arc<Course>) -> Rc<Link> {
        let resuming = start.saved_state().is_some();
        let link = Rc::new(Link { launch: start.launch, course, sent: RefCell::new(Sent::default()) });
        let title = link.title();
        let mut due = vec![(Verb::Initialized, Object::Course { title: &title }, Outcome::default())];
        if resuming {
            due.push((Verb::Resumed, Object::Course { title: &title }, Outcome::default()));
        }
        link.send(due);
        link
    }

    /// A question was answered: what was asked, what the learner said, and
    /// how it was graded.
    pub(crate) fn answered(&self, question: &scormcraft_core::schema::Question, answer: &scormcraft_player::Answer, grade: &scormcraft_player::Grade, _attempts: u32) {
        let lang = self.lang();
        let text = |s: &scormcraft_core::schema::LocalizedString| s.resolve(&lang, &lang).unwrap_or_default().to_owned();
        let definition = xapi::interaction(question, &lang, &text);
        let outcome = Outcome {
            success: Some(grade.correct),
            completion: Some(true),
            points: Some((grade.earned, grade.possible)),
            response: Some(xapi::response(answer)),
            ..Outcome::default()
        };
        self.send(vec![(Verb::Answered, Object::Question { id: question.base.id.as_str(), definition }, outcome)]);
    }

    fn lang(&self) -> String {
        self.course.metadata.language.to_string()
    }

    fn title(&self) -> String {
        let lang = self.lang();
        self.course.metadata.title.resolve(&lang, &lang).unwrap_or("Course").to_owned()
    }

    /// Send what has changed since the last report, and save the place.
    pub(crate) fn report(&self, progress: &scormcraft_player::lms::Progress) {
        let title = self.title();
        let slide_title = self.course.slides().find(|s| s.id().as_str() == progress.location).map(|s| s.base.name.clone()).unwrap_or_default();
        let now = Now {
            slide_id: progress.location,
            slide_title: &slide_title,
            completed: progress.completed,
            passed: progress.passed,
            score: progress.score,
            session_ms: progress.session_ms,
        };
        let due = self.sent.borrow_mut().next(&now, &title);
        self.send(due);
        let state = progress.suspend_data.to_owned();
        let url = xapi::state_url(&self.launch);
        let launch = self.launch.clone();
        wasm_bindgen_futures::spawn_local(async move {
            fetch_body(&launch, "PUT", &url, "application/octet-stream", &state).await;
        });
    }

    /// The session is over.
    pub(crate) fn finish(&self, progress: &scormcraft_player::lms::Progress) {
        self.report(progress);
        let title = self.title();
        let outcome = Outcome { session_ms: Some(progress.session_ms), ..Outcome::default() };
        let mut due = Vec::new();
        // Leaving part-way: the learner can come back to where they were.
        if !progress.completed {
            due.push((Verb::Suspended, Object::Course { title: &title }, outcome.clone()));
        }
        due.push((Verb::Terminated, Object::Course { title: &title }, outcome));
        self.send(due);
    }

    fn send(&self, due: Vec<(Verb, Object, Outcome)>) {
        if due.is_empty() {
            return;
        }
        let lang = self.lang();
        let stamp = js_sys::Date::new_0().to_iso_string().as_string().unwrap_or_default();
        let statements: Vec<_> = due.iter().map(|(verb, object, outcome)| xapi::statement(&self.launch, *verb, object, outcome, &uuid(), &stamp, &lang)).collect();
        let body = serde_json::to_string(&statements).unwrap_or_default();
        let url = xapi::statements_url(&self.launch);
        let launch = self.launch.clone();
        wasm_bindgen_futures::spawn_local(async move {
            fetch_body(&launch, "POST", &url, "application/json", &body).await;
        });
    }
}

/// A random version-4 UUID, for a statement's id.
fn uuid() -> String {
    let mut bytes = [0u8; 16];
    if let Some(crypto) = web_sys::window().and_then(|w| w.crypto().ok()) {
        let _ = crypto.get_random_values_with_u8_array(&mut bytes);
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let h: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

fn headers(launch: &Launch, content_type: Option<&str>) -> Option<Headers> {
    let h = Headers::new().ok()?;
    h.set("Authorization", &launch.auth).ok()?;
    h.set("X-Experience-API-Version", xapi::VERSION).ok()?;
    if let Some(t) = content_type {
        h.set("Content-Type", t).ok()?;
    }
    Some(h)
}

async fn fetch(launch: &Launch, method: &str, url: &str, body: Option<(&str, &str)>) -> Option<Response> {
    let init = RequestInit::new();
    init.set_method(method);
    // web-sys keeps `keepalive` behind its unstable APIs; it is a plain field.
    let _ = js_sys::Reflect::set(&init, &"keepalive".into(), &JsValue::TRUE);
    init.set_headers(&headers(launch, body.map(|b| b.0))?.into());
    if let Some((_, text)) = body {
        init.set_body(&JsValue::from_str(text));
    }
    let promise = web_sys::window()?.fetch_with_str_and_init(url, &init);
    let res = wasm_bindgen_futures::JsFuture::from(promise).await;
    match res.ok().and_then(|r| r.dyn_into::<Response>().ok()) {
        Some(r) if r.ok() => Some(r),
        Some(r) => {
            // A missing state document is how a first launch looks.
            if r.status() != 404 {
                web_sys::console::warn_1(&format!("scormcraft: the LRS answered {} to {method}", r.status()).into());
            }
            None
        }
        None => {
            web_sys::console::warn_1(&"scormcraft: could not reach the LRS".into());
            None
        }
    }
}

async fn fetch_text(launch: &Launch, method: &str, url: &str) -> Option<String> {
    let res = fetch(launch, method, url, None).await?;
    let text = wasm_bindgen_futures::JsFuture::from(res.text().ok()?).await.ok()?;
    text.as_string()
}

async fn fetch_body(launch: &Launch, method: &str, url: &str, content_type: &str, body: &str) {
    fetch(launch, method, url, Some((content_type, body))).await;
}
