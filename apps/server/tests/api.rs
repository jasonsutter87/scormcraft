//! End-to-end API tests against the real router and an in-memory database.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use podium_server::{app, AppState, Config};
use podium_store::{Database, LocalBlobStore};
use serde_json::{json, Value};
use tower::ServiceExt;

struct Client {
    app: Router,
    _media: tempfile::TempDir,
}

struct Res {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: Value,
    bytes: Vec<u8>,
}

impl Client {
    async fn new() -> Self {
        let db = Database::in_memory().await.unwrap();
        let media = tempfile::tempdir().unwrap();
        let state = AppState::new(db, Arc::new(LocalBlobStore::new(media.path())), Config::default());
        Self { app: app(state), _media: media }
    }

    async fn send(&self, req: Request<Body>) -> Res {
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let bytes = res.into_body().collect().await.unwrap().to_bytes().to_vec();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Res { status, headers, body, bytes }
    }

    async fn json(&self, method: &str, uri: &str, token: Option<&str>, body: Value) -> Res {
        let mut req = Request::builder().method(method).uri(uri).header("content-type", "application/json");
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        self.send(req.body(Body::from(body.to_string())).unwrap()).await
    }

    async fn get(&self, uri: &str, token: &str) -> Res {
        let req = Request::get(uri).header("authorization", format!("Bearer {token}"));
        self.send(req.body(Body::empty()).unwrap()).await
    }

    /// Sign up and return (token, tenant id).
    async fn signup(&self, email: &str, org: &str) -> (String, String) {
        let r = self
            .json(
                "POST",
                "/api/v1/auth/signup",
                None,
                json!({ "email": email, "password": "correct horse battery", "name": "Ada", "organization": org }),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.body);
        (r.body["token"].as_str().unwrap().to_owned(), r.body["me"]["tenants"][0]["id"].as_str().unwrap().to_owned())
    }
}

fn id(n: u32) -> String {
    format!("{n:08x}-0000-4000-8000-000000000000")
}

fn course() -> Value {
    json!({
        "id": id(1),
        "metadata": { "title": { "en": "Safety 101" } },
        "scenes": [{ "id": id(2), "name": "Intro", "slides": [
            { "id": id(3), "name": "Welcome", "type": "content" }
        ]}]
    })
}

#[tokio::test]
async fn signup_with_a_blank_organization_does_not_burn_the_email() {
    let c = Client::new().await;
    let body = |org: &str| json!({ "email": "ada@example.com", "password": "correct horse battery", "name": "A", "organization": org });
    let bad = c.json("POST", "/api/v1/auth/signup", None, body("   ")).await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad.body["issues"][0]["path"], "/organization");
    // The same email can still sign up with a valid organization.
    let ok = c.json("POST", "/api/v1/auth/signup", None, body("Acme")).await;
    assert_eq!(ok.status, StatusCode::CREATED);
}

