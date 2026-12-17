//! The player's connection to an xAPI Learning Record Store, when an LMS
//! launched it that way (see [`scormcraft_player::xapi`] for what is sent).
//!
//! Requests go out with `fetch` and nothing waits on them, except reading
//! the learner's saved place before the course starts. They are sent with
//! `keepalive`, so the last ones still go when the page is closing. What
//! can't be delivered waits in [`Queue`], in this page only: statements name
//! the learner, so nothing is left on the device.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use scormcraft_core::schema::Course;
use scormcraft_player::xapi::{self, Launch, Now, Object, Outcome, Sent, Verb};
use web_sys::wasm_bindgen::{JsCast, JsValue};
use web_sys::{Headers, RequestInit, Response};

use crate::lms::Delivery;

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
    queue: Rc<Queue>,
}

/// The most statements kept while the LRS can't be reached.
const MAX_WAITING: usize = 5000;
/// A browser refuses a `keepalive` request with more than 64 KB in it.
const MAX_KEEPALIVE: usize = 60_000;

/// What the LRS is still to be told.
struct Queue {
    launch: Launch,
    /// Statements to send, oldest first.
    waiting: RefCell<Vec<serde_json::Value>>,
    /// The newest resume state, and whether the LRS is known not to have it.
    state: RefCell<String>,
    state_unsaved: Cell<bool>,
    /// Requests on their way.
    busy: Cell<usize>,
    /// The LRS won't take the newest state, or a statement.
    state_lost: Cell<bool>,
    lost: Cell<bool>,
}

impl Queue {
    /// Send every waiting statement, in order.
    async fn send(&self) {
        let batch = self.waiting.take();
        if batch.is_empty() {
            return;
        }
        match self.post(&batch).await {
            Sending::Later => self.put_back(batch),
            // One of them did arrive the last time, though its answer didn't:
            // the LRS refuses the lot. On their own, only that one is refused.
            Sending::Refused(409) if batch.len() > 1 => {
                self.one_by_one(batch).await;
            }
            // So is one that the LRS finds fault with.
            Sending::Refused(_) if batch.len() > 1 => self.one_by_one(batch).await,
            Sending::Refused(409) | Sending::Done => {}
            Sending::Refused(_) => self.lost.set(true),
        }
    }

    async fn one_by_one(&self, batch: Vec<serde_json::Value>) {
        for (i, one) in batch.iter().enumerate() {
            match self.post(std::slice::from_ref(one)).await {
                Sending::Later => {
                    self.put_back(batch[i..].to_vec());
                    return;
                }
                Sending::Refused(409) | Sending::Done => {}
                Sending::Refused(_) => self.lost.set(true),
            }
        }
    }

    async fn post(&self, batch: &[serde_json::Value]) -> Sending {
        let body = serde_json::to_string(batch).unwrap_or_default();
        fetch_body(&self.launch, "POST", &xapi::statements_url(&self.launch), "application/json", &body).await
    }

    fn put_last(&self, due: impl Iterator<Item = serde_json::Value>) {
        let mut waiting = self.waiting.borrow_mut();
        waiting.extend(due);
        Self::cut(&mut waiting);
    }

    /// Back in front of anything said since.
    fn put_back(&self, mut batch: Vec<serde_json::Value>) {
        let mut waiting = self.waiting.borrow_mut();
        batch.append(&mut waiting);
        Self::cut(&mut batch);
        *waiting = batch;
    }

    /// The oldest go first: the newest say how the course ended.
    fn cut(list: &mut Vec<serde_json::Value>) {
        let over = list.len().saturating_sub(MAX_WAITING);
        list.drain(..over);
    }

    async fn save_state(&self, state: String) {
        *self.state.borrow_mut() = state.clone();
        let url = xapi::state_url(&self.launch);
        let sending = fetch_body(&self.launch, "PUT", &url, "application/octet-stream", &state).await;
        // An older save that comes back late says nothing about the newest.
        if *self.state.borrow() == state {
            self.state_unsaved.set(matches!(sending, Sending::Later));
            self.state_lost.set(matches!(sending, Sending::Refused(_)));
        }
    }
}

/// How a request went.
enum Sending {
    Done,
    /// The LRS answered, and won't take it.
    Refused(u16),
    /// The LRS couldn't be reached or is busy: try again.
    Later,
}

