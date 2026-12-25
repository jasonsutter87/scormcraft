//! The people in one course.

use std::collections::{BTreeMap, VecDeque};

use scormcraft_edit::Patch;
use serde_json::{Map, Value};

use crate::{
    close, iso, payload, Chat, Cursor, Edited, Envelope, Has, Lock, Objects, Person, Placed, Position, Saved, View, Welcome, MAX_SMALL, PALETTE, PROTO, SERVER, VERSION,
};

/// How long someone who drops out may take to come back before they have left.
pub const GRACE_MS: u64 = 3_000;
/// How long without a message before someone is away from their desk.
pub const IDLE_MS: u64 = 60_000;
/// How long a lock lasts unless its holder asks again.
pub const LOCK_MS: u64 = 5_000;
/// The most things one person may hold.
const MAX_LOCKS_EACH: usize = 500;
/// Bytes of edits kept for those who were away for a moment, once saved.
const KEEP_SAVED: usize = 1024 * 1024;
/// Bytes of edits kept in all, as when the course can't be saved for long.
const KEEP_MOST: usize = 16 * 1024 * 1024;
/// Bytes of edits a connection may send at once, and then per second.
const BURST_BYTES: f64 = 8.0 * 1024.0 * 1024.0;
const BYTES_PER_SECOND: f64 = 512.0 * 1024.0;
/// Chat messages kept for those who come later.
const KEEP_CHAT: usize = 100;
pub const MAX_PEOPLE: usize = 50;
/// The most windows one person may have a course open in.
pub const MAX_SOCKETS_EACH: usize = 8;
/// Messages a connection may send at once, and then per second.
const BURST: f64 = 120.0;
const PER_SECOND: f64 = 40.0;
/// How far ahead of the room a client's clock is believed. One that is
/// further would use up the numbers every other clock has to go past.
const CLOCK_AHEAD: u64 = 1_000_000;

/// Who a message goes to.
#[derive(Debug, Clone, PartialEq)]
pub enum To {
    /// One connection.
    Socket(u64),
    /// Everyone but this person.
    Others(String),
    /// Every connection but this one.
    Rest(u64),
    All,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Out {
    pub to: To,
    pub message: Envelope,
}

/// A connection to close, with the code and the reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closing(pub u16, pub &'static str);

/// Whether the room is empty, and can be forgotten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Away(pub bool);

struct Member {
    name: String,
    color: &'static str,
    viewing: Option<String>,
    idle: bool,
    heard: u64,
    /// When their last connection went, if none is left.
    gone: Option<u64>,
}

struct Socket {
    user: String,
    name: String,
    /// Whether they may change the course.
    edits: bool,
    greeted: bool,
    allowance: f64,
    bytes: f64,
    counted: u64,
}

/// One course's room.
pub struct Room {
    id: String,
    clock: u64,
    people: BTreeMap<String, Member>,
    sockets: BTreeMap<u64, Socket>,
    /// Who holds what, and until when.
    locks: BTreeMap<String, (String, u64)>,
    /// The saved course the edits are made to, once known.
    revision: u64,
    /// The saved course this record of edits began with.
    began: u64,
    /// The last edit's place, and that of the last one saved.
    at: Position,
    saved: u64,
    edits: VecDeque<(Edited, usize)>,
    /// What was said, for as long as someone is here.
    chat: VecDeque<Chat>,
}

impl Room {
    pub fn new(id: &str) -> Self {
        Room {
            id: id.into(),
            clock: 0,
            people: BTreeMap::new(),
            sockets: BTreeMap::new(),
            locks: BTreeMap::new(),
            revision: 0,
            began: 0,
            at: Position { log: scormcraft_core::Id::new().to_string(), seq: 0 },
            saved: 0,
            edits: VecDeque::new(),
            chat: VecDeque::new(),
        }
    }

