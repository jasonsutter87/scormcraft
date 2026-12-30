//! A live session (see `scormcraft_session`): the learner's player goes where
//! the trainer's is, and the trainer sees who keeps up.
//!
//! The connection belongs to the page's [`crate::Player`], so it lasts when
//! the learner changes the language. What each player does with it is in
//! [`use_live`], and what shows of it in [`LiveBar`].

use std::cell::RefCell;
use std::rc::Rc;

use dioxus::prelude::*;
use scormcraft_core::Id;
use scormcraft_player::Input;
use scormcraft_session::{close, Person, Say, Tell, MOST_NAME};
use web_sys::wasm_bindgen::closure::Closure;
use web_sys::wasm_bindgen::JsCast;
use web_sys::{CloseEvent, MessageEvent, WebSocket};

use crate::app::Ctl;
use crate::chrome::activation_stays_here;
use crate::dialog::Dialog;
use crate::i18n::{mark, tr};

/// How often what has arrived is looked at.
const LOOK_MS: u32 = 50;
/// The longest wait before connecting again, and how many times it is tried.
const LONGEST_WAIT_MS: u32 = 15_000;
const TRIES: u32 = 10;

const OVER: &str = mark("The live session is over. You can carry on by yourself.");

/// A page that is part of a live session: the connection's address, relative
/// to the page, and what the server says this player is (`trainer`, `learner`,
/// or `invited` for one who came for something else).
#[derive(Clone, PartialEq)]
pub struct LiveStart {
    pub url: String,
    pub role: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    /// The learner is asked whether, and as whom.
    Asking,
    Declined,
    Joining,
    In,
    /// The connection dropped, and is tried again.
    Lost,
    Over(&'static str),
}

/// Where the trainer is, and whether learners are held there.
#[derive(Debug, Clone, Default, PartialEq)]
struct Lead {
    slide: Option<String>,
    follow: bool,
    led: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Live {
    url: Signal<String>,
    trainer: bool,
    invited: bool,
    phase: Signal<Phase>,
    name: Signal<String>,
    /// Makes this the same person after the connection was lost.
    key: Signal<Option<String>>,
    code: Signal<String>,
    lead: Signal<Lead>,
    class: Signal<Vec<Person>>,
    locked: Signal<bool>,
    socket: Signal<Option<WebSocket>>,
}

enum Event {
    Opened,
    Text(String),
    Closed(u16),
}

/// An open connection. What arrives goes into a list: a browser's callback is
/// no place to change what is on the page.
struct Wire {
    ws: WebSocket,
    _open: Closure<dyn FnMut()>,
    _text: Closure<dyn FnMut(MessageEvent)>,
    _close: Closure<dyn FnMut(CloseEvent)>,
}

impl Wire {
    fn open(url: &str, events: &Rc<RefCell<Vec<Event>>>) -> Option<Self> {
        let page = web_sys::window()?.location().href().ok()?;
        let page = page.split(['?', '#']).next()?.strip_prefix("http")?;
        let ws = WebSocket::new(&format!("ws{}/{url}", page.rsplit_once('/')?.0)).ok()?;
        let on = |events: &Rc<RefCell<Vec<Event>>>| events.clone();
        let (a, b, c) = (on(events), on(events), on(events));
        let open = Closure::<dyn FnMut()>::new(move || a.borrow_mut().push(Event::Opened));
        let text = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| b.borrow_mut().extend(e.data().as_string().map(Event::Text)));
        let closed = Closure::<dyn FnMut(CloseEvent)>::new(move |e: CloseEvent| c.borrow_mut().push(Event::Closed(e.code())));
        ws.set_onopen(Some(open.as_ref().unchecked_ref()));
        ws.set_onmessage(Some(text.as_ref().unchecked_ref()));
        ws.set_onclose(Some(closed.as_ref().unchecked_ref()));
        Some(Wire { ws, _open: open, _text: text, _close: closed })
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        self.ws.set_onopen(None);
        self.ws.set_onmessage(None);
        self.ws.set_onclose(None);
        let _ = self.ws.close();
    }
}

/// What a closed connection means for whoever was `before`.
fn closed(code: u16, before: Phase) -> Phase {
    match code {
        close::OVER => Phase::Over(OVER),
        close::REMOVED => Phase::Over(mark("Your trainer took you out of the live session.")),
        close::LOCKED => Phase::Over(mark("Nobody new can join this live session now.")),
        close::FULL if before == Phase::Joining => Phase::Over(mark("This live session is full.")),
        _ => Phase::Lost,
    }
}

impl Live {
    fn say(&self, what: &Say) {
        if let (Some(ws), Ok(text)) = (&*self.socket.peek(), serde_json::to_string(what)) {
            if ws.ready_state() == WebSocket::OPEN {
                let _ = ws.send_with_str(&text);
            }
        }
    }

