//! Live sessions: a trainer takes a class through a course that is shared by
//! link (`scormcraft_session::Session` has the rules).
//!
//! A session has two addresses, both under `/play/`: one with a short code,
//! for learners to type, and the trainer's own, with a long token. Each is the
//! same walled-off page as a shared course (see `publish`), so whoever is in it
//! is known by the address they opened and by nothing else: no cookie goes
//! with the connection, which any page that knows the address may open.
//! A learner an LMS sent is asked to join the session of the course, if one is on.
//!
//! Nothing here is saved: a server that restarts ends its sessions.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::header::LOCATION;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use scormcraft_api::{SessionInfo, JOIN_PATH, PLAY_PATH};
use scormcraft_auth::Permission;
use scormcraft_core::Id;
use scormcraft_session::{close, Closing, Out, Role, Say, Session, MAX_MESSAGE};
use scormcraft_store::{PublicationStore, UserStore};
use tokio::sync::mpsc;
use tokio::time::{interval, Instant};

use crate::auth::Authed;
use crate::error::{ApiError, ApiPath as Path, ApiResult};
use crate::limit::ClientIp;
use crate::live::{now_ms, send, PING, RECHECK, SILENT, WAITING};
use crate::AppState;

/// Sessions one person may have running, an organisation, and all of a server's.
const MAX_EACH: usize = 5;
const MAX_TENANT: usize = 100;
const MAX_ALL: usize = 500;
/// What a code is made of: nothing that is easily taken for something else.
const LETTERS: &[u8; 31] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
const CODE: usize = 8;

struct Running {
    tenant: Id,
    course: Id,
    user: Id,
    /// The trainer's address.
    token: String,
    session: Session,
    sockets: HashMap<u64, mpsc::Sender<Arc<str>>>,
}

impl Running {
    fn deliver(&mut self, out: Vec<Out>) {
        for (to, tell) in out {
            let text: Arc<str> = serde_json::to_string(&tell).expect("a message is JSON").into();
            for socket in self.session.reach(to) {
                // One that reads too slowly to keep up has to connect again.
                if self.sockets.get(&socket).is_some_and(|tx| tx.try_send(text.clone()).is_err()) {
                    self.sockets.remove(&socket);
                }
            }
        }
    }
}

#[derive(Default)]
struct All {
    next: u64,
    /// By the learners' code.
    running: HashMap<String, Running>,
    /// The code of each trainer's address.
    trainers: HashMap<String, String>,
}

impl All {
    fn sweep(&mut self) {
        let now = now_ms();
        self.running.retain(|_, r| !r.session.is_over(now));
        self.trainers.retain(|_, code| self.running.contains_key(code));
    }
}

/// Every session that is on.
#[derive(Default)]
pub struct Sessions(Mutex<All>);

/// What an address under `/play/` opens in a session.
pub struct Opened {
    pub code: String,
    pub tenant: Id,
    pub course: Id,
    pub trainer: bool,
}

fn is_code(token: &str) -> bool {
    token.len() == CODE && token.bytes().all(|b| LETTERS.contains(&b))
}

/// What someone typed, as a code.
fn typed(code: &str) -> String {
    code.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect()
}

fn new_code(taken: impl Fn(&str) -> bool) -> String {
    loop {
        // Far more bytes than letters are needed, so that each is as likely as the next.
        let random = scormcraft_auth::new_session_token().into_bytes();
        let code: String = random
            .chunks(8)
            .take(CODE)
            .map(|c| {
                let n = c.iter().fold(0u32, |n, b| (n << 4) | (*b as char).to_digit(16).unwrap_or_default());
                LETTERS[n as usize % LETTERS.len()] as char
            })
            .collect();
        if !taken(&code) {
            return code;
        }
    }
}

