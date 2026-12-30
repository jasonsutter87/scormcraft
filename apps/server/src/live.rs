//! Who has a course open, over a WebSocket: each connection joins its
//! course's room (`scormcraft_live::Room`), which says what to pass on to whom.
//!
//! Nothing here is saved. The rooms are in this process's memory, so everyone
//! in a course must be on the same server, which SCORMCraft's one program is.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::header::{HOST, ORIGIN};
use axum::http::HeaderMap;
use axum::response::Response;
use scormcraft_core::access::{Permission, Role};
use scormcraft_core::Id;
use scormcraft_live::{close, Closing, Out, Position, Room, Said, MAX_MESSAGE};
use tokio::sync::mpsc;
use tokio::time::{interval, Instant};

use crate::auth::Authed;
use crate::error::{ApiError, ApiResult};
use crate::AppState;

/// The most connections one person may have, over all courses.
const MAX_EACH: usize = 24;
/// Messages waiting for a connection that reads slowly, before it is dropped.
pub const WAITING: usize = 64;
/// How long a connection may take to accept one message.
const SLOW: Duration = Duration::from_secs(20);
pub const PING: Duration = Duration::from_secs(20);
/// A connection that hasn't even answered a ping for this long is gone.
pub const SILENT: Duration = Duration::from_secs(65);
/// How often to ask whether someone connected may still be.
pub const RECHECK: Duration = Duration::from_secs(30);

type Key = (Id, Id);

#[derive(Default)]
struct Rooms {
    next: u64,
    rooms: HashMap<Key, Open>,
    /// Connections of each person.
    each: HashMap<Id, usize>,
}

struct Open {
    room: Room,
    sockets: HashMap<u64, mpsc::Sender<Arc<str>>>,
}

impl Open {
    fn deliver(&mut self, out: Vec<Out>) {
        for o in out {
            let text: Arc<str> = o.message.json().into();
            for socket in self.room.reach(&o.to) {
                let Some(tx) = self.sockets.get(&socket) else { continue };
                // A missed pointer is soon made up for. After any other
                // missed message a client would be wrong until it reconnects,
                // so it is made to: its queue ends, and with it the connection.
                if tx.try_send(text.clone()).is_err() && o.message.kind != "cursor" {
                    self.sockets.remove(&socket);
                }
            }
        }
    }
}

/// Every course somebody has open.
#[derive(Default)]
pub struct Hub(Mutex<Rooms>);

impl Hub {
    fn rooms(&self) -> MutexGuard<'_, Rooms> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn open(self: &Arc<Self>, key: Key, user: &Id, name: &str, edits: bool) -> Result<(Seat, mpsc::Receiver<Arc<str>>), Closing> {
        let mut all = self.rooms();
        if all.each.get(user).is_some_and(|n| *n >= MAX_EACH) {
            return Err(Closing(close::OVERLOADED, "open in too many windows"));
        }
        all.next += 1;
        let socket = all.next;
        let open = all.rooms.entry(key.clone()).or_insert_with(|| Open { room: Room::new(key.1.as_str()), sockets: HashMap::new() });
        // Only a room with people in it refuses, so a new one is never left empty.
        open.room.open(socket, user.as_str(), name, edits, now_ms())?;
        let (tx, rx) = mpsc::channel(WAITING);
        open.sockets.insert(socket, tx);
        *all.each.entry(user.clone()).or_default() += 1;
        Ok((Seat { hub: self.clone(), key, socket, user: user.clone() }, rx))
    }
}

impl Hub {
    /// The course was saved, with everyone's edits up to `with`, or without.
    pub fn saved(&self, tenant: &Id, course: &Id, revision: u64, with: Option<(Position, String)>) {
        if let Some(open) = self.rooms().rooms.get_mut(&(tenant.clone(), course.clone())) {
            let (with, digest) = with.unzip();
            let out = open.room.was_saved(revision, with, digest, now_ms());
            open.deliver(out);
        }
    }

    fn found(&self, key: &Key, revision: u64) {
        if let Some(open) = self.rooms().rooms.get_mut(key) {
            let out = open.room.found(revision, now_ms());
            open.deliver(out);
        }
    }
}

/// A connection's place in its room, given up when dropped.
struct Seat {
    hub: Arc<Hub>,
    key: Key,
    socket: u64,
    user: Id,
}

impl Seat {
    fn receive(&self, text: &str) -> Result<(), Closing> {
        // Before anyone else has to wait.
        let said = Said::read(text);
        let mut all = self.hub.rooms();
        let Some(open) = all.rooms.get_mut(&self.key) else { return Ok(()) };
        let out = open.room.hear(self.socket, said, now_ms())?;
        open.deliver(out);
        Ok(())
    }