impl Link {
    pub(crate) fn open(start: XapiStart, course: Arc<Course>) -> Rc<Link> {
        let resuming = start.saved_state().is_some();
        let queue = Rc::new(Queue {
            launch: start.launch.clone(),
            waiting: RefCell::default(),
            state: RefCell::default(),
            state_unsaved: Cell::new(false),
            busy: Cell::new(0),
            state_lost: Cell::new(false),
            lost: Cell::new(false),
        });
        let link = Rc::new(Link { launch: start.launch, course, sent: RefCell::new(Sent::default()), queue });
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

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn unsent(&self) -> bool {
        self.queue.state_unsaved.get() || !self.queue.waiting.borrow().is_empty()
    }

    /// How what was reported stands.
    pub(crate) fn delivery(&self) -> Delivery {
        let q = &self.queue;
        if q.busy.get() > 0 {
            Delivery::Sending
        } else if q.state_unsaved.get() || !q.waiting.borrow().is_empty() {
            Delivery::Waiting
        } else if q.lost.get() || q.state_lost.get() {
            Delivery::Lost
        } else {
            Delivery::Saved
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn send_again(&self) {
        self.run(|queue| async move {
            queue.send().await;
            if queue.state_unsaved.get() {
                let state = queue.state.borrow().clone();
                queue.save_state(state).await;
            }
        });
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
        self.run(|queue| async move { queue.save_state(state).await });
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

    /// Send `due`, after anything still waiting from before.
    fn send(&self, due: Vec<(Verb, Object, Outcome)>) {
        let lang = self.lang();
        let stamp = js_sys::Date::new_0().to_iso_string().as_string().unwrap_or_default();
        self.queue.put_last(due.iter().map(|(verb, object, outcome)| xapi::statement(&self.launch, *verb, object, outcome, &uuid(), &stamp, &lang)));
        self.run(|queue| async move { queue.send().await });
    }

    /// Do `work` in the background, counted as on its way until it is done.
    fn run<F: std::future::Future<Output = ()> + 'static>(&self, work: impl FnOnce(Rc<Queue>) -> F) {
        let queue = self.queue.clone();
        queue.busy.set(queue.busy.get() + 1);
        let work = work(queue.clone());
        wasm_bindgen_futures::spawn_local(async move {
            work.await;
            queue.busy.set(queue.busy.get() - 1);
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

async fn fetch(launch: &Launch, method: &str, url: &str, body: Option<(&str, &str)>) -> Result<Response, Sending> {
    let init = RequestInit::new();
    init.set_method(method);
    // web-sys keeps `keepalive` behind its unstable APIs; it is a plain field.
    if body.is_none_or(|(_, text)| text.len() < MAX_KEEPALIVE) {
        let _ = js_sys::Reflect::set(&init, &"keepalive".into(), &JsValue::TRUE);
    }
    init.set_headers(&headers(launch, body.map(|b| b.0)).ok_or(Sending::Refused(0))?.into());
    if let Some((_, text)) = body {
        init.set_body(&JsValue::from_str(text));
    }
    let promise = web_sys::window().ok_or(Sending::Refused(0))?.fetch_with_str_and_init(url, &init);
    let res = wasm_bindgen_futures::JsFuture::from(promise).await;
    match res.ok().and_then(|r| r.dyn_into::<Response>().ok()) {
        Some(r) if r.ok() => Ok(r),
        Some(r) => {
            let status = r.status();
            // A missing state document is how a first launch looks.
            if status != 404 {
                web_sys::console::warn_1(&format!("scormcraft: the LRS answered {status} to {method}").into());
            }
            // A launch that has run out can be renewed where it came from, so
            // 401 and 403 are tried again too.
            Err(if matches!(status, 401 | 403 | 408 | 429 | 500..) { Sending::Later } else { Sending::Refused(status) })
        }
        None => {
            web_sys::console::warn_1(&"scormcraft: could not reach the LRS".into());
            Err(Sending::Later)
        }
    }
}

async fn fetch_text(launch: &Launch, method: &str, url: &str) -> Option<String> {
    let res = fetch(launch, method, url, None).await.ok()?;
    let text = wasm_bindgen_futures::JsFuture::from(res.text().ok()?).await.ok()?;
    text.as_string()
}

async fn fetch_body(launch: &Launch, method: &str, url: &str, content_type: &str, body: &str) -> Sending {
    match fetch(launch, method, url, Some((content_type, body))).await {
        Ok(_) => Sending::Done,
        Err(how) => how,
    }
}