    /// The connections a message to `to` goes to.
    pub fn reach(&self, to: &To) -> Vec<u64> {
        match to {
            To::Socket(s) => vec![*s],
            To::Rest(but) => self.sockets.iter().filter(|(id, s)| s.greeted && *id != but).map(|(id, _)| *id).collect(),
            To::All => self.sockets.iter().filter(|(_, s)| s.greeted).map(|(id, _)| *id).collect(),
            To::Others(user) => self.sockets.iter().filter(|(_, s)| s.greeted && &s.user != user).map(|(id, _)| *id).collect(),
        }
    }

    /// A signed-in person's connection opened. They are in the room once they
    /// have said `hello`.
    pub fn open(&mut self, socket: u64, user: &str, name: &str, edits: bool, now: u64) -> Result<(), Closing> {
        if self.sockets.values().filter(|s| s.user == user).count() >= MAX_SOCKETS_EACH {
            return Err(Closing(close::OVERLOADED, "open in too many windows"));
        }
        let known = self.people.contains_key(user) || self.sockets.values().any(|s| s.user == user);
        if !known {
            let waiting: std::collections::BTreeSet<&str> =
                self.sockets.values().map(|s| s.user.as_str()).filter(|u| !self.people.contains_key(*u)).collect();
            if self.people.len() + waiting.len() >= MAX_PEOPLE {
                return Err(Closing(close::VIOLATION, "room full"));
            }
        }
        self.sockets.insert(socket, Socket { user: user.into(), name: name.into(), edits, greeted: false, allowance: BURST, bytes: BURST_BYTES, counted: now });
        Ok(())
    }

    /// The course is saved at `revision`, as read when someone came.
    pub fn found(&mut self, revision: u64, now: u64) -> Vec<Out> {
        if revision <= self.revision {
            return Vec::new();
        }
        let first = self.revision == 0;
        self.revision = revision;
        if first {
            self.began = revision;
        }
        // Saved by a program that this wasn't told of in time.
        if first { Vec::new() } else { self.begin_again(now) }
    }

    /// The course was saved, with the edits up to `with`, or without them.
    pub fn was_saved(&mut self, revision: u64, with: Option<Position>, now: u64) -> Vec<Out> {
        if revision <= self.revision {
            return Vec::new();
        }
        self.revision = revision;
        match with.filter(|w| w.log == self.at.log && (self.saved..=self.at.seq).contains(&w.seq)) {
            Some(w) => {
                self.saved = w.seq;
                self.forget_edits();
                vec![self.say(To::All, "saved", SERVER, payload(&Saved { revision, at: w }), now)]
            }
            None => self.begin_again(now),
        }
    }

    /// The saved course isn't made of the edits here: a new record of them.
    fn begin_again(&mut self, now: u64) -> Vec<Out> {
        self.at = Position { log: scormcraft_core::Id::new().to_string(), seq: 0 };
        self.saved = 0;
        self.began = self.revision;
        self.edits.clear();
        let news = Saved { revision: self.revision, at: self.at.clone() };
        vec![self.say(To::All, "saved", SERVER, payload(&news), now)]
    }

    fn forget_edits(&mut self) {
        let mut kept: usize = self.edits.iter().map(|(_, n)| n).sum();
        while kept > KEEP_SAVED && self.edits.front().is_some_and(|(e, _)| e.seq <= self.saved) {
            kept -= self.edits.pop_front().map_or(0, |(_, n)| n);
        }
    }

    /// What someone who has `has` is missing, or `None` if it can't be told.
    fn missing(&self, has: &Has) -> Option<Vec<Edited>> {
        let from = if has.at.log == self.at.log && has.at.seq <= self.at.seq {
            has.at.seq
        } else if has.revision == self.revision {
            self.saved
        } else if has.revision == self.began {
            0
        } else {
            return None;
        };
        // The oldest kept must be no later than the first one missing.
        let oldest = self.edits.front().map_or(self.at.seq + 1, |(e, _)| e.seq);
        (oldest <= from + 1).then(|| self.edits.iter().filter(|(e, _)| e.seq > from).map(|(e, _)| e.clone()).collect())
    }

