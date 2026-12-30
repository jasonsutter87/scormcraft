//! A trainer and learners in a live session, over real connections.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use scormcraft_core::access::Role;
use scormcraft_core::Id;
use scormcraft_server::{app, serve, AppState, Config, ServeConfig, Signup};
use scormcraft_store::{CourseStore, Database, LocalBlobStore, NewVersion, PublicationStore, UserStore};
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Server {
    addr: std::net::SocketAddr,
    db: Database,
    _files: tempfile::TempDir,
}

impl Server {
    async fn new() -> Self {
        let db = Database::in_memory().await.unwrap();
        let files = tempfile::tempdir().unwrap();
        let player = files.path().join("player");
        std::fs::create_dir(&player).unwrap();
        std::fs::write(player.join("index.html"), "<html><head></head><body></body></html>").unwrap();
        let config = Config { signup: Signup::Open, player_dir: Some(player), ..Config::default() };
        let state = AppState::new(db.clone(), Arc::new(LocalBlobStore::new(files.path().join("media"))), config).with_builtin_packs(vec![]);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(serve(listener, app(state), ServeConfig::default()));
        Self { addr, db, _files: files }
    }

    /// The status, and the body or where it sends one.
    async fn ask(&self, method: &'static str, path: &str, token: &str, body: Option<Value>) -> (u16, String) {
        let (url, token) = (format!("http://{}{path}", self.addr), token.to_owned());
        let asked = move || {
            let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).max_redirects(0).build().into();
            let mut res = match method {
                "GET" => agent.get(url).call().unwrap(),
                _ => agent.post(url).header("authorization", format!("Bearer {token}")).header("content-type", "application/json").send(body.unwrap_or(json!({})).to_string()).unwrap(),
            };
            let to = res.headers().get("location").map(|l| l.to_str().unwrap().to_owned());
            (res.status().as_u16(), to.unwrap_or_else(|| res.body_mut().read_to_string().unwrap()))
        };
        tokio::task::spawn_blocking(asked).await.unwrap()
    }

    async fn person(&self, name: &str) -> (Id, String, Id) {
        let body = json!({"email": format!("{name}@example.com"), "password": "correct horse battery", "name": name, "organization": name});
        let v: Value = serde_json::from_str(&self.ask("POST", "/api/v1/auth/signup", "", Some(body)).await.1).unwrap();
        let id = |v: &Value| Id::try_from(v.as_str().unwrap().to_owned()).unwrap();
        (id(&v["me"]["user"]["id"]), v["token"].as_str().unwrap().into(), id(&v["me"]["tenants"][0]["id"]))
    }

    async fn connect(&self, path: &str) -> Result<Socket, u16> {
        match connect_async(format!("ws://{}{path}live", self.addr)).await {
            Ok((ws, _)) => Ok(ws),
            Err(Error::Http(res)) => Err(res.status().as_u16()),
            Err(e) => panic!("{e}"),
        }
    }
}

async fn say(ws: &mut Socket, what: Value) {
    ws.send(Message::text(what.to_string())).await.unwrap();
}

/// What is told next, or the code the server closed with.
async fn next(ws: &mut Socket) -> Result<Value, u16> {
    loop {
        match tokio::time::timeout(Duration::from_secs(10), ws.next()).await.expect("nothing came").expect("ended").unwrap() {
            Message::Text(t) => return Ok(serde_json::from_str(&t).unwrap()),
            Message::Close(c) => return Err(c.expect("a code").code.into()),
            _ => {}
        }
    }
}

