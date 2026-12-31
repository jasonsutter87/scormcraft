//! The player's connection to an xAPI Learning Record Store, when an LMS
//! launched it that way (see [`scormcraft_player::xapi`] for what is sent,
//! and [`scormcraft_player::cmi5`] for the rules when it is a cmi5 LMS).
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
use scormcraft_player::cmi5::{self, Preferences, Record, Session};
use scormcraft_player::xapi::{self, Launch, Now, Object, Outcome, Sent, Verb};
use web_sys::wasm_bindgen::{JsCast, JsValue};
use web_sys::{Headers, RequestInit, Response};

use crate::i18n::tr;
use crate::lms::Delivery;

/// An xAPI launch and the learner's saved place, read before the player
/// starts, so it can open where they left off.
#[derive(Clone, PartialEq)]
pub struct XapiStart {
    launch: Launch,
    /// The saved resume state, if the LRS has one.
    state: Option<String>,
    /// More that a cmi5 LMS says, when it is one.
    cmi5: Option<Cmi5>,
}

#[derive(Clone, PartialEq)]
struct Cmi5 {
    session: Session,
    record: Record,
    preferences: Preferences,
}

/// The launch in this page's URL and the learner's saved place, or `None`
/// when the page wasn't launched for xAPI or cmi5. `course` supplies the
/// activity id when the launch names none.
///
/// A cmi5 launch that can't be used is an error, in words for the learner:
/// playing on would look fine and record nothing.
pub async fn xapi_start(course: &scormcraft_core::schema::Course) -> Result<Option<XapiStart>, String> {
    let Some(query) = web_sys::window().and_then(|w| w.location().search().ok()) else { return Ok(None) };
    if let Some(request) = cmi5::parse_launch(&query) {
        let start = match request {
            Ok(request) => cmi5_start(request).await,
            Err(refused) => Err(refused),
        };
        return start.map(Some).map_err(|cmi5::Refused| {
            crate::i18n::set(crate::i18n::lang_for(course.metadata.language.as_str()));
            tr("This course can't reach your LMS, so your progress wouldn't be saved. Close this window and open the course from your LMS again.").to_owned()
        });
    }
    let Some(launch) = xapi::parse_launch(&query, Some(&course.activity_id())) else { return Ok(None) };
    let state = fetch_text(&launch, "GET", &xapi::state_url(&launch)).await;
    Ok(Some(XapiStart { launch, state, cmi5: None }))
}

/// Sign in to a cmi5 LMS, and read what it has for this launch.
async fn cmi5_start(request: cmi5::Request) -> Result<XapiStart, cmi5::Refused> {
    // The token is given out once, so this isn't tried again.
    let answer = post_for_token(&request.fetch).await.ok_or(cmi5::Refused)?;
    let launch = request.signed_in(&answer)?;
    let data = fetch_text(&launch, "GET", &cmi5::state_url(&launch, cmi5::LAUNCH_DATA)).await.ok_or(cmi5::Refused)?;
    let session = Session::parse(&data)?;
    let state = fetch_text(&launch, "GET", &xapi::state_url(&launch)).await;
    let record = fetch_text(&launch, "GET", &cmi5::state_url(&launch, cmi5::RECORD)).await.map(|d| Record::parse(&d)).unwrap_or_default();
    let preferences = fetch_text(&launch, "GET", &cmi5::preferences_url(&launch)).await.map(|d| Preferences::parse(&d)).unwrap_or_default();
    Ok(XapiStart { launch, state, cmi5: Some(Cmi5 { session, record, preferences }) })
}

/// The launch says who the learner is. With their cookies too, a made-up
/// launch could have the browser do things in an LMS in their name.
fn no_cookies(init: &RequestInit) {
    let _ = js_sys::Reflect::set(init, &"credentials".into(), &"omit".into());
}

/// What a cmi5 `fetch` address answers. It takes a bare POST.
async fn post_for_token(url: &str) -> Option<String> {
    let init = RequestInit::new();
    init.set_method("POST");
    no_cookies(&init);
    if let Some(signal) = give_up() {
        let _ = js_sys::Reflect::set(&init, &"signal".into(), &signal);
    }
    let res = wasm_bindgen_futures::JsFuture::from(web_sys::window()?.fetch_with_str_and_init(url, &init)).await.ok()?;
    let res = res.dyn_into::<Response>().ok().filter(Response::ok)?;
    wasm_bindgen_futures::JsFuture::from(res.text().ok()?).await.ok()?.as_string()
}

impl XapiStart {
    pub(crate) fn saved_state(&self) -> Option<&str> {
        self.state.as_deref().filter(|s| !s.is_empty())
    }

