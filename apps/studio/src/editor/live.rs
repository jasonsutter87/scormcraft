//! Who else has this course open: their badges in the title bar and on the
//! slide each is on, and their pointers on the canvas.
//!
//! Only on a team's server. The Mac app and the studio at /try have one
//! author, so there [`use_live`] connects to nothing and nobody is shown.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use scormcraft_core::Id;
use scormcraft_live::{text_on, Cursor, Person, AWAY};

use super::Doc;
use crate::i18n::tr;
use crate::trf;

/// Badges in the title bar before the rest become a number.
const SHOWN: usize = 4;

/// The others in the course.
#[derive(Clone, Copy)]
pub(super) struct Live {
    people: Signal<BTreeMap<String, Person>>,
    /// Apart from the people, so a moving pointer only redraws the pointers.
    cursors: Signal<BTreeMap<String, Cursor>>,
    out: Coroutine<Say>,
}

/// Something this author did that the others see.
#[cfg_attr(any(feature = "desktop", feature = "try"), allow(dead_code))]
enum Say {
    View(Id),
    Point(Cursor),
    /// Still working, though the pointer may be at rest.
    Busy,
}

/// Join the course's room for as long as the editor is open.
pub(super) fn use_live(doc: Doc) {
    let people = use_signal(BTreeMap::new);
    let cursors = use_signal(BTreeMap::new);
    let session = use_context::<crate::Session>();
    let out = use_coroutine(move |rx: UnboundedReceiver<Say>| async move {
        #[cfg(any(feature = "desktop", feature = "try"))]
        let _ = (rx, session, doc);
        #[cfg(not(any(feature = "desktop", feature = "try")))]
        if let Some(me) = session.me.peek().as_ref().map(|m| m.user.id.clone()) {
            socket::stay(doc, me, people, cursors, rx).await;
        }
    });
    use_context_provider(|| Live { people, cursors, out });
    use_effect(move || {
        let slide = doc.slide.read().clone();
        out.send(Say::View(slide));
    });
    let version = use_memo(move || doc.history.read().version());
    use_effect(move || {
        version();
        if !people.peek().is_empty() {
            out.send(Say::Busy);
        }
    });
}

impl Live {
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
            self.out.send(Say::Point(c));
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
    use std::pin::pin;

    use futures_util::{future, stream, SinkExt, StreamExt};
    use gloo_net::websocket::{futures::WebSocket, Message, WebSocketError};
    use scormcraft_live::{close, payload, Envelope, View, Welcome, CURSOR_EVERY_MS, PALETTE};
    use serde_json::{json, Map, Value};

    use super::*;

    /// The longest wait before trying to connect again.
    const MOST_MS: u32 = 30_000;
    /// How often edits alone are said to be signs of life.
    const BUSY_EVERY_MS: f64 = 15_000.0;

    enum Event {
        Said(Say),
        Heard(Option<Result<Message, WebSocketError>>),
    }

    /// How a connection ended.
    enum Ended {
        /// The server won't have this person: don't come back.
        Refused,
        /// Otherwise; whether the room had been joined.
        Lost(bool),
        /// The editor closed.
        Done,
    }

