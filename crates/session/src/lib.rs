//! A live session: a trainer takes a class through a course, each learner in
//! a player of their own that follows the trainer's.
//!
//! [`Session`] holds the rules and does no input or output: it is given what
//! arrived and the time, and says what to send to whom. [`Say`] and [`Tell`]
//! are the messages, which the player shares. Each is one JSON object.
//!
//! Learners are never told who else is there: only the trainer sees names,
//! unless they show the leaderboard.
//!
//! A question the trainer takes the class to is a round: everyone answers
//! once, and sees how it went when the trainer shows the results. Each player
//! grades its own learner's answer (it has the course, answers and all), so
//! the leaderboard is as honest as the learners' browsers are.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The most people in one session, those who have left included while there
/// is room for them.
pub const MAX_PEOPLE: usize = 200;
/// The most windows one person may have it open in, the trainer too.
pub const MAX_WINDOWS: usize = 4;
/// The most bytes one message to the server may have.
pub const MAX_MESSAGE: usize = 4 * 1024;
/// How long a session goes on without its trainer.
pub const ALONE_MS: u64 = 30 * 60_000;
/// How long it goes on at all.
pub const LONGEST_MS: u64 = 12 * 60 * 60_000;
/// How often the trainer is told who is there, at most.
const NEWS_MS: u64 = 500;
/// How long a connection may take to say who it is.
const JOIN_MS: u64 = 15_000;
/// Characters of a name the trainer sees.
pub const MOST_NAME: usize = 60;
/// Characters of an id or a key.
const MOST_ID: usize = 100;
/// Questions of one session that are kept count of.
const MOST_ROUNDS: usize = 200;
/// Choices of a question.
const MOST_PICKS: usize = 50;
/// People on the leaderboard.
const MOST_PLACES: usize = 10;
/// Messages a connection may send at once, and then per second.
const BURST: f64 = 60.0;
const PER_SECOND: f64 = 10.0;

/// Why a connection was closed (WebSocket close codes).
pub mod close {
    pub const VIOLATION: u16 = 4001;
    /// The trainer took this person out.
    pub const REMOVED: u16 = 4003;
    pub const FULL: u16 = 4004;
    pub const FLOODING: u16 = 4008;
    /// The session is over.
    pub const OVER: u16 = 4010;
    /// Nobody new may come in.
    pub const LOCKED: u16 = 4011;
}

/// What a player says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Say {
    /// The first thing a learner says.
    Join {
        #[serde(default)]
        name: String,
        /// From [`Tell::Welcome`], when they were here before.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
    },
    /// The slide on their screen, and whether they are done with it.
    At {
        slide: String,
        done: bool,
        /// From the trainer: the question asked there, if there is just one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        question: Option<String>,
    },
    /// The learner's answer to the round's question. The first one counts.
    Answer {
        question: String,
        /// Which choices, by their place in the course; none for a question
        /// without choices.
        picks: Vec<u8>,
        right: bool,
        /// The whole answer, given back in [`Tell::Welcome`] if they load the
        /// page again before the results show.
        answer: String,
    },
    /// The trainer: show how the round went, with the leaderboard or without.
    Show { names: bool },
    /// The trainer: whether everyone follows, or looks around on their own.
    Lead { follow: bool },
    /// The trainer: whether others may still join.
    Lock { on: bool },
    /// The trainer: take someone out.
    Remove { person: u32 },
    /// The trainer: that was it.
    End,
}

/// What a player is told.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Tell {
    Welcome {
        /// As the trainer sees them; empty for the trainer.
        name: String,
        /// The session's code, for the trainer to show.
        code: String,
        /// What to join with to be the same person again.
        key: String,
        follow: bool,
        locked: bool,
        /// Where the trainer is, once they have opened the course.
        slide: Option<String>,
        /// Whether a trainer is there.
        led: bool,
        round: Option<Round>,
        /// What they have answered in this round.
        given: Option<String>,
    },
    /// The trainer went to a slide, or let go, or took over again.
    Lead { slide: Option<String>, follow: bool, led: bool, round: Option<Round> },
    /// How a round went, once the trainer shows it.
    Results(Results),
    /// To the trainer: everyone, in the order they came.
    Class {
        people: Vec<Person>,
        locked: bool,
        /// How many have answered in this round.
        answered: usize,
        /// Whoever changed the slide isn't told [`Tell::Lead`]: coming late,
        /// it would take them back.
        round: Option<Round>,
    },
}

