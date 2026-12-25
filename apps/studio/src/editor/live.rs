//! The others who have this course open: their badges in the title bar and on
//! the slide each is on, their pointers on the canvas, what each is working
//! on, and everyone's edits as they are made.
//!
//! An edit shows here at once, and goes to the others through the server,
//! which puts everyone's in one order (`scormcraft_live::Shared`). What
//! someone has selected, or has just changed, is theirs for the moment: the
//! others see their name on it, and [`Doc::edit`] refuses to change it.
//!
//! Only on a team's server. The Mac app and the studio at /try have one
//! author, so there [`use_live`] connects to nothing and nobody is shown.

use std::collections::BTreeMap;
use std::sync::Arc;

use dioxus::prelude::*;
use scormcraft_core::schema::Course;
use scormcraft_core::Id;
use scormcraft_edit::Patch;
use scormcraft_live::{text_on, Chat, Cursor, Fit, Person, Shared, AWAY, MAX_CHAT};

use super::icons::Icon;
use super::{a11y, Doc, SaveState};
use crate::i18n::tr;
use crate::trf;

/// Badges in the title bar before the rest become a number.
const SHOWN: usize = 4;

/// How long after losing the connection to wait for it before saving without it.
const WAIT_MS: f64 = 15_000.0;

/// The others in the course, and this window's part in editing it together.
#[derive(Clone, Copy, PartialEq)]
pub struct Live {
    me: Signal<String>,
    people: Signal<BTreeMap<String, Person>>,
    /// Apart from the people, so a moving pointer only redraws the pointers.
    cursors: Signal<BTreeMap<String, Cursor>>,
    /// Who holds what, this author included.
    locks: Signal<BTreeMap<String, String>>,
    /// Who holds what the last edit would have changed, and what was selected then.
    refused: Signal<Option<(String, Vec<Id>)>>,
    shared: Signal<Shared>,
    joined: Signal<bool>,
    chat: Signal<Vec<Chat>>,
    chat_open: Signal<bool>,
    /// How many messages came since the chat was last open.
    unread: Signal<usize>,
    /// The last request to look at a slide, until it is put away.
    nudged: Signal<Option<Chat>>,
    /// Whether this person may change the course, and not only look.
    may_edit: Signal<bool>,
    /// When the connection was lost.
    lost: Signal<Option<f64>>,
    /// The last edit is too large to send: it is saved instead.
    too_large: Signal<bool>,
    out: Signal<Option<Coroutine<Say>>>,
}

/// Something this author did.
#[cfg_attr(any(feature = "desktop", feature = "try"), allow(dead_code))]
pub enum Say {
    View(Id),
    Point(Cursor),
    /// The course changed.
    Edited,
    /// The others should have it now.
    Send,
    /// These are selected.
    Hold(Vec<Id>),
    Chat(Chat),
    /// Start over: something doesn't add up.
    Reconnect,
}

/// How to save.
pub(super) enum Way {
    /// With everyone's edits.
    Together,
    /// Not yet: the connection may be back in a moment.
    Later,
    Alone,
}

/// The state of [`Live`]; [`use_live`] starts it.
pub(super) fn use_state(course: &Arc<Course>, revision: u64) -> Live {
    Live {
        me: use_signal(String::new),
        people: use_signal(BTreeMap::new),
        cursors: use_signal(BTreeMap::new),
        locks: use_signal(BTreeMap::new),
        refused: use_signal(|| None),
        shared: use_signal(|| Shared::new(course.clone(), revision)),
        joined: use_signal(|| false),
        chat: use_signal(Vec::new),
        chat_open: use_signal(|| false),
        unread: use_signal(|| 0),
        nudged: use_signal(|| None),
        may_edit: use_signal(|| false),
        lost: use_signal(|| None),
        too_large: use_signal(|| false),
        out: use_signal(|| None),
    }
}

/// Join the course's room for as long as the editor is open.
pub(super) fn use_live(doc: Doc, mut live: Live) {
    let session = use_context::<crate::Session>();
    let out = use_coroutine(move |rx: UnboundedReceiver<Say>| async move {
        #[cfg(any(feature = "desktop", feature = "try"))]
        let _ = (rx, session, doc);
        #[cfg(not(any(feature = "desktop", feature = "try")))]
        if let Some(me) = session.me.peek().as_ref().map(|m| m.user.id.clone()) {
            let may_edit = session.tenant.peek().as_ref().is_some_and(|t| t.role.allows(scormcraft_core::access::Permission::EditCourses));
            live.me.set(me.to_string());
            live.may_edit.set(may_edit);
            socket::stay(doc, live, rx).await;
        }
    });
    use_hook(move || live.out.set(Some(out)));
    use_effect(move || {
        let slide = doc.slide.read().clone();
        live.say(Say::View(slide));
    });
    use_effect(move || {
        let selected = doc.selection.read().clone();
        // On to something else, unless it was the edit itself that changed the selection.
        let old = live.refused.peek().as_ref().is_some_and(|(_, then)| *then != selected);
        if old {
            live.refused.set(None);
        }
        live.say(Say::Hold(selected));
    });
}

impl Live {
    fn say(&self, what: Say) {
        if let Some(out) = *self.out.peek() {
            out.send(what);
        }
    }

    /// This author changed the course.
    pub(super) fn edited(mut self) {
        if self.refused.peek().is_some() {
            self.refused.set(None);
        }
        self.say(Say::Edited);
    }