    /// A connection closed.
    pub fn close(&mut self, socket: u64, now: u64) -> Away {
        if let Some(gone) = self.sockets.remove(&socket) {
            if !self.sockets.values().any(|s| s.user == gone.user && s.greeted) {
                if let Some(m) = self.people.get_mut(&gone.user) {
                    m.gone = Some(now);
                }
            }
        }
        // With nobody to tell, there is no one to wait for either.
        Away(self.sockets.is_empty())
    }

    /// Time passed: who has left, and who has gone quiet.
    pub fn tick(&mut self, now: u64) -> Vec<Out> {
        let left: Vec<String> =
            self.people.iter().filter(|(_, m)| m.gone.is_some_and(|at| now.saturating_sub(at) >= GRACE_MS)).map(|(u, _)| u.clone()).collect();
        let mut out = Vec::new();
        for user in left {
            let mut person = self.person(&user).expect("just found");
            person.joined = Some(false);
            self.people.remove(&user);
            let held = self.locks.len();
            self.locks.retain(|_, (holder, _)| *holder != user);
            let freed = self.locks.len() < held;
            out.push(self.say(To::Others(user), "presence", SERVER, payload(&person), now));
            if freed {
                out.push(self.lock_state(now));
            }
        }
        let held = self.locks.len();
        // Those of someone who dropped out wait for them as long as they do.
        let people = &self.people;
        self.locks.retain(|_, (holder, until)| *until > now || people.get(holder).is_some_and(|m| m.gone.is_some()));
        if self.locks.len() < held {
            out.push(self.lock_state(now));
        }
        let quiet: Vec<String> = self
            .people
            .iter_mut()
            .filter(|(_, m)| !m.idle && m.gone.is_none() && now.saturating_sub(m.heard) >= IDLE_MS)
            .map(|(u, m)| {
                m.idle = true;
                u.clone()
            })
            .collect();
        for user in quiet {
            out.extend(self.presence(&user, None, now));
        }
        out
    }

    /// A message arrived.
    pub fn receive(&mut self, socket: u64, text: &str, now: u64) -> Result<Vec<Out>, Closing> {
        let Some(from) = self.sockets.get_mut(&socket) else { return Ok(Vec::new()) };
        let earned = now.saturating_sub(from.counted) as f64 / 1000.0 * PER_SECOND;
        from.counted = now;
        from.allowance = (from.allowance + earned).min(BURST) - 1.0;
        if from.allowance < 0.0 {
            return Err(Closing(close::FLOODING, "too many messages"));
        }
        from.bytes = (from.bytes + earned / PER_SECOND * BYTES_PER_SECOND).min(BURST_BYTES) - text.len() as f64;
        if from.bytes < 0.0 {
            return Err(Closing(close::FLOODING, "too much at once"));
        }
        let (user, name, greeted, edits) = (from.user.clone(), from.name.clone(), from.greeted, from.edits);

        let malformed = Closing(close::VIOLATION, "malformed message");
        let m: Envelope = serde_json::from_str(text).map_err(|_| malformed)?;
        if m.proto != PROTO || m.v < VERSION || (!matches!(m.kind.as_str(), "edit" | "hello") && text.len() > MAX_SMALL) {
            return Err(malformed);
        }
        if m.room != self.id {
            return Err(Closing(close::VIOLATION, "another room's message"));
        }
        if m.from != user {
            return Err(Closing(close::AUTH, "not who is signed in"));
        }
        if m.t.0 <= self.clock.saturating_add(CLOCK_AHEAD) {
            self.clock = self.clock.max(m.t.0);
        }
        self.clock += 1;

        if !greeted {
            if m.kind != "hello" {
                return Err(Closing(close::VIOLATION, "say hello first"));
            }
            return Ok(self.hello(socket, &user, &name, &m, now));
        }
        if m.kind == "hello" {
            return Err(Closing(close::VIOLATION, "said hello twice"));
        }

        let person = self.people.get_mut(&user).expect("whoever said hello is in the room");
        person.heard = now;
        let woke = std::mem::take(&mut person.idle);
        let mut out = Vec::new();
        match m.kind.as_str() {
            "view" => {
                let view: View = m.read().filter(|v: &View| (1..=100).contains(&v.viewing.len())).ok_or(malformed)?;
                person.viewing = Some(view.viewing);
                out.extend(self.presence(&user, None, now));
                return Ok(out);
            }
            "cursor" => {
                let near = |n: f64| (-10.0..=10.0).contains(&n);
                m.read().filter(|c: &Cursor| near(c.x) && near(c.y)).ok_or(malformed)?;
                out.push(self.relay(m, now));
            }
            "chat" => {
                let said = m.read().and_then(Chat::checked).ok_or(malformed)?;
                // To the sender too, whose other windows show it in the same place.
                let news = self.say(To::All, "chat", &user, payload(&Chat { name, ..said }), now);
                self.chat.extend(Chat::of(&news.message));
                if self.chat.len() > KEEP_CHAT {
                    self.chat.pop_front();
                }
                out.push(news);
            }
            "edit" if edits => {
                let patch: Patch = m.payload.get("patch").and_then(|p| serde_json::from_value(p.clone()).ok()).ok_or(malformed)?;
                let id = m.payload.get("id").and_then(Value::as_str).filter(|i| i.len() <= 64).unwrap_or_default().to_owned();
                out.extend(self.edit(socket, &user, id, patch, text.len(), now));
            }
            "grab" if edits => {
                let what: Objects = m.read().ok_or(malformed)?;
                out.extend(self.grab(socket, &user, what, now).ok_or(malformed)?);
            }
            "release" => {
                let what: Objects = m.read().ok_or(malformed)?;
                let held = self.locks.len();
                for o in what.object.iter().chain(&what.objects) {
                    if self.locks.get(o).is_some_and(|(h, _)| *h == user) {
                        self.locks.remove(o);
                    }
                }
                if self.locks.len() < held {
                    out.push(self.lock_state(now));
                }
            }
            // Types this version doesn't know are dropped, as the protocol asks.
            _ => {}
        }
        if woke {
            out.extend(self.presence(&user, None, now));
        }
        Ok(out)
    }