/// The question everyone is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Round {
    pub question: String,
    /// Whether it is over: the results show, and nobody can answer any more.
    pub shown: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Results {
    pub question: String,
    /// How many picked each choice, up to the last one anybody picked.
    pub counts: Vec<usize>,
    pub answered: usize,
    pub right: usize,
    /// Who was first with the right answer, and the leaderboard: only when
    /// the trainer shows names.
    pub names: bool,
    pub first: Option<String>,
    pub board: Vec<Place>,
}

/// A place on the leaderboard: most right answers first, then the quickest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    pub right: usize,
}

/// A learner, as the trainer sees them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: u32,
    pub name: String,
    pub here: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slide: Option<String>,
    /// Whether they are done with that slide.
    pub done: bool,
}

/// Who opens a connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    Trainer,
    /// Someone who gives their name.
    Guest,
    /// Someone the server knows: a key that is always the same for them, and
    /// their name, if it knows that.
    Known { key: String, name: Option<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum To {
    Socket(u64),
    Trainers,
    /// Every learner who has joined.
    Learners,
}

pub type Out = (To, Tell);

/// A connection to close, with the code and the reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closing(pub u16, pub &'static str);

struct Socket {
    role: Role,
    /// Set once a learner has joined.
    person: Option<u32>,
    since: u64,
    allowance: f64,
    counted: u64,
}

struct Learner {
    person: Person,
    key: String,
    /// Whether the server knows them, by a key that nobody else can give.
    known: bool,
}

struct Given {
    picks: Vec<u8>,
    right: bool,
    ms: u64,
}

struct Asked {
    began: u64,
    shown: bool,
    /// By person.
    given: BTreeMap<u32, Given>,
}

pub struct Session {
    code: String,
    began: u64,
    /// When the last trainer left; none is there.
    alone: Option<u64>,
    follow: bool,
    locked: bool,
    slide: Option<String>,
    /// The question on the trainer's slide.
    question: Option<String>,
    rounds: BTreeMap<String, Asked>,
    /// Whole answers of the round that is on, by person.
    whole: BTreeMap<u32, String>,
    names: bool,
    sockets: BTreeMap<u64, Socket>,
    people: BTreeMap<u32, Learner>,
    next: u32,
    /// Something the trainer hasn't been told, and when they last were.
    news: bool,
    told: u64,
    over: bool,
}

/// `name` as others see it, and not one that is taken.
fn plain(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let whole = scormcraft_core::text::clean_name(name);
    let mut short: String = if whole.is_empty() { "?".into() } else { whole.chars().take(MOST_NAME).collect() };
    if !whole.is_empty() && short.len() < whole.len() {
        short.push('…');
    }
    if !taken(&short) {
        return short;
    }
    (2..).map(|n| format!("{short} ({n})")).find(|n| !taken(n)).unwrap_or(short)
}

impl Session {
    pub fn new(code: &str, now: u64) -> Self {
        Session {
            code: code.into(),
            began: now,
            alone: Some(now),
            follow: true,
            locked: false,
            slide: None,
            question: None,
            rounds: BTreeMap::new(),
            whole: BTreeMap::new(),
            names: false,
            sockets: BTreeMap::new(),
            people: BTreeMap::new(),
            next: 1,
            news: false,
            told: 0,
            over: false,
        }
    }

    /// When it was started.
    pub fn began(&self) -> u64 {
        self.began
    }

    /// Whether it has ended, or been left alone for too long.
    pub fn is_over(&self, now: u64) -> bool {
        self.over || now.saturating_sub(self.began) >= LONGEST_MS || self.alone.is_some_and(|at| now.saturating_sub(at) >= ALONE_MS)
    }

    /// The connections a message goes to.
    pub fn reach(&self, to: To) -> Vec<u64> {
        match to {
            To::Socket(s) => vec![s],
            To::Trainers => self.sockets.iter().filter(|(_, s)| s.role == Role::Trainer).map(|(id, _)| *id).collect(),
            To::Learners => self.sockets.iter().filter(|(_, s)| s.person.is_some()).map(|(id, _)| *id).collect(),
        }
    }

    fn led(&self) -> bool {
        self.alone.is_none()
    }

    /// A connection opened. A trainer is welcomed at once, a learner when
    /// they have joined.
    pub fn open(&mut self, socket: u64, role: Role, now: u64) -> Result<Vec<Out>, Closing> {
        if self.is_over(now) {
            return Err(Closing(close::OVER, "the session is over"));
        }
        // Room for everyone, a second window for some, and the trainer.
        if self.sockets.len() >= MAX_PEOPLE * 2 && role != Role::Trainer {
            return Err(Closing(close::FULL, "the session is full"));
        }
        let trainer = role == Role::Trainer;
        if trainer && self.reach(To::Trainers).len() >= MAX_WINDOWS {
            return Err(Closing(close::FULL, "open in too many windows"));
        }
        self.sockets.insert(socket, Socket { role, person: None, since: now, allowance: BURST, counted: now });
        if !trainer {
            return Ok(Vec::new());
        }
        let back = self.alone.take().is_some();
        let mut out = vec![(To::Socket(socket), self.welcome(None, String::new(), String::new())), (To::Socket(socket), self.class())];
        out.extend(self.results().map(|r| (To::Socket(socket), r)));
        if back {
            out.push((To::Learners, self.lead()));
        }
        Ok(out)
    }

    fn welcome(&self, person: Option<u32>, name: String, key: String) -> Tell {
        Tell::Welcome { name, code: self.code.clone(), key, follow: self.follow, locked: self.locked, slide: self.slide.clone(), led: self.led(), round: self.round(), given: person.and_then(|p| self.whole.get(&p).cloned()) }
    }

    fn lead(&self) -> Tell {
        Tell::Lead { slide: self.slide.clone(), follow: self.follow, led: self.led(), round: self.round() }
    }

    /// The round that is on, while the class follows.
    fn round(&self) -> Option<Round> {
        let question = self.question.as_ref().filter(|_| self.follow)?;
        Some(Round { question: question.clone(), shown: self.rounds.get(question)?.shown })
    }

    /// Whoever hasn't answered by now is too late.
    fn close_round(&mut self) {
        self.whole.clear();
        if let Some(asked) = self.question.as_ref().and_then(|q| self.rounds.get_mut(q)) {
            asked.shown = true;
        }
    }

    /// Ask the question on the trainer's slide, if it hasn't been.
    fn open_round(&mut self, now: u64) {
        if let Some(q) = self.question.as_ref().filter(|q| self.follow && (self.rounds.contains_key(*q) || self.rounds.len() < MOST_ROUNDS)) {
            self.rounds.entry(q.clone()).or_insert(Asked { began: now, shown: false, given: BTreeMap::new() });
        }
        self.news = true;
    }

    /// How the round went, if that is to be seen.
    fn results(&self) -> Option<Tell> {
        let round = self.round().filter(|r| r.shown)?;
        let given = &self.rounds.get(&round.question)?.given;
        let mut counts = Vec::new();
        for pick in given.values().flat_map(|g| &g.picks).map(|p| usize::from(*p)) {
            if counts.len() <= pick {
                counts.resize(pick + 1, 0);
            }
            counts[pick] += 1;
        }
        let name = |id: &u32| self.people.get(id).map(|l| l.person.name.clone());
        let (mut first, mut board) = (None, Vec::new());
        if self.names {
            first = given.iter().filter(|(id, g)| g.right && self.people.contains_key(id)).min_by_key(|(_, g)| g.ms).and_then(|(id, _)| name(id));
            let mut places: BTreeMap<u32, (usize, u64)> = BTreeMap::new();
            for (id, g) in self.rounds.values().filter(|r| r.shown).flat_map(|r| &r.given).filter(|(_, g)| g.right) {
                let place = places.entry(*id).or_default();
                *place = (place.0 + 1, place.1 + g.ms);
            }
            let mut places: Vec<_> = places.into_iter().filter_map(|(id, (right, ms))| Some((name(&id)?, right, ms))).collect();
            places.sort_by_key(|(_, right, ms)| (std::cmp::Reverse(*right), *ms));
            board = places.into_iter().take(MOST_PLACES).map(|(name, right, _)| Place { name, right }).collect();
        }
        let right = given.values().filter(|g| g.right).count();
        Some(Tell::Results(Results { question: round.question, counts, answered: given.len(), right, names: self.names, first, board }))
    }

    /// The same for everyone who is there.
    fn everyone(&self, tell: Tell) -> Vec<Out> {
        vec![(To::Learners, tell.clone()), (To::Trainers, tell)]
    }

    fn class(&self) -> Tell {
        Tell::Class { people: self.people.values().map(|l| l.person.clone()).collect(), locked: self.locked, answered: self.round().and_then(|r| self.rounds.get(&r.question)).map_or(0, |a| a.given.len()), round: self.round() }
    }

    /// A message arrived.
    pub fn hear(&mut self, socket: u64, say: Say, now: u64) -> Result<Vec<Out>, Closing> {
        if self.is_over(now) {
            return Err(Closing(close::OVER, "the session is over"));
        }
        let Some(from) = self.sockets.get_mut(&socket) else { return Ok(Vec::new()) };
        let earned = now.saturating_sub(from.counted) as f64 / 1000.0 * PER_SECOND;
        from.counted = now;
        from.allowance = (from.allowance + earned).min(BURST) - 1.0;
        if from.allowance < 0.0 {
            return Err(Closing(close::FLOODING, "too many messages"));
        }
        let (role, person) = (from.role.clone(), from.person);
        let trainer = role == Role::Trainer;
        Ok(match (say, person) {
            (Say::Join { name, key }, None) if !trainer => self.join(socket, role, &name, key)?,
            (Say::At { slide, done, question }, _) if trainer && (1..=MOST_ID).contains(&slide.len()) => {
                let _ = done;
                let question = question.filter(|q| (1..=MOST_ID).contains(&q.len()));
                if self.slide.as_ref() == Some(&slide) && self.question == question {
                    return Ok(Vec::new());
                }
                self.close_round();
                (self.slide, self.question) = (Some(slide), question);
                self.open_round(now);
                // The trainer's other windows come along, too.
                let others = self.reach(To::Trainers).into_iter().filter(|s| *s != socket).map(To::Socket);
                let mut out: Vec<Out> = std::iter::once(To::Learners).chain(others).map(|to| (to, self.lead())).collect();
                // One they have been on before.
                out.extend(self.results().into_iter().flat_map(|r| self.everyone(r)));
                out
            }
            (Say::At { slide, done, .. }, Some(id)) if (1..=MOST_ID).contains(&slide.len()) => {
                if let Some(l) = self.people.get_mut(&id) {
                    self.news |= l.person.slide.as_ref() != Some(&slide) || l.person.done != done;
                    (l.person.slide, l.person.done) = (Some(slide), done);
                }
                Vec::new()
            }
            (Say::Answer { question, picks, right, answer }, Some(id)) => {
                if picks.len() > MOST_PICKS || picks.iter().any(|p| usize::from(*p) >= MOST_PICKS) {
                    return Err(Closing(close::VIOLATION, "malformed message"));
                }
                // One that crossed with the results, or a second one, is no
                // reason to complain.
                if self.people.contains_key(&id) && self.round().is_some_and(|r| r.question == question && !r.shown) {
                    let asked = self.rounds.get_mut(&question).expect("it is on");
                    let ms = now.saturating_sub(asked.began);
                    if let std::collections::btree_map::Entry::Vacant(first) = asked.given.entry(id) {
                        let mut picks = picks;
                        picks.sort_unstable();
                        picks.dedup();
                        first.insert(Given { picks, right, ms });
                        self.whole.insert(id, answer);
                        self.news = true;
                    }
                }
                Vec::new()
            }
            (Say::Show { names }, _) if trainer => {
                self.names = names;
                let was = self.round();
                self.close_round();
                let mut out = if self.round() == was { Vec::new() } else { self.everyone(self.lead()) };
                out.extend(self.results().into_iter().flat_map(|r| self.everyone(r)));
                out
            }
            (Say::Lead { follow }, _) if trainer => {
                if self.follow != follow {
                    // Left to themselves, they answer as the course has it.
                    self.close_round();
                    self.follow = follow;
                    self.open_round(now);
                }
                let mut out = self.everyone(self.lead());
                out.extend(self.results().into_iter().flat_map(|r| self.everyone(r)));
                out
            }
            (Say::Lock { on }, _) if trainer => {
                self.locked = on;
                vec![(To::Trainers, self.class())]
            }
            (Say::Remove { person }, _) if trainer => {
                self.people.remove(&person);
                self.whole.remove(&person);
                vec![(To::Trainers, self.class())]
            }
            (Say::End, _) if trainer => {
                self.over = true;
                Vec::new()
            }
            _ => return Err(Closing(close::VIOLATION, "not yours to say")),
        })
    }

    fn join(&mut self, socket: u64, role: Role, name: &str, key: Option<String>) -> Result<Vec<Out>, Closing> {
        let (known, key, name) = match role {
            Role::Known { key, name: theirs } => (true, Some(key), theirs.unwrap_or_else(|| name.to_owned())),
            _ => (false, key, name.to_owned()),
        };
        let before = key.as_ref().and_then(|k| self.people.iter().find(|(_, l)| l.known == known && l.key == *k).map(|(id, _)| *id));
        let id = match before {
            Some(id) => id,
            None => {
                if self.locked {
                    return Err(Closing(close::LOCKED, "nobody new can join now"));
                }
                if self.people.len() >= MAX_PEOPLE {
                    // Whoever left first makes room.
                    let gone = self.people.iter().find(|(_, l)| !l.person.here).map(|(id, _)| *id);
                    self.people.remove(&gone.ok_or(Closing(close::FULL, "the session is full"))?);
                }
                let name = plain(&name, |n| self.people.values().any(|l| l.person.name.to_lowercase() == n.to_lowercase()));
                let id = self.next;
                self.next += 1;
                let key = if known { key.unwrap_or_default() } else { scormcraft_core::Id::new().to_string() };
                self.people.insert(id, Learner { person: Person { id, name, here: true, slide: None, done: false }, key, known });
                id
            }
        };
        if self.sockets.values().filter(|s| s.person == Some(id)).count() >= MAX_WINDOWS {
            return Err(Closing(close::FULL, "open in too many windows"));
        }
        if let Some(s) = self.sockets.get_mut(&socket) {
            s.person = Some(id);
        }
        let l = self.people.get_mut(&id).expect("found or just added");
        l.person.here = true;
        let (name, key) = (l.person.name.clone(), if known { String::new() } else { l.key.clone() });
        self.news = true;
        let mut out = vec![(To::Socket(socket), self.welcome(Some(id), name, key))];
        out.extend(self.results().map(|r| (To::Socket(socket), r)));
        Ok(out)
    }

    /// A connection closed.
    pub fn close(&mut self, socket: u64, now: u64) -> Vec<Out> {
        let Some(gone) = self.sockets.remove(&socket) else { return Vec::new() };
        if gone.role == Role::Trainer {
            if self.reach(To::Trainers).is_empty() {
                self.alone = Some(now);
                return vec![(To::Learners, self.lead())];
            }
        } else if let Some(id) = gone.person {
            if !self.sockets.values().any(|s| s.person == Some(id)) {
                if let Some(l) = self.people.get_mut(&id) {
                    l.person.here = false;
                    self.news = true;
                }
            }
        }
        Vec::new()
    }

    /// Whether this connection is to be closed now, asked now and then.
    pub fn stays(&self, socket: u64, now: u64) -> Result<(), Closing> {
        if self.is_over(now) {
            return Err(Closing(close::OVER, "the session is over"));
        }
        match self.sockets.get(&socket) {
            Some(Socket { person: Some(id), .. }) if !self.people.contains_key(id) => Err(Closing(close::REMOVED, "taken out by the trainer")),
            Some(s) if s.role != Role::Trainer && s.person.is_none() && now.saturating_sub(s.since) > JOIN_MS => Err(Closing(close::VIOLATION, "didn't join")),
            _ => Ok(()),
        }
    }

    /// What the trainer should hear by now.
    pub fn tick(&mut self, now: u64) -> Vec<Out> {
        if !self.news || now.saturating_sub(self.told) < NEWS_MS || !self.led() {
            return Vec::new();
        }
        self.news = false;
        self.told = now;
        vec![(To::Trainers, self.class())]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn join(s: &mut Session, socket: u64, name: &str, key: Option<&str>) -> Result<(String, String), Closing> {
        s.open(socket, Role::Guest, 0)?;
        match s.hear(socket, Say::Join { name: name.into(), key: key.map(Into::into) }, 0)?.remove(0) {
            (To::Socket(to), Tell::Welcome { name, key, .. }) if to == socket => Ok((name, key)),
            other => panic!("{other:?}"),
        }
    }

    fn class(s: &Session) -> Vec<Person> {
        let Tell::Class { people, .. } = s.class() else { unreachable!() };
        people
    }

    fn answer(q: &str, picks: &[u8], right: bool) -> Say {
        Say::Answer { question: q.into(), picks: picks.into(), right, answer: format!("{picks:?}") }
    }

    fn ask(s: &mut Session, slide: &str, q: &str, now: u64) -> Vec<Out> {
        s.hear(1, Say::At { slide: slide.into(), done: false, question: Some(q.into()) }, now).unwrap()
    }

    fn results(out: Vec<Out>) -> Vec<(To, Results)> {
        out.into_iter().filter_map(|(to, t)| if let Tell::Results(r) = t { Some((to, r)) } else { None }).collect()
    }

    #[test]
    fn a_question_is_answered_once_and_shown_to_all() {
        let mut s = Session::new("ABC234", 0);
        s.open(1, Role::Trainer, 0).unwrap();
        for (socket, name) in [(2, "Bo"), (3, "Cy"), (4, "Di")] {
            join(&mut s, socket, name, None).unwrap();
        }
        let out = ask(&mut s, "s1", "q1", 1000);
        assert!(matches!(&out[0], (To::Learners, Tell::Lead { round: Some(Round { shown: false, .. }), .. })) && results(out).is_empty());
        s.hear(2, answer("q1", &[1], false), 2000).unwrap();
        s.hear(2, answer("q1", &[0], true), 2100).unwrap();
        s.hear(3, answer("q1", &[0], true), 4000).unwrap();
        s.hear(4, answer("q1", &[0, 0], true), 3000).unwrap();
        s.hear(4, answer("q2", &[0], true), 3000).unwrap();
        assert!(s.hear(2, answer("q1", &[50], true), 3000).is_err() && s.hear(2, Say::Show { names: true }, 3000).is_err());
        assert!(matches!(&s.tick(9000)[..], [(To::Trainers, Tell::Class { answered: 3, round: Some(Round { shown: false, .. }), .. })]));

        // Nobody's name, until the trainer shows them.
        let shown = results(s.hear(1, Say::Show { names: false }, 5000).unwrap());
        assert_eq!(shown.iter().map(|(to, _)| *to).collect::<Vec<_>>(), [To::Learners, To::Trainers]);
        assert_eq!(shown[0].1, Results { question: "q1".into(), counts: vec![2, 1], answered: 3, right: 2, ..Results::default() });
        s.hear(2, answer("q1", &[0], true), 5001).unwrap();
        let named = results(s.hear(1, Say::Show { names: true }, 5100).unwrap()).remove(0).1;
        assert_eq!((named.answered, named.first.as_deref()), (3, Some("Di")));
        assert_eq!(named.board.iter().map(|p| (p.name.as_str(), p.right)).collect::<Vec<_>>(), [("Di", 1), ("Cy", 1)]);

        // More right answers count for more than quick ones, and someone taken out is gone.
        ask(&mut s, "s2", "q2", 6000);
        s.hear(3, answer("q2", &[], true), 9000).unwrap();
        let named = results(s.hear(1, Say::Show { names: true }, 9100).unwrap()).remove(0).1;
        assert_eq!(named.board[0], Place { name: "Cy".into(), right: 2 });
        s.hear(1, Say::Remove { person: 2 }, 9200).unwrap();
        let named = results(s.hear(1, Say::Show { names: true }, 9300).unwrap()).remove(0).1;
        assert_eq!((named.first, named.board.len()), (None, 1));
        // Back at the first one, its results are still there, and it is closed.
        let again = results(ask(&mut s, "s1", "q1", 9400));
        assert_eq!(again[0].1.answered, 3);
    }

    #[test]
    fn a_page_loaded_again_still_has_its_answer() {
        let mut s = Session::new("ABC234", 0);
        s.open(1, Role::Trainer, 0).unwrap();
        let (_, key) = join(&mut s, 2, "Bo", None).unwrap();
        ask(&mut s, "s1", "q1", 0);
        s.hear(2, answer("q1", &[1], false), 10).unwrap();
        s.close(2, 20);
        let given = |s: &mut Session, socket| {
            s.open(socket, Role::Guest, 30).unwrap();
            match s.hear(socket, Say::Join { name: "Bo".into(), key: Some(key.clone()) }, 30).unwrap().remove(0) {
                (_, Tell::Welcome { given, .. }) => given,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(given(&mut s, 3).as_deref(), Some("[1]"));
        // Let go of, everyone answers by the course's own rules.
        s.hear(1, Say::Lead { follow: false }, 40).unwrap();
        assert!(s.round().is_none() && given(&mut s, 4).is_none());
    }

    #[test]
    fn a_trainers_windows_stay_together() {
        let mut s = Session::new("ABC234", 0);
        s.open(1, Role::Trainer, 0).unwrap();
        s.hear(1, at("s3", false), 0).unwrap();
        let out = s.open(2, Role::Trainer, 0).unwrap();
        assert!(matches!(&out[0], (To::Socket(2), Tell::Welcome { slide: Some(at), .. }) if at == "s3"), "a page loaded again goes on there");
        let to: Vec<To> = s.hear(2, at("s4", false), 0).unwrap().into_iter().map(|(to, _)| to).collect();
        assert_eq!(to, [To::Learners, To::Socket(1)]);
    }

    fn at(slide: &str, done: bool) -> Say {
        Say::At { slide: slide.into(), done, question: None }
    }

    #[test]
    fn learners_follow_and_the_trainer_sees_who_keeps_up() {
        let mut s = Session::new("ABC234", 0);
        join(&mut s, 1, "Ana", None).unwrap();
        assert!(!s.led(), "the trainer isn't there yet");
        assert!(s.open(2, Role::Trainer, 0).unwrap().contains(&(To::Learners, Tell::Lead { slide: None, follow: true, led: true, round: None })));
        let out = s.hear(2, at("s1", false), 0).unwrap();
        assert_eq!(out, [(To::Learners, Tell::Lead { slide: Some("s1".into()), follow: true, led: true, round: None })]);
        assert!(s.hear(2, at("s1", true), 0).unwrap().is_empty(), "no news");
        assert_eq!(s.reach(To::Learners), [1]);

        s.hear(1, at("s1", true), 0).unwrap();
        let told = s.tick(1_000);
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].0, To::Trainers);
        assert_eq!((class(&s)[0].slide.as_deref(), class(&s)[0].done), (Some("s1"), true));
        s.hear(1, at("s2", false), 1_100).unwrap();
        assert!(s.tick(1_200).is_empty(), "not so soon again");
        assert_eq!(s.tick(1_600).len(), 1);
        assert!(s.tick(9_000).is_empty(), "nothing new");

        assert!(s.hear(2, Say::Lead { follow: false }, 0).unwrap().contains(&(To::Learners, Tell::Lead { slide: Some("s1".into()), follow: false, led: true, round: None })));
        assert_eq!(s.close(2, 5), [(To::Learners, Tell::Lead { slide: Some("s1".into()), follow: false, led: false, round: None })]);
    }

    #[test]
    fn a_learner_cannot_lead_and_is_not_told_of_others() {
        let mut s = Session::new("ABC234", 0);
        s.open(9, Role::Trainer, 0).unwrap();
        join(&mut s, 1, "Ana", None).unwrap();
        for say in [Say::Lead { follow: false }, Say::Lock { on: true }, Say::Remove { person: 1 }, Say::End, Say::Join { name: "x".into(), key: None }] {
            assert_eq!(s.hear(1, say, 0).unwrap_err().0, close::VIOLATION);
        }
        s.open(2, Role::Guest, 0).unwrap();
        assert_eq!(s.hear(2, at("s1", true), 0).unwrap_err().0, close::VIOLATION, "join first");
        assert_eq!(s.stays(2, JOIN_MS + 1).unwrap_err().0, close::VIOLATION);
        assert!(s.hear(1, at("s1", true), 0).unwrap().is_empty());
        assert!(s.tick(9_000).iter().all(|(to, _)| *to == To::Trainers));
        assert!((0..100).any(|_| s.hear(1, at("s1", true), 10_000).is_err()), "not without end");
    }

    #[test]
    fn whoever_comes_back_is_the_same_person() {
        let mut s = Session::new("ABC234", 0);
        let (name, key) = join(&mut s, 1, "Ana\u{202e}\n Lu", None).unwrap();
        assert_eq!(name, "Ana Lu");
        assert_eq!(join(&mut s, 2, "ana lu", None).unwrap().0, "ana lu (2)");
        s.close(1, 0);
        assert!(!class(&s)[0].here);
        assert_eq!(join(&mut s, 3, "whatever", Some(&key)).unwrap().0, "Ana Lu");
        assert_eq!(class(&s).len(), 2);
        assert_ne!(join(&mut s, 4, "Eve", Some("a guess")).unwrap().0, "Ana Lu");

        // One the LMS named. Nobody becomes them by giving their key.
        let known = Role::Known { key: "lms".into(), name: Some("Bo".into()) };
        for socket in [5, 6] {
            s.open(socket, known.clone(), 0).unwrap();
            s.hear(socket, Say::Join { name: "ignored".into(), key: None }, 0).unwrap();
        }
        assert_eq!(class(&s).iter().filter(|p| p.name == "Bo").count(), 1);
        assert_eq!(join(&mut s, 7, "Mallory", Some("lms")).unwrap().0, "Mallory");
    }

    #[test]
    fn a_nameless_learner_gets_something_to_be_called_by() {
        let mut s = Session::new("ABC234", 0);
        assert_eq!(join(&mut s, 1, " \u{200b}", None).unwrap().0, "?");
    }

    #[test]
    fn the_trainer_locks_the_door_takes_someone_out_and_ends_it() {
        let mut s = Session::new("ABC234", 0);
        s.open(9, Role::Trainer, 0).unwrap();
        let (_, key) = join(&mut s, 1, "Ana", None).unwrap();
        join(&mut s, 2, "Bo", None).unwrap();
        s.hear(9, Say::Lock { on: true }, 0).unwrap();
        assert_eq!(join(&mut s, 3, "Cy", None).unwrap_err().0, close::LOCKED);
        s.close(1, 0);
        assert!(join(&mut s, 4, "Ana", Some(&key)).is_ok(), "who was here may come back");
        s.hear(9, Say::Remove { person: 2 }, 0).unwrap();
        assert_eq!(s.stays(2, 0).unwrap_err().0, close::REMOVED);
        assert_eq!(s.stays(4, 0), Ok(()));
        s.hear(9, Say::End, 0).unwrap();
        assert_eq!(s.stays(4, 0).unwrap_err().0, close::OVER);
        assert!(s.open(10, Role::Guest, 0).is_err());
    }

    #[test]
    fn it_ends_by_itself_and_has_so_many_places() {
        let mut s = Session::new("ABC234", 0);
        assert!(!s.is_over(ALONE_MS - 1) && s.is_over(ALONE_MS));
        s.open(0, Role::Trainer, 0).unwrap();
        assert!(!s.is_over(ALONE_MS) && s.is_over(LONGEST_MS));
        for n in 1..=MAX_PEOPLE as u64 {
            join(&mut s, n, "Ana", None).unwrap();
        }
        assert_eq!(join(&mut s, 1_000, "Bo", None).unwrap_err().0, close::FULL);
        s.close(1_000, 0);
        s.close(7, 0);
        assert!(join(&mut s, 1_001, "Bo", None).is_ok(), "in the place of one who left");
        assert_eq!(class(&s).len(), MAX_PEOPLE);
        assert!((1..=MAX_WINDOWS as u64).any(|n| s.open(2_000 + n, Role::Trainer, 0).is_err()));
    }

    #[test]
    fn messages_are_plain_json() {
        let json = r#"{"type":"at","slide":"s1","done":true}"#;
        assert_eq!(serde_json::from_str::<Say>(json).unwrap(), at("s1", true));
        assert_eq!(serde_json::to_string(&at("s1", true)).unwrap(), json);
        assert_eq!(serde_json::from_str::<Say>(r#"{"type":"join"}"#).unwrap(), Say::Join { name: String::new(), key: None });
    }
}
