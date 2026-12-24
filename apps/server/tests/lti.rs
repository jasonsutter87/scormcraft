//! Connecting an LMS, and every launch that must not open a course. One that
//! does needs a signature, so it is tested in a browser with a pretend LMS
//! (`e2e/tests/lti.spec.ts`).

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use scormcraft_core::{now, Id};
use scormcraft_server::{app, AppState, Config, Signup};
use scormcraft_store::{Database, LocalBlobStore, LtiSession, LtiStore, PublicationStore};
use serde_json::{json, Value};
use tower::ServiceExt;

struct Server {
    app: Router,
    db: Database,
    token: String,
    tenant: String,
    _media: tempfile::TempDir,
}

struct Res {
    status: StatusCode,
    headers: HeaderMap,
    text: String,
}

impl Res {
    fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or(Value::Null)
    }

    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map(|v| v.to_str().unwrap()).unwrap_or_default()
    }
}

const COURSE: &str = "00000001-0000-4000-8000-000000000000";

impl Server {
    async fn new() -> Self {
        let db = Database::in_memory().await.unwrap();
        let media = tempfile::tempdir().unwrap();
        let config = Config { signup: Signup::Open, public_url: "https://sc.example".into(), ..Config::default() };
        let app = app(AppState::new(db.clone(), Arc::new(LocalBlobStore::new(media.path())), config).with_builtin_packs(vec![]));
        let mut s = Self { app, db, token: String::new(), tenant: String::new(), _media: media };
        (s.token, s.tenant) = s.signup("ada@example.com").await;
        s
    }

    async fn signup(&self, email: &str) -> (String, String) {
        let body = json!({ "email": email, "password": "correct horse battery", "name": "Ada", "organization": "Acme" });
        let r = self.api("POST", "/api/v1/auth/signup", "", body).await.json();
        (r["token"].as_str().unwrap().to_owned(), r["me"]["tenants"][0]["id"].as_str().unwrap().to_owned())
    }

    async fn send(&self, req: Request<Body>) -> Res {
        let res = self.app.clone().oneshot(req).await.unwrap();
        let (status, headers) = (res.status(), res.headers().clone());
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        Res { status, headers, text: String::from_utf8_lossy(&bytes).into_owned() }
    }

    async fn api(&self, method: &str, uri: &str, token: &str, body: Value) -> Res {
        let req = Request::builder().method(method).uri(uri).header("content-type", "application/json").header("authorization", format!("Bearer {token}"));
        self.send(req.body(Body::from(body.to_string())).unwrap()).await
    }

    fn at(&self, rest: &str) -> String {
        format!("/api/v1/tenants/{}/lti-platforms{rest}", self.tenant)
    }

    async fn connect(&self) -> String {
        let r = self.api("POST", &self.at(""), &self.token, lms()).await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        r.json()["id"].as_str().unwrap().to_owned()
    }

    async fn get(&self, uri: &str) -> Res {
        self.send(Request::get(uri).body(Body::empty()).unwrap()).await
    }

    /// Start a sign-in: the `state` given out, and the cookie.
    async fn login(&self, platform: &str) -> (String, String) {
        let r = self.get(&format!("/lti/{platform}/login?{LOGIN}")).await;
        assert_eq!(r.status, StatusCode::FOUND, "{}", r.text);
        let cookie = r.header("set-cookie").split(';').next().unwrap().to_owned();
        (asked(&r)["state"].clone(), cookie)
    }

    async fn answer(&self, platform: &str, cookie: &str, body: String) -> Res {
        let req = Request::post(format!("/lti/{platform}/launch")).header("content-type", "application/x-www-form-urlencoded").header("cookie", cookie);
        self.send(req.body(Body::from(body)).unwrap()).await
    }
}

const LOGIN: &str = "iss=https%3A%2F%2Flms.example&login_hint=u%261&target_link_uri=https%3A%2F%2Fsc.example%2Flti%2Fcourse%2Fx&lti_message_hint=m";

