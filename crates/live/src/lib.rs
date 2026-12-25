//! Several people in one course at once: who is there, which slide each is
//! on, and where they point.
//!
//! The messages are those of the partyparrot protocol, version 1: JSON over a
//! WebSocket, each in the same envelope. A room is a course. SCORMCraft differs
//! from it in three ways, all because the server knows who is asking:
//!
//! - Ids are SCORMCraft's own (of people, courses and slides), not ULIDs.
//! - A person's id and name come from their sign-in, never from `hello`.
//! - `welcome` also says which slide each person is on.
//!
//! It adds one thing, live edits (`edit`, `placed`, `saved`), as the protocol's
//! `nudge` is for one property of one thing and has no order that lets a
//! window that was away catch up. See [`Shared`] for the other end.
//!
//! [`Room`] holds the rules and does no input or output: it is given what
//! arrived and the time, and says what to send to whom.

mod room;
mod shared;

pub use room::{Away, Closing, Out, Room, Said, To, GRACE_MS, IDLE_MS, LOCK_MS, MAX_PEOPLE, MAX_SOCKETS_EACH, MOST_CHANGES};
pub use shared::{digest, fit, Fit, Missed, Shared, MOST_COURSE};

use scormcraft_edit::Patch;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const PROTO: &str = "partyparrot";
pub const VERSION: u32 = 1;
/// Who a message is from when it is the server's own.
pub const SERVER: &str = "00000000000000000000000000";
/// The most bytes one message may have.
pub const MAX_MESSAGE: usize = 2 * 1024 * 1024;
/// The most bytes of a message that isn't an edit.
pub const MAX_SMALL: usize = 64 * 1024;
/// The least time between two cursor messages of one client.
pub const CURSOR_EVERY_MS: u32 = 50;
/// The `gesture` of a pointer that has left the slide.
pub const AWAY: &str = "away";

/// The colours people are given, in the protocol's order.
pub const PALETTE: [&str; 12] = [
    "#3D8AFF", "#FF8A3D", "#2EB872", "#C04CDB", "#E84545", "#F0C419", "#00B5C0", "#8A6FE8", "#FF6B9D", "#5A8F2E", "#B5651D", "#6E7681",
];

/// Why a connection was closed (WebSocket close codes).
pub mod close {
    pub const VIOLATION: u16 = 4001;
    pub const AUTH: u16 = 4003;
    pub const OVERLOADED: u16 = 4004;
    pub const FLOODING: u16 = 4008;
}

/// What every message is wrapped in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub proto: String,
    pub v: u32,
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
    pub room: String,
    pub from: String,
    /// A Lamport clock, which orders messages, and the time, for people to read.
    pub t: (u64, String),
    pub payload: Map<String, Value>,
    /// Fields this version doesn't know, passed on as they came.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl Envelope {
    pub fn new(kind: &str, room: &str, from: &str, clock: u64, now_ms: u64, payload: Map<String, Value>) -> Self {
        Envelope {
            proto: PROTO.into(),
            v: VERSION,
            kind: kind.into(),
            id: scormcraft_core::Id::new().to_string(),
            room: room.into(),
            from: from.into(),
            t: (clock, iso(now_ms)),
            payload,
            rest: Map::new(),
        }
    }

    pub fn json(&self) -> String {
        serde_json::to_string(self).expect("an envelope is JSON")
    }

    /// The payload as `T`, if it is one.
    pub fn read<T: serde::de::DeserializeOwned>(&self) -> Option<T> {
        serde_json::from_value(Value::Object(self.payload.clone())).ok()
    }
}

/// A payload from its type.
pub fn payload<T: Serialize>(of: &T) -> Map<String, Value> {
    match serde_json::to_value(of) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

/// UTC with milliseconds, as the protocol writes the time.
fn iso(ms: u64) -> String {
    let at = i64::try_from(ms).ok().and_then(chrono::DateTime::from_timestamp_millis).unwrap_or_default();
    at.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// Someone in the course, in `welcome` and in `presence`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub user_id: String,
    pub display_name: String,
    pub color: String,
    /// The slide they have open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewing: Option<String>,
    #[serde(default)]
    pub idle: bool,
    /// In `presence`: `true` when they have just come, `false` when they left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joined: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Welcome {
    #[serde(rename = "self")]
    pub me: Person,
    pub users: Vec<Person>,
    #[serde(default)]
    pub locks: Vec<Lock>,
    /// How far everyone's edits have got.
    #[serde(default)]
    pub at: Position,
    /// How far they are saved.
    #[serde(default)]
    pub saved: Option<Saved>,
    /// The edits the newcomer doesn't have.
    #[serde(default)]
    pub edits: Vec<Edited>,
    /// The newcomer's course isn't one the edits can be put on: it must be
    /// read again.
    #[serde(default)]
    pub stale: bool,
    /// What was said last, the oldest first.
    #[serde(default)]
    pub chat: Vec<Chat>,
}

/// A place in a server's record of a course's edits.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    /// Which record: another one is begun when the course is saved without it.
    pub log: String,
    pub seq: u64,
}