    fn told(mut self, what: Tell) {
        match what {
            Tell::Welcome { name, code, key, follow, locked, slide, led } => {
                self.name.set(name);
                self.code.set(code);
                self.key.set(Some(key).filter(|k| !k.is_empty()));
                self.locked.set(locked);
                self.lead.set(Lead { slide, follow, led });
                self.phase.set(Phase::In);
            }
            Tell::Lead { slide, follow, led } => self.lead.set(Lead { slide, follow, led }),
            Tell::Class { people, locked } => {
                self.class.set(people);
                self.locked.set(locked);
            }
        }
    }

    async fn stay(mut self) {
        let mut tries = 0;
        loop {
            if !matches!(*self.phase.peek(), Phase::Joining | Phase::Lost) {
                scormcraft_platform::sleep(200).await;
                continue;
            }
            let events = Rc::new(RefCell::new(Vec::new()));
            let url = self.url.peek().clone();
            let wire = Wire::open(&url, &events);
            self.socket.set(wire.as_ref().map(|w| w.ws.clone()));
            let mut ended = wire.is_none().then_some(0);
            while ended.is_none() {
                scormcraft_platform::sleep(LOOK_MS).await;
                let come: Vec<Event> = events.borrow_mut().drain(..).collect();
                for e in come {
                    match e {
                        Event::Opened if !self.trainer => self.say(&Say::Join { name: self.name.peek().clone(), key: self.key.peek().clone() }),
                        Event::Opened => {}
                        Event::Text(t) => {
                            if let Ok(what) = serde_json::from_str(&t) {
                                self.told(what);
                                tries = 0;
                            }
                        }
                        Event::Closed(code) => ended = Some(code),
                    }
                }
            }
            self.socket.set(None);
            drop(wire);
            let now = closed(ended.unwrap_or_default(), *self.phase.peek());
            tries += 1;
            // A session that is gone answers nothing at all.
            self.phase.set(if tries >= TRIES { Phase::Over(OVER) } else { now });
            if now == Phase::Lost {
                // Not everyone at once, when a server comes back.
                let wait = (500u32 << tries.min(5)).min(LONGEST_WAIT_MS);
                scormcraft_platform::sleep(wait + (scormcraft_platform::random() * f64::from(wait)) as u32).await;
            }
        }
    }