    /// Which of the course's languages the learner asked their LMS for.
    pub(crate) fn language<'a>(&self, offered: &'a [String]) -> Option<&'a str> {
        self.cmi5.as_ref()?.preferences.pick(offered)
    }

    /// Whether the learner asked their LMS for courses to start silent.
    pub(crate) fn silent(&self) -> bool {
        self.cmi5.as_ref().is_some_and(|c| c.preferences.audio == Some(false))
    }
}

/// A live xAPI session.
pub(crate) struct Link {
    launch: Launch,
    course: Arc<Course>,
    sent: RefCell<Sent>,
    queue: Rc<Queue>,
    /// The rules of a cmi5 launch, and what this enrolment has been told.
    cmi5: Option<(Session, Cell<Record>)>,
}

/// The most statements kept while the LRS can't be reached.
const MAX_WAITING: usize = 5000;
/// The most sent at once, so a slow connection gets them across in time.
const MAX_BATCH: usize = 500;
/// After this many refusals in one go, what is left is tried once as it is:
/// the LRS finds fault with more than a statement.
const MAX_REFUSALS: usize = 16;
/// The most unanswered batches remembered.
const MAX_UNANSWERED: usize = 50;
/// A browser refuses a `keepalive` request with more than 64 KB in it.
pub(crate) const MAX_KEEPALIVE: usize = 60_000;

/// What the LRS is still to be told.
struct Queue {
    launch: Launch,
    /// Statements to send, oldest first, numbered as they were made: tries
    /// can overlap, and what comes back goes in its old place.
    waiting: RefCell<Vec<(u64, serde_json::Value)>>,
    made: Cell<u64>,
    /// The first and last number of each batch that was sent and not
    /// answered: the LRS has all of it, or nothing.
    unanswered: RefCell<Vec<(u64, u64)>>,
    /// Statements are on their way: newer ones wait for them, as they may
    /// have to be sent again.
    sending: Cell<bool>,
    /// The session is over, and the page may close at any moment.
    leaving: Cell<bool>,
    /// The newest resume state, and whether the LRS is known not to have it.
    state: RefCell<String>,
    state_unsaved: Cell<bool>,
    /// The same for the record a cmi5 enrolment keeps.
    record: Cell<Record>,
    record_unsaved: Cell<bool>,
    /// Requests on their way.
    busy: Cell<usize>,
    /// The LRS won't take the newest state, or a statement.
    state_lost: Cell<bool>,
    lost: Cell<bool>,
}

impl Queue {
    /// Send every waiting statement, in order. Those made while older ones
    /// are on their way go after them, unless the page may close first.
    async fn send(&self) {
        if self.sending.get() && !self.leaving.get() {
            return;
        }
        let mine = !self.sending.replace(true);
        while self.deliver().await && mine && !self.waiting.borrow().is_empty() {}
        if mine {
            self.sending.set(false);
        }
    }

    /// Send what is waiting now; false when the rest has to wait. When the LRS
    /// refuses a batch, each half is tried, down to the statement it finds
    /// fault with: that one is lost, or did arrive the last time, though its
    /// answer didn't (409).
    async fn deliver(&self) -> bool {
        let mut batches = self.batches();
        let mut refusals = 0;
        while let Some(mut batch) = batches.pop() {
            let (Some(first), Some(last)) = (batch.first().map(|s| s.0), batch.last().map(|s| s.0)) else { continue };
            match self.post(&batch).await {
                Sending::Done => {}
                how @ (Sending::Later | Sending::Unanswered) => {
                    if matches!(how, Sending::Unanswered) {
                        self.remember(first, last);
                    }
                    batches.push(batch);
                    self.put(batches.into_iter().flatten());
                    return false;
                }
                Sending::Refused(409) if self.unanswered.borrow().iter().any(|(a, b)| *a <= first && last <= *b) => {}
                Sending::Refused(_) if batch.len() > 1 && refusals < MAX_REFUSALS => {
                    refusals += 1;
                    let second = batch.split_off(batch.len() / 2);
                    batches.extend([second, batch]);
                }
                Sending::Refused(409) if batch.len() == 1 => {}
                Sending::Refused(_) => self.lost.set(true),
            }
        }
        true
    }

    /// The waiting statements in batches, the first to send last. One never
    /// holds a part of an unanswered batch and something else.
    fn batches(&self) -> Vec<Vec<(u64, serde_json::Value)>> {
        let waiting = self.waiting.take();
        let mut unanswered = self.unanswered.borrow_mut();
        let oldest = waiting.first().map_or(u64::MAX, |s| s.0);
        unanswered.retain(|(_, last)| *last >= oldest);
        let mut out: Vec<Vec<(u64, serde_json::Value)>> = Vec::new();
        for s in waiting {
            let parts = |before: u64| unanswered.iter().any(|(a, b)| (*a <= before && before <= *b) != (*a <= s.0 && s.0 <= *b));
            match out.last_mut() {
                Some(batch) if batch.len() < MAX_BATCH && !batch.last().is_some_and(|b| parts(b.0)) => batch.push(s),
                _ => out.push(vec![s]),
            }
        }
        out.reverse();
        out
    }