    /// Whether `course` may become `next`: not if that changes what someone else
    /// is working on. Says so if it doesn't.
    pub(super) fn allows(mut self, doc: Doc, course: &Course, next: impl FnOnce() -> Option<Course>) -> bool {
        let me = self.me.peek().clone();
        if self.locks.peek().values().all(|h| *h == me) {
            return true;
        }
        let Some(next) = next() else { return true };
        let touched = Patch::between(course, &next).touches(Some(course));
        let holder = self.locks.peek().iter().find(|(o, h)| **h != me && touched.contains(*o)).map(|(_, h)| h.clone());
        match holder {
            None => true,
            Some(h) => {
                self.refused.set(Some((self.name(&h), doc.selection.peek().clone())));
                false
            }
        }
    }

    fn name(&self, user: &str) -> String {
        self.people.peek().get(user).map_or_else(|| tr("Someone else").to_owned(), |p| p.display_name.clone())
    }

    /// Who else is working on a block.
    pub(super) fn holder(&self, block: &Id) -> Option<Person> {
        let locks = self.locks.read();
        let holder = locks.get(block.as_str()).filter(|h| **h != *self.me.peek())?;
        self.people.read().get(holder).cloned()
    }

    /// Who was in the way of the last edit.
    pub(super) fn in_the_way(&self) -> Option<String> {
        self.refused.read().as_ref().map(|(name, _)| name.clone())
    }

    pub(super) fn way(&self) -> Way {
        // The server tells someone who may only look that they can't save.
        if *self.too_large.peek() || !*self.may_edit.peek() {
            return Way::Alone;
        }
        if *self.joined.peek() {
            return Way::Together;
        }
        let waited = (*self.lost.peek()).map(|at| scormcraft_platform::now_ms() - at);
        if waited.is_some_and(|w| w < WAIT_MS) { Way::Later } else { Way::Alone }
    }

    /// Whether there are edits, of anyone, that aren't saved and that this window could.
    pub(super) fn unsaved(&self) -> bool {
        *self.joined.peek() && *self.may_edit.peek() && self.shared.peek().to_save().is_some()
    }

    /// Saved without the others.
    pub(super) fn saved_alone(mut self, course: Arc<Course>, revision: u64) {
        self.too_large.set(false);
        self.shared.write().saved_alone(course, revision);
    }

    /// The server has a newer version than this window's edits were made to. Put
    /// them on it, unless someone changed the same things.
    pub(super) async fn move_on(mut self, mut doc: Doc) -> Result<bool, crate::api::ApiError> {
        let (tenant, id) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        let new = crate::api::get_course(&tenant, &id).await?;
        let course = doc.course.peek().clone();
        let merged = self.shared.write().moved_on(Arc::new(new.course), new.revision, &course);
        let Some(merged) = merged else {
            doc.save.set(SaveState::Conflict { current: new.revision });
            return Ok(false);
        };
        doc.revision.set(new.revision);
        self.show(doc, merged);
        self.settle(doc);
        Ok(true)
    }

    /// Show the course with what others did.
    fn show(self, mut doc: Doc, course: Arc<Course>) {
        let now = doc.course.peek().clone();
        if Arc::ptr_eq(&now, &course) || now == course {
            return;
        }
        doc.history.write().share(&now);
        doc.course.set(course);
        doc.fix_selection();
        if *doc.save.peek() == SaveState::Blocked {
            doc.save.set(SaveState::Unsaved);
        }
    }

    /// Whether all there is, here and with the others, is saved.
    fn all_saved(&self, doc: Doc) -> bool {
        let shared = self.shared.peek();
        *self.joined.peek() && shared.to_save().is_none() && shared.is_sent(&doc.course.peek())
    }

    /// Say whether this window's work is saved.
    fn settle(self, mut doc: Doc) {
        let shared = self.shared.peek();
        if *doc.revision.peek() != shared.revision {
            doc.revision.set(shared.revision);
        }
        let version = doc.history.peek().version();
        if self.all_saved(doc) {
            if *doc.saved_version.peek() != version {
                doc.saved_version.set(version);
            }
            if matches!(*doc.save.peek(), SaveState::Unsaved | SaveState::Blocked | SaveState::Failed(_)) {
                doc.save.set(SaveState::Saved);
            }
        }
    }

