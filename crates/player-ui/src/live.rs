//! A live session (see `scormcraft_session`): the learner's player goes where
//! the trainer's is, and the trainer sees who keeps up.
//!
//! The connection belongs to the page's [`crate::Player`], so it lasts when
//! the learner changes the language. What each player does with it is in
//! [`use_live`], and what shows of it in [`LiveBar`].

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use dioxus::prelude::*;
use scormcraft_core::Id;
use scormcraft_core::schema::{Question, QuestionKind};
use scormcraft_player::grade::grade_question;
use scormcraft_player::{Answer, Input};
use scormcraft_session::{close, Hold, Person, Results, Round, Say, Team, Tell, MAX_MESSAGE, MOST_ACT, MOST_IN_TEAM, MOST_NAME};
use serde::{Deserialize, Serialize};
use web_sys::wasm_bindgen::closure::Closure;
use web_sys::wasm_bindgen::JsCast;
use web_sys::{CloseEvent, MessageEvent, WebSocket};

use crate::app::Ctl;
use crate::board::{put, Placed};
use crate::chrome::activation_stays_here;
use crate::dialog::Dialog;
use crate::i18n::{mark, tr};

/// How often what has arrived is looked at.
const LOOK_MS: u32 = 50;
/// Acts to remember until they come back.
const MOST_AWAITED: usize = 100;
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
    /// The same for everyone in a session, so that a random question is the
    /// same one.
    pub seed: Option<u64>,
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
    round: Option<Round>,
}

/// The learner's answer in a round. It is graded, with its feedback, when the
/// trainer shows the results.
#[derive(Debug, Clone, PartialEq)]
struct Held {
    question: String,
    answer: Answer,
    graded: bool,
}

/// What one of a team did, for all of their players to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Act {
    /// The slide it was done on. A player that is elsewhere goes there first.
    slide: Id,
    /// Which page did it, and its how manieth it was.
    from: u32,
    n: u32,
    what: What,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum What {
    Input(Input),
    /// A tile on a question's board, put in a place or back in the list.
    Place { board: String, tile: String, place: Option<String>, single: bool },
    /// Another try at a question.
    Again { question: Id },
}

/// Whether a team does this together. The rest is each player's own: time,
/// what the pointer is over, how loud it is.
fn together(input: &Input) -> bool {
    matches!(
        input,
        Input::Next
            | Input::Prev
            | Input::GoToSlide { .. }
            | Input::Click { .. }
            | Input::DragDrop { .. }
            | Input::KeyPress { .. }
            | Input::Swipe { .. }
            | Input::Submit { .. }
            | Input::SubmitSet { .. }
            | Input::SetVariable { .. }
            | Input::Retry
            | Input::Remediate { .. }
            | Input::ReturnFromReview
            | Input::CloseLayer { .. }
            | Input::CloseLightbox
    )
}

/// The team as this player shows it.
#[derive(Debug, Clone, PartialEq)]
struct Mine {
    number: u32,
    names: Vec<String>,
}

enum Todo {
    /// The team begins on the class's slide, or this player begins again.
    Afresh { turn: u32 },
    Act(String),
}