    fn remember(&self, first: u64, last: u64) {
        let mut unanswered = self.unanswered.borrow_mut();
        if unanswered.contains(&(first, last)) {
            return;
        }
        // Without all of them, none can be relied on.
        if unanswered.len() >= MAX_UNANSWERED {
            unanswered.clear();
        }
        unanswered.push((first, last));
    }

    async fn post(&self, batch: &[(u64, serde_json::Value)]) -> Sending {
        let body = serde_json::to_string(&batch.iter().map(|(_, s)| s).collect::<Vec<_>>()).unwrap_or_default();
        fetch_body(&self.launch, "POST", &xapi::statements_url(&self.launch), "application/json", &body).await
    }

    /// Add statements to the list, each in its place. Over the limit the
    /// oldest go first: the newest say how the course ended.
    fn put(&self, more: impl Iterator<Item = (u64, serde_json::Value)>) {
        let mut waiting = self.waiting.borrow_mut();
        waiting.extend(more);
        waiting.sort_by_key(|(n, _)| *n);
        let over = waiting.len().saturating_sub(MAX_WAITING);
        waiting.drain(..over);
    }

    async fn save_state(&self, state: String) {
        *self.state.borrow_mut() = state.clone();
        let url = xapi::state_url(&self.launch);
        let sending = fetch_body(&self.launch, "PUT", &url, "application/octet-stream", &state).await;
        // An older save that comes back late says nothing about the newest.
        if *self.state.borrow() == state {
            self.state_unsaved.set(matches!(sending, Sending::Later | Sending::Unanswered));
            self.state_lost.set(matches!(sending, Sending::Refused(_)));
        }
    }

    async fn save_record(&self, record: Record) {
        self.record.set(record);
        let text = serde_json::to_string(&record).unwrap_or_default();
        let sending = fetch_body(&self.launch, "PUT", &cmi5::state_url(&self.launch, cmi5::RECORD), "application/json", &text).await;
        if self.record.get() == record {
            self.record_unsaved.set(matches!(sending, Sending::Later | Sending::Unanswered));
        }
    }

    /// Whether the LRS is still to be told something.
    fn unsent(&self) -> bool {
        self.state_unsaved.get() || self.record_unsaved.get() || !self.waiting.borrow().is_empty()
    }
}

/// How a request went.
enum Sending {
    Done,
    /// The LRS answered, and won't take it.
    Refused(u16),
    /// The LRS is busy, or wants a new sign-in: try again.
    Later,
    /// The same, but it may have taken what was sent.
    Unanswered,
}

impl Link {
    pub(crate) fn learner_name(&self) -> Option<&str> {
        self.launch.actor.get("name")?.as_str()
    }

    pub(crate) fn open(start: XapiStart, course: Arc<Course>) -> Rc<Link> {
        let resuming = start.saved_state().is_some();
        let queue = Rc::new(Queue {
            launch: start.launch.clone(),
            waiting: RefCell::default(),
            made: Cell::new(0),
            unanswered: RefCell::default(),
            sending: Cell::new(false),
            leaving: Cell::new(false),
            state: RefCell::default(),
            state_unsaved: Cell::new(false),
            record: Cell::default(),
            record_unsaved: Cell::new(false),
            busy: Cell::new(0),
            state_lost: Cell::new(false),
            lost: Cell::new(false),
        });
        let cmi5 = start.cmi5.map(|c| (c.session, Cell::new(c.record)));
        let link = Rc::new(Link { launch: start.launch, course, sent: RefCell::new(Sent::default()), queue, cmi5 });
        let title = link.title();
        let mut due = vec![(Verb::Initialized, Object::Course { title: &title }, Outcome::default())];
        if resuming && link.counts() {
            due.push((Verb::Resumed, Object::Course { title: &title }, Outcome::default()));
        }
        link.send(due);
        link
    }