#[tokio::test]
async fn a_class_follows_its_trainer() {
    let s = Server::new().await;
    let (ana, token, tenant) = s.person("ana").await;
    let (_, stranger, _) = s.person("eve").await;
    let course: Value = serde_json::from_str(include_str!("../../../examples/courses/hiking-safety.json")).unwrap();
    let course = s.db.create_course(&tenant, serde_json::from_value(course).unwrap(), None).await.unwrap().id;
    let api = format!("/api/v1/tenants/{tenant}/courses/{course}/session");

    assert_eq!(s.ask("POST", &api, &token, None).await.0, 422, "not shared yet");
    let shared = s.db.publish(&tenant, &course, &NewVersion { revision: 1, media: &[], scored: false }, &"f".repeat(64), &ana).await.unwrap();
    assert_eq!(s.ask("POST", &api, "", None).await.0, 401);
    assert_eq!(s.ask("POST", &api, &stranger, None).await.0, 404);
    let (status, made) = s.ask("POST", &api, &token, None).await;
    assert_eq!(status, 200, "{made}");
    let made: Value = serde_json::from_str(&made).unwrap();
    let (code, path, lead) = (made["code"].as_str().unwrap(), made["path"].as_str().unwrap(), made["trainerPath"].as_str().unwrap());

    // The three pages know what they are, and only the learners' is guessable.
    let role = |page: &str| page.split("scormcraft-live-role\" content=\"").nth(1).map(|r| r.split('"').next().unwrap().to_owned());
    assert_eq!(role(&s.ask("GET", path, "", None).await.1).as_deref(), Some("learner"));
    assert_eq!(role(&s.ask("GET", lead, "", None).await.1).as_deref(), Some("trainer"));
    assert_eq!(role(&s.ask("GET", &format!("/play/{}/", shared.token), "", None).await.1), None);
    assert_eq!(s.ask("GET", &format!("/join?code=+{}+", code.to_lowercase()), "", None).await, (303, path.to_owned()));
    let wrong = s.ask("GET", "/join?code=%3Cb%3E", "", None).await;
    assert!(wrong.0 == 200 && wrong.1.contains("no session with that code") && !wrong.1.contains("<b>"));

    let mut bo = s.connect(path).await.unwrap();
    say(&mut bo, json!({"type": "join", "name": "Bo"})).await;
    let hi = next(&mut bo).await.unwrap();
    assert_eq!((&hi["name"], &hi["follow"], &hi["led"], &hi["slide"]), (&json!("Bo"), &json!(true), &json!(false), &json!(null)));

    let mut trainer = s.connect(lead).await.unwrap();
    assert_eq!(next(&mut trainer).await.unwrap()["type"], "welcome");
    assert_eq!(next(&mut trainer).await.unwrap()["people"][0]["name"], "Bo");
    assert_eq!(next(&mut bo).await.unwrap()["led"], json!(true));
    say(&mut trainer, json!({"type": "at", "slide": "slide-x", "done": false})).await;
    assert_eq!(next(&mut bo).await.unwrap(), json!({"type": "lead", "slide": "slide-x", "follow": true, "led": true, "round": null}));
    say(&mut bo, json!({"type": "at", "slide": "slide-x", "done": true})).await;
    loop {
        let class = next(&mut trainer).await.unwrap();
        if class["people"][0]["done"] == json!(true) {
            break;
        }
    }

    // A learner who gives themselves the trainer's words is shown the door.
    let mut cy = s.connect(path).await.unwrap();
    say(&mut cy, json!({"type": "join", "name": "Cy"})).await;
    next(&mut cy).await.unwrap();
    say(&mut cy, json!({"type": "end"})).await;
    assert_eq!(next(&mut cy).await, Err(4001));

    say(&mut trainer, json!({"type": "end"})).await;
    let end = loop {
        if let Err(code) = next(&mut bo).await {
            break code;
        }
    };
    assert_eq!(end, 4010);
    assert_eq!(s.connect(path).await.err(), Some(404));
    assert_eq!(s.ask("GET", path, "", None).await.0, 404);
}

#[tokio::test]
async fn a_viewer_cannot_start_one_and_guessing_codes_is_slow() {
    let s = Server::new().await;
    let (ana, _, tenant) = s.person("ana").await;
    let (bo, token, _) = s.person("bo").await;
    s.db.add_member(&tenant, &bo, Role::Viewer).await.unwrap();
    let course: Value = serde_json::from_str(include_str!("../../../examples/courses/hiking-safety.json")).unwrap();
    let course = s.db.create_course(&tenant, serde_json::from_value(course).unwrap(), None).await.unwrap().id;
    s.db.publish(&tenant, &course, &NewVersion { revision: 1, media: &[], scored: false }, &"f".repeat(64), &ana).await.unwrap();
    assert_eq!(s.ask("POST", &format!("/api/v1/tenants/{tenant}/courses/{course}/session"), &token, None).await.0, 403);

    let mut refused = 0;
    for _ in 0..130 {
        refused += u32::from(s.ask("GET", "/play/ABCD2345/", "", None).await.0 == 429);
    }
    assert!(refused >= 5, "{refused}");
    assert_ne!(s.ask("GET", &format!("/play/{}/", "f".repeat(64)), "", None).await.0, 429, "only codes");
}