/// How far this player has come with what the team did.
#[derive(Default)]
struct Done {
    turn: u32,
    /// Answers given to the engine in this turn, and still to be passed over
    /// because it has them.
    submitted: usize,
    skip: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct Live {
    url: Signal<String>,
    trainer: bool,
    invited: bool,
    pub(crate) seed: Option<u64>,
    phase: Signal<Phase>,
    name: Signal<String>,
    /// Makes this the same person after the connection was lost.
    key: Signal<Option<String>>,
    code: Signal<String>,
    lead: Signal<Lead>,
    class: Signal<Vec<Person>>,
    answered: Signal<usize>,
    held: Signal<Option<Held>>,
    results: Signal<Option<Results>>,
    /// Whether the class is in teams, for the trainer.
    teams: Signal<bool>,
    team: Signal<Option<Mine>>,
    pieces: Signal<Vec<Hold>>,
    holding: Signal<bool>,
    todo: Signal<Vec<Todo>>,
    done: Signal<Done>,
    /// The team's boards, by question.
    boards: Signal<BTreeMap<String, Placed>>,
    /// This page, how much it has sent, and the last change of a control,
    /// which waits a little for the next one.
    page: u32,
    sent: Signal<u32>,
    moving: Signal<Option<(String, Act)>>,
    /// Acts sent from here that haven't come back yet.
    awaited: Signal<Vec<String>>,
    /// Whether what happens now is someone else's doing.
    others: Signal<bool>,
    /// The control changed last here, and in which act.
    moved: Signal<(String, u32)>,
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
            // The server hangs up on a longer one.
            if text.len() <= MAX_MESSAGE && ws.ready_state() == WebSocket::OPEN {
                let _ = ws.send_with_str(&text);
            }
        }
    }

    fn told(mut self, what: Tell) {
        match what {
            Tell::Welcome { name, code, key, follow, locked, slide, led, round, given } => {
                if let (Some(r), Some(answer), None) = (&round, given.and_then(|g| serde_json::from_str(&g).ok()), &*self.held.peek()) {
                    let mut held = self.held;
                    held.set(Some(Held { question: r.question.clone(), answer, graded: false }));
                }
                self.name.set(name);
                self.code.set(code);
                self.key.set(Some(key).filter(|k| !k.is_empty()));
                self.locked.set(locked);
                self.lead.set(Lead { slide, follow, led, round });
                self.team.set(None);
                self.phase.set(Phase::In);
            }
            Tell::Lead { slide, follow, led, round } => self.lead.set(Lead { slide, follow, led, round }),
            Tell::Results(r) => self.results.set(Some(r)),
            Tell::Team { team: Some(Team { number, turn, names, acts, held }) } => {
                self.team.set(Some(Mine { number, names }));
                self.pieces.set(held);
                self.boards.set(BTreeMap::new());
                self.todo.set(std::iter::once(Todo::Afresh { turn }).chain(acts.into_iter().map(Todo::Act)).collect());
            }
            Tell::Team { team: None } => {
                self.team.set(None);
                self.pieces.set(Vec::new());
                self.boards.set(BTreeMap::new());
                self.todo.set(Vec::new());
            }
            Tell::Mates { names } => self.team.with_mut(|t| t.iter_mut().for_each(|t| t.names.clone_from(&names))),
            Tell::Acted { act } => self.todo.push(Todo::Act(act)),
            Tell::Held { held } => self.pieces.set(held),
            Tell::Class { people, locked, answered, round, teams } => {
                self.teams.set(teams);
                if self.lead.peek().round != round {
                    self.lead.with_mut(|l| l.round = round);
                }
                self.answered.set(answered);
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
            let mut looks = 0u32;
            while ended.is_none() {
                scormcraft_platform::sleep(LOOK_MS).await;
                looks += 1;
                if looks.is_multiple_of(4) {
                    self.send_moving();
                }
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

    /// Whether what this learner does is the team's.
    pub(crate) fn in_team(&self) -> bool {
        !self.trainer && self.team.read().is_some() && matches!((self.phase)(), Phase::In | Phase::Lost)
    }

    fn act(mut self, ctl: Ctl, what: What) -> Act {
        self.sent += 1;
        Act { slide: ctl.engine.peek().current_slide().id().clone(), from: self.page, n: *self.sent.peek(), what }
    }

    fn send_act(mut self, act: &Act, piece: Option<String>, over: Option<String>) {
        if let Ok(act) = serde_json::to_string(act) {
            if act.len() <= MOST_ACT {
                self.awaited.with_mut(|a| {
                    // The server says nothing about one it turned down.
                    if a.len() >= MOST_AWAITED {
                        a.remove(0);
                    }
                    a.push(act.clone());
                });
                self.say(&Say::Act { act, piece, over });
            }
        }
    }

    fn send_moving(mut self) {
        if self.moving.peek().is_some() {
            if let Some((over, act)) = self.moving.take() {
                self.send_act(&act, None, Some(over));
            }
        }
    }

    /// Give this to the whole team, if it is for them. It happens here, too,
    /// when it comes back.
    pub(crate) fn share(mut self, ctl: Ctl, input: &Input) -> bool {
        if !self.in_team() {
            return false;
        }
        match input {
            Input::PointerDown { block_id } => self.hold_piece(Some(block_id.to_string())),
            Input::PointerUp { .. } => self.hold_piece(None),
            _ => {}
        }
        if !together(input) {
            return false;
        }
        if let Input::Submit { id, answer } = input {
            // An unfinished answer is this learner's own mistake.
            let whole = ctl.engine.peek().slide_questions().iter().find(|q| &q.base.id == id).is_none_or(|q| grade_question(q, answer).is_ok());
            if !whole {
                return false;
            }
        }
        let act = self.act(ctl, What::Input(input.clone()));
        if let Input::SetVariable { variable_id, .. } = input {
            // A slider or a text box: it can't wait to be told where it is.
            let over = variable_id.to_string();
            if self.moving.peek().as_ref().is_some_and(|(o, _)| *o != over) {
                self.send_moving();
            }
            self.moved.set((over.clone(), act.n));
            self.moving.set(Some((over, act)));
            return false;
        }
        self.send_moving();
        let piece = match input {
            Input::Click { block_id } => Some(block_id.to_string()),
            Input::DragDrop { source_id, .. } => Some(source_id.to_string()),
            _ => None,
        };
        self.send_act(&act, piece, None);
        true
    }

    pub(crate) fn place(self, ctl: Ctl, board: &str, tile: &str, place: Option<String>, single: bool) {
        let act = self.act(ctl, What::Place { board: board.into(), tile: tile.into(), place, single });
        self.send_act(&act, Some(tile.to_owned()), None);
        self.hold_piece(None);
    }

    pub(crate) fn again(self, ctl: Ctl, question: &Id) {
        let act = self.act(ctl, What::Again { question: question.clone() });
        self.send_act(&act, None, None);
    }

    /// Whether a teammate is behind what happens now, or it is done over: the
    /// page stays open, and opens no others.
    pub(crate) fn by_others(&self) -> bool {
        *self.others.peek()
    }

    /// Say which piece this learner is moving, so that nobody else does.
    pub(crate) fn hold_piece(mut self, piece: Option<String>) {
        if self.in_team() && (piece.is_some() || *self.holding.peek()) {
            self.holding.set(piece.is_some());
            self.say(&Say::Hold { piece });
        }
    }

    /// Who else is moving a piece.
    pub(crate) fn holder(&self, piece: &str) -> Option<String> {
        let me = self.name.read();
        self.pieces.read().iter().find(|h| h.piece == piece && h.name != *me).map(|h| h.name.clone())
    }

    /// Where the team has put the tiles of a board.
    pub(crate) fn board(&self, question: &str) -> Placed {
        self.boards.read().get(question).cloned().unwrap_or_default()
    }

    /// Do what the team has done since this player last looked.
    fn catch_up(mut self, ctl: Ctl) {
        let todo = self.todo.take();
        for t in todo {
            match t {
                Todo::Afresh { turn } => {
                    self.done.with_mut(|d| {
                        let again = d.turn == turn;
                        *d = Done { turn, submitted: if again { d.submitted } else { 0 }, skip: if again { d.submitted } else { 0 } };
                    });
                    let slide = self.lead.peek().slide.clone().and_then(|s| Id::try_from(s).ok());
                    if let Some(slide_id) = slide {
                        ctl.send_now(Input::Afresh { slide_id });
                    }
                    let questions: Vec<Id> = ctl.engine.peek().slide_questions().iter().map(|q| q.base.id.clone()).collect();
                    questions.iter().for_each(|q| ctl.clear(q));
                }
                Todo::Act(text) => {
                    let mine = self.awaited.peek().iter().position(|a| *a == text);
                    if let Some(i) = mine {
                        self.awaited.with_mut(|a| a.remove(i));
                    }
                    if let Ok(act) = serde_json::from_str::<Act>(&text) {
                        self.others.set(mine.is_none());
                        self.do_act(ctl, act);
                        self.others.set(false);
                    }
                }
            }
        }
    }

    fn do_act(mut self, ctl: Ctl, act: Act) {
        let elsewhere = {
            let e = ctl.engine.peek();
            e.current_slide().id() != &act.slide && e.place().id() != &act.slide
        };
        if elsewhere {
            // Anyone can write a message by hand: it leads no further than
            // this learner may go.
            if !ctl.engine.peek().may_come_along(&act.slide) {
                return;
            }
            ctl.send_now(Input::Follow { slide_id: act.slide });
        }
        match act.what {
            What::Input(Input::SetVariable { variable_id, value }) => {
                // It was done here at once; only one from before it is late.
                let newer = act.from == self.page && self.moved.peek().0 == variable_id.as_str() && self.moved.peek().1 > act.n;
                if !newer && ctl.engine.peek().sets_here(&variable_id) && ctl.engine.peek().state().variables.get(&variable_id) != Some(&value) {
                    ctl.send_now(Input::SetVariable { variable_id, value });
                }
            }
            What::Input(input) if together(&input) => {
                if matches!(input, Input::Submit { .. } | Input::SubmitSet { .. }) {
                    if self.done.peek().skip > 0 {
                        self.done.with_mut(|d| d.skip -= 1);
                        return;
                    }
                    self.done.with_mut(|d| d.submitted += 1);
                }
                ctl.send_now(input);
            }
            What::Input(_) => {}
            What::Place { board, tile, place, single } => self.boards.with_mut(|b| put(b.entry(board).or_default(), &tile, place.as_deref(), single)),
            What::Again { question } => {
                self.boards.with_mut(|b| b.remove(question.as_str()));
                ctl.clear(&question);
                let mut open = ctl.feedback_open;
                open.set(false);
            }
        }
    }

    /// The round this learner is in.
    fn round(&self) -> Option<Round> {
        self.lead.read().round.clone().filter(|_| self.follows())
    }

    /// Whether a question can't be answered now: it has been, in this round,
    /// or the results are out.
    pub(crate) fn closed(&self, question: &Id) -> bool {
        self.round().is_some_and(|r| r.question == question.as_str() && (r.shown || self.held.read().as_ref().is_some_and(|h| h.question == r.question)))
    }

    /// Keep an answer until the results show. `false`: it is not for a round
    /// (or not a whole answer), so the player deals with it as ever.
    pub(crate) fn hold(mut self, question: &Question, answer: &Answer) -> bool {
        let id = question.base.id.as_str();
        if self.round().is_none_or(|r| r.question != id) {
            return false;
        }
        if self.closed(&question.base.id) {
            return true;
        }
        let Ok(grade) = grade_question(question, answer) else { return false };
        // One that is too long isn't kept for a page that is loaded again.
        let answer_text = serde_json::to_string(answer).ok().filter(|a| a.len() <= MOST_ACT).unwrap_or_default();
        self.say(&Say::Answer { question: id.to_owned(), picks: picks(question, answer), right: grade.correct, answer: answer_text });
        self.held.set(Some(Held { question: id.to_owned(), answer: answer.clone(), graded: false }));
        true
    }

    /// Whether the slides are the trainer's to change.
    fn follows(&self) -> bool {
        let lead = self.lead.read();
        !self.trainer && matches!((self.phase)(), Phase::In | Phase::Lost) && lead.follow && (lead.led || lead.slide.is_none())
    }
}

/// Which of a question's choices an answer picks, for the chart.
fn picks(question: &Question, answer: &Answer) -> Vec<u8> {
    match (&question.kind, answer) {
        (QuestionKind::MultipleChoice { choices, .. }, Answer::Choices(ids)) => (0u8..).zip(choices).filter(|(_, c)| ids.contains(&c.id)).map(|(n, _)| n).collect(),
        (QuestionKind::TrueFalse { .. }, Answer::TrueFalse(yes)) => vec![u8::from(!yes)],
        _ => Vec::new(),
    }
}

/// For the page's player: connect, if the page is part of a session, and let
/// the player inside find it.
pub(crate) fn use_session(start: Option<LiveStart>) {
    let role = start.as_ref().map(|s| s.role.clone()).unwrap_or_default();
    let on = start.is_some();
    let trainer = role == "trainer";
    let seed = start.as_ref().and_then(|s| s.seed);
    let live = Live {
        url: use_signal(|| start.map(|s| s.url).unwrap_or_default()),
        trainer,
        invited: role == "invited",
        seed,
        phase: use_signal(|| if trainer { Phase::Joining } else { Phase::Asking }),
        name: use_signal(String::new),
        key: use_signal(|| None),
        code: use_signal(String::new),
        lead: use_signal(Lead::default),
        class: use_signal(Vec::new),
        answered: use_signal(|| 0),
        held: use_signal(|| None),
        results: use_signal(|| None),
        teams: use_signal(|| false),
        team: use_signal(|| None),
        pieces: use_signal(Vec::new),
        holding: use_signal(|| false),
        todo: use_signal(Vec::new),
        done: use_signal(Done::default),
        boards: use_signal(BTreeMap::new),
        page: use_hook(|| (scormcraft_platform::random() * f64::from(u32::MAX)) as u32),
        sent: use_signal(|| 0),
        moving: use_signal(|| None),
        awaited: use_signal(Vec::new),
        others: use_signal(|| false),
        moved: use_signal(Default::default),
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
        let questions = e.slide_questions();
        let given = |id: &Id| e.state().answers.contains_key(id) || live.is_some_and(|l| l.closed(id));
        let left = questions.iter().any(|q| !given(&q.base.id));
        // A question that has the slide to itself is asked of the class.
        let question = match questions[..] {
            [q] if e.current_slide().id() == slide.id() => Some(q.base.id.to_string()),
            _ => None,
        };
        Some((slide.id().to_string(), !left && e.slide_complete(slide), question))
    });
    use_effect(move || {
        let (Some(live), Some((slide, done, question))) = (live, at()) else { return };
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
        live.say(&Say::At { slide, done, question: question.filter(|_| live.trainer) });
    });
    use_effect(move || {
        let Some(live) = live else { return };
        let (held, slide) = (live.follows() && !live.in_team(), live.lead.read().slide.clone());
        // The results are out, or the class moves on: now it counts.
        let mut kept = live.held;
        let waiting = kept.read().clone().filter(|h| !h.graded && live.round().is_none_or(|r| r.shown || r.question != h.question));
        if let Some(h) = waiting {
            kept.with_mut(|k| k.iter_mut().for_each(|k| k.graded = true));
            if let Ok(id) = Id::try_from(h.question) {
                ctl.send_now(Input::Submit { id, answer: h.answer });
            }
        }
        {
            let mut e = engine.write();
            e.set_leads(live.trainer);
            e.set_led(held);
            e.set_in_team(live.in_team());
        }
        let new = live.trainer && slide != *landed.peek();
        if new {
            landed.set(slide.clone());
        }
        if let Some(slide_id) = slide.filter(|_| held || new).and_then(|s| Id::try_from(s).ok()) {
            ctl.send(Input::Follow { slide_id });
        }
        if !live.todo.read().is_empty() {
            live.catch_up(ctl);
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
        _ if live.trainer => rsx! { TrainerBar { live } ResultsView { live } },
        _ => rsx! { LearnerBar { live } ResultsView { live } },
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
            }
            p { {tr("Your trainer sees your name, and can show it to the others.")} }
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
    let held = live.follows();
    let given = live.round().is_some_and(|r| !r.shown && live.held.read().as_ref().is_some_and(|h| h.question == r.question));
    let team = live.team.read().clone().filter(|_| live.in_team());
    // Someone else's pieces can be seen, but not moved.
    let theirs: Vec<Hold> = live.pieces.read().iter().filter(|h| team.is_some() && live.holder(&h.piece).is_some()).cloned().collect();
    let kept: String = theirs
        .iter()
        .filter(|h| h.piece.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .map(|h| format!(".scormcraft-stage [data-id=\"{}\"]{{outline:3px dashed var(--scormcraft-accent);outline-offset:3px;pointer-events:none}}", h.piece))
        .collect();
    let text = match phase {
        Phase::Over(why) => tr(why),
        Phase::In if held && lead.slide.is_none() => tr("Waiting for your trainer."),
        Phase::In if given => tr("Your answer is in. Your trainer will show the results."),
        Phase::In if held => tr("Your trainer changes the slides."),
        Phase::In => tr("You can look around on your own for now."),
        _ => tr("Reconnecting…"),
    };
    let apart = (phase == Phase::In && !held && lead.slide.as_deref() != Some(ctl.engine.read().place().id().as_str())).then_some(lead.slide).flatten();
    rsx! {
        div { class: "scormcraft-live", role: "region", "aria-label": tr("Live session"), onkeydown: activation_stays_here,
            if let (Some(t), Phase::In) = (&team, phase) {
                style { "{kept}" }
                span { role: "status", {trf!("Team {number}: {names}. You all work on the same slide.", number = t.number, names = t.names.join(", "))} }
                for h in theirs.iter() {
                    span { key: "{h.piece}", class: "scormcraft-live-holder", {trf!("{name} is moving something.", name = h.name)} }
                }
            } else {
                span { role: "status", "{text}" }
            }
            if let Some(slide) = apart.filter(|_| team.is_none()) {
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
    let mut teaming = use_signal(|| false);
    let mut size = use_signal(|| 3u8);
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
    let round = live.lead.read().round.clone();
    let named = live.results.read().as_ref().is_some_and(|r| r.names);
    let address = web_sys::window().and_then(|w| w.location().host().ok()).unwrap_or_default() + "/join";
    rsx! {
        div { class: "scormcraft-live trainer", role: "region", "aria-label": tr("Live session"), onkeydown: activation_stays_here,
            if phase == Phase::In {
                span { {trf!("Learners join at {address} with the code", address = address)} " " strong { class: "scormcraft-live-code", "{live.code}" } }
                if round.as_ref().is_some_and(|r| !r.shown) {
                    span { role: "status", {trf!("{answered} of {here} have answered", answered = (live.answered)(), here = here)} }
                } else {
                    span { role: "status", {trf!("{here} here, {done} done with this slide", here = here, done = done)} }
                }
            } else {
                span { role: "status", {tr("Reconnecting…")} }
            }
            span { class: "scormcraft-live-actions",
                match round {
                    Some(r) if !r.shown => rsx! {
                        button { r#type: "button", class: "scormcraft-live-button main", onclick: move |_| live.say(&Say::Show { names: named }), {tr("Show results")} }
                    },
                    Some(_) => rsx! {
                        button { r#type: "button", class: "scormcraft-live-button", onclick: move |_| live.say(&Say::Show { names: !named }),
                            if named { {tr("Hide the leaderboard")} } else { {tr("Show the leaderboard")} }
                        }
                    },
                    None => rsx! {},
                }
                if (live.teams)() {
                    button { r#type: "button", class: "scormcraft-live-button", onclick: move |_| live.say(&Say::Teams { size: 0 }), {tr("End the teams")} }
                } else if teaming() {
                    label { class: "scormcraft-live-size",
                        {tr("People in a team")}
                        input {
                            r#type: "number",
                            min: "2",
                            max: "{MOST_IN_TEAM}",
                            value: "{size}",
                            oninput: move |e| if let Ok(n) = e.value().parse::<u8>() { size.set(n) },
                        }
                    }
                    button {
                        r#type: "button",
                        class: "scormcraft-live-button main",
                        onclick: move |_| {
                            live.say(&Say::Teams { size: (*size.peek()).clamp(2, MOST_IN_TEAM) });
                            teaming.set(false);
                        },
                        {tr("Start")}
                    }
                    button { r#type: "button", class: "scormcraft-live-button", onclick: move |_| teaming.set(false), {tr("Cancel")} }
                } else if follow {
                    button { r#type: "button", class: "scormcraft-live-button", onclick: move |_| teaming.set(true), {tr("Make teams")} }
                }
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
                            if let Some(n) = p.team {
                                span { class: "scormcraft-live-where", {trf!("Team {number}", number = n)} }
                            }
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

/// How a round went: how many picked what, and the leaderboard.
#[component]
fn ResultsView(live: Live) -> Element {
    let ctl = use_context::<Ctl>();
    let on = live.lead.read().round.clone().filter(|r| r.shown && (live.trainer || live.follows()));
    let Some(r) = live.results.read().clone().filter(|r| on.is_some_and(|on| on.question == r.question)) else { return rsx! {} };
    let question = ctl.engine.read().slide_questions().into_iter().find(|q| q.base.id.as_str() == r.question).cloned();
    let rows: Vec<(String, bool)> = match question.map(|q| q.kind) {
        Some(QuestionKind::MultipleChoice { choices, .. }) => choices.iter().map(|c| (ctl.text(&c.text), c.correct)).collect(),
        Some(QuestionKind::TrueFalse { correct_answer }) => vec![(tr("True").into(), correct_answer), (tr("False").into(), !correct_answer)],
        _ => Vec::new(),
    };
    rsx! {
        section { class: "scormcraft-live-results", "aria-label": tr("Results"), onkeydown: activation_stays_here,
            div {
                h2 { {trf!("{right} of {answered} right", right = r.right, answered = r.answered)} }
                if let Some(name) = &r.first {
                    p { {trf!("First with the right answer: {name}", name = name)} }
                }
                ul { class: "scormcraft-live-chart",
                    for (n, (text, right)) in rows.into_iter().enumerate() {
                        li { key: "{n}", class: if right { "right" },
                            span { class: "scormcraft-live-choice",
                                "{text}"
                                if right {
                                    " "
                                    crate::icons::Icon { path: crate::icons::CHECK, size: 16, stroke: 3.0 }
                                    span { class: "scormcraft-sr", {tr("Correct")} }
                                }
                            }
                            span { class: "scormcraft-live-track", "aria-hidden": "true",
                                span { style: "width:{share(r.counts.get(n).copied().unwrap_or(0), r.answered)}%" }
                            }
                            span { class: "scormcraft-live-count", "{r.counts.get(n).copied().unwrap_or(0)}" }
                        }
                    }
                }
            }
            if r.names {
                div {
                    h2 { {tr("Leaderboard")} }
                    if r.board.is_empty() {
                        p { {tr("Nobody has a right answer yet.")} }
                    }
                    ol {
                        for (n, p) in r.board.iter().enumerate() {
                            li { key: "{n}", span { "{p.name}" } strong { "{p.right}" } }
                        }
                    }
                }
            }
        }
    }
}

fn share(count: usize, of: usize) -> usize {
    (count * 100).checked_div(of).unwrap_or(0)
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
    fn a_teammate_cannot_do_what_no_learner_can() {
        let id = Id::new();
        for own in [Input::Tick { ms: 1e9 }, Input::Follow { slide_id: id.clone() }, Input::Start, Input::Afresh { slide_id: id.clone() }, Input::MediaEnded { block_id: id.clone() }, Input::Script { slide_id: id.clone(), calls: vec![] }] {
            assert!(!together(&own), "{own:?}");
        }
        let act = Act { slide: id.clone(), from: 1, n: 2, what: What::Input(Input::Click { block_id: id }) };
        assert_eq!(serde_json::from_str::<Act>(&serde_json::to_string(&act).unwrap()).unwrap(), act);
    }

    #[test]
    fn picks_are_places_in_the_course() {
        let (a, b, c) = (Id::new(), Id::new(), Id::new());
        let choice = |id: &Id| serde_json::json!({ "id": id, "text": { "en": "x" }, "correct": id == &b });
        let q: Question = serde_json::from_value(serde_json::json!({ "id": Id::new(), "type": "multiple-choice", "prompt": { "en": "?" }, "points": 1.0, "choices": [choice(&a), choice(&b), choice(&c)] })).unwrap();
        assert_eq!(picks(&q, &Answer::Choices(vec![c, a])), [0, 2]);
        assert_eq!(picks(&q, &Answer::Text("b".into())), [0u8; 0]);
        assert_eq!((share(1, 3), share(0, 0)), (33, 0));
    }

    #[test]
    fn a_lost_connection_is_not_the_end_of_the_session() {
        assert_eq!(closed(1006, Phase::In), Phase::Lost);
        assert_eq!(closed(close::FULL, Phase::In), Phase::Lost, "read too slowly");
        assert!(matches!(closed(close::FULL, Phase::Joining), Phase::Over(_)));
        assert_eq!(closed(close::OVER, Phase::In), Phase::Over(OVER));
    }
}