    /// Whether the slides are the trainer's to change.
    fn held(&self) -> bool {
        let lead = self.lead.read();
        !self.trainer && matches!((self.phase)(), Phase::In | Phase::Lost) && lead.follow && (lead.led || lead.slide.is_none())
    }
}

/// For the page's player: connect, if the page is part of a session, and let
/// the player inside find it.
pub(crate) fn use_session(start: Option<LiveStart>) {
    let role = start.as_ref().map(|s| s.role.clone()).unwrap_or_default();
    let on = start.is_some();
    let trainer = role == "trainer";
    let live = Live {
        url: use_signal(|| start.map(|s| s.url).unwrap_or_default()),
        trainer,
        invited: role == "invited",
        phase: use_signal(|| if trainer { Phase::Joining } else { Phase::Asking }),
        name: use_signal(String::new),
        key: use_signal(|| None),
        code: use_signal(String::new),
        lead: use_signal(Lead::default),
        class: use_signal(Vec::new),
        locked: use_signal(|| false),
        socket: use_signal(|| None),
    };
    use_context_provider(|| on.then_some(live));
    use_future(move || async move {
        if on {
            live.stay().await;
        }
    });
}

/// Keep this player where the trainer is, and say where it is.
pub(crate) fn use_live(ctl: Ctl) {
    let live = use_context::<Option<Live>>();
    let mut engine = ctl.engine;
    // The slide of the session a trainer's window has been to. A window that
    // has just opened, or opened again, goes there before it leads.
    let mut landed = use_signal(|| None::<String>);
    let at = use_memo(move || {
        live?;
        let e = engine.read();
        let slide = e.place();
        let left = e.slide_questions().iter().any(|q| !e.state().answers.contains_key(&q.base.id));
        Some((slide.id().to_string(), !left && e.slide_complete(slide)))
    });
    use_effect(move || {
        let (Some(live), Some((slide, done))) = (live, at()) else { return };
        if (live.phase)() != Phase::In {
            return;
        }
        if live.trainer {
            if live.lead.peek().slide != *landed.peek() {
                return;
            }
            let mut lead = live.lead;
            lead.with_mut(|l| l.slide = Some(slide.clone()));
            landed.set(Some(slide.clone()));
        }
        live.say(&Say::At { slide, done });
    });
    use_effect(move || {
        let Some(live) = live else { return };
        let (held, slide) = (live.held(), live.lead.read().slide.clone());
        {
            let mut e = engine.write();
            e.set_leads(live.trainer);
            e.set_led(held);
        }
        let new = live.trainer && slide != *landed.peek();
        if new {
            landed.set(slide.clone());
        }
        if let Some(slide_id) = slide.filter(|_| held || new).and_then(|s| Id::try_from(s).ok()) {
            ctl.send(Input::Follow { slide_id });
        }
    });
}

/// What the session shows over the course.
#[component]
pub(crate) fn LiveBar() -> Element {
    let Some(live) = use_context::<Option<Live>>() else { return rsx! {} };
    match (live.phase)() {
        Phase::Asking => rsx! { Asking { live } },
        Phase::Declined => rsx! {},
        _ if live.trainer => rsx! { TrainerBar { live } },
        _ => rsx! { LearnerBar { live } },
    }
}

impl PartialEq for Live {
    fn eq(&self, other: &Self) -> bool {
        self.phase == other.phase
    }
}

#[component]
fn Asking(live: Live) -> Element {
    let mut live = live;
    let mut typed = use_signal(String::new);
    let ready = live.invited || !typed.read().trim().is_empty();
    let join = move || {
        if live.invited || !typed.peek().trim().is_empty() {
            live.name.set(typed.peek().trim().to_owned());
            live.phase.set(Phase::Joining);
        }
    };
    rsx! {
        div { class: "scormcraft-scrim" }
        Dialog { label: tr("Join the live session"), class: "scormcraft-modal", escapable: live.invited, on_close: move |_| live.phase.set(Phase::Declined),
            h2 { {tr("Join the live session")} }
            if live.invited {
                p { {tr("A live session of this course is on. Your trainer will change the slides for you.")} }
            } else {
                label { class: "scormcraft-live-name",
                    {tr("Your name")}
                    input {
                        r#type: "text",
                        maxlength: "{MOST_NAME}",
                        autocomplete: "name",
                        value: "{typed}",
                        oninput: move |e| typed.set(e.value()),
                        onkeydown: {
                            let mut join = join;
                            move |e: KeyboardEvent| if e.key() == Key::Enter { join() }
                        },
                    }
                }
                p { {tr("Your trainer sees this name.")} }
            }
            div { class: "scormcraft-modal-actions",
                if live.invited {
                    button { r#type: "button", class: "scormcraft-button secondary", onclick: move |_| live.phase.set(Phase::Declined), {tr("Not now")} }
                }
                button {
                    r#type: "button",
                    class: "scormcraft-button",
                    disabled: !ready,
                    onclick: {
                        let mut join = join;
                        move |_| join()
                    },
                    {tr("Join")}
                }
            }
        }
    }
}

#[component]
fn LearnerBar(live: Live) -> Element {
    let mut live = live;
    let ctl = use_context::<Ctl>();
    let phase = (live.phase)();
    let lead = live.lead.read().clone();
    let held = live.held();
    let text = match phase {
        Phase::Over(why) => tr(why),
        Phase::In if held && lead.slide.is_none() => tr("Waiting for your trainer."),
        Phase::In if held => tr("Your trainer changes the slides."),
        Phase::In => tr("You can look around on your own for now."),
        _ => tr("Reconnecting…"),
    };
    let apart = (phase == Phase::In && !held && lead.slide.as_deref() != Some(ctl.engine.read().place().id().as_str())).then_some(lead.slide).flatten();
    rsx! {
        div { class: "scormcraft-live", role: "region", "aria-label": tr("Live session"), onkeydown: activation_stays_here,
            span { role: "status", "{text}" }
            if let Some(slide) = apart {
                button {
                    r#type: "button",
                    class: "scormcraft-live-button",
                    onclick: move |_| {
                        if let Ok(slide_id) = Id::try_from(slide.clone()) {
                            ctl.send(Input::Follow { slide_id });
                        }
                    },
                    {tr("Go to your trainer's slide")}
                }
            }
            if let Phase::Over(_) = phase {
                button { r#type: "button", class: "scormcraft-live-button", onclick: move |_| live.phase.set(Phase::Declined), {tr("Dismiss")} }
            }
        }
    }
}

#[component]
fn TrainerBar(live: Live) -> Element {
    let ctl = use_context::<Ctl>();
    let mut listed = use_signal(|| false);
    let mut ending = use_signal(|| false);
    let phase = (live.phase)();
    if let Phase::Over(why) = phase {
        return rsx! {
            div { class: "scormcraft-live", role: "region", "aria-label": tr("Live session"), span { role: "status", {tr(why)} } }
        };
    }
    let slide = ctl.engine.read().place().id().to_string();
    let class = live.class.read();
    let here = class.iter().filter(|p| p.here).count();
    let done = class.iter().filter(|p| p.here && p.done && p.slide.as_ref() == Some(&slide)).count();
    let follow = live.lead.read().follow;
    let address = web_sys::window().and_then(|w| w.location().host().ok()).unwrap_or_default() + "/join";
    rsx! {
        div { class: "scormcraft-live trainer", role: "region", "aria-label": tr("Live session"), onkeydown: activation_stays_here,
            if phase == Phase::In {
                span { {trf!("Learners join at {address} with the code", address = address)} " " strong { class: "scormcraft-live-code", "{live.code}" } }
                span { role: "status", {trf!("{here} here, {done} done with this slide", here = here, done = done)} }
            } else {
                span { role: "status", {tr("Reconnecting…")} }
            }
            span { class: "scormcraft-live-actions",
                button { r#type: "button", class: "scormcraft-live-button", onclick: move |_| live.say(&Say::Lead { follow: !follow }),
                    if follow { {tr("Let learners look around")} } else { {tr("Bring everyone back")} }
                }
                button { r#type: "button", class: "scormcraft-live-button", "aria-haspopup": "dialog", onclick: move |_| listed.set(true), {tr("Learners")} }
                if ending() {
                    button { r#type: "button", class: "scormcraft-live-button danger", onclick: move |_| live.say(&Say::End), {tr("End it for everyone")} }
                    button { r#type: "button", class: "scormcraft-live-button", onclick: move |_| ending.set(false), {tr("Stay")} }
                } else {
                    button { r#type: "button", class: "scormcraft-live-button", onclick: move |_| ending.set(true), {tr("End the session")} }
                }
            }
        }
        if listed() {
            div { class: "scormcraft-scrim", onclick: move |_| listed.set(false) }
            Dialog { label: tr("Learners"), class: "scormcraft-modal scormcraft-live-class", on_close: move |_| listed.set(false),
                h2 { {tr("Learners")} }
                if class.is_empty() {
                    p { {tr("Nobody has joined yet.")} }
                }
                ul {
                    for p in class.iter().cloned() {
                        li { key: "{p.id}", class: if !p.here { "away" },
                            span { "{p.name}" }
                            span { class: "scormcraft-live-where", {whereabouts(&ctl, &p)} }
                            button {
                                r#type: "button",
                                class: "scormcraft-round plain",
                                "aria-label": trf!("Take {name} out", name = p.name),
                                title: trf!("Take {name} out", name = p.name),
                                onclick: move |_| live.say(&Say::Remove { person: p.id }),
                                crate::icons::Icon { path: crate::icons::CLOSE, size: 16 }
                            }
                        }
                    }
                }
                div { class: "scormcraft-modal-actions",
                    button { r#type: "button", class: "scormcraft-button secondary", onclick: move |_| live.say(&Say::Lock { on: !*live.locked.peek() }),
                        if (live.locked)() { {tr("Let others join")} } else { {tr("Stop others joining")} }
                    }
                    button { r#type: "button", class: "scormcraft-button", onclick: move |_| listed.set(false), {tr("Close")} }
                }
            }
        }
    }
}

/// Where a learner is, for the trainer's list.
fn whereabouts(ctl: &Ctl, p: &Person) -> String {
    if !p.here {
        return tr("Not here now").into();
    }
    let engine = ctl.engine.read();
    let course = engine.course();
    let Some(at) = course.slides().position(|s| Some(s.id().as_str()) == p.slide.as_deref()) else { return String::new() };
    let place = trf!("Slide {at} of {total}", at = at + 1, total = course.slides().count());
    if p.done { format!("{place} ✓") } else { place }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_connection_is_not_the_end_of_the_session() {
        assert_eq!(closed(1006, Phase::In), Phase::Lost);
        assert_eq!(closed(close::FULL, Phase::In), Phase::Lost, "read too slowly");
        assert!(matches!(closed(close::FULL, Phase::Joining), Phase::Over(_)));
        assert_eq!(closed(close::OVER, Phase::In), Phase::Over(OVER));
    }
}