    fn hello(&mut self, socket: u64, user: &str, name: &str, m: &Envelope, now: u64) -> Vec<Out> {
        if let Some(s) = self.sockets.get_mut(&socket) {
            s.greeted = true;
        }
        let known = self.people.contains_key(user);
        let asked = m.payload.get("color").and_then(Value::as_str).unwrap_or_default();
        let color = self.color(asked);
        let member = self.people.entry(user.to_owned()).or_insert_with(|| Member {
            name: name.into(),
            color,
            viewing: None,
            idle: false,
            heard: now,
            gone: None,
        });
        member.gone = None;
        member.heard = now;
        let woke = std::mem::take(&mut member.idle);
        let me = self.person(user).expect("just added");
        let users = self.people.keys().filter(|u| *u != user).filter_map(|u| self.person(u)).collect();
        let has: Option<Has> = m.read();
        let mut news = Vec::new();
        // Edits from before a restart that nobody has brought back yet.
        if let Some(has) = has.as_ref().filter(|h| h.at.log != self.at.log && self.sockets.get(&socket).is_some_and(|s| s.edits) && self.missing(h).is_some()) {
            for e in &has.since {
                if !e.id.is_empty() && !self.edits.iter().any(|(known, _)| known.id == e.id) {
                    let size = serde_json::to_string(e).map_or(0, |s| s.len());
                    news.push(self.place(socket, user, e.id.clone(), e.patch.clone(), size, now));
                }
            }
        }
        let missing = has.map_or(Some(Vec::new()), |has| self.missing(&has));
        let stale = missing.is_none();
        let saved = Some(Saved { revision: self.revision, at: Position { log: self.at.log.clone(), seq: self.saved } });
        let chat = self.chat.iter().cloned().collect();
        let welcome = payload(&Welcome { me, users, locks: self.lock_list(), at: self.at.clone(), saved, edits: missing.unwrap_or_default(), stale, chat });
        let mut out = news;
        out.push(self.say(To::Socket(socket), "welcome", SERVER, welcome, now));
        if !known {
            out.extend(self.presence(user, Some(true), now));
        } else if woke {
            out.extend(self.presence(user, None, now));
        }
        out
    }