    pub async fn stay(doc: Doc, me: Id, mut people: Signal<BTreeMap<String, Person>>, mut cursors: Signal<BTreeMap<String, Cursor>>, mut said: UnboundedReceiver<Say>) {
        let mut wait = 1_000;
        loop {
            let ended = connected(doc, &me, people, cursors, &mut said).await;
            if !people.peek().is_empty() {
                people.set(BTreeMap::new());
                cursors.set(BTreeMap::new());
            }
            match ended {
                Ended::Refused | Ended::Done => return,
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

    /// This side of the conversation: who and where it is, and its clock.
    struct Speaker {
        me: String,
        room: String,
        clock: u64,
    }

    impl Speaker {
        fn say(&mut self, kind: &str, payload: Map<String, Value>) -> Message {
            let m = Envelope::new(kind, &self.room, &self.me, self.clock, scormcraft_platform::epoch_ms() as u64, payload);
            self.clock += 1;
            Message::Text(m.json())
        }
    }

    async fn connected(doc: Doc, me: &Id, mut people: Signal<BTreeMap<String, Person>>, mut cursors: Signal<BTreeMap<String, Cursor>>, said: &mut UnboundedReceiver<Say>) -> Ended {
        let Some(Ok(ws)) = address(doc).map(|url| WebSocket::open(&url)) else { return Ended::Lost(false) };
        let (mut tell, hear) = ws.split();
        let mut speaker = Speaker { me: me.to_string(), room: doc.course.peek().id.to_string(), clock: 0 };
        // The same colour each time, unless someone has it.
        let color = PALETTE[me.as_str().bytes().map(usize::from).sum::<usize>() % PALETTE.len()];
        let hello = json!({ "userId": me, "color": color, "clientVersion": concat!("scormcraft/", env!("CARGO_PKG_VERSION")) });
        if tell.send(speaker.say("hello", payload(&hello))).await.is_err() {
            return Ended::Lost(false);
        }
        let mut events = stream::select(
            said.map(Event::Said),
            // The end of the connection is an event too, though `said` goes on.
            hear.map(|m| Event::Heard(Some(m))).chain(stream::once(future::ready(Event::Heard(None)))),
        );
        let mut welcomed = false;
        // The pointer's latest place, until it is time to send it.
        let mut place: Option<Cursor> = None;
        let (mut pointed, mut sign) = (0.0, 0.0);
        loop {
            let now = scormcraft_platform::now_ms();
            let event = match &place {
                None => events.next().await,
                Some(_) => {
                    let left = (pointed + CURSOR_EVERY_MS as f64 - now).max(0.0);
                    match future::select(events.next(), pin!(scormcraft_platform::sleep(left as u32))).await {
                        future::Either::Left((event, _)) => event,
                        future::Either::Right(_) => {
                            if let Some(c) = place.take() {
                                pointed = scormcraft_platform::now_ms();
                                sign = pointed;
                                if tell.send(speaker.say("cursor", payload(&c))).await.is_err() {
                                    return Ended::Lost(welcomed);
                                }
                            }
                            continue;
                        }
                    }
                }
            };
            let message = match event {
                None => return Ended::Done,
                // What was done before the welcome is made up for by it.
                Some(Event::Said(_)) if !welcomed => continue,
                Some(Event::Said(Say::Point(c))) => {
                    place = Some(c);
                    continue;
                }
                Some(Event::Said(Say::Busy)) if now - sign < BUSY_EVERY_MS => continue,
                Some(Event::Said(Say::Busy)) => {
                    sign = now;
                    speaker.say("typing", payload(&json!({ "where": doc.slide.peek().clone() })))
                }
                Some(Event::Said(Say::View(slide))) => speaker.say("view", payload(&View { viewing: slide.to_string() })),
                Some(Event::Heard(Some(Ok(Message::Text(text))))) => {
                    let Ok(m) = serde_json::from_str::<Envelope>(&text) else { continue };
                    speaker.clock = speaker.clock.max(m.t.0) + 1;
                    match m.kind.as_str() {
                        "welcome" => {
                            let Some(w) = m.read::<Welcome>() else { continue };
                            people.set(w.users.into_iter().map(|p| (p.user_id.clone(), p)).collect());
                            welcomed = true;
                            speaker.say("view", payload(&View { viewing: doc.slide.peek().to_string() }))
                        }
                        "presence" => {
                            if let Some(p) = m.read::<Person>().filter(|p| p.user_id != speaker.me) {
                                let known = people.peek().get(&p.user_id).cloned();
                                // On another slide, or gone: the pointer isn't there any more.
                                if (p.joined == Some(false) || known.as_ref().is_some_and(|k| k.viewing != p.viewing)) && cursors.peek().contains_key(&p.user_id) {
                                    cursors.write().remove(&p.user_id);
                                }
                                if p.joined == Some(false) {
                                    people.write().remove(&p.user_id);
                                } else if known.as_ref() != Some(&p) {
                                    people.write().insert(p.user_id.clone(), p);
                                }
                            }
                            continue;
                        }
                        "cursor" => {
                            if let Some(c) = m.read::<Cursor>() {
                                cursors.write().insert(m.from, c);
                            }
                            continue;
                        }
                        _ => continue,
                    }
                }
                Some(Event::Heard(Some(Ok(_)))) => continue,
                Some(Event::Heard(Some(Err(WebSocketError::ConnectionClose(e))))) if e.code == close::AUTH => return Ended::Refused,
                Some(Event::Heard(Some(Err(_)) | None)) => return Ended::Lost(welcomed),
            };
            if tell.send(message).await.is_err() {
                return Ended::Lost(welcomed);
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
    let live = use_context::<Live>();
    let people: Vec<Person> = live.people.read().values().cloned().collect();
    if people.is_empty() {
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
    }
}

/// Small badges of those on one slide, for its thumbnail.
#[component]
pub(super) fn OnSlide(slide: Id) -> Element {
    let live = use_context::<Live>();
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
    let live = use_context::<Live>();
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
