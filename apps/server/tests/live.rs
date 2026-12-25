//! Two people in one course, over real connections.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use scormcraft_core::Id;
use scormcraft_server::{app, serve, AppState, Config, ServeConfig, Signup};
use scormcraft_store::{CourseStore, Database, LocalBlobStore, UserStore};
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Error, Message};
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Server {
    addr: std::net::SocketAddr,
    db: Database,
    tenant: Id,
    course: Id,
    _media: tempfile::TempDir,
}

/// Someone with an account: their id and session token.
struct Who {
    id: Id,
    token: String,
}

impl Server {
    async fn new() -> (Self, Who) {
        let db = Database::in_memory().await.unwrap();
        let media = tempfile::tempdir().unwrap();
        let config = Config { signup: Signup::Open, ..Config::default() };
        let state = AppState::new(db.clone(), Arc::new(LocalBlobStore::new(media.path())), config).with_builtin_packs(vec![]);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        // The studio's real way in, which has to let a connection change protocol.
        tokio::spawn(serve(listener, app(state), ServeConfig::default()));
        let mut s = Self { addr, db, tenant: Id::new(), course: Id::new(), _media: media };
        let ana = s.person("Ana").await;
        s.tenant = s.db.memberships(&ana.id).await.unwrap()[0].tenant.id.clone();
        let course: Value = serde_json::from_str(include_str!("../../../examples/courses/hiking-safety.json")).unwrap();
        s.course = s.db.create_course(&s.tenant, serde_json::from_value(course).unwrap(), None).await.unwrap().id;
        (s, ana)
    }

    async fn person(&self, name: &str) -> Who {
        let body = json!({"email": format!("{}@example.com", name.to_lowercase()), "password": "correct horse battery", "name": name, "organization": name}).to_string();
        let url = format!("http://{}/api/v1/auth/signup", self.addr);
        let text = tokio::task::spawn_blocking(move || {
            ureq::post(url).header("content-type", "application/json").send(body).unwrap().body_mut().read_to_string().unwrap()
        });
        let v: Value = serde_json::from_str(&text.await.unwrap()).unwrap();
        Who { id: Id::try_from(v["me"]["user"]["id"].as_str().unwrap().to_owned()).unwrap(), token: v["token"].as_str().unwrap().into() }
    }

    async fn connect(&self, who: &Who, origin: Option<&str>) -> Result<Socket, u16> {
        let url = format!("ws://{}/api/v1/tenants/{}/courses/{}/live", self.addr, self.tenant, self.course);
        let mut req = url.into_client_request().unwrap();
        req.headers_mut().insert("cookie", format!("{}={}", scormcraft_api::SESSION_COOKIE, who.token).parse().unwrap());
        if let Some(o) = origin {
            req.headers_mut().insert("origin", o.parse().unwrap());
        }
        match connect_async(req).await {
            Ok((ws, _)) => Ok(ws),
            Err(Error::Http(res)) => Err(res.status().as_u16()),
            Err(e) => panic!("{e}"),
        }
    }

    async fn say(&self, ws: &mut Socket, from: &Who, kind: &str, payload: Value) {
        let m = json!({"proto": "partyparrot", "v": 1, "type": kind, "id": "x", "room": self.course, "from": from.id, "t": [0, "2026-01-01T00:00:00.000Z"], "payload": payload});
        ws.send(Message::text(m.to_string())).await.unwrap();
    }
}

/// The next message of the protocol, or the code the server closed with.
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
async fn two_people_see_each_other() {
    let (s, ana) = Server::new().await;
    let bo = s.person("Bo").await;
    let page = format!("http://{}", s.addr);
    assert_eq!(s.connect(&bo, Some(&page)).await.err(), Some(404), "not in the organisation");
    s.db.add_member(&s.tenant, &bo.id, scormcraft_core::access::Role::Viewer).await.unwrap();
    assert_eq!(s.connect(&ana, Some("https://evil.example")).await.err(), Some(403));
    assert_eq!(s.connect(&Who { id: ana.id.clone(), token: "0".repeat(64) }, None).await.err(), Some(401));

    let mut a = s.connect(&ana, Some(&page)).await.unwrap();
    s.say(&mut a, &ana, "hello", json!({})).await;
    assert_eq!(next(&mut a).await.unwrap()["payload"]["users"], json!([]));
    let mut b = s.connect(&bo, None).await.unwrap();
    s.say(&mut b, &bo, "hello", json!({"displayName": "Ana"})).await;
    let welcome = next(&mut b).await.unwrap();
    assert_eq!((&welcome["payload"]["self"]["displayName"], &welcome["payload"]["users"][0]["displayName"]), (&json!("Bo"), &json!("Ana")));
    assert!(!welcome.to_string().contains("example.com"), "no one's email");
    assert_eq!(next(&mut a).await.unwrap()["payload"]["joined"], json!(true));

    s.say(&mut a, &ana, "view", json!({"viewing": "slide-1"})).await;
    s.say(&mut a, &ana, "cursor", json!({"x": 0.5, "y": 0.5})).await;
    assert_eq!(next(&mut b).await.unwrap()["payload"]["viewing"], json!("slide-1"));
    assert_eq!(next(&mut b).await.unwrap()["type"], json!("cursor"));

    // Leaving is told after a few seconds, in case it was a reload.
    drop(a);
    assert_eq!(next(&mut b).await.unwrap()["payload"]["joined"], json!(false));

    // Speaking as someone else ends the connection.
    s.say(&mut b, &ana, "cursor", json!({"x": 0, "y": 0})).await;
    assert_eq!(next(&mut b).await, Err(4003));
}