    /// Give an edit its place, and everyone the edit.
    fn edit(&mut self, socket: u64, user: &str, id: String, patch: Patch, size: usize, now: u64) -> Vec<Out> {
        let holder = patch.touches(None).iter().find_map(|o| self.locks.get(o).filter(|(h, _)| h != user)).map(|(h, _)| h.clone());
        let full = self.edits.iter().map(|(_, n)| n).sum::<usize>() + size > KEEP_MOST;
        if holder.is_some() || full {
            return vec![self.say(To::Socket(socket), "placed", SERVER, payload(&Placed { seq: None, holder }), now)];
        }
        let news = self.place(socket, user, id, patch, size, now);
        vec![self.say(To::Socket(socket), "placed", SERVER, payload(&Placed { seq: Some(self.at.seq), holder: None }), now), news]
    }

    /// Put an edit at the end of the record; what to tell the others.
    fn place(&mut self, socket: u64, user: &str, id: String, patch: Patch, size: usize, now: u64) -> Out {
        self.at.seq += 1;
        let edited = Edited { seq: self.at.seq, id, patch };
        let news = payload(&edited);
        self.edits.push_back((edited, size));
        self.forget_edits();
        self.say(To::Rest(socket), "edit", user, news, now)
    }

    /// Hold things for someone, or go on holding them. `None` if that is too many.
    fn grab(&mut self, socket: u64, user: &str, what: Objects, now: u64) -> Option<Vec<Out>> {
        let mut changed = false;
        let mut out = Vec::new();
        let mut held = self.locks.values().filter(|(h, _)| h == user).count();
        for object in what.object.into_iter().chain(what.objects) {
            if !(1..=100).contains(&object.len()) {
                return None;
            }
            match self.locks.get_mut(&object) {
                Some((holder, until)) if holder == user => *until = now + LOCK_MS,
                Some((holder, until)) => {
                    let denied = payload(&Lock { object, holder: holder.clone(), expires_at: iso(*until) });
                    out.push(self.say(To::Socket(socket), "denied", SERVER, denied, now));
                }
                None if held >= MAX_LOCKS_EACH => return None,
                None => {
                    held += 1;
                    changed = true;
                    self.locks.insert(object, (user.into(), now + LOCK_MS));
                }
            }
        }
        // The whole table says what was granted, to the one who asked too.
        if changed {
            out.push(self.lock_state(now));
        }
        Some(out)
    }

    fn lock_list(&self) -> Vec<Lock> {
        self.locks.iter().map(|(o, (h, until))| Lock { object: o.clone(), holder: h.clone(), expires_at: iso(*until) }).collect()
    }

    fn lock_state(&mut self, now: u64) -> Out {
        let mut table = Map::new();
        table.insert("locks".into(), serde_json::to_value(self.lock_list()).expect("locks are JSON"));
        self.say(To::All, "lock-state", SERVER, table, now)
    }

    /// The colour asked for if nobody has it, or else the first free one. Once
    /// they are all taken, the one fewest people have.
    fn color(&self, asked: &str) -> &'static str {
        let held = |c: &str| self.people.values().filter(|m| m.color == c).count();
        if let Some(free) = PALETTE.iter().find(|c| **c == asked && held(c) == 0) {
            return free;
        }
        PALETTE.iter().min_by_key(|c| held(c)).expect("the palette has colours")
    }

    fn person(&self, user: &str) -> Option<Person> {
        let m = self.people.get(user)?;
        Some(Person {
            user_id: user.into(),
            display_name: m.name.clone(),
            color: m.color.into(),
            viewing: m.viewing.clone(),
            idle: m.idle,
            joined: None,
        })
    }