    /// Save everyone's edits, this window's among them.
    pub(super) async fn save_together(mut self, mut doc: Doc) {
        let version = doc.history.peek().version();
        let own = doc.dirty();
        if own {
            doc.save.set(SaveState::Saving);
        }
        self.say(Say::Send);
        // With a mistake in it, this window's work stays here (see `Shared`).
        let fit = self.shared.peek().fit(&doc.course.peek());
        let sound = fit == Fit::Fits;
        for _ in 0..100 {
            if !sound || !*self.joined.peek() || *self.too_large.peek() || self.shared.peek().is_sent(&doc.course.peek()) {
                break;
            }
            scormcraft_platform::sleep(30).await;
        }
        let all_sent = |live: &Live| live.shared.peek().is_sent(&doc.course.peek()) && doc.history.peek().version() == version;
        let (course, revision, at) = {
            let s = self.shared.peek();
            (s.to_save(), s.revision, s.at.clone())
        };
        let state = match course.filter(|_| *self.joined.peek()) {
            None if all_sent(&self) && *self.joined.peek() => SaveState::Saved,
            None => SaveState::Unsaved,
            Some(course) => {
                let (tenant, id) = (doc.tenant.peek().clone(), course.id.clone());
                match crate::api::save_course(&tenant, &id, revision, &course, Some(at.header())).await {
                    Ok(saved) => {
                        // Unless the server began again meanwhile, and then this is read anew.
                        if self.shared.peek().at.log == at.log {
                            let _ = self.shared.write().saved(saved.revision, at.seq, None);
                            doc.revision.set(saved.revision);
                        }
                        if all_sent(&self) { SaveState::Saved } else { SaveState::Unsaved }
                    }
                    // Someone else saved everyone's edits first, and the news is on its
                    // way. If it doesn't come, starting over finds out what happened.
                    Err(e) if e.status == 409 => {
                        scormcraft_platform::sleep(1_000).await;
                        if self.shared.peek().revision == revision {
                            self.say(Say::Reconnect);
                        }
                        SaveState::Unsaved
                    }
                    Err(e) => SaveState::Failed(e.describe()),
                }
            }
        };
        let state = match fit {
            Fit::Mistaken if state == SaveState::Unsaved => SaveState::Blocked,
            Fit::TooLarge if state == SaveState::Unsaved => SaveState::Failed(tr("This course is too large to save. Take something out of it, or make it two courses.").to_owned()),
            _ => state,
        };
        // Someone else may have saved it all while this was under way.
        let (state, version) = if self.all_saved(doc) { (SaveState::Saved, doc.history.peek().version()) } else { (state, version) };
        if state == SaveState::Saved {
            doc.saved_version.set(version);
        }
        let conflict = matches!(*doc.save.peek(), SaveState::Conflict { .. });
        if (own || state != SaveState::Unsaved) && !conflict && *doc.save.peek() != state {
            doc.save.set(state);
        }
    }

    /// Messages that weren't here before.
    #[cfg(not(any(feature = "desktop", feature = "try")))]
    fn heard(mut self, new: &[Chat]) {
        let me = self.me.peek().clone();
        let mut others = new.iter().filter(|c| c.from != me);
        if !*self.chat_open.peek() {
            let n = others.clone().count();
            if n > 0 {
                *self.unread.write() += n;
            }
        }
        let asked = others.rfind(|c| c.slide.is_some() && c.to.as_ref().is_none_or(|to| *to == me));
        if let Some(c) = asked {
            self.nudged.set(Some(c.clone()));
        }
    }

    /// The pointer moved over the canvas; `None` when it left.
    pub(super) fn point(&self, doc: Doc, at: Option<(f64, f64)>) {
        // With nobody to see it, it isn't sent. A component or master being
        // edited on its own isn't a slide the others have.
        if self.people.peek().is_empty() || doc.source.is_some() {
            return;
        }
        let cursor = match at {
            None => Some(Cursor { x: 0.0, y: 0.0, gesture: Some(AWAY.into()) }),
            Some((x, y)) => on_slide(x, y).map(|(x, y)| Cursor { x, y, gesture: None }),
        };
        if let Some(c) = cursor {
            self.say(Say::Point(c));
        }
    }
}

/// A point of the window as a share of the slide on the canvas.
fn on_slide(x: f64, y: f64) -> Option<(f64, f64)> {
    let r = web_sys::window()?.document()?.query_selector(".canvas .canvas-overlay").ok()??.get_bounding_client_rect();
    let share = |at: f64, from: f64, size: f64| (size > 0.0).then(|| ((at - from) / size).clamp(-10.0, 10.0));
    Some((share(x, r.left(), r.width())?, share(y, r.top(), r.height())?))
}

/// The connection to the server, in a browser.
#[cfg(not(any(feature = "desktop", feature = "try")))]
mod socket {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::pin::pin;
    use std::rc::Rc;

    use futures_util::{future, stream, SinkExt, StreamExt};
    use gloo_net::websocket::{futures::WebSocket, Message, WebSocketError};
    use scormcraft_live::{close, payload, Edited, Envelope, Lock, Objects, Placed, Saved, View, Welcome, CURSOR_EVERY_MS, LOCK_MS, MOST_CHANGES, PALETTE};
    use serde_json::{json, Map, Value};
    use web_sys::wasm_bindgen::{closure::Closure, JsCast};

    use super::*;

    /// The longest wait before trying to connect again.
    const MOST_MS: u32 = 30_000;
    /// The least time between two edits, so a drag isn't hundreds.
    const EDIT_EVERY_MS: f64 = 100.0;
    /// How often what is held is asked for again.
    const RENEW_MS: f64 = 2_000.0;
    /// How often a sign of life is given when nothing else is said.
    const SIGN_MS: f64 = 15_000.0;
    /// How long after the last key or movement the author lets go of things.
    const AWAY_MS: f64 = 60_000.0;
    /// The most things held at once; more than that is not one thing being worked on.
    const MOST_HELD: usize = 200;
    /// The largest edit sent, in bytes. The server takes a little more.
    const LARGEST: usize = 1_500_000;

    /// When the author last did anything in this window, typing included.
    /// Listens for as long as it is kept.
    struct Active {
        at: Rc<Cell<f64>>,
        heard: Closure<dyn FnMut()>,
    }

    /// What says that the author is here.
    const SIGNS: [&str; 4] = ["pointermove", "pointerdown", "keydown", "wheel"];

    impl Active {
        fn new() -> Self {
            let at = Rc::new(Cell::new(scormcraft_platform::now_ms()));
            let last = at.clone();
            let heard = Closure::<dyn FnMut()>::new(move || last.set(scormcraft_platform::now_ms()));
            if let Some(w) = web_sys::window() {
                for sign in SIGNS {
                    let _ = w.add_event_listener_with_callback_and_bool(sign, heard.as_ref().unchecked_ref(), true);
                }
            }
            Self { at, heard }
        }
    }