/// The next message of one kind, past the others.
async fn next_of(ws: &mut Socket, kind: &str) -> Value {
    loop {
        let m = next(ws).await.unwrap();
        if m["type"] == json!(kind) {
            return m["payload"].clone();
        }
    }
}

impl Server {
    async fn put(&self, who: &Who, revision: u64, course: &Value, with: Option<String>) -> u16 {
        let url = format!("http://{}/api/v1/tenants/{}/courses/{}", self.addr, self.tenant, self.course);
        let body = json!({"revision": revision, "course": course}).to_string();
        let bearer = format!("Bearer {}", who.token);
        tokio::task::spawn_blocking(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
            let mut req = agent.put(url).header("content-type", "application/json").header("authorization", bearer).header("x-scormcraft-csrf", "1");
            if let Some(with) = with {
                req = req.header(scormcraft_api::LIVE_HEADER, with);
            }
            req.send(body).unwrap().status().as_u16()
        })
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn edits_reach_the_others_and_are_saved_together() {
    use scormcraft_core::access::Role;
    let (s, ana) = Server::new().await;
    let (bo, vi) = (s.person("Bo").await, s.person("Vi").await);
    s.db.add_member(&s.tenant, &bo.id, Role::Author).await.unwrap();
    s.db.add_member(&s.tenant, &vi.id, Role::Viewer).await.unwrap();
    let before = s.db.get_course(&s.tenant, &s.course).await.unwrap();
    let mut after = before.course.clone();
    after.scenes[0].slides[0].base.name = "Bo's name".into();
    let slide = after.scenes[0].slides[0].base.id.to_string();
    let patch = scormcraft_edit::Patch::between(&before.course, &after);

    let hello = json!({"revision": before.revision});
    let (mut a, mut b, mut v) = (s.connect(&ana, None).await.unwrap(), s.connect(&bo, None).await.unwrap(), s.connect(&vi, None).await.unwrap());
    let mut at = Value::Null;
    for (ws, who) in [(&mut a, &ana), (&mut b, &bo), (&mut v, &vi)] {
        s.say(ws, who, "hello", hello.clone()).await;
        let welcome = next_of(ws, "welcome").await;
        assert_ne!(welcome["stale"], json!(true));
        at = welcome["at"].clone();
    }

    // Ana holds the slide, so Bo's edit of it is refused until she lets go.
    s.say(&mut a, &ana, "grab", json!({"objects": [slide]})).await;
    assert_eq!(next_of(&mut b, "lock-state").await["locks"][0]["holder"], json!(ana.id));
    s.say(&mut b, &bo, "edit", json!({"id": "b1", "patch": patch})).await;
    let refused = next_of(&mut b, "placed").await;
    assert_eq!((&refused["seq"], &refused["holder"]), (&Value::Null, &json!(ana.id)));
    s.say(&mut a, &ana, "release", json!({"objects": [slide]})).await;
    assert_eq!(next_of(&mut b, "lock-state").await["locks"], json!([]));
    s.say(&mut b, &bo, "edit", json!({"id": "b2", "patch": patch})).await;
    let seq = next_of(&mut b, "placed").await["seq"].as_u64().unwrap();
    for ws in [&mut a, &mut v] {
        assert_eq!(next_of(ws, "edit").await["patch"], serde_json::to_value(&patch).unwrap());
    }

    // Saved with it: everyone hears so, in the same record, and what was saved.
    let digest = scormcraft_live::digest(&after);
    let after = serde_json::to_value(&after).unwrap();
    let log = at["log"].as_str().unwrap().to_owned();
    assert_eq!(s.put(&vi, before.revision, &after, Some(format!("{log}:{seq}"))).await, 403);
    assert_eq!(s.put(&bo, before.revision, &after, Some(format!("{log}:{seq}"))).await, 200);
    for ws in [&mut a, &mut b, &mut v] {
        let saved = next_of(ws, "saved").await;
        assert_eq!((&saved["revision"], &saved["at"]["log"], &saved["at"]["seq"]), (&json!(before.revision + 1), &json!(log), &json!(seq)));
        assert_eq!(saved["digest"], json!(digest));
    }
    // A save of an old copy is still refused, and one without the header begins again.
    assert_eq!(s.put(&ana, before.revision, &after, Some(format!("{log}:{seq}"))).await, 409);
    assert_eq!(s.put(&ana, before.revision + 1, &after, None).await, 200);
    let saved = next_of(&mut b, "saved").await;
    assert_eq!(saved["revision"], json!(before.revision + 2));
    assert_ne!(saved["at"]["log"], json!(log));

    // Someone who may only look can't edit or hold anything.
    s.say(&mut v, &vi, "edit", json!({"id": "v1", "patch": patch})).await;
    s.say(&mut v, &vi, "grab", json!({"objects": [slide]})).await;
    s.say(&mut a, &ana, "cursor", json!({"x": 0.5, "y": 0.5})).await;
    loop {
        let m = next(&mut b).await.unwrap();
        assert!(m["type"] != json!("edit") && m["type"] != json!("lock-state"), "{m}");
        if m["type"] == json!("cursor") {
            break;
        }
    }
}