    /// A question was answered: what was asked, what the learner said, and
    /// how it was graded.
    pub(crate) fn answered(&self, question: &scormcraft_core::schema::Question, answer: &scormcraft_player::Answer, grade: &scormcraft_player::Grade, _attempts: u32) {
        if !self.counts() {
            return;
        }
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

    /// Whether what the learner does is recorded: not when a cmi5 LMS opened
    /// the course only to look at.
    fn counts(&self) -> bool {
        self.cmi5.as_ref().is_none_or(|(session, _)| session.counts)
    }

    /// Where the LMS wants the learner to go once they have left.
    pub(crate) fn return_url(&self) -> Option<&str> {
        self.cmi5.as_ref()?.0.return_url.as_deref()
    }

    fn lang(&self) -> String {
        self.course.metadata.language.to_string()
    }

    fn title(&self) -> String {
        let lang = self.lang();
        self.course.metadata.title.resolve(&lang, &lang).unwrap_or("Course").to_owned()
    }

    /// Whether a request is on its way.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn busy(&self) -> bool {
        self.queue.busy.get() > 0
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn unsent(&self) -> bool {
        self.queue.unsent()
    }

    /// How what was reported stands.
    pub(crate) fn delivery(&self) -> Delivery {
        let q = &self.queue;
        if q.busy.get() > 0 {
            Delivery::Sending
        } else if q.unsent() {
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
            if queue.record_unsaved.get() {
                queue.save_record(queue.record.get()).await;
            }
        });
    }

    /// Send what has changed since the last report, and save the place.
    pub(crate) fn report(&self, progress: &scormcraft_player::lms::Progress) {
        self.tell(progress, false);
    }

    fn tell(&self, progress: &scormcraft_player::lms::Progress, leaving: bool) {
        if !self.counts() {
            return;
        }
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
        let mut due = self.sent.borrow_mut().next(&now, &title);
        let mut record = None;
        if let Some((session, told)) = &self.cmi5 {
            // How the learner did goes by cmi5's rules instead.
            due.retain(|(verb, ..)| *verb == Verb::Experienced);
            let mut latest = told.get();
            due.extend(latest.next(session, &now, leaving).into_iter().map(|(verb, outcome)| (verb, Object::Course { title: &title }, outcome)));
            if told.replace(latest) != latest {
                record = Some(latest);
            }
        }
        self.send(due);
        if let Some(record) = record {
            self.run(|queue| async move { queue.save_record(record).await });
        }
        let state = progress.suspend_data.to_owned();
        self.run(|queue| async move { queue.save_state(state).await });
    }

    /// The session is over.
    pub(crate) fn finish(&self, progress: &scormcraft_player::lms::Progress) {
        self.queue.leaving.set(true);
        self.tell(progress, true);
        let title = self.title();
        let outcome = Outcome { session_ms: Some(progress.session_ms), ..Outcome::default() };
        let mut due = Vec::new();
        // Leaving part-way: the learner can come back to where they were.
        if !progress.completed && self.counts() {
            due.push((Verb::Suspended, Object::Course { title: &title }, outcome.clone()));
        }
        due.push((Verb::Terminated, Object::Course { title: &title }, outcome));
        self.send(due);
    }

    /// Send `due`, after anything still waiting from before.
    fn send(&self, due: Vec<(Verb, Object, Outcome)>) {
        let lang = self.lang();
        let stamp = js_sys::Date::new_0().to_iso_string().as_string().unwrap_or_default();
        self.queue.put(due.iter().map(|(verb, object, outcome)| {
            let n = self.queue.made.replace(self.queue.made.get() + 1);
            let mut statement = xapi::statement(&self.launch, *verb, object, outcome, &uuid(), &stamp, &lang);
            if let Some((session, _)) = &self.cmi5 {
                session.dress(&mut statement, *verb, matches!(object, Object::Course { .. }));
            }
            (n, statement)
        }));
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

/// How long to wait for the LRS's answer before trying again, in milliseconds.
const MAX_WAIT: f64 = 30_000.0;

/// What ends a request that is never answered; older browsers have none.
pub(crate) fn give_up() -> Option<JsValue> {
    let signals = js_sys::Reflect::get(&js_sys::global(), &"AbortSignal".into()).ok()?;
    let timeout = js_sys::Reflect::get(&signals, &"timeout".into()).ok()?.dyn_into::<js_sys::Function>().ok()?;
    timeout.call1(&signals, &MAX_WAIT.into()).ok()
}

async fn fetch(launch: &Launch, method: &str, url: &str, body: Option<(&str, &str)>) -> Result<Response, Sending> {
    let init = RequestInit::new();
    init.set_method(method);
    no_cookies(&init);
    // web-sys keeps `keepalive` behind its unstable APIs; it is a plain field.
    if body.is_none_or(|(_, text)| text.len() < MAX_KEEPALIVE) {
        let _ = js_sys::Reflect::set(&init, &"keepalive".into(), &JsValue::TRUE);
    }
    if let Some(signal) = give_up() {
        let _ = js_sys::Reflect::set(&init, &"signal".into(), &signal);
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
            Err(match status {
                // Said on the way, when the LRS itself didn't answer.
                408 | 502 | 504 => Sending::Unanswered,
                401 | 403 | 429 | 500.. => Sending::Later,
                _ => Sending::Refused(status),
            })
        }
        None => {
            web_sys::console::warn_1(&"scormcraft: could not reach the LRS".into());
            Err(Sending::Unanswered)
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