    fn tick(&self) {
        if let Some(open) = self.hub.rooms().rooms.get_mut(&self.key) {
            let out = open.room.tick(now_ms());
            open.deliver(out);
        }
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut all = self.hub.rooms();
        if let Some(open) = all.rooms.get_mut(&self.key) {
            open.sockets.remove(&self.socket);
            if open.room.close(self.socket, now_ms()).0 {
                all.rooms.remove(&self.key);
            }
        }
        if let Some(n) = all.each.get_mut(&self.user) {
            *n -= 1;
            if *n == 0 {
                all.each.remove(&self.user);
            }
        }
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Whether a page may connect. Browsers send the session cookie along with
/// a WebSocket whichever page opens it, and no rule about reading answers
/// from other sites holds for one, so the page has to be this server's own.
/// A program that isn't a browser sends no origin.
fn own_page(headers: &HeaderMap, public_url: &str) -> bool {
    let Some(origin) = headers.get(ORIGIN) else { return true };
    let Ok(origin) = origin.to_str() else { return false };
    let host = headers.get(HOST).and_then(|h| h.to_str().ok());
    let authority = origin.strip_prefix("https://").or_else(|| origin.strip_prefix("http://"));
    let public = public_url.match_indices('/').nth(2).map_or(public_url, |(i, _)| &public_url[..i]);
    origin.eq_ignore_ascii_case(public) || authority.zip(host).is_some_and(|(a, h)| a.eq_ignore_ascii_case(h))
}

pub async fn join(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course)): Path<(Id, Id)>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> ApiResult<Response> {
    if !own_page(&headers, &s.config.public_url) {
        return Err(ApiError::Forbidden("another site's page can't connect"));
    }
    // Whoever comes is told all there is, so not over and over.
    s.limits.live(authed.user.id.as_str())?;
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    if s.db.course_revision(&tenant, &course).await?.is_none() {
        return Err(ApiError::NotFound);
    }
    Ok(ws.max_message_size(MAX_MESSAGE).max_frame_size(MAX_MESSAGE).on_upgrade(move |ws| attend(s, authed, (tenant, course), ws)))
}

async fn attend(s: AppState, authed: Authed, key: Key, mut ws: WebSocket) {
    if let Err(Closing(code, reason)) = stay(&s, &authed, key, &mut ws).await {
        send(&mut ws, Message::Close(Some(CloseFrame { code, reason: reason.into() }))).await;
    }
}

/// Whether it went. One that reads nothing would otherwise hold its messages,
/// and its place in the room, for as long as it likes.
pub async fn send(ws: &mut WebSocket, message: Message) -> bool {
    matches!(tokio::time::timeout(SLOW, ws.send(message)).await, Ok(Ok(())))
}

/// Until the connection ends; `Err` when it is the server that ends it.
async fn stay(s: &AppState, authed: &Authed, key: Key, ws: &mut WebSocket) -> Result<(), Closing> {
    let edits = |r: &ApiResult<Role>| r.as_ref().is_ok_and(|r| r.allows(Permission::EditCourses));
    let may_edit = edits(&authed.require(s, &key.0, Permission::ViewCourses).await);
    let (seat, mut queue) = s.live.open(key.clone(), &authed.user.id, &authed.user.name, may_edit)?;
    // Asked with the seat taken, so that a save after this is told to the room.
    match s.db.course_revision(&key.0, &key.1).await {
        Ok(Some(revision)) => s.live.found(&key, revision),
        _ => return Err(Closing(close::OVERLOADED, "the course can't be read now")),
    }
    let (mut tick, mut ping, mut recheck) = (interval(Duration::from_secs(1)), interval(PING), interval(RECHECK));
    recheck.reset();
    let mut heard = Instant::now();
    loop {
        tokio::select! {
            said = ws.recv() => {
                heard = Instant::now();
                match said {
                    Some(Ok(Message::Text(text))) => seat.receive(text.as_str())?,
                    Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Binary(_))) => {}
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return Ok(()),
                }
            }
            next = queue.recv() => {
                let text = next.ok_or(Closing(close::OVERLOADED, "reading too slowly"))?;
                if !send(ws, Message::Text(text.as_ref().into())).await {
                    return Ok(());
                }
            }
            _ = tick.tick() => seat.tick(),
            _ = ping.tick() => {
                if heard.elapsed() > SILENT || !send(ws, Message::Ping(Default::default())).await {
                    return Ok(());
                }
            }
            _ = recheck.tick() => {
                // Signed out, removed from the organisation, or the course is
                // deleted. A database that can't be asked just now is no reason to go.
                let role = authed.require(s, &key.0, Permission::ViewCourses).await;
                let gone = matches!(authed.still(s).await, Err(ApiError::Unauthorized))
                    || matches!(role, Err(ApiError::NotFound | ApiError::Forbidden(_)))
                    || matches!(s.db.course_revision(&key.0, &key.1).await, Ok(None));
                if gone {
                    return Err(Closing(close::AUTH, "no longer has access"));
                }
                if role.is_ok() && edits(&role) != may_edit {
                    return Err(Closing(close::OVERLOADED, "connect again with the new role"));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_servers_own_pages_connect() {
        let ask = |origin: Option<&str>, host: &str| {
            let mut h = HeaderMap::new();
            h.insert(HOST, host.parse().unwrap());
            if let Some(o) = origin {
                h.insert(ORIGIN, o.parse().unwrap());
            }
            own_page(&h, "https://sc.example/")
        };
        assert!(ask(Some("http://localhost:8080"), "localhost:8080"));
        assert!(ask(Some("https://sc.example"), "inner:8080"), "behind a proxy that changes the host");
        assert!(ask(None, "sc.example"), "not a browser");
        for other in ["https://evil.example", "null", "http://localhost:9090", "https://sc.example.evil.example", "localhost:8080"] {
            assert!(!ask(Some(other), "localhost:8080"), "{other}");
        }
    }

    #[test]
    fn a_seat_given_up_leaves_nothing_behind() {
        let hub = Arc::new(Hub::default());
        let (course, user) = (Id::new(), Id::new());
        let key = |c: &Id| (Id::try_from("t".to_owned()).unwrap_or_else(|_| c.clone()), c.clone());
        let first = hub.open(key(&course), &user, "Ana", true).ok().unwrap();
        let more: Vec<_> = (1..MAX_EACH).map(|_| hub.open(key(&Id::new()), &user, "Ana", true).ok().unwrap()).collect();
        assert!(hub.open(key(&Id::new()), &user, "Ana", true).is_err());
        drop((first, more));
        let all = hub.rooms();
        assert!(all.rooms.is_empty() && all.each.is_empty());
    }
}