    impl Drop for Active {
        fn drop(&mut self) {
            if let Some(w) = web_sys::window() {
                for sign in SIGNS {
                    let _ = w.remove_event_listener_with_callback_and_bool(sign, self.heard.as_ref().unchecked_ref(), true);
                }
            }
        }
    }

    enum Event {
        Said(Say),
        Heard(Option<Result<Message, WebSocketError>>),
        Time,
    }

    /// How a connection ended.
    enum Ended {
        /// The server won't have this person: don't come back.
        Refused,
        /// The server has another version of the course.
        MovedOn,
        /// Otherwise; whether the room had been joined.
        Lost(bool),
        /// The editor closed.
        Done,
    }

    pub async fn stay(doc: Doc, mut live: Live, mut said: UnboundedReceiver<Say>) {
        let mut wait = 1_000;
        loop {
            let ended = connected(doc, live, &mut said).await;
            if *live.joined.peek() {
                live.joined.set(false);
                live.lost.set(Some(scormcraft_platform::now_ms()));
                live.people.set(BTreeMap::new());
                live.cursors.set(BTreeMap::new());
                live.locks.set(BTreeMap::new());
            }
            match ended {
                Ended::Refused | Ended::Done => {
                    live.lost.set(None);
                    return;
                }
                Ended::MovedOn => match live.move_on(doc).await {
                    Ok(true) => {
                        wait = 1_000;
                        continue;
                    }
                    // The author has to reload, and is told so.
                    Ok(false) => {
                        live.lost.set(None);
                        return;
                    }
                    Err(_) => wait = (wait * 2).min(MOST_MS),
                },
                Ended::Lost(true) => wait = 1_000,
                Ended::Lost(false) => wait = (wait * 2).min(MOST_MS),
            }
            // Not all at once, when it was the server that went away.
            scormcraft_platform::sleep((wait as f64 * (0.5 + scormcraft_platform::random() / 2.0)) as u32).await;
        }
    }

    fn address(doc: Doc) -> Option<String> {
        let at = web_sys::window()?.location();
        let scheme = if at.protocol().ok()? == "https:" { "wss" } else { "ws" };
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        Some(format!("{scheme}://{}{}/tenants/{tenant}/courses/{course}/live", at.host().ok()?, scormcraft_api::API_PREFIX))
    }

    /// This side of the conversation.
    struct Talk {
        doc: Doc,
        live: Live,
        may_edit: bool,
        me: String,
        room: String,
        clock: u64,
        welcomed: bool,
        /// The pointer's latest place, until it is time to send it.
        place: Option<Cursor>,
        pointed: f64,
        /// When to send what changed, and when that was last done.
        send_at: Option<f64>,
        sent: f64,
        /// What is selected, and whether it has been asked for.
        want: Vec<String>,
        holding: bool,
        /// What was changed without being selected, and until when it is held.
        brief: HashMap<String, f64>,
        renew_at: f64,
        active: Active,
        sign: f64,
        say: Vec<Message>,
    }

    fn objects(objects: Vec<String>) -> Map<String, Value> {
        payload(&Objects { object: None, objects })
    }

    impl Talk {
        fn tell(&mut self, kind: &str, payload: Map<String, Value>) {
            let m = Envelope::new(kind, &self.room, &self.me, self.clock, scormcraft_platform::epoch_ms() as u64, payload);
            self.clock += 1;
            self.say.push(Message::Text(m.json()));
        }

        fn others(&self) -> bool {
            !self.live.people.peek().is_empty()
        }

        /// Whether the others lack something this window has.
        fn behind(&self) -> bool {
            self.may_edit && !self.live.shared.peek().is_sent(&self.doc.course.peek())
        }

        /// When there is something to do without being asked.
        fn due(&self) -> Option<f64> {
            let pointer = self.place.as_ref().map(|_| self.pointed + CURSOR_EVERY_MS as f64);
            let renew = (self.welcomed && self.others()).then_some(self.renew_at);
            [pointer, self.send_at, renew].into_iter().flatten().reduce(f64::min)
        }

        fn on_time(&mut self) {
            let now = scormcraft_platform::now_ms();
            if self.pointed + CURSOR_EVERY_MS as f64 <= now {
                if let Some(c) = self.place.take() {
                    (self.pointed, self.sign) = (now, now);
                    self.tell("cursor", payload(&c));
                }
            }
            if self.send_at.is_some_and(|at| at <= now) {
                self.send_edit(now);
            }
            if self.others() && self.renew_at <= now {
                self.renew_at = now + RENEW_MS;
                let quiet = now - self.active.at.get();
                if quiet >= AWAY_MS {
                    self.let_go(self.want.clone());
                    self.holding = false;
                } else {
                    self.hold(self.want.clone());
                    if quiet < SIGN_MS && now - self.sign > SIGN_MS {
                        self.sign = now;
                        let slide = self.doc.slide.peek().clone();
                        self.tell("typing", payload(&json!({ "where": slide })));
                    }
                }
            }
        }

        fn hold(&mut self, what: Vec<String>) {
            if self.may_edit && self.others() && !what.is_empty() {
                self.holding = true;
                self.tell("grab", objects(what));
            }
        }

        fn let_go(&mut self, what: Vec<String>) {
            if self.holding && !what.is_empty() {
                self.tell("release", objects(what));
            }
        }