impl Position {
    /// As the header says it with which the studio saves (`LIVE_HEADER`).
    pub fn header(&self) -> String {
        format!("{}:{}", self.log, self.seq)
    }

    pub fn from_header(s: &str) -> Option<Self> {
        let (log, seq) = s.rsplit_once(':')?;
        Some(Position { log: log.into(), seq: seq.parse().ok()? })
    }
}

/// What a newcomer has, in `hello`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Has {
    pub revision: u64,
    #[serde(default)]
    pub at: Position,
    /// The edits since then, in case the server has been restarted and
    /// doesn't know them any more.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub since: Vec<Edited>,
}

/// An edit in its place.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edited {
    pub seq: u64,
    /// The sender's name for it, by which a window that lost its connection
    /// knows that its own edit had arrived.
    #[serde(default)]
    pub id: String,
    pub patch: Patch,
}

/// The answer to an edit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Placed {
    /// Its place, or `None` if it was refused.
    pub seq: Option<u64>,
    /// Who holds what it would have changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<String>,
}

/// The course was saved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub revision: u64,
    /// With the edits up to here. In another record than before, it was saved without them.
    pub at: Position,
    /// What was saved, as [`digest`] has it. It is whoever saves that says what
    /// is in it, and this is how the others can tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lock {
    pub object: String,
    pub holder: String,
    pub expires_at: String,
}

/// What to take or let go: one thing, or several at once.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Objects {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<String>,
}

/// Where someone points, as a share of the slide's width and height.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cursor {
    pub x: f64,
    pub y: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gesture: Option<String>,
}

/// The most characters in a chat message.
pub const MAX_CHAT: usize = 2_000;

/// A chat message. One with a `slide` asks to look at it: `to` one person, or
/// everyone. As it is sent, only the text and what it points to are given; the
/// rest is the server's.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Chat {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
    /// The sender's name, who may have left since.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slide: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t: Option<(u64, String)>,
}

impl Chat {
    /// The message as sent, or `None` if there is nothing in it or too much.
    fn checked(self) -> Option<Self> {
        let short = |s: &Option<String>| s.as_ref().is_none_or(|s| (1..=100).contains(&s.len()));
        let text = self.text.trim().to_owned();
        let fits = text.chars().count() <= MAX_CHAT && short(&self.reply_to) && short(&self.slide) && short(&self.to);
        // Only someone asked to look at a slide is addressed: the rest is for all to read.
        let to = self.to.filter(|_| self.slide.is_some());
        (fits && (!text.is_empty() || self.slide.is_some())).then(|| Chat { text, reply_to: self.reply_to, slide: self.slide, to, ..Chat::default() })
    }

    /// The message a `chat` envelope carries.
    pub fn of(m: &Envelope) -> Option<Self> {
        Some(Chat { id: m.id.clone(), from: m.from.clone(), t: Some(m.t.clone()), ..m.read()? })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct View {
    pub viewing: String,
}

/// Whether black or white reads better on a `#RRGGBB` colour.
pub fn text_on(color: &str) -> &'static str {
    let part = |i: usize| color.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(0) as f64 / 255.0;
    let linear = |c: f64| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let light = 0.2126 * linear(part(1)) + 0.7152 * linear(part(3)) + 0.0722 * linear(part(5));
    // Where contrast with black and with white is the same.
    if light > 0.179 { "#000" } else { "#fff" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_envelope_is_the_protocols() {
        let sent = r##"{"proto":"partyparrot","v":1,"type":"cursor","id":"X","room":"R","from":"M","t":[2,"2026-04-28T21:34:02.000Z"],"payload":{"x":0.3,"y":0.5,"new":[1]},"later":true}"##;
        let e: Envelope = serde_json::from_str(sent).unwrap();
        assert_eq!((e.kind.as_str(), e.t.0), ("cursor", 2));
        assert_eq!(serde_json::from_str::<Value>(&e.json()).unwrap(), serde_json::from_str::<Value>(sent).unwrap(), "unknown fields too");
        assert_eq!(iso(1_777_412_042_005), "2026-04-28T21:34:02.005Z");
    }

    #[test]
    fn names_can_be_read_on_every_colour() {
        assert_eq!((text_on("#F0C419"), text_on("#000080")), ("#000", "#fff"));
        assert_eq!(text_on("é"), "#fff", "nonsense doesn't panic");
    }
}