fn lms() -> Value {
    json!({
        "name": " Our Moodle ", "issuer": "https://lms.example", "clientId": "tool-1", "deployments": ["1", "1", "2"],
        "loginUrl": "https://lms.example/auth?x=1", "keysUrl": "https://127.0.0.1:1/keys"
    })
}

fn with(name: &str, value: Value) -> Value {
    let mut v = lms();
    v[name] = value;
    v
}

/// What the LMS is asked.
fn asked(r: &Res) -> HashMap<String, String> {
    let query = r.header("location").split_once('?').unwrap().1;
    form_urlencoded::parse(query.as_bytes()).into_owned().collect()
}

#[tokio::test]
async fn only_people_who_manage_the_organisation_connect_an_lms() {
    let s = Server::new().await;
    let made = s.api("POST", &s.at(""), &s.token, lms()).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.text);
    let made = made.json();
    let id = made["id"].as_str().unwrap();
    assert_eq!((&made["name"], &made["deployments"]), (&json!("Our Moodle"), &json!(["1", "2"])));
    assert_eq!(made["toolLoginUrl"], format!("https://sc.example/lti/{id}/login"));
    assert_eq!(made["toolLaunchUrl"], format!("https://sc.example/lti/{id}/launch"));
    assert_eq!(s.api("POST", &s.at(""), &s.token, lms()).await.status, StatusCode::CONFLICT);
    let list = s.api("GET", &s.at(""), &s.token, Value::Null).await.json();
    assert_eq!(list, json!([made]));

    for (name, value) in [
        ("name", json!(" ")), ("issuer", json!("a".repeat(256))), ("clientId", json!("a\nb")), ("deployments", json!(["a\tb"])),
        ("loginUrl", json!("http://lms.example/auth")), ("loginUrl", json!("javascript:alert(1)")), ("keysUrl", json!("https://a@lms.example/keys")),
        ("keysUrl", json!("https://lms.example/keys#x")), ("keysUrl", json!("/keys")),
    ] {
        let r = s.api("PUT", &s.at(&format!("/{id}")), &s.token, with(name, value.clone())).await;
        assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{name} {value}: {}", r.text);
        assert_eq!(r.json()["issues"][0]["path"], format!("/{name}"));
    }
    assert_eq!(s.api("PUT", &s.at(&format!("/{id}")), &s.token, with("name", json!("Moodle"))).await.json()["name"], "Moodle");

    // Someone from elsewhere, and a member who doesn't manage people.
    let (eve, _) = s.signup("eve@example.com").await;
    let user = scormcraft_store::UserStore::find_login(&s.db, "eve@example.com").await.unwrap().0.id;
    for refused in [StatusCode::NOT_FOUND, StatusCode::FORBIDDEN] {
        assert_eq!(s.api("GET", &s.at(""), &eve, Value::Null).await.status, refused);
        assert_eq!(s.api("POST", &s.at(""), &eve, with("clientId", json!("2"))).await.status, refused);
        assert_eq!(s.api("PUT", &s.at(&format!("/{id}")), &eve, lms()).await.status, refused);
        assert_eq!(s.api("DELETE", &s.at(&format!("/{id}")), &eve, Value::Null).await.status, refused);
        let tenant = Id::try_from(s.tenant.clone()).unwrap();
        scormcraft_store::UserStore::add_member(&s.db, &tenant, &user, scormcraft_auth::Role::Author).await.unwrap();
    }
    assert_eq!(s.api("DELETE", &s.at(&format!("/{id}")), &s.token, Value::Null).await.status, StatusCode::NO_CONTENT);
    assert_eq!(s.get(&format!("/lti/{id}/login?{LOGIN}")).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_lms_can_be_added_before_it_gives_out_its_details() {
    let s = Server::new().await;
    let made = s.api("POST", &s.at(""), &s.token, json!({ "name": "New" })).await;
    assert_eq!((made.status, &made.json()["ready"]), (StatusCode::CREATED, &json!(false)));
    let id = made.json()["id"].as_str().unwrap().to_owned();
    // It takes no one in yet, not even for an issuer as empty as its own.
    for iss in ["", "https%3A%2F%2Flms.example"] {
        let r = s.get(&format!("/lti/{id}/login?iss={iss}&login_hint=u&target_link_uri=x")).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{iss}");
    }
    let done = s.api("PUT", &s.at(&format!("/{id}")), &s.token, lms()).await.json();
    assert_eq!((&done["ready"], &done["toolKeysUrl"]), (&json!(true), &json!("https://sc.example/lti/keys")));
    assert_eq!(s.get(&format!("/lti/{id}/login?{LOGIN}")).await.status, StatusCode::FOUND);
    assert_eq!(s.get("/lti/keys").await.json(), json!({ "keys": [] }));
}

#[tokio::test]
async fn a_sign_in_goes_to_the_registered_lms_only() {
    let s = Server::new().await;
    let id = s.connect().await;
    let r = s.get(&format!("/lti/{id}/login?{LOGIN}")).await;
    assert!(r.header("location").starts_with("https://lms.example/auth?x=1&"), "{}", r.header("location"));
    let q = asked(&r);
    for (name, value) in [
        ("scope", "openid"), ("response_type", "id_token"), ("response_mode", "form_post"), ("prompt", "none"), ("client_id", "tool-1"),
        ("redirect_uri", &format!("https://sc.example/lti/{id}/launch")), ("login_hint", "u&1"), ("lti_message_hint", "m"),
    ] {
        assert_eq!(q[name], value, "{name}");
    }
    assert!(q["state"].len() >= 32 && q["nonce"].len() >= 32 && q["state"] != q["nonce"]);
    let cookie = r.header("set-cookie");
    for part in ["HttpOnly", "SameSite=None", "Secure", "Partitioned", "Path=/lti/"] {
        assert!(cookie.contains(part), "{cookie}");
    }
    assert!(!r.headers.contains_key("x-frame-options"), "an LMS frames it");

    // The same by POST.
    let post = Request::post(format!("/lti/{id}/login")).header("content-type", "application/x-www-form-urlencoded").body(Body::from(LOGIN)).unwrap();
    assert_eq!(s.send(post).await.status, StatusCode::FOUND);
    let long = format!("{LOGIN}{}", "a".repeat(5000));
    for bad in ["", "iss=x", &LOGIN.replace("lms.example", "evil.example"), &format!("{LOGIN}&client_id=other"), &long] {
        let r = s.get(&format!("/lti/{id}/login?{bad}")).await;
        assert_eq!((r.status, r.header("location")), (StatusCode::NOT_FOUND, ""), "{bad}");
    }
    assert_eq!(s.get(&format!("/lti/{COURSE}/login?{LOGIN}")).await.status, StatusCode::NOT_FOUND);
    assert_eq!(s.get(&format!("/lti/course/{COURSE}")).await.status, StatusCode::OK);
}

#[tokio::test]
async fn an_answer_counts_once_and_in_the_browser_that_asked() {
    let s = Server::new().await;
    let id = s.connect().await;
    let token = "id_token=a.b.c";

    let r = s.answer(&id, "", format!("state=made-up&{token}")).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);

    // Without the cookie, it is offered in a new tab, where it starts again.
    let (state, cookie) = s.login(&id).await;
    let r = s.answer(&id, "", format!("state={state}&{token}")).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.text.contains(&format!("href=\"https://sc.example/lti/{id}/login?iss=https%3A%2F%2Flms.example&amp;login_hint=u%261&amp;")), "{}", r.text);
    assert!(r.header("content-security-policy").contains("frame-ancestors *"));
    assert_eq!(s.answer(&id, &cookie, format!("state={state}&{token}")).await.status, StatusCode::BAD_REQUEST, "used up");

    // Another sign-in's cookie won't do.
    let (one, _) = s.login(&id).await;
    let (_, other) = s.login(&id).await;
    assert!(s.answer(&id, &other, format!("state={one}&{token}")).await.text.contains("new tab"));

    // The LMS said no; then an LMS whose keys are on this server's own network.
    let (state, cookie) = s.login(&id).await;
    assert_eq!(s.answer(&id, &cookie, format!("state={state}&error=login_required")).await.status, StatusCode::FORBIDDEN);
    let (state, cookie) = s.login(&id).await;
    let r = s.answer(&id, &cookie, format!("state={state}&{token}")).await;
    assert_eq!((r.status, r.header("location")), (StatusCode::BAD_GATEWAY, ""));

    let big = format!("state=x&id_token={}", "a".repeat(200_000));
    assert_eq!(s.answer(&id, "", big).await.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_learners_place_is_kept_at_their_own_address() {
    let s = Server::new().await;
    let platform = Id::try_from(s.connect().await).unwrap();
    let (tenant, course) = (Id::try_from(s.tenant.clone()).unwrap(), Id::try_from(COURSE.to_owned()).unwrap());
    let doc = json!({ "id": COURSE, "metadata": { "title": { "en": "T" } }, "scenes": [{ "id": "00000002-0000-4000-8000-000000000000", "name": "S", "slides": [
        { "id": "00000003-0000-4000-8000-000000000000", "name": "A", "type": "content" }] }] });
    assert_eq!(s.api("POST", &format!("/api/v1/tenants/{tenant}/courses"), &s.token, doc).await.status, StatusCode::CREATED);
    let user = scormcraft_store::UserStore::find_login(&s.db, "ada@example.com").await.unwrap().0.id;
    s.db.publish(&tenant, &course, 1, "shared", &user, &[]).await.unwrap();
    let session = |learner: Option<&str>| LtiSession {
        platform_id: platform.clone(),
        tenant_id: tenant.clone(),
        course_id: course.clone(),
        deployment: "1".into(),
        resource_link: "r".into(),
        learner: learner.map(str::to_owned),
        name: None,
        instructor: false,
        context: None,
        context_title: None,
    };
    let soon = now() + chrono::Duration::hours(1);
    for (token, learner) in [("tess", Some("t")), ("again", Some("t")), ("omar", Some("o")), ("nobody", None)] {
        s.db.create_lti_session(&scormcraft_auth::token_hash(token), &session(learner), soon).await.unwrap();
    }
    let save = async |token: &str, body: Value| s.send(Request::post(format!("/play/{token}/progress")).body(Body::from(body.to_string())).unwrap()).await;

    assert_eq!(s.get("/play/tess/progress").await.text, "null");
    let done = json!({ "state": "p1.abc", "completed": true, "passed": false, "score": 40.0 });
    let r = save("tess", done.clone()).await;
    assert_eq!((r.status, r.header("access-control-allow-origin")), (StatusCode::NO_CONTENT, "*"));
    let r = s.get("/play/again/progress").await;
    assert_eq!((r.json(), r.header("cache-control")), (done.clone(), "no-store"));
    assert_eq!(s.get("/play/omar/progress").await.text, "null");
    assert_eq!(save("nobody", done.clone()).await.status, StatusCode::NO_CONTENT);
    assert_eq!(s.get("/play/nobody/progress").await.text, "null");

    // A course shared by link keeps nothing, and neither does a made-up address.
    for none in ["shared", "made-up"] {
        assert_eq!(s.get(&format!("/play/{none}/progress")).await.status, StatusCode::NOT_FOUND);
        assert_eq!(save(none, done.clone()).await.status, StatusCode::NOT_FOUND);
    }
    for bad in [json!({ "state": "a b", "completed": true }), json!({ "state": "p1.x", "completed": true, "score": 101 }), json!({ "state": "a".repeat(64_001), "completed": true })] {
        assert_eq!(save("tess", bad).await.status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(save("tess", json!({ "state": 1 })).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(save("tess", json!({ "state": "a".repeat(200_000), "completed": true })).await.status, StatusCode::PAYLOAD_TOO_LARGE);

    // The course is there while it is published.
    assert_eq!(s.get("/play/tess/scormcraft/course.json").await.json()["id"], COURSE);
    s.db.unpublish(&tenant, &course).await.unwrap();
    assert_eq!(s.get("/play/tess/scormcraft/course.json").await.status, StatusCode::NOT_FOUND);
}