        fn send_edit(&mut self, now: f64) {
            self.send_at = None;
            if !self.may_edit {
                return;
            }
            let course = self.doc.course.peek().clone();
            let Some((id, patch)) = self.live.shared.write().next(&course) else { return };
            let edit = payload(&json!({ "id": id, "patch": patch }));
            if patch.0.len() > MOST_CHANGES || serde_json::to_string(&edit).map_or(0, |s| s.len()) > LARGEST {
                self.live.shared.write().unsent();
                self.live.too_large.set(true);
                return;
            }
            self.sent = now;
            // What is being changed is held for a moment, selected or not.
            self.brief.retain(|_, until| *until > now);
            let touched: Vec<String> = patch.touches(None).into_iter().filter(|o| !self.want.contains(o) && !self.brief.contains_key(o)).collect();
            if self.others() && !touched.is_empty() && touched.len() <= MOST_HELD {
                // Asked for again before it runs out, if it is still being changed.
                self.brief.extend(touched.iter().map(|o| (o.clone(), now + LOCK_MS as f64 / 2.0)));
                self.tell("grab", objects(touched));
            }
            self.tell("edit", edit);
        }

        fn said(&mut self, what: Say) -> Option<Ended> {
            let now = scormcraft_platform::now_ms();
            match what {
                // What was done before the welcome is made up for by it.
                _ if !self.welcomed => {}
                Say::Reconnect => return Some(Ended::Lost(true)),
                Say::Point(c) => self.place = Some(c),
                Say::View(slide) => self.tell("view", payload(&View { viewing: slide.to_string() })),
                // Alone, it goes with the next save.
                Say::Edited if !self.others() => {}
                Say::Edited => {
                    self.send_at.get_or_insert(now.max(self.sent + EDIT_EVERY_MS));
                }
                Say::Chat(c) => self.tell("chat", payload(&c)),
                Say::Send => self.send_edit(now),
                Say::Hold(ids) => {
                    let want: Vec<String> = ids.iter().take(MOST_HELD).map(|i| i.to_string()).collect();
                    let old = std::mem::replace(&mut self.want, want);
                    self.let_go(old.iter().filter(|o| !self.want.contains(o)).cloned().collect());
                    self.hold(self.want.iter().filter(|o| !old.contains(o)).cloned().collect());
                }
            }
            None
        }

        /// Somebody is here now: they should have what is new, and know what is held.
        fn company(&mut self) {
            if self.behind() {
                self.send_at = Some(0.0);
            }
            self.renew_at = 0.0;
        }

        fn heard(&mut self, m: Envelope) -> Option<Ended> {
            self.clock = self.clock.max(m.t.0) + 1;
            let (doc, mut live) = (self.doc, self.live);
            match m.kind.as_str() {
                "welcome" => {
                    let w = m.read::<Welcome>()?;
                    if w.stale {
                        return Some(Ended::MovedOn);
                    }
                    let course = doc.course.peek().clone();
                    let shown = live.shared.write().joined(w.at, w.saved, w.edits, &course);
                    let Some(course) = shown else { return Some(Ended::MovedOn) };
                    live.show(doc, course);
                    live.people.set(w.users.into_iter().map(|p| (p.user_id.clone(), p)).collect());
                    self.locks(w.locks);
                    // What was said while the connection was down is news; what
                    // was said before this window opened isn't.
                    let known: Vec<String> = live.chat.peek().iter().map(|c| c.id.clone()).collect();
                    let missed: Vec<Chat> = w.chat.iter().filter(|c| !known.contains(&c.id)).cloned().collect();
                    if live.lost.peek().is_some() {
                        live.heard(&missed);
                    }
                    if !missed.is_empty() {
                        live.chat.write().extend(missed);
                    }
                    self.welcomed = true;
                    live.joined.set(true);
                    live.settle(doc);
                    self.want = doc.selection.peek().iter().take(MOST_HELD).map(|i| i.to_string()).collect();
                    let slide = doc.slide.peek().to_string();
                    self.tell("view", payload(&View { viewing: slide }));
                    if self.others() {
                        self.company();
                    }
                }
                _ if !self.welcomed => {}
                "presence" => {
                    let p = m.read::<Person>().filter(|p| p.user_id != self.me)?;
                    let known = live.people.peek().get(&p.user_id).cloned();
                    // On another slide, or gone: the pointer isn't there any more.
                    if (p.joined == Some(false) || known.as_ref().is_some_and(|k| k.viewing != p.viewing)) && live.cursors.peek().contains_key(&p.user_id) {
                        live.cursors.write().remove(&p.user_id);
                    }
                    if p.joined == Some(false) {
                        live.people.write().remove(&p.user_id);
                    } else if known.as_ref() != Some(&p) {
                        let first = !self.others();
                        live.people.write().insert(p.user_id.clone(), p);
                        if first {
                            self.company();
                        }
                    }
                }
                "cursor" => {
                    let c = m.read::<Cursor>()?;
                    live.cursors.write().insert(m.from, c);
                }
                "chat" => {
                    let c = Chat::of(&m)?;
                    live.heard(std::slice::from_ref(&c));
                    live.chat.write().push(c);
                }
                "lock-state" => {
                    let locks: Vec<Lock> = m.payload.get("locks").and_then(|l| serde_json::from_value(l.clone()).ok())?;
                    self.locks(locks);
                }
                "edit" => {
                    let edit = m.read::<Edited>()?;
                    let course = doc.course.peek().clone();
                    let shown = live.shared.write().received(edit, &course);
                    match shown {
                        Ok(course) => live.show(doc, course),
                        Err(_) => return Some(Ended::Lost(true)),
                    }
                }
                "placed" => {
                    let placed = m.read::<Placed>()?;
                    match (placed.seq, placed.holder) {
                        (Some(seq), _) => {
                            if live.shared.write().placed(seq).is_err() {
                                return Some(Ended::Lost(true));
                            }
                            // What was done meanwhile.
                            if self.behind() {
                                self.send_at.get_or_insert(self.sent + EDIT_EVERY_MS);
                            }
                        }
                        // Both changed it at the same moment, and the other was first.
                        (None, Some(holder)) => {
                            let course = doc.course.peek().clone();
                            let course = live.shared.write().refused(&course);
                            live.show(doc, course);
                            let name = live.name(&holder);
                            live.refused.set(Some((name, doc.selection.peek().clone())));
                        }
                        (None, None) => live.shared.write().unsent(),
                    }
                }
                "saved" => {
                    let saved = m.read::<Saved>()?;
                    let ours = live.shared.peek().at.log == saved.at.log;
                    if ours {
                        if !live.shared.write().saved(saved.revision, saved.at.seq, saved.digest.as_deref()) {
                            return Some(Ended::MovedOn);
                        }
                        live.settle(doc);
                    } else if !live.shared.write().begun(&saved) {
                        return Some(Ended::MovedOn);
                    }
                }
                _ => {}
            }
            None
        }

