//! A live session: a trainer takes a class through a course, each learner in
//! a player of their own that follows the trainer's.
//!
//! [`Session`] holds the rules and does no input or output: it is given what
//! arrived and the time, and says what to send to whom. [`Say`] and [`Tell`]
//! are the messages, which the player shares. Each is one JSON object.
//!
//! Learners are never told who else is there: only the trainer sees names.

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
    At { slide: String, done: bool },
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
    },
    /// The trainer went to a slide, or let go, or took over again.
    Lead { slide: Option<String>, follow: bool, led: bool },
    /// To the trainer: everyone, in the order they came.
    Class { people: Vec<Person>, locked: bool },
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

pub struct Session {
    code: String,
    began: u64,
    /// When the last trainer left; none is there.
    alone: Option<u64>,
    follow: bool,
    locked: bool,
    slide: Option<String>,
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
        let mut out = vec![(To::Socket(socket), self.welcome(String::new(), String::new())), (To::Socket(socket), self.class())];
        if back {
            out.push((To::Learners, self.lead()));
        }
        Ok(out)
    }

    fn welcome(&self, name: String, key: String) -> Tell {
        Tell::Welcome { name, code: self.code.clone(), key, follow: self.follow, locked: self.locked, slide: self.slide.clone(), led: self.led() }
    }

    fn lead(&self) -> Tell {
        Tell::Lead { slide: self.slide.clone(), follow: self.follow, led: self.led() }
    }

    fn class(&self) -> Tell {
        Tell::Class { people: self.people.values().map(|l| l.person.clone()).collect(), locked: self.locked }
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
            (Say::At { slide, done }, _) if trainer && (1..=MOST_ID).contains(&slide.len()) => {
                let _ = done;
                if self.slide.as_ref() == Some(&slide) {
                    return Ok(Vec::new());
                }
                self.slide = Some(slide);
                // The trainer's other windows come along, too.
                let others = self.reach(To::Trainers).into_iter().filter(|s| *s != socket).map(To::Socket);
                std::iter::once(To::Learners).chain(others).map(|to| (to, self.lead())).collect()
            }
            (Say::At { slide, done }, Some(id)) if (1..=MOST_ID).contains(&slide.len()) => {
                if let Some(l) = self.people.get_mut(&id) {
                    self.news |= l.person.slide.as_ref() != Some(&slide) || l.person.done != done;
                    (l.person.slide, l.person.done) = (Some(slide), done);
                }
                Vec::new()
            }
            (Say::Lead { follow }, _) if trainer => {
                self.follow = follow;
                vec![(To::Learners, self.lead()), (To::Trainers, self.lead())]
            }
            (Say::Lock { on }, _) if trainer => {
                self.locked = on;
                vec![(To::Trainers, self.class())]
            }
            (Say::Remove { person }, _) if trainer => {
                self.people.remove(&person);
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
        Ok(vec![(To::Socket(socket), self.welcome(name, key))])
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
        Say::At { slide: slide.into(), done }
    }

    #[test]
    fn learners_follow_and_the_trainer_sees_who_keeps_up() {
        let mut s = Session::new("ABC234", 0);
        join(&mut s, 1, "Ana", None).unwrap();
        assert!(!s.led(), "the trainer isn't there yet");
        assert!(s.open(2, Role::Trainer, 0).unwrap().contains(&(To::Learners, Tell::Lead { slide: None, follow: true, led: true })));
        let out = s.hear(2, at("s1", false), 0).unwrap();
        assert_eq!(out, [(To::Learners, Tell::Lead { slide: Some("s1".into()), follow: true, led: true })]);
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

        assert!(s.hear(2, Say::Lead { follow: false }, 0).unwrap().contains(&(To::Learners, Tell::Lead { slide: Some("s1".into()), follow: false, led: true })));
        assert_eq!(s.close(2, 5), [(To::Learners, Tell::Lead { slide: Some("s1".into()), follow: false, led: false })]);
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