impl Sessions {
    fn all(&self) -> MutexGuard<'_, All> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn start(&self, tenant: Id, course: Id, user: Id) -> ApiResult<SessionInfo> {
        let mut all = self.all();
        all.sweep();
        // Asked again, as when the page was loaded again: the same one.
        let theirs: Vec<_> = all.running.iter().filter(|(_, r)| r.user == user).collect();
        if let Some((code, r)) = theirs.iter().find(|(_, r)| (&r.tenant, &r.course) == (&tenant, &course)) {
            return Ok(info(code, &r.token));
        }
        let tenants = all.running.values().filter(|r| r.tenant == tenant).count();
        if theirs.len() >= MAX_EACH || tenants >= MAX_TENANT || all.running.len() >= MAX_ALL {
            return Err(ApiError::invalid("course", "too many live sessions are on; end one first"));
        }
        let (code, token) = (new_code(|c| all.running.contains_key(c)), scormcraft_auth::new_session_token());
        let made = info(&code, &token);
        all.trainers.insert(token.clone(), code.clone());
        let session = Session::new(&code, now_ms());
        all.running.insert(code, Running { tenant, course, user, token, session, sockets: HashMap::new() });
        Ok(made)
    }

    /// The session at an address, a learner's or a trainer's.
    pub fn at(&self, token: &str) -> Option<Opened> {
        let mut all = self.all();
        all.sweep();
        let (code, trainer) = match all.trainers.get(token) {
            Some(code) => (code.clone(), true),
            None => (token.to_owned(), false),
        };
        let r = all.running.get(&code)?;
        Some(Opened { code, tenant: r.tenant.clone(), course: r.course.clone(), trainer })
    }

    /// The code of a course's newest session, for learners an LMS sends.
    pub fn of_course(&self, tenant: &Id, course: &Id) -> Option<String> {
        let mut all = self.all();
        all.sweep();
        all.running.iter().filter(|(_, r)| (&r.tenant, &r.course) == (tenant, course)).max_by_key(|(_, r)| r.session.began()).map(|(code, _)| code.clone())
    }

    fn open(self: &Arc<Self>, code: &str, role: Role) -> Result<(Seat, mpsc::Receiver<Arc<str>>), Closing> {
        let mut all = self.all();
        all.next += 1;
        let socket = all.next;
        let r = all.running.get_mut(code).ok_or(Closing(close::OVER, "the session is over"))?;
        let out = r.session.open(socket, role, now_ms())?;
        let (tx, rx) = mpsc::channel(WAITING);
        r.sockets.insert(socket, tx);
        r.deliver(out);
        Ok((Seat { sessions: self.clone(), code: code.to_owned(), socket }, rx))
    }

    /// Stop one whose trainer may no longer lead it.
    fn stop(&self, code: &str) {
        self.all().running.remove(code);
    }
}

fn info(code: &str, token: &str) -> SessionInfo {
    SessionInfo { code: code.into(), path: format!("{PLAY_PATH}{code}/"), trainer_path: format!("{PLAY_PATH}{token}/") }
}

/// A connection's place in its session, given up when dropped.
struct Seat {
    sessions: Arc<Sessions>,
    code: String,
    socket: u64,
}

impl Seat {
    fn receive(&self, text: &str) -> Result<(), Closing> {
        let say: Say = serde_json::from_str(text).map_err(|_| Closing(close::VIOLATION, "malformed message"))?;
        let mut all = self.sessions.all();
        let r = all.running.get_mut(&self.code).ok_or(Closing(close::OVER, "the session is over"))?;
        let out = r.session.hear(self.socket, say, now_ms())?;
        r.deliver(out);
        r.session.stays(self.socket, now_ms())
    }

    fn tick(&self) -> Result<(), Closing> {
        let mut all = self.sessions.all();
        let r = all.running.get_mut(&self.code).ok_or(Closing(close::OVER, "the session is over"))?;
        let out = r.session.tick(now_ms());
        r.deliver(out);
        r.session.stays(self.socket, now_ms())
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        if let Some(r) = self.sessions.all().running.get_mut(&self.code) {
            r.sockets.remove(&self.socket);
            let out = r.session.close(self.socket, now_ms());
            r.deliver(out);
        }
    }
}