        fn locks(&mut self, locks: Vec<Lock>) {
            let locks: BTreeMap<String, String> = locks.into_iter().map(|l| (l.object, l.holder)).collect();
            if *self.live.locks.peek() != locks {
                self.live.locks.set(locks);
            }
        }
    }

    async fn connected(doc: Doc, live: Live, said: &mut UnboundedReceiver<Say>) -> Ended {
        let Some(Ok(ws)) = address(doc).map(|url| WebSocket::open(&url)) else { return Ended::Lost(false) };
        let (mut tell, hear) = ws.split();
        let me = live.me.peek().clone();
        let mut talk = Talk {
            doc,
            live,
            may_edit: *live.may_edit.peek(),
            room: doc.course.peek().id.to_string(),
            clock: 0,
            welcomed: false,
            place: None,
            pointed: 0.0,
            send_at: None,
            sent: 0.0,
            want: Vec::new(),
            holding: false,
            brief: HashMap::new(),
            renew_at: 0.0,
            active: Active::new(),
            sign: scormcraft_platform::now_ms(),
            say: Vec::new(),
            me,
        };
        // The same colour each time, unless someone has it.
        let color = PALETTE[talk.me.bytes().map(usize::from).sum::<usize>() % PALETTE.len()];
        let mut hello = payload(&live.shared.peek().has());
        hello.extend(payload(&json!({ "userId": talk.me, "color": color, "clientVersion": concat!("scormcraft/", env!("CARGO_PKG_VERSION")) })));
        talk.tell("hello", hello);
        let mut events = stream::select(
            said.map(Event::Said),
            // The end of the connection is an event too, though `said` goes on.
            hear.map(|m| Event::Heard(Some(m))).chain(stream::once(future::ready(Event::Heard(None)))),
        );
        loop {
            for m in std::mem::take(&mut talk.say) {
                if tell.send(m).await.is_err() {
                    return Ended::Lost(talk.welcomed);
                }
            }
            let event = match talk.due() {
                None => events.next().await,
                Some(at) => {
                    let left = (at - scormcraft_platform::now_ms()).max(0.0).ceil() as u32;
                    match future::select(events.next(), pin!(scormcraft_platform::sleep(left))).await {
                        future::Either::Left((event, _)) => event,
                        future::Either::Right(_) => Some(Event::Time),
                    }
                }
            };
            let began = scormcraft_platform::now_ms();
            let ended = match event {
                None => Some(Ended::Done),
                Some(Event::Time) => {
                    talk.on_time();
                    None
                }
                Some(Event::Said(what)) => talk.said(what),
                Some(Event::Heard(Some(Ok(Message::Text(text))))) => serde_json::from_str::<Envelope>(&text).ok().and_then(|m| talk.heard(m)),
                Some(Event::Heard(Some(Ok(_)))) => None,
                Some(Event::Heard(Some(Err(WebSocketError::ConnectionClose(e))))) if e.code == close::AUTH => Some(Ended::Refused),
                Some(Event::Heard(Some(Err(_)) | None)) => Some(Ended::Lost(talk.welcomed)),
            };
            if let Some(ended) = ended {
                return ended;
            }
            // Others' edits to a very large course take a while. The author
            // has the window for as long in between.
            let took = scormcraft_platform::now_ms() - began;
            if took > 30.0 {
                scormcraft_platform::sleep(took.min(1_000.0) as u32).await;
            }
        }
    }
}

fn colors(p: &Person) -> String {
    format!("background:{};color:{};", p.color, text_on(&p.color))
}