#[tokio::test]
async fn signup_login_and_me() {
    let c = Client::new().await;
    let (token, _) = c.signup("ada@example.com", "Acme Training").await;

    let me = c.get("/api/v1/me", &token).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body["tenants"][0]["slug"], "acme-training");
    assert_eq!(me.body["tenants"][0]["role"], "owner");

    let bad = c.json("POST", "/api/v1/auth/login", None, json!({ "email": "ada@example.com", "password": "nope nope nope" })).await;
    assert_eq!(bad.status, StatusCode::UNAUTHORIZED);
    let unknown = c.json("POST", "/api/v1/auth/login", None, json!({ "email": "who@example.com", "password": "whatever123" })).await;
    assert_eq!(unknown.status, StatusCode::UNAUTHORIZED);

    let ok = c.json("POST", "/api/v1/auth/login", None, json!({ "email": "ADA@example.com", "password": "correct horse battery" })).await;
    assert_eq!(ok.status, StatusCode::OK);
    let cookie = ok.headers["set-cookie"].to_str().unwrap();
    assert!(cookie.starts_with("podium_session=") && cookie.contains("HttpOnly"));

    let dup = c
        .json("POST", "/api/v1/auth/signup", None, json!({ "email": "ada@example.com", "password": "correct horse battery", "name": "A", "organization": "X" }))
        .await;
    assert_eq!(dup.status, StatusCode::CONFLICT);
    let weak = c
        .json("POST", "/api/v1/auth/signup", None, json!({ "email": "b@example.com", "password": "short", "name": "B", "organization": "X" }))
        .await;
    assert_eq!(weak.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(weak.body["issues"][0]["path"], "/password");

    let out = c.json("POST", "/api/v1/auth/logout", Some(&token), json!({})).await;
    assert_eq!(out.status, StatusCode::NO_CONTENT);
    assert_eq!(c.get("/api/v1/me", &token).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn course_crud_revisions_and_conflicts() {
    let c = Client::new().await;
    let (token, t) = c.signup("ada@example.com", "Acme").await;
    let base = format!("/api/v1/tenants/{t}/courses");

    let created = c.json("POST", &base, Some(&token), course()).await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.body);
    assert_eq!(created.body["revision"], 1);

    let list = c.get(&base, &token).await;
    assert_eq!(list.body["items"][0]["title"], "Safety 101");
    assert_eq!(list.body["items"][0]["slideCount"], 1);

    let mut edited = course();
    edited["metadata"]["title"]["en"] = json!("Safety 102");
    let saved = c.json("PUT", &format!("{base}/{}", id(1)), Some(&token), json!({ "revision": 1, "course": edited })).await;
    assert_eq!(saved.status, StatusCode::OK);
    assert_eq!(saved.body["revision"], 2);

    let stale = c.json("PUT", &format!("{base}/{}", id(1)), Some(&token), json!({ "revision": 1, "course": course() })).await;
    assert_eq!(stale.status, StatusCode::CONFLICT);
    assert_eq!(stale.body["currentRevision"], 2);

    let revs = c.get(&format!("{base}/{}/revisions", id(1)), &token).await;
    assert_eq!(revs.body["items"].as_array().unwrap().len(), 2);
    let v1 = c.get(&format!("{base}/{}/revisions/1", id(1)), &token).await;
    assert_eq!(v1.body["metadata"]["title"]["en"], "Safety 101");

    let slides = c.get(&format!("{base}/{}/slides", id(1)), &token).await;
    assert_eq!(slides.body["items"][0]["name"], "Welcome");

    let mut broken = course();
    broken["scenes"][0]["slides"] = json!([]);
    let invalid = c.json("PUT", &format!("{base}/{}", id(1)), Some(&token), json!({ "revision": 2, "course": broken })).await;
    assert_eq!(invalid.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(invalid.body["issues"][0]["path"], "/scenes/0/slides");

    let deleted = c.json("DELETE", &format!("{base}/{}", id(1)), Some(&token), json!(null)).await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert_eq!(c.get(&format!("{base}/{}", id(1)), &token).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn tenants_cannot_see_each_other() {
    let c = Client::new().await;
    let (ada, acme) = c.signup("ada@example.com", "Acme").await;
    let (bob, _) = c.signup("bob@example.com", "Globex").await;
    c.json("POST", &format!("/api/v1/tenants/{acme}/courses"), Some(&ada), course()).await;

    for uri in [format!("/api/v1/tenants/{acme}/courses"), format!("/api/v1/tenants/{acme}/courses/{}", id(1))] {
        assert_eq!(c.get(&uri, &bob).await.status, StatusCode::NOT_FOUND, "{uri}");
    }
    let r = c.json("POST", &format!("/api/v1/tenants/{acme}/courses"), Some(&bob), course()).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn roles_are_enforced() {
    let c = Client::new().await;
    let (owner, t) = c.signup("ada@example.com", "Acme").await;
    let (viewer, _) = c.signup("val@example.com", "Val's Org").await;
    let add = c.json("POST", &format!("/api/v1/tenants/{t}/members"), Some(&owner), json!({ "email": "val@example.com", "role": "viewer" })).await;
    assert_eq!(add.status, StatusCode::NO_CONTENT);

    c.json("POST", &format!("/api/v1/tenants/{t}/courses"), Some(&owner), course()).await;
    assert_eq!(c.get(&format!("/api/v1/tenants/{t}/courses"), &viewer).await.status, StatusCode::OK);
    let write = c.json("POST", &format!("/api/v1/tenants/{t}/courses"), Some(&viewer), course()).await;
    assert_eq!(write.status, StatusCode::FORBIDDEN);
    let escalate = c.json("POST", &format!("/api/v1/tenants/{t}/members"), Some(&viewer), json!({ "email": "val@example.com", "role": "owner" })).await;
    assert_eq!(escalate.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn cookie_writes_need_the_csrf_header() {
    let c = Client::new().await;
    let (token, t) = c.signup("ada@example.com", "Acme").await;
    let uri = format!("/api/v1/tenants/{t}/courses");
    let with_cookie = |csrf: bool| {
        let mut b = Request::post(&uri).header("content-type", "application/json").header("cookie", format!("podium_session={token}"));
        if csrf {
            b = b.header("x-podium-csrf", "1");
        }
        b.body(Body::from(course().to_string())).unwrap()
    };
    assert_eq!(c.send(with_cookie(false)).await.status, StatusCode::FORBIDDEN);
    assert_eq!(c.send(with_cookie(true)).await.status, StatusCode::CREATED);
    let read = Request::get(&uri).header("cookie", format!("podium_session={token}")).body(Body::empty()).unwrap();
    assert_eq!(c.send(read).await.status, StatusCode::OK);
}

#[tokio::test]
async fn asset_upload_and_safe_download() {
    let c = Client::new().await;
    let (token, t) = c.signup("ada@example.com", "Acme").await;
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
    let req = Request::post(format!("/api/v1/tenants/{t}/assets?name=logo.svg"))
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "image/svg+xml")
        .body(Body::from(&svg[..]))
        .unwrap();
    let up = c.send(req).await;
    assert_eq!(up.status, StatusCode::CREATED, "{:?}", up.body);
    let asset = up.body["id"].as_str().unwrap();

    let file = c.get(&format!("/api/v1/tenants/{t}/assets/{asset}/content"), &token).await;
    assert_eq!(file.status, StatusCode::OK);
    assert_eq!(file.bytes, svg);
    assert_eq!(file.headers["content-type"], "image/svg+xml");
    assert!(file.headers["content-security-policy"].to_str().unwrap().starts_with("sandbox"));
    assert_eq!(file.headers["x-content-type-options"], "nosniff");
    let path = up.body["path"].as_str().unwrap();
    let by_path = c.get(&format!("/api/v1/tenants/{t}/{path}"), &token).await;
    assert_eq!(by_path.bytes, svg);
    assert!(by_path.headers["content-security-policy"].to_str().unwrap().starts_with("sandbox"));

    let exe = Request::post(format!("/api/v1/tenants/{t}/assets?name=x.exe"))
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/x-msdownload")
        .body(Body::from("MZ"))
        .unwrap();
    assert_eq!(c.send(exe).await.status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn validate_reports_issues_without_saving() {
    let c = Client::new().await;
    let (token, t) = c.signup("ada@example.com", "Acme").await;
    let ok = c.json("POST", "/api/v1/validate", Some(&token), course()).await;
    assert_eq!(ok.body["valid"], true);

    let mut bad = course();
    bad["metadata"]["language"] = json!("fr");
    let r = c.json("POST", "/api/v1/validate", Some(&token), bad).await;
    assert_eq!(r.body["valid"], false);
    assert_eq!(r.body["issues"][0]["path"], "/metadata/supportedLocales");

    let garbage = c.json("POST", "/api/v1/validate", Some(&token), json!({ "id": "nope" })).await;
    assert_eq!(garbage.body["valid"], false);
    assert!(c.get(&format!("/api/v1/tenants/{t}/courses"), &token).await.body["items"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn imports_a_lectern_course() {
    let c = Client::new().await;
    let (token, t) = c.signup("ada@example.com", "Acme").await;
    let json = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/lectern-import/tests/fixtures/JediCourse-converted.lecture.json"
    ))
    .unwrap();
    let req = Request::post(format!("/api/v1/tenants/{t}/import/lectern"))
        .header("authorization", format!("Bearer {token}"))
        .body(Body::from(json))
        .unwrap();
    let r = c.send(req).await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.body);
    assert_eq!(r.body["course"]["revision"], 1);
    assert_eq!(r.body["pendingAssets"], 112);
    assert!(r.body["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("invalid or duplicate ids")));
    let list = c.get(&format!("/api/v1/tenants/{t}/courses"), &token).await;
    assert_eq!(list.body["items"][0]["slideCount"], 11);
}

#[tokio::test]
async fn serves_the_studio_with_spa_fallback_but_not_for_api_paths() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("index.html"), "<!doctype html><p>studio</p>").unwrap();
    std::fs::write(dir.path().join("app.js"), "console.log(1)").unwrap();
    let db = Database::in_memory().await.unwrap();
    let media = tempfile::tempdir().unwrap();
    let config = Config { studio_dir: Some(dir.path().into()), ..Config::default() };
    let c = Client { app: app(AppState::new(db, Arc::new(LocalBlobStore::new(media.path())), config)), _media: media };

    let page = c.send(Request::get("/courses/123/edit").body(Body::empty()).unwrap()).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&page.bytes).contains("studio"));
    let js = c.send(Request::get("/app.js").body(Body::empty()).unwrap()).await;
    assert_eq!(String::from_utf8_lossy(&js.bytes), "console.log(1)");
    let api = c.send(Request::get("/api/nope").body(Body::empty()).unwrap()).await;
    assert_eq!(api.status, StatusCode::NOT_FOUND);
    assert_eq!(api.body["error"], "not_found");
}

fn authed(method: &str, uri: &str, token: &str, content_type: Option<&str>, body: impl Into<Body>) -> Request<Body> {
    let mut b = Request::builder().method(method).uri(uri).header("authorization", format!("Bearer {token}"));
    if let Some(ct) = content_type {
        b = b.header("content-type", ct);
    }
    b.body(body.into()).unwrap()
}

#[tokio::test]
async fn every_error_is_an_error_body_with_a_code() {
    let c = Client::new().await;
    let (token, t) = c.signup("ada@example.com", "Acme").await;
    let base = format!("/api/v1/tenants/{t}");
    let expect = |r: &Res, status: StatusCode, code: &str| {
        assert_eq!(r.status, status, "{:?}", r.body);
        assert_eq!(r.body["error"], code, "{:?}", r.body);
        assert!(r.body["message"].as_str().is_some_and(|m| !m.is_empty()));
        assert!(r.headers.contains_key("x-request-id"));
    };

    // Path and query parameters that don't parse.
    expect(&c.get(&format!("{base}/courses/not-an-id"), &token).await, StatusCode::BAD_REQUEST, "malformed");
    expect(&c.get(&format!("{base}/courses/{}/revisions/abc", id(1)), &token).await, StatusCode::BAD_REQUEST, "malformed");
    expect(&c.get("/api/v1/tenants/nope/courses", &token).await, StatusCode::BAD_REQUEST, "malformed");
    expect(&c.get(&format!("{base}/courses?limit=lots"), &token).await, StatusCode::BAD_REQUEST, "malformed");
    // Parameters that parse but break a rule carry an issue path.
    let r = c.get(&format!("{base}/courses?limit=0"), &token).await;
    expect(&r, StatusCode::UNPROCESSABLE_ENTITY, "invalid");
    assert_eq!(r.body["issues"][0]["path"], "/limit");
    let r = c.get(&format!("{base}/assets?cursor=zz"), &token).await;
    assert_eq!(r.body["issues"][0]["path"], "/cursor");
    // Upload without ?name=.
    let r = c.send(authed("POST", &format!("{base}/assets"), &token, Some("image/png"), "x")).await;
    expect(&r, StatusCode::UNPROCESSABLE_ENTITY, "invalid");
    assert_eq!(r.body["issues"][0]["path"], "/name");

    // Bodies: syntax, shape, content type, size, method, route.
    expect(&c.send(authed("POST", &format!("{base}/courses"), &token, Some("application/json"), "{nope")).await, StatusCode::BAD_REQUEST, "malformed");
    let r = c.json("POST", &format!("{base}/courses"), Some(&token), json!({ "id": "x" })).await;
    expect(&r, StatusCode::UNPROCESSABLE_ENTITY, "invalid");
    assert_eq!(r.body["issues"][0]["path"], "");
    expect(&c.send(authed("POST", &format!("{base}/courses"), &token, Some("text/plain"), "{}")).await, StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type");
    expect(&c.send(authed("PATCH", &format!("{base}/courses"), &token, None, Body::empty())).await, StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed");
    expect(&c.get("/api/v1/nope", &token).await, StatusCode::NOT_FOUND, "not_found");
    expect(&c.get("/api/me", &token).await, StatusCode::NOT_FOUND, "not_found");

    // Auth.
    let r = c.send(Request::get("/api/v1/me").body(Body::empty()).unwrap()).await;
    expect(&r, StatusCode::UNAUTHORIZED, "unauthorized");
    assert!(r.headers["www-authenticate"].to_str().unwrap().starts_with("Bearer"));
    let r = c.json("POST", "/api/v1/auth/login", None, json!({ "email": "ada@example.com", "password": "wrong wrong wrong" })).await;
    expect(&r, StatusCode::UNAUTHORIZED, "invalid_credentials");
    let cookie = Request::post(format!("{base}/courses")).header("cookie", format!("podium_session={token}")).body(Body::empty()).unwrap();
    expect(&c.send(cookie).await, StatusCode::FORBIDDEN, "csrf_required");
}

#[tokio::test]
async fn oversized_bodies_are_payload_too_large_errors() {
    let db = Database::in_memory().await.unwrap();
    let media = tempfile::tempdir().unwrap();
    let config = Config { max_json_bytes: 300, ..Config::default() };
    let c = Client { app: app(AppState::new(db, Arc::new(LocalBlobStore::new(media.path())), config)), _media: media };
    let (token, _) = c.signup("ada@example.com", "Acme").await;
    let big = json!({ "email": "a@example.com", "password": "x".repeat(400), "name": "A", "organization": "O" });
    let r = c.json("POST", "/api/v1/auth/signup", None, big).await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE, "{:?}", r.body);
    assert_eq!(r.body["error"], "payload_too_large");
    // Handlers that take raw bytes get the same shape from the safety net.
    let r = c.send(authed("POST", "/api/v1/validate", &token, None, "x".repeat(400))).await;
    assert_eq!((r.status, r.body["error"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("payload_too_large")));
}

#[tokio::test]
async fn a_failed_lectern_import_explains_itself() {
    let c = Client::new().await;
    let (token, t) = c.signup("ada@example.com", "Acme").await;
    let uri = format!("/api/v1/tenants/{t}/import/lectern");
    let shape = |n: u32| json!({ "id": "dup", "type": "shape", "shape": "circle", "name": format!("s{n}"),
        "position": { "x": 0, "y": 0 }, "size": { "width": 1, "height": 1 } });
    let raw = json!({
        "id": id(1),
        "metadata": { "title": { "en": "Dup" } },
        "scenes": [{ "id": id(2), "name": "S", "slides": [
            { "id": id(3), "name": "One", "type": "content", "blocks": [shape(1), shape(2)],
              "triggers": [{ "id": id(5), "event": { "type": "click", "targetId": "dup" }, "actions": [{ "type": "nextSlide" }] }] }
        ]}]
    });
    let r = c.send(authed("POST", &uri, &token, Some("application/json"), raw.to_string())).await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.body);
    assert_eq!(r.body["error"], "invalid");
    assert!(r.body["notes"][0].as_str().unwrap().contains("replaced 2 invalid or duplicate ids"), "{:?}", r.body);
    assert!(!r.body["issues"].as_array().unwrap().is_empty());

    let r = c.send(authed("POST", &uri, &token, None, "not json")).await;
    assert_eq!((r.status, r.body["error"].as_str()), (StatusCode::BAD_REQUEST, Some("malformed")));
    let r = c.send(authed("POST", &uri, &token, None, "[1,2]")).await;
    assert_eq!((r.status, r.body["error"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid")));
}

#[tokio::test]
async fn lists_are_paged_newest_first_and_creates_say_where() {
    let c = Client::new().await;
    let (token, t) = c.signup("ada@example.com", "Acme").await;
    let base = format!("/api/v1/tenants/{t}/courses");
    for n in 1..=5u32 {
        let mut course = course();
        course["id"] = json!(id(n));
        let r = c.json("POST", &base, Some(&token), course).await;
        assert_eq!(r.status, StatusCode::CREATED);
        assert_eq!(r.headers["location"], format!("{base}/{}", id(n)).as_str());
    }
    let mut seen = vec![];
    let mut uri = format!("{base}?limit=2");
    let mut pages = 0;
    loop {
        let page = c.get(&uri, &token).await;
        assert_eq!(page.status, StatusCode::OK);
        seen.extend(page.body["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap().to_owned()));
        pages += 1;
        match page.body["nextCursor"].as_str() {
            Some(cursor) => uri = format!("{base}?limit=2&cursor={cursor}"),
            None => break,
        }
    }
    assert_eq!(pages, 3);
    // Newest first, each course once.
    assert_eq!(seen, (1..=5u32).rev().map(id).collect::<Vec<_>>());

    // Revisions page the same way.
    for rev in 1..=3u64 {
        let r = c.json("PUT", &format!("{base}/{}", id(1)), Some(&token), json!({ "revision": rev, "course": { "id": id(1), "metadata": { "title": { "en": format!("v{rev}") } }, "scenes": course()["scenes"] } })).await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    }
    let first = c.get(&format!("{base}/{}/revisions?limit=3", id(1)), &token).await;
    let revs: Vec<_> = first.body["items"].as_array().unwrap().iter().map(|r| r["revision"].as_u64().unwrap()).collect();
    assert_eq!(revs, [4, 3, 2]);
    let cursor = first.body["nextCursor"].as_str().unwrap();
    let rest = c.get(&format!("{base}/{}/revisions?limit=3&cursor={cursor}", id(1)), &token).await;
    assert_eq!(rest.body["items"].as_array().unwrap().len(), 1);
    assert!(rest.body["nextCursor"].is_null());
}

#[tokio::test]
async fn uploads_say_where_the_asset_is() {
    let c = Client::new().await;
    let (token, t) = c.signup("ada@example.com", "Acme").await;
    let up = c.send(authed("POST", &format!("/api/v1/tenants/{t}/assets?name=a.png"), &token, Some("image/png"), "png")).await;
    assert_eq!(up.status, StatusCode::CREATED, "{:?}", up.body);
    let loc = up.headers["location"].to_str().unwrap().to_owned();
    assert_eq!(c.get(&loc, &token).await.body["id"], up.body["id"]);
    let list = c.get(&format!("/api/v1/tenants/{t}/assets"), &token).await;
    assert_eq!(list.body["items"][0]["id"], up.body["id"]);
}