/// Start a session of a course that is shared by link. Whoever started one
/// already gets that one.
pub async fn start(State(s): State<AppState>, authed: Authed, Path((tenant, course)): Path<(Id, Id)>) -> ApiResult<Json<SessionInfo>> {
    authed.require(&s, &tenant, Permission::Publish).await?;
    if s.db.publication(&tenant, &course).await?.is_none() {
        return Err(ApiError::invalid("course", "share the course by link first"));
    }
    s.sessions.start(tenant, course, authed.user.id).map(Json)
}

#[derive(serde::Deserialize)]
pub struct JoinQuery {
    #[serde(default)]
    code: String,
}

/// Where learners type the code.
pub async fn join(State(s): State<AppState>, ClientIp(ip): ClientIp, Query(q): Query<JoinQuery>) -> Response {
    let code = typed(&q.code);
    let mut wrong = !code.is_empty();
    if is_code(&code) {
        match find(&s, &ip, &code) {
            Ok(Some(_)) => {
                let to = HeaderValue::from_str(&format!("{PLAY_PATH}{code}/")).expect("letters and digits");
                return (StatusCode::SEE_OTHER, [(LOCATION, to)]).into_response();
            }
            Ok(None) => {}
            Err(e) => return e.into_response(),
        }
    } else if code.len() > CODE {
        wrong = true;
    }
    let note = if wrong { "<p role=\"alert\" style=\"color:#b42318\">There is no session with that code. Check it with your trainer.</p>" } else { "" };
    crate::publish::html(
        StatusCode::OK,
        format!(
            "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>Join a live session</title>\
             <style>:root{{color-scheme:light dark}}body{{font:18px/1.5 system-ui,sans-serif;margin:15vh auto;max-width:22em;padding:0 1em}}h1{{font-size:1.4em}}\
             input,button{{font:inherit;box-sizing:border-box;width:100%;padding:.6em;border-radius:8px;border:1px solid #777}}\
             input{{text-transform:uppercase;letter-spacing:.3em;text-align:center;margin:.3em 0 .8em}}button{{background:#1d4ed8;border-color:#1d4ed8;color:#fff;cursor:pointer}}</style>\
             <body><h1>Join a live session</h1>{note}<form action=\"{JOIN_PATH}\"><label for=\"code\">The code your trainer gave you</label>\
             <input id=\"code\" name=\"code\" required maxlength=\"12\" autocomplete=\"off\" autocapitalize=\"characters\" spellcheck=\"false\" autofocus>\
             <button>Join</button></form></body></html>"
        ),
    )
}

/// The session at an address. An address that guesses codes runs out of guesses.
pub fn find(s: &AppState, ip: &str, token: &str) -> ApiResult<Option<Opened>> {
    let guess = is_code(token);
    if guess {
        s.limits.code_ip.take(ip)?;
    }
    let found = s.sessions.at(token);
    if guess && found.is_some() {
        s.limits.code_ip.give_back(ip);
    }
    Ok(found)
}

/// The connection of a player: who it is comes from the address.
pub async fn connect(State(s): State<AppState>, ClientIp(ip): ClientIp, Path(token): Path<String>, ws: WebSocketUpgrade) -> ApiResult<Response> {
    s.limits.play(&ip)?;
    let (code, role) = match find(&s, &ip, &token)? {
        Some(o) => (o.code, if o.trainer { Role::Trainer } else { Role::Guest }),
        None => {
            let l = crate::publish::learner(&s, &token).await?.ok_or(ApiError::NotFound)?;
            let code = s.sessions.of_course(&l.tenant_id, &l.course_id).ok_or(ApiError::NotFound)?;
            let role = match l.learner {
                Some(id) => Role::Known { key: format!("{} {id}", l.platform_id), name: l.name },
                None => Role::Guest,
            };
            (code, role)
        }
    };
    Ok(ws.max_message_size(MAX_MESSAGE).max_frame_size(MAX_MESSAGE).on_upgrade(move |ws| attend(s, code, role, ws)))
}

async fn attend(s: AppState, code: String, role: Role, mut ws: WebSocket) {
    if let Err(Closing(code, reason)) = stay(&s, &code, role, &mut ws).await {
        send(&mut ws, Message::Close(Some(CloseFrame { code, reason: reason.into() }))).await;
    }
}