/// The badges of the others in the course. Clicking one goes to their slide.
#[component]
pub(super) fn PeopleHere() -> Element {
    let mut doc = use_context::<Doc>();
    let Some(live) = doc.live else { return rsx! {} };
    let people: Vec<Person> = live.people.read().values().cloned().collect();
    if people.is_empty() && live.chat.read().is_empty() {
        return rsx! {};
    }
    let course = doc.course.read().clone();
    let more: Vec<String> = people.iter().skip(SHOWN).map(|p| p.display_name.clone()).collect();
    rsx! {
        ul { class: "people-here", "aria-label": tr("Also in this course"),
            for p in people.into_iter().take(SHOWN) {
                {
                    let on = course.slides().enumerate().find(|(_, s)| Some(s.id().as_str()) == p.viewing.as_deref()).map(|(i, s)| (i + 1, s.id().clone()));
                    let label = match (&on, p.idle) {
                        (Some((number, _)), false) => trf!("{name}, on slide {number}", name = p.display_name, number = number),
                        (Some((number, _)), true) => trf!("{name}, on slide {number}, away", name = p.display_name, number = number),
                        (None, false) => p.display_name.clone(),
                        (None, true) => trf!("{name}, away", name = p.display_name),
                    };
                    rsx! {
                        li { key: "{p.user_id}",
                            button {
                                r#type: "button",
                                class: if p.idle { "person-badge idle" } else { "person-badge" },
                                style: colors(&p),
                                title: "{label}",
                                "aria-label": "{label}",
                                onclick: move |_| if let Some((_, slide)) = on.clone() {
                                    doc.slide.set(slide);
                                    doc.select(vec![]);
                                },
                                {crate::initials(&p.display_name)}
                            }
                        }
                    }
                }
            }
            if !more.is_empty() {
                li { class: "people-more", title: more.join(", "), "+{more.len()}" }
            }
        }
        ChatButton { live }
    }
}

/// The chat, and a request to look at a slide, over the rest of the editor.
#[component]
pub(super) fn ChatWindows() -> Element {
    let Some(live) = use_context::<Doc>().live else { return rsx! {} };
    let alone = live.people.read().is_empty() && live.chat.read().is_empty();
    rsx! {
        if *live.chat_open.read() && !alone {
            ChatPanel { live }
        }
        if let Some(asked) = live.nudged.read().clone() {
            Asked { live, asked }
        }
    }
}

/// Opens the chat, and says how much of it is new.
#[component]
fn ChatButton(live: Live) -> Element {
    let mut live = live;
    let open = *live.chat_open.read();
    let unread = *live.unread.read();
    let label = if unread > 0 { trf!("Chat, {n} new", n = unread) } else { tr("Chat").to_owned() };
    rsx! {
        button {
            r#type: "button",
            class: "tool chat-button",
            title: "{label}",
            "aria-label": "{label}",
            "aria-expanded": open,
            onclick: move |_| {
                live.unread.set(0);
                live.chat_open.set(!open);
            },
            Icon { name: "chat", size: 18 }
            if unread > 0 {
                span { class: "chat-unread", "aria-hidden": "true", if unread > 99 { "99+" } else { "{unread}" } }
            }
        }
    }
}

/// Where a slide is in the course, from 1.
fn number_of(course: &Course, slide: &str) -> Option<usize> {
    course.slides().position(|s| s.id().as_str() == slide).map(|i| i + 1)
}

/// Go to a slide, if it is still there.
fn go_to(mut doc: Doc, slide: &str) {
    let found = doc.course.peek().slides().find(|s| s.id().as_str() == slide).map(|s| s.id().clone());
    if let Some(id) = found {
        doc.slide.set(id);
        doc.select(vec![]);
    }
}