    fn presence(&mut self, user: &str, joined: Option<bool>, now: u64) -> Option<Out> {
        let mut person = self.person(user)?;
        person.joined = joined;
        Some(self.say(To::Others(user.into()), "presence", SERVER, payload(&person), now))
    }

    fn say(&mut self, to: To, kind: &str, from: &str, payload: Map<String, Value>, now: u64) -> Out {
        self.clock += 1;
        Out { to, message: Envelope::new(kind, &self.id, from, self.clock, now, payload) }
    }

    /// Someone's own message, for everyone else: a new id and time, the rest as it came.
    fn relay(&mut self, m: Envelope, now: u64) -> Out {
        let rest = m.rest;
        let mut out = self.say(To::Others(m.from.clone()), &m.kind, &m.from, m.payload, now);
        out.message.rest = rest;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn msg(from: &str, kind: &str, payload: Value) -> String {
        json!({"proto": PROTO, "v": 1, "type": kind, "id": "x", "room": "c", "from": from, "t": [0, "2026-01-01T00:00:00.000Z"], "payload": payload}).to_string()
    }

    /// `user` joins on `socket`; returns what was sent.
    fn join(room: &mut Room, socket: u64, user: &str, now: u64) -> Vec<Out> {
        room.open(socket, user, &format!("{user}'s name"), true, now).unwrap();
        room.receive(socket, &msg(user, "hello", json!({"displayName": "The Pope", "color": PALETTE[2]})), now).unwrap()
    }

    #[test]
    fn people_see_each_other_come_look_and_go() {
        let mut room = Room::new("c");
        assert_eq!(join(&mut room, 1, "ana", 0).len(), 2);
        let out = join(&mut room, 2, "bo", 10);
        let w: Welcome = out[0].message.read().unwrap();
        assert_eq!((w.me.display_name.as_str(), w.me.color.as_str()), ("bo's name", PALETTE[0]), "the sign-in's name; ana has the green asked for");
        assert_eq!(w.users.iter().map(|p| p.user_id.as_str()).collect::<Vec<_>>(), ["ana"]);
        let p: Person = out[1].message.read().unwrap();
        assert_eq!((p.joined, room.reach(&out[1].to)), (Some(true), vec![1]));

        let out = room.receive(1, &msg("ana", "view", json!({"viewing": "s2"})), 20).unwrap();
        assert_eq!(out[0].message.read::<Person>().unwrap().viewing.as_deref(), Some("s2"));
        let out = room.receive(1, &msg("ana", "cursor", json!({"x": 0.5, "y": 0.25, "more": 1})), 30).unwrap();
        assert_eq!((out[0].message.from.as_str(), &out[0].message.payload["more"], room.reach(&out[0].to)), ("ana", &json!(1), vec![2]));
        assert_ne!(out[0].message.id, "x", "a message passed on is a new one");

        // A reload is not leaving.
        assert_eq!(room.close(1, 100), Away(false));
        assert!(room.tick(1_000).is_empty());
        assert_eq!(join(&mut room, 3, "ana", 2_000).len(), 1, "a welcome, and no news for bo");
        assert!(room.tick(10_000).is_empty());
        room.close(3, 10_000);
        let out = room.tick(13_000);
        assert_eq!(out[0].message.read::<Person>().unwrap().joined, Some(false));
        assert_eq!(room.close(2, 13_000), Away(true));
    }

    #[test]
    fn a_person_with_two_windows_is_one_person() {
        let mut room = Room::new("c");
        join(&mut room, 1, "bo", 0);
        join(&mut room, 2, "ana", 0);
        assert_eq!(join(&mut room, 3, "ana", 0).len(), 1);
        room.close(2, 0);
        assert!(room.tick(GRACE_MS * 2).is_empty(), "the other window is still open");
        for n in 0..MAX_SOCKETS_EACH as u64 - 1 {
            room.open(10 + n, "ana", "", true, 0).unwrap();
        }
        assert!(room.open(99, "ana", "", true, 0).is_err());
    }

    #[test]
    fn quiet_people_are_idle_until_heard_from() {
        let mut room = Room::new("c");
        join(&mut room, 1, "ana", 0);
        join(&mut room, 2, "bo", 50_000);
        let out = room.tick(IDLE_MS);
        assert_eq!(out.len(), 1);
        assert!(out[0].message.read::<Person>().unwrap().idle);
        assert!(room.tick(IDLE_MS + 1).is_empty(), "said once");
        let out = room.receive(1, &msg("ana", "cursor", json!({"x": 0, "y": 0})), IDLE_MS + 2).unwrap();
        assert!(!out[1].message.read::<Person>().unwrap().idle);
    }

    #[test]
    fn nobody_can_speak_for_another_or_out_of_turn() {
        let mut room = Room::new("c");
        room.open(1, "ana", "Ana", true, 0).unwrap();
        let code = |r: Result<Vec<Out>, Closing>| r.unwrap_err().0;
        assert_eq!(code(room.receive(1, &msg("ana", "cursor", json!({"x": 0, "y": 0})), 0)), close::VIOLATION);
        assert_eq!(code(room.receive(1, &msg("bo", "hello", json!({})), 0)), close::AUTH);
        room.receive(1, &msg("ana", "hello", json!({})), 0).unwrap();
        for bad in [
            msg("ana", "hello", json!({})),
            msg("ana", "cursor", json!({"x": 1e9, "y": 0})),
            msg("ana", "cursor", json!({"y": 0})),
            msg("ana", "view", json!({"viewing": "s".repeat(101)})),
            msg("ana", "view", json!({"viewing": "s"})).replace("\"c\"", "\"d\""),
            "[]".into(),
        ] {
            assert_eq!(code(room.receive(1, &bad, 0)), close::VIOLATION, "{bad}");
        }
        assert_eq!(room.receive(1, &msg("ana", "from-the-future", json!({})), 0), Ok(vec![]));
    }

    #[test]
    fn what_is_said_reaches_everyone_and_those_who_come_later() {
        let mut room = Room::new("c");
        join(&mut room, 1, "ana", 0);
        // Nobody can sign with another name, or date it.
        let sent = json!({"text": " hi ", "name": "Bo", "from": "bo", "to": "bo", "t": [0, "then"]});
        let out = room.receive(1, &msg("ana", "chat", sent), 5).unwrap();
        assert_eq!(room.reach(&out[0].to), [1]);
        let said = Chat::of(&out[0].message).unwrap();
        assert_eq!((said.text.as_str(), said.name.as_str(), said.from.as_str(), &said.to), ("hi", "ana's name", "ana", &None));
        assert_eq!(said.t.as_ref().unwrap().1, "1970-01-01T00:00:00.005Z");
        room.receive(1, &msg("ana", "chat", json!({"text": "", "slide": "s1", "to": "bo"})), 5).unwrap();
        let w: Welcome = join(&mut room, 2, "bo", 10)[0].message.read().unwrap();
        assert_eq!((&w.chat[0], w.chat[1].slide.as_deref(), w.chat[1].to.as_deref()), (&said, Some("s1"), Some("bo")));
        for n in 0..150 {
            room.receive(2, &msg("bo", "chat", json!({"text": n.to_string()})), n * 100).unwrap();
        }
        assert_eq!((room.chat.len(), room.chat[99].text.as_str()), (KEEP_CHAT, "149"));
        for bad in [json!({"text": "  "}), json!({}), json!({"text": "x".repeat(2_001)}), json!({"text": "x", "slide": "s".repeat(101)})] {
            assert_eq!(room.receive(2, &msg("bo", "chat", bad), 20_000).unwrap_err().0, close::VIOLATION);
        }
    }

    #[test]
    fn a_flood_and_a_runaway_clock_are_stopped() {
        let mut room = Room::new("c");
        join(&mut room, 1, "ana", 0);
        let far = msg("ana", "cursor", json!({"x": 0, "y": 0})).replace("[0,", &format!("[{},", u64::MAX));
        assert!(room.receive(1, &far, 0).unwrap()[0].message.t.0 < 100);
        let flood = (0..200).find_map(|_| room.receive(1, &msg("ana", "cursor", json!({"x": 0, "y": 0})), 0).err());
        assert_eq!(flood.unwrap().0, close::FLOODING);
        // Twenty a second, as the studio sends them, is fine for good.
        join(&mut room, 2, "bo", 0);
        assert!((0..2_000).all(|n| room.receive(2, &msg("bo", "cursor", json!({"x": 0, "y": 0})), n * 50).is_ok()));
    }

    #[test]
    fn a_room_fills_up_and_colours_run_out() {
        let mut room = Room::new("c");
        for n in 0..MAX_PEOPLE as u64 {
            join(&mut room, n, &format!("u{n}"), 0);
        }
        assert_eq!(room.open(100, "late", "", true, 0), Err(Closing(close::VIOLATION, "room full")));
        let most = PALETTE.iter().map(|c| room.people.values().filter(|m| m.color == *c).count()).max();
        assert_eq!(most, Some(5), "shared out evenly");
    }

    #[test]
    fn a_thing_is_held_by_one_person_until_let_go() {
        let mut room = Room::new("c");
        join(&mut room, 1, "ana", 0);
        join(&mut room, 2, "bo", 0);
        let kinds = |out: &[Out]| out.iter().map(|o| o.message.kind.clone()).collect::<Vec<_>>();
        let out = room.receive(1, &msg("ana", "grab", json!({"objects": ["b1", "b2"]})), 0).unwrap();
        assert_eq!((kinds(&out), room.reach(&out[0].to)), (vec!["lock-state".to_owned()], vec![1, 2]));
        assert!(room.receive(1, &msg("ana", "grab", json!({"object": "b1"})), 3_000).unwrap().is_empty(), "held on to, which is no news");
        let out = room.receive(2, &msg("bo", "grab", json!({"object": "b1"})), 3_000).unwrap();
        assert_eq!((kinds(&out), &out[0].message.payload["holder"]), (vec!["denied".to_owned()], &json!("ana")));

        // Bo can't change it, nor release it, but can change something else.
        let edit = |id: &str| json!({"patch": [{"do": "set", "at": ["scenes", {"id": "s"}, "slides", {"id": "l"}, "blocks", {"id": id}], "key": "name", "value": "x"}]});
        room.receive(2, &msg("bo", "release", json!({"object": "b1"})), 3_000).unwrap();
        let out = room.receive(2, &msg("bo", "edit", edit("b1")), 3_000).unwrap();
        assert_eq!(out[0].message.read::<Placed>().unwrap(), Placed { seq: None, holder: Some("ana".into()) });
        let out = room.receive(2, &msg("bo", "edit", edit("b9")), 3_000).unwrap();
        assert_eq!((out[0].message.read::<Placed>().unwrap().seq, room.reach(&out[1].to)), (Some(1), vec![1]));

        // b2 wasn't asked for again, so it is free after five seconds; b1 later.
        assert_eq!(room.tick(LOCK_MS)[0].message.payload["locks"].as_array().unwrap().len(), 1);
        assert_eq!(kinds(&room.tick(3_000 + LOCK_MS)), ["lock-state"]);
        // Someone who drops out holds on for the grace, then no longer.
        room.receive(1, &msg("ana", "grab", json!({"object": "b1"})), 10_000).unwrap();
        room.close(1, 14_000);
        assert!(room.tick(15_500).is_empty());
        assert_eq!(kinds(&room.tick(17_000)), ["presence", "lock-state"]);
    }

    #[test]
    fn someone_who_may_only_look_changes_nothing() {
        let mut room = Room::new("c");
        room.open(1, "vi", "Vi", false, 0).unwrap();
        room.receive(1, &msg("vi", "hello", json!({})), 0).unwrap();
        for m in [msg("vi", "edit", json!({"patch": []})), msg("vi", "grab", json!({"object": "b"}))] {
            assert_eq!(room.receive(1, &m, 0), Ok(vec![]));
        }
        assert!(room.locks.is_empty() && room.at.seq == 0);
    }
}
