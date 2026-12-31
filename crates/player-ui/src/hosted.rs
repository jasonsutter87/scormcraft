//! The player on a SCORMCraft server, for a learner an LMS sent there by LTI:
//! the server keeps their place and score, at an address the page names.
//!
//! The page has an origin of its own (see the server's `publish`), so what is
//! sent is plain text: anything else would have to be asked for first, and
//! the last report, sent as the page closes, would be too late.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use scormcraft_player::lms::Progress;
use web_sys::wasm_bindgen::{JsCast, JsValue};
use web_sys::{RequestInit, Response};

use crate::i18n::tr;
use crate::lms::Delivery;
use crate::xapi::{give_up, MAX_KEEPALIVE};

/// How many characters of resume text are kept: with the rest of a report,
/// less than a browser sends from a page that is closing.
pub(crate) const STATE_LIMIT: usize = 50_000;

/// Where to keep the learner's place, and where they were.
#[derive(Clone, PartialEq)]
pub struct HostedStart {
    url: String,
    state: Option<String>,
    /// The learner's name, as the LMS wrote it.
    name: Option<String>,
}

/// Read the learner's place from `url`. When that fails it is an error, in
/// words for the learner: starting over would write over their place.
pub async fn hosted_start(url: String, course: &scormcraft_core::schema::Course) -> Result<HostedStart, String> {
    match saved_place(&url).await {
        Some((state, name)) => Ok(HostedStart { url, state, name }),
        None => {
            crate::i18n::set(crate::i18n::lang_for(course.metadata.language.as_str()));
            Err(tr("This course can't reach your LMS, so your progress wouldn't be saved. Close this window and open the course from your LMS again.").to_owned())
        }
    }
}

/// The resume text, with none on a first visit, and the learner's name.
async fn saved_place(url: &str) -> Option<(Option<String>, Option<String>)> {
    let res = send(url, None).await.filter(Response::ok)?;
    let text = wasm_bindgen_futures::JsFuture::from(res.text().ok()?).await.ok()?.as_string()?;
    let answer: serde_json::Value = serde_json::from_str(&text).ok()?;
    let text = |key: &str| answer.get(key).and_then(|s| s.as_str()).map(str::to_owned);
    Some((text("state"), text("name")))
}

/// What the server answers, if it does. A `body` is posted.
async fn send(url: &str, body: Option<&str>) -> Option<Response> {
    let init = RequestInit::new();
    if let Some(signal) = give_up() {
        let _ = js_sys::Reflect::set(&init, &"signal".into(), &signal);
    }
    if let Some(text) = body {
        init.set_method("POST");
        init.set_body(&JsValue::from_str(text));
        // web-sys keeps `keepalive` behind its unstable APIs; it is a plain field.
        if text.len() < MAX_KEEPALIVE {
            let _ = js_sys::Reflect::set(&init, &"keepalive".into(), &JsValue::TRUE);
        }
    }
    let promise = web_sys::window()?.fetch_with_str_and_init(url, &init);
    wasm_bindgen_futures::JsFuture::from(promise).await.ok()?.dyn_into::<Response>().ok()
}

/// A live session. Each report says all there is to say, so only the newest
/// is ever sent, one at a time: an older one can't arrive after it.
pub(crate) struct Link {
    url: String,
    name: Option<String>,
    newest: RefCell<String>,
    /// The server is not known to have the newest report.
    unsaved: Cell<bool>,
    /// The server won't take it.
    lost: Cell<bool>,
    /// Requests on their way.
    busy: Cell<usize>,
}

impl Link {
    pub(crate) fn open(start: HostedStart) -> (Rc<Link>, Option<String>) {
        let link = Link { url: start.url, name: start.name, newest: RefCell::default(), unsaved: Cell::new(false), lost: Cell::new(false), busy: Cell::new(0) };
        (Rc::new(link), start.state)
    }

    pub(crate) fn learner_name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Keep where the learner stands. When they are `leaving` this doesn't
    /// wait for a report on its way: the page may close at any moment.
    pub(crate) fn report(self: &Rc<Self>, p: &Progress, leaving: bool) {
        let report = serde_json::json!({ "state": p.suspend_data, "completed": p.completed, "passed": p.passed, "score": p.score.map(|s| s.clamp(0.0, 100.0)) }).to_string();
        if *self.newest.borrow() == report && !self.unsaved.get() {
            return;
        }
        *self.newest.borrow_mut() = report;
        self.unsaved.set(true);
        self.lost.set(false);
        if leaving || self.busy.get() == 0 {
            self.push();
        }
    }

    fn push(self: &Rc<Self>) {
        let link = self.clone();
        link.busy.set(link.busy.get() + 1);
        wasm_bindgen_futures::spawn_local(async move {
            while link.deliver().await {}
            link.busy.set(link.busy.get() - 1);
        });
    }

    /// Send the newest report; true when there is a newer one by then.
    async fn deliver(&self) -> bool {
        let report = self.newest.borrow().clone();
        let status = send(&self.url, Some(&report)).await.map(|r| r.status());
        let newest = *self.newest.borrow() == report;
        match status {
            Some(200..300) if newest => self.unsaved.set(false),
            Some(200..300) => return self.unsaved.get(),
            // Busy, or no answer: it is sent again later.
            None | Some(408 | 429 | 500..) => {}
            Some(status) => {
                web_sys::console::warn_1(&format!("scormcraft: the server answered {status} to the learner's progress").into());
                if newest {
                    self.unsaved.set(false);
                    self.lost.set(true);
                }
            }
        }
        false
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn busy(&self) -> bool {
        self.busy.get() > 0
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn unsent(&self) -> bool {
        self.unsaved.get()
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn send_again(self: &Rc<Self>) {
        if self.unsaved.get() && self.busy.get() == 0 {
            self.push();
        }
    }

    pub(crate) fn delivery(&self) -> Delivery {
        if self.busy.get() > 0 {
            Delivery::Sending
        } else if self.unsaved.get() {
            Delivery::Waiting
        } else if self.lost.get() {
            Delivery::Lost
        } else {
            Delivery::Saved
        }
    }
}