/// What was said, who is here to be asked to look at the slide, and a line to write.
#[component]
fn ChatPanel(live: Live) -> Element {
    let mut live = live;
    let doc = use_context::<Doc>();
    let mut draft = use_signal(String::new);
    a11y::use_return_focus();
    let joined = *live.joined.read();
    let course = doc.course.read().clone();
    let here = doc.slide.read().to_string();
    let number = number_of(&course, &here).unwrap_or(1);
    let people: Vec<Person> = live.people.read().values().cloned().collect();
    let name_of = |id: &str| if *live.me.read() == id { Some(tr("you").to_owned()) } else { people.iter().find(|p| p.user_id == id).map(|p| p.display_name.clone()) };
    rsx! {
        section {
            class: "chat-panel",
            "aria-label": tr("Chat"),
            onkeydown: move |e| {
                e.stop_propagation();
                if e.key() == Key::Escape {
                    live.chat_open.set(false);
                }
            },
            div { class: "props-head",
                span { class: "dialog-title", {tr("Chat")} }
                button { r#type: "button", class: "tool", title: tr("Close"), "aria-label": tr("Close"), onclick: move |_| live.chat_open.set(false),
                    Icon { name: "close", size: 18 }
                }
            }
            div { class: "chat-scroll", tabindex: "0", role: "log", "aria-label": tr("Messages"),
                div { class: "chat-list",
                    if live.chat.read().is_empty() {
                        p { class: "chat-none", {tr("Messages are for whoever has the course open, and are gone when everyone has closed it. Use review comments for what should stay.")} }
                    }
                    for c in live.chat.read().iter() {
                        div { key: "{c.id}", class: "chat-message",
                            div { class: "chat-from",
                                strong { "{c.name}" }
                                if let Some(at) = c.t.as_ref().and_then(|t| serde_json::from_value(serde_json::Value::String(t.1.clone())).ok()) {
                                    span { {crate::review::when(&at)} }
                                }
                            }
                            if let Some(slide) = c.slide.clone() {
                                {
                                    let at = number_of(&course, &slide);
                                    let to = c.to.as_deref().map(|id| name_of(id).unwrap_or_else(|| tr("someone who has left").to_owned()));
                                    let text = match (to, at) {
                                        (Some(to), Some(n)) => trf!("Asked {name} to look at slide {number}", name = to, number = n),
                                        (None, Some(n)) => trf!("Asked everyone to look at slide {number}", number = n),
                                        (_, None) => tr("Asked to look at a slide that is gone").to_owned(),
                                    };
                                    rsx! {
                                        button { r#type: "button", class: "chat-slide", disabled: at.is_none(), onclick: move |_| go_to(doc, &slide), "{text}" }
                                    }
                                }
                            }
                            if !c.text.is_empty() {
                                p { "{c.text}" }
                            }
                        }
                    }
                }
            }
            if !people.is_empty() {
                ul { class: "chat-people", "aria-label": tr("Ask someone to look"),
                    for p in people.iter().cloned() {
                        li { key: "{p.user_id}",
                            span { class: "person-dot", style: "background:{p.color};" }
                            span { class: "chat-name", "{p.display_name}" }
                            button {
                                r#type: "button",
                                class: "studio-button ghost small",
                                disabled: !joined,
                                title: tr("What you have written goes with it"),
                                "aria-label": trf!("Ask {name} to look at slide {number}", name = p.display_name, number = number),
                                onclick: {
                                    let (to, slide) = (p.user_id.clone(), here.clone());
                                    move |_| {
                                        live.say(Say::Chat(Chat { text: draft.take(), slide: Some(slide.clone()), to: Some(to.clone()), ..Chat::default() }));
                                    }
                                },
                                {trf!("Look at slide {number}", number = number)}
                            }
                        }
                    }
                }
            }
            form {
                class: "chat-write",
                onsubmit: move |e| {
                    e.prevent_default();
                    if *live.joined.peek() && !draft.peek().trim().is_empty() {
                        live.say(Say::Chat(Chat { text: draft.take(), ..Chat::default() }));
                    }
                },
                input {
                    r#type: "text",
                    maxlength: "{MAX_CHAT}",
                    "aria-label": tr("Message"),
                    placeholder: if joined { tr("Write a message") } else { tr("Connecting…") },
                    value: "{draft}",
                    onmounted: move |e| async move { let _ = e.set_focus(true).await; },
                    oninput: move |e| draft.set(e.value()),
                }
                button { r#type: "submit", class: "studio-button", disabled: !joined || draft.read().trim().is_empty(), {tr("Send")} }
            }
        }
    }
}

/// Someone asks this author to look at a slide.
#[component]
fn Asked(live: Live, asked: Chat) -> Element {
    let mut live = live;
    let doc = use_context::<Doc>();
    let slide = asked.slide.clone().unwrap_or_default();
    let Some(number) = number_of(&doc.course.read(), &slide) else { return rsx! {} };
    rsx! {
        div { class: "asked", role: "alert",
            p { {trf!("{name} asks you to look at slide {number}", name = asked.name, number = number)} }
            if !asked.text.is_empty() {
                p { class: "asked-text", "{asked.text}" }
            }
            div { class: "asked-do",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| live.nudged.set(None), {tr("Not now")} }
                button {
                    r#type: "button",
                    class: "studio-button",
                    onclick: move |_| {
                        live.nudged.set(None);
                        go_to(doc, &slide);
                    },
                    {trf!("Go to slide {number}", number = number)}
                }
            }
        }
    }
}

/// Small badges of those on one slide, for its thumbnail.
#[component]
pub(super) fn OnSlide(slide: Id) -> Element {
    let Some(live) = use_context::<Doc>().live else { return rsx! {} };
    let here = use_memo(use_reactive!(|slide| {
        live.people.read().values().filter(|p| p.viewing.as_deref() == Some(slide.as_str())).cloned().collect::<Vec<_>>()
    }));
    let here = here();
    if here.is_empty() {
        return rsx! {};
    }
    rsx! {
        span { class: "thumb-people",
            for p in here.iter().take(SHOWN) {
                span { key: "{p.user_id}", class: "person-dot", style: colors(p), title: "{p.display_name}", {crate::initials(&p.display_name)} }
            }
        }
    }
}

/// The others' pointers on the slide being edited.
#[component]
pub(super) fn Cursors(scale: f64) -> Element {
    let doc = use_context::<Doc>();
    let Some(live) = doc.live else { return rsx! {} };
    let slide = doc.slide.read().clone();
    let people = live.people.read();
    let cursors = live.cursors.read();
    let inside = |n: f64| (0.0..=1.0).contains(&n);
    let shown = cursors
        .iter()
        .filter(|(_, c)| c.gesture.as_deref() != Some(AWAY) && inside(c.x) && inside(c.y))
        .filter_map(|(user, c)| Some((people.get(user).filter(|p| !p.idle && p.viewing.as_deref() == Some(slide.as_str()))?, c)));
    rsx! {
        div { class: "live-cursors", "aria-hidden": "true",
            for (p, c) in shown {
                div { key: "{p.user_id}", class: if c.x > 0.8 { "live-cursor flip" } else { "live-cursor" },
                    style: "left:{c.x * 100.0}%;top:{c.y * 100.0}%;transform:scale({1.0 / scale});",
                    svg { width: "16", height: "20", view_box: "0 0 16 20",
                        path { d: "M1 1v15l4-3.6 2.6 6 2.7-1.2-2.6-5.8H13z", fill: "{p.color}", stroke: "#fff", stroke_width: "1.5" }
                    }
                    span { style: colors(p), "{p.display_name}" }
                }
            }
        }
    }
}

/// The name of whoever has a block, on it.
#[component]
pub(super) fn HeldBy(person: Person, scale: f64) -> Element {
    rsx! {
        span { class: "held-by", "aria-hidden": "true", style: "{colors(&person)}transform:scale({1.0 / scale});", "{person.display_name}" }
    }
}