/// Whether whoever started a session may still lead it, and the course is
/// still shared. A database that can't be asked just now is no reason to stop.
async fn may_go_on(s: &AppState, code: &str) -> bool {
    let Some((tenant, course, user)) = s.sessions.all().running.get(code).map(|r| (r.tenant.clone(), r.course.clone(), r.user.clone())) else { return false };
    let member = match s.db.member_access(&tenant, &user).await {
        Ok(m) => m.is_some_and(|(role, suspended)| !suspended && role.allows(Permission::Publish)),
        Err(_) => true,
    };
    member && !matches!(s.db.publication(&tenant, &course).await, Ok(None))
}

/// Until the connection ends; `Err` when it is the server that ends it.
async fn stay(s: &AppState, code: &str, role: Role, ws: &mut WebSocket) -> Result<(), Closing> {
    let trainer = role == Role::Trainer;
    let (seat, mut queue) = s.sessions.open(code, role)?;
    let (mut tick, mut ping, mut recheck) = (interval(Duration::from_secs(1)), interval(PING), interval(RECHECK));
    recheck.reset();
    let mut heard = Instant::now();
    loop {
        tokio::select! {
            said = ws.recv() => {
                heard = Instant::now();
                match said {
                    Some(Ok(Message::Text(text))) => seat.receive(text.as_str())?,
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                    Some(Ok(Message::Binary(_))) => return Err(Closing(close::VIOLATION, "malformed message")),
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return Ok(()),
                }
            }
            next = queue.recv() => {
                // The session may have ended meanwhile, which is worth saying.
                let Some(text) = next else {
                    seat.tick()?;
                    return Err(Closing(close::FULL, "reading too slowly"));
                };
                if !send(ws, Message::Text(text.as_ref().into())).await {
                    return Ok(());
                }
            }
            _ = tick.tick() => seat.tick()?,
            _ = ping.tick() => {
                if heard.elapsed() > SILENT || !send(ws, Message::Ping(Default::default())).await {
                    return Ok(());
                }
            }
            _ = recheck.tick(), if trainer => {
                if !may_go_on(s, code).await {
                    s.sessions.stop(code);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_easy_to_type() {
        let code = new_code(|_| false);
        assert!(is_code(&code), "{code}");
        assert_eq!(typed(&format!(" {}-{} ", code[..3].to_lowercase(), &code[3..])), code);
        assert!(!is_code("ABC10OXY") && !is_code("ABCDEFG"));
    }

    #[test]
    fn a_session_is_found_by_both_addresses_until_it_ends() {
        let all = Arc::new(Sessions::default());
        let (tenant, course, user) = (Id::new(), Id::new(), Id::new());
        let i = all.start(tenant.clone(), course.clone(), user.clone()).unwrap();
        assert_eq!(all.start(tenant.clone(), course.clone(), user.clone()).unwrap(), i, "the same one again");
        let token = i.trainer_path.trim_start_matches(PLAY_PATH).trim_end_matches('/').to_owned();
        assert!(all.at(&token).unwrap().trainer && !all.at(&i.code).unwrap().trainer);
        assert_eq!(all.of_course(&tenant, &course).as_ref(), Some(&i.code));
        for _ in 1..MAX_EACH {
            all.start(tenant.clone(), Id::new(), user.clone()).unwrap();
        }
        assert!(all.start(tenant.clone(), Id::new(), user).is_err());

        for n in MAX_EACH..MAX_TENANT {
            assert!(all.start(tenant.clone(), Id::new(), Id::new()).is_ok(), "{n}");
        }
        assert!(all.start(tenant, Id::new(), Id::new()).is_err(), "as many as one organisation may have");
        let other = all.start(Id::new(), Id::new(), Id::new()).unwrap();
        all.stop(&other.code);

        let (seat, _rx) = all.open(&i.code, Role::Trainer).unwrap();
        assert!(seat.receive("{}").is_err());
        assert_eq!(seat.receive(r#"{"type":"end"}"#).unwrap_err().0, close::OVER);
        assert!(all.at(&token).is_none() && all.at(&i.code).is_none() && all.all().trainers.len() == MAX_TENANT - 1);
    }
}
