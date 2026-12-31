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
use scormcraft_store::{Database, LocalBlobStore, LtiServices, LtiSession, LtiStore, PublicationStore};
use serde_json::{json, Value};
use tower::ServiceExt;

struct Server {
    app: Router,
    state: AppState,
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
        Self::with(false).await
    }

    /// `lti_private` lets it reach an LMS on this computer.
    async fn with(lti_private: bool) -> Self {
        let db = Database::in_memory().await.unwrap();
        let media = tempfile::tempdir().unwrap();
        let config = Config { signup: Signup::Open, public_url: "https://sc.example".into(), lti_private, ..Config::default() };
        let state = AppState::new(db.clone(), Arc::new(LocalBlobStore::new(media.path())), config).with_builtin_packs(vec![]);
        let mut s = Self { app: app(state.clone()), state, db, token: String::new(), tenant: String::new(), _media: media };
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

    /// A course of one slide, shared at `/play/shared/`.
    async fn publish(&self, tenant: &Id, course: &Id) {
        let s = self;
        let doc = json!({ "id": COURSE, "metadata": { "title": { "en": "T" } }, "scenes": [{ "id": "00000002-0000-4000-8000-000000000000", "name": "S", "slides": [
            { "id": "00000003-0000-4000-8000-000000000000", "name": "A", "type": "content" }] }] });
        assert_eq!(s.api("POST", &format!("/api/v1/tenants/{tenant}/courses"), &s.token, doc).await.status, StatusCode::CREATED);
        let user = scormcraft_store::UserStore::find_login(&s.db, "ada@example.com").await.unwrap().0.id;
        s.db.publish(tenant, course, &scormcraft_store::NewVersion { revision: 1, media: &[], scored: true }, "shared", &user).await.unwrap();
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
    assert_eq!((&done["ready"], &done["toolKeysUrl"]), (&json!(true), &json!(format!("https://sc.example/lti/{id}/keys"))));
    assert_eq!(s.get(&format!("/lti/{id}/login?{LOGIN}")).await.status, StatusCode::FOUND);
    let keys = s.get(&format!("/lti/{id}/keys")).await.json();
    assert_eq!((&keys["keys"][0]["kty"], &keys["keys"][0]["alg"]), (&json!("RSA"), &json!("RS256")));
    assert!(keys["keys"][0].get("d").is_none(), "only the public half");
    assert_eq!(s.get(&format!("/lti/{id}/keys")).await.json(), keys, "the same key each time");
    // Another LMS has another key, even one that claims to be the same tool:
    // what is signed for one must mean nothing to the other.
    let (eve, eves) = s.signup("eve@example.com").await;
    let r = s.api("POST", &format!("/api/v1/tenants/{eves}/lti-platforms"), &eve, lms()).await.json();
    let theirs = s.get(&format!("/lti/{}/keys", r["id"].as_str().unwrap())).await.json();
    assert_eq!(theirs["keys"].as_array().unwrap().len(), 1);
    assert_ne!((&theirs["keys"][0]["n"], &theirs["keys"][0]["kid"]), (&keys["keys"][0]["n"], &keys["keys"][0]["kid"]));
    assert_eq!(s.get(&format!("/lti/{COURSE}/keys")).await.status, StatusCode::NOT_FOUND);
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
    // Within each value's limit, but too much to keep.
    let wide = format!("{}{}", LOGIN.replace("lti_message_hint=m", "lti_message_hint="), "%25".repeat(3000));
    for bad in [&wide, "", "iss=x", &LOGIN.replace("lms.example", "evil.example"), &format!("{LOGIN}&client_id=other"), &long] {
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
    s.publish(&tenant, &course).await;
    let session = |learner: Option<&str>| LtiSession {
        platform_id: platform.clone(),
        tenant_id: tenant.clone(),
        course_id: course.clone(),
        deployment: "1".into(),
        resource_link: "r".into(),
        learner: learner.map(str::to_owned),
        name: learner.filter(|l| *l == "t").map(|_| "Tess Lee".into()),
        instructor: false,
        context: None,
        context_title: None,
    };
    let soon = now() + chrono::Duration::hours(1);
    for (token, learner) in [("tess", Some("t")), ("again", Some("t")), ("omar", Some("o")), ("nobody", None)] {
        s.db.create_lti_session(&scormcraft_auth::token_hash(token), &session(learner), soon).await.unwrap();
    }
    let save = async |token: &str, body: Value| s.send(Request::post(format!("/play/{token}/progress")).body(Body::from(body.to_string())).unwrap()).await;

    assert_eq!(s.get("/play/tess/progress").await.json(), json!({ "name": "Tess Lee" }), "a first visit");
    let done = json!({ "state": "p1.abc", "completed": true, "passed": false, "score": 40.0 });
    let r = save("tess", done.clone()).await;
    assert_eq!((r.status, r.header("access-control-allow-origin")), (StatusCode::NO_CONTENT, "*"));
    let r = s.get("/play/again/progress").await;
    let mut named = done.clone();
    named["name"] = json!("Tess Lee");
    assert_eq!((r.json(), r.header("cache-control")), (named, "no-store"));
    assert_eq!(s.get("/play/omar/progress").await.text, "{}");
    assert_eq!(save("nobody", done.clone()).await.status, StatusCode::NO_CONTENT);
    assert_eq!(s.get("/play/nobody/progress").await.text, "{}");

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

/// What a pretend LMS was asked: the path, `Authorization` and body.
type Asked = Arc<std::sync::Mutex<Vec<(String, String, String)>>>;

/// An LMS that lets this server in, takes scores unless `down`, and has a
/// class list of two pages.
async fn pretend_lms() -> (String, Asked, Arc<std::sync::atomic::AtomicBool>) {
    use axum::response::IntoResponse;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let (asked, down): (Asked, Arc<std::sync::atomic::AtomicBool>) = Default::default();
    let (log, base, off) = (asked.clone(), at.clone(), down.clone());
    let answer = move |req: Request<Body>| async move {
        let auth = req.headers().get("authorization").map(|v| v.to_str().unwrap().to_owned()).unwrap_or_default();
        let path = req.uri().to_string();
        let body = req.into_body().collect().await.unwrap().to_bytes();
        log.lock().unwrap().push((path.clone(), auth.clone(), String::from_utf8_lossy(&body).into_owned()));
        if path == "/token" {
            return axum::Json(json!({ "access_token": "let-me-in", "expires_in": 3600 })).into_response();
        }
        if auth != "Bearer let-me-in" {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        let member = |id: &str, name: &str| json!({ "members": [{ "user_id": id, "name": name, "roles": ["Learner"], "status": "Active" }] });
        match path.as_str() {
            "/li/1/scores?t=2" if off.load(std::sync::atomic::Ordering::SeqCst) => StatusCode::BAD_GATEWAY.into_response(),
            "/li/1/scores?t=2" => StatusCode::OK.into_response(),
            "/members" => ([("link", format!("<{base}/members?p=2>; rel=\"next\""))], axum::Json(member("t", "Tess"))).into_response(),
            // The next page is somewhere else, which gets no token.
            "/members?p=2" => ([("link", "<http://127.0.0.1:1/x>; rel=\"next\"".to_owned())], axum::Json(member("o", "Omar"))).into_response(),
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    };
    let app = Router::new().fallback(answer);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (at, asked, down)
}

#[tokio::test(flavor = "multi_thread")]
async fn grades_reach_the_gradebook_and_the_class_list_is_read() {
    use base64::Engine as _;
    let s = Server::with(true).await;
    let (lms_at, asked, down) = pretend_lms().await;
    let mut settings = lms();
    settings["tokenUrl"] = json!("not an address");
    assert_eq!(s.api("POST", &s.at(""), &s.token, settings.clone()).await.json()["issues"][0]["path"], "/tokenUrl");
    settings["tokenUrl"] = json!(format!("{lms_at}/token"));
    let platform = s.api("POST", &s.at(""), &s.token, settings.clone()).await.json()["id"].as_str().unwrap().to_owned();
    let (tenant, course) = (Id::try_from(s.tenant.clone()).unwrap(), Id::try_from(COURSE.to_owned()).unwrap());
    s.publish(&tenant, &course).await;
    let session = |learner: &str, instructor| LtiSession {
        platform_id: Id::try_from(platform.clone()).unwrap(),
        tenant_id: tenant.clone(),
        course_id: course.clone(),
        deployment: "1".into(),
        resource_link: "r".into(),
        learner: Some(learner.into()),
        name: None,
        instructor,
        context: None,
        context_title: Some("Biology".into()),
    };
    let offers = LtiServices { gradebook: Some(format!("{lms_at}/li/1?t=2")), class_list: Some(format!("{lms_at}/members")) };
    s.db.open_lti_link(&session("t", false), &offers).await.unwrap();
    for (token, learner, teaches) in [("tess", "t", false), ("head", "h", true)] {
        s.db.create_lti_session(&scormcraft_auth::token_hash(token), &session(learner, teaches), now() + chrono::Duration::hours(1)).await.unwrap();
    }
    let save = async |token: &str, score: f64| {
        let body = json!({ "state": "p1.x", "completed": true, "passed": true, "score": score });
        let r = s.send(Request::post(format!("/play/{token}/progress")).body(Body::from(body.to_string())).unwrap()).await;
        assert_eq!(r.status, StatusCode::NO_CONTENT);
    };
    let grades = || asked.lock().unwrap().iter().filter(|(p, ..)| p.starts_with("/li/")).map(|(.., b)| serde_json::from_str::<Value>(b).unwrap()).collect::<Vec<_>>();

    // The LMS is down, then back; a teacher's own try is never sent.
    save("head", 100.0).await;
    save("tess", 70.0).await;
    down.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(s.state.send_grades().await.unwrap(), 0);
    let classes = s.api("GET", &s.at(&format!("/{platform}/classes")), &s.token, Value::Null).await.json();
    assert_eq!((&classes[0]["title"], &classes[0]["started"], &classes[0]["finished"], &classes[0]["courseTitle"]), (&json!("Biology"), &json!(1), &json!(1), &json!("T")));
    let class = s.at(&format!("/{platform}/classes/{}", classes[0]["id"].as_str().unwrap()));
    let r = s.api("GET", &class, &s.token, Value::Null).await.json();
    assert_eq!(r["learners"][1]["grade"], json!({ "state": "waiting", "error": "the LMS's gradebook answered 502" }), "{r}");
    down.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(s.state.send_grades().await.unwrap(), 0, "it waits a little");
    // Saving the connection tries again at once.
    assert_eq!(s.api("PUT", &s.at(&format!("/{platform}")), &s.token, settings.clone()).await.status, StatusCode::OK);
    assert_eq!(s.state.send_grades().await.unwrap(), 1);
    save("tess", 50.0).await;
    assert_eq!(s.state.send_grades().await.unwrap(), 0, "a worse one isn't sent");
    save("tess", 90.0).await;
    assert_eq!(s.state.send_grades().await.unwrap(), 1);
    let sent: Vec<_> = grades().iter().map(|g| (g["userId"].as_str().unwrap().to_owned(), g["scoreGiven"].as_f64().unwrap())).collect();
    assert_eq!(sent, [("t".into(), 70.0), ("t".into(), 70.0), ("t".into(), 90.0)]);

    // How it was let in: signed with the key listed for this LMS.
    let (_, _, form) = asked.lock().unwrap().iter().find(|(p, ..)| p == "/token").unwrap().clone();
    let form: HashMap<String, String> = form_urlencoded::parse(form.as_bytes()).into_owned().collect();
    assert_eq!((form["grant_type"].as_str(), form["scope"].as_str()), ("client_credentials", scormcraft_lti::SCORE_SCOPE));
    let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(form["client_assertion"].split('.').nth(1).unwrap()).unwrap();
    let claims: Value = serde_json::from_slice(&claims).unwrap();
    let kid = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(form["client_assertion"].split('.').next().unwrap()).unwrap();
    let kid = serde_json::from_slice::<Value>(&kid).unwrap()["kid"].clone();
    assert_eq!(kid, s.get(&format!("/lti/{platform}/keys")).await.json()["keys"][0]["kid"]);
    assert_eq!((&claims["iss"], &claims["sub"], &claims["aud"]), (&json!("tool-1"), &json!("tool-1"), &settings["tokenUrl"]));

    // The class: one who hasn't come, and one who has the best of three.
    let r = s.api("GET", &class, &s.token, Value::Null).await.json();
    assert_eq!(r["learners"], json!([
        { "id": "o", "name": "Omar", "enrolled": true, "started": false, "finished": false },
        { "id": "t", "name": "Tess", "enrolled": true, "started": true, "finished": true, "passed": true, "score": 90.0, "grade": { "state": "sent" } },
    ]));
    assert!(r.get("listError").is_none(), "{r}");

    // Without a way in, only who came; and it is nobody else's to see.
    settings["tokenUrl"] = json!("");
    s.api("PUT", &s.at(&format!("/{platform}")), &s.token, settings).await;
    let r = s.api("GET", &class, &s.token, Value::Null).await.json();
    assert_eq!((r["learners"].as_array().unwrap().len(), r["listError"].is_string()), (1, true));
    let (eve, eves) = s.signup("eve@example.com").await;
    assert_eq!(s.api("GET", &class, &eve, Value::Null).await.status, StatusCode::NOT_FOUND);
    assert_eq!(s.api("GET", &class.replace(&s.tenant, &eves), &eve, Value::Null).await.status, StatusCode::NOT_FOUND);
    let user = scormcraft_store::UserStore::find_login(&s.db, "eve@example.com").await.unwrap().0.id;
    scormcraft_store::UserStore::add_member(&s.db, &tenant, &user, scormcraft_auth::Role::Author).await.unwrap();
    assert_eq!(s.api("GET", &class, &eve, Value::Null).await.status, StatusCode::FORBIDDEN);
}
