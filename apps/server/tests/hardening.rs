//! Hardening for 0.1.0: closed sign-up, storage quota, upload and reviewer
//! throttles, sanitised review comments, and housekeeping.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use scormcraft_server::{app, AppState, Config, Limits, Rate, Signup};
use scormcraft_store::{CourseStore, Database, LocalBlobStore, UserStore};
use serde_json::{json, Value};
use tower::ServiceExt;

struct Client {
    app: Router,
    state: AppState,
    _media: tempfile::TempDir,
}

struct Res {
    status: StatusCode,
    body: Value,
}

impl Client {
    async fn new(config: Config) -> Self {
        let db = Database::in_memory().await.unwrap();
        let media = tempfile::tempdir().unwrap();
        let state = AppState::new(db, Arc::new(LocalBlobStore::new(media.path())), config).with_builtin_packs(vec![]);
        Self { app: app(state.clone()), state, _media: media }
    }

    async fn send(&self, req: Request<Body>) -> Res {
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        Res { status, body: serde_json::from_slice(&bytes).unwrap_or(Value::Null) }
    }

    async fn json(&self, method: &str, uri: &str, token: Option<&str>, body: Value) -> Res {
        let mut req = Request::builder().method(method).uri(uri).header("content-type", "application/json");
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        self.send(req.body(Body::from(body.to_string())).unwrap()).await
    }

    async fn get(&self, uri: &str) -> Res {
        self.send(Request::get(uri).body(Body::empty()).unwrap()).await
    }

    async fn signup_as(&self, email: &str, org: &str) -> Res {
        self.json(
            "POST",
            "/api/v1/auth/signup",
            None,
            json!({ "email": email, "password": "correct horse battery", "name": "Ada", "organization": org }),
        )
        .await
    }

    /// Sign up (the server must take it) and return (token, tenant id).
    async fn signup(&self, email: &str, org: &str) -> (String, String) {
        let r = self.signup_as(email, org).await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.body);
        (r.body["token"].as_str().unwrap().to_owned(), r.body["me"]["tenants"][0]["id"].as_str().unwrap().to_owned())
    }

    async fn upload(&self, token: &str, tenant: &str, mut bytes: Vec<u8>) -> Res {
        // Uploads must be what they say: start it as a PNG.
        let k = bytes.len().min(8);
        bytes[..k].copy_from_slice(&b"\x89PNG\r\n\x1a\n"[..k]);
        let req = Request::post(format!("/api/v1/tenants/{tenant}/assets?name=a.png"))
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "image/png")
            .body(Body::from(bytes))
            .unwrap();
        self.send(req).await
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

// ---------------------------------------------------------------------------
// Sign-up is closed by default
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_default_is_closed_and_the_first_account_is_the_owner() {
    assert_eq!(Config::default().signup, Signup::Closed);
    let c = Client::new(Config::default()).await;
    assert_eq!(c.get("/api/v1/auth/signup").await.body, json!({ "open": true }), "the first account may be made");
    let (token, tenant) = c.signup("ada@example.com", "Acme").await;
    let me = c.json("GET", "/api/v1/me", Some(&token), Value::Null).await;
    assert_eq!(me.body["tenants"][0]["role"], "owner");
    assert_eq!(me.body["tenants"][0]["id"], tenant);

    // From then on it is closed, with a clear answer.
    assert_eq!(c.get("/api/v1/auth/signup").await.body, json!({ "open": false }));
    let refused = c.signup_as("bob@example.com", "Bob's").await;
    assert_eq!((refused.status, refused.body["error"].as_str()), (StatusCode::FORBIDDEN, Some("signup_closed")), "{:?}", refused.body);
    let message = refused.body["message"].as_str().unwrap();
    assert!(message.contains("invite") && message.contains("SCORMCRAFT_SIGNUP=open"), "{message}");
    assert_eq!(c.state.db.user_count().await.unwrap(), 1, "nothing was created");
    // The same answer for an address that already has an account: it tells nothing.
    let again = c.signup_as("ada@example.com", "Acme").await;
    assert_eq!(again.body["error"], "signup_closed");
}

#[tokio::test]
async fn two_first_sign_ups_at_once_make_one_account() {
    let c = Client::new(Config::default()).await;
    let (a, b) = tokio::join!(c.signup_as("ada@example.com", "A"), c.signup_as("bob@example.com", "B"));
    let mut statuses = [a.status, b.status];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::CREATED, StatusCode::FORBIDDEN]);
    assert_eq!(c.state.db.user_count().await.unwrap(), 1);
}

#[tokio::test]
async fn an_invited_address_can_still_sign_up_and_join() {
    let c = Client::new(Config::default()).await;
    let (owner, t) = c.signup("ada@example.com", "Acme").await;
    let sent = c
        .json("POST", &format!("/api/v1/tenants/{t}/members"), Some(&owner), json!({ "email": "Bob@Example.com", "role": "author" }))
        .await;
    assert_eq!(sent.status, StatusCode::CREATED, "{:?}", sent.body);
    // Someone else is still refused.
    assert_eq!(c.signup_as("eve@example.com", "Eve").await.body["error"], "signup_closed");
    // The invited address makes its account...
    let (bob, _) = c.signup("bob@example.com", "Bob's").await;
    // ...and opens the link.
    let token = sent.body["link"].as_str().unwrap().split_once('#').unwrap().1.to_owned();
    let joined = c.json("POST", "/api/v1/invitations/accept", Some(&bob), json!({ "token": token })).await;
    assert_eq!(joined.status, StatusCode::OK, "{:?}", joined.body);
    assert_eq!(joined.body["role"], "author");
}

#[tokio::test]
async fn only_owners_and_admins_invite_and_look_alike_addresses_do_not_match() {
    let c = Client::new(Config::default()).await;
    let (owner, t) = c.signup("ada@example.com", "Acme").await;
    let invite = |token: String, email: &'static str| {
        let (c, t) = (&c, t.clone());
        async move { c.json("POST", &format!("/api/v1/tenants/{t}/members"), Some(&token), json!({ "email": email, "role": "viewer" })).await }
    };
    // An author joins, and can't invite anyone.
    let sent = invite(owner.clone(), "bob@example.com").await;
    assert_eq!(sent.status, StatusCode::CREATED);
    let sent = c.json("POST", &format!("/api/v1/tenants/{t}/members"), Some(&owner), json!({ "email": "bob@example.com", "role": "author" })).await;
    let token = sent.body["link"].as_str().unwrap().split_once('#').unwrap().1.to_owned();
    let (bob, _) = c.signup("bob@example.com", "Bob's").await;
    let joined = c.json("POST", "/api/v1/invitations/accept", Some(&bob), json!({ "token": token })).await;
    assert_eq!(joined.status, StatusCode::OK, "{:?}", joined.body);
    assert_eq!(invite(bob.clone(), "carol@example.com").await.status, StatusCode::FORBIDDEN);
    // The Kelvin-sign spelling of an invited address is not that address.
    let k = invite(owner.clone(), "\u{212A}im@example.com").await;
    assert_eq!(k.status, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", k.body);
    assert_eq!(invite(owner.clone(), "kim@example.com").await.status, StatusCode::CREATED);
    let lookalike = c.signup_as("\u{212A}im@example.com", "Kim").await;
    assert!(!lookalike.status.is_success(), "the look-alike must not sign up as the invited address: {:?}", lookalike.body);
    assert_eq!(c.signup_as("kim@example.com", "Kim").await.status, StatusCode::CREATED);
}

#[tokio::test]
async fn open_sign_up_lets_anyone_in() {
    let c = Client::new(Config { signup: Signup::Open, ..Config::default() }).await;
    c.signup("ada@example.com", "Acme").await;
    c.signup("bob@example.com", "Bob's").await;
    assert_eq!(c.get("/api/v1/auth/signup").await.body, json!({ "open": true }));
}

// ---------------------------------------------------------------------------
// Storage quota and upload rate
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_organisation_cannot_store_past_its_quota() {
    let c = Client::new(Config { signup: Signup::Open, storage_quota_bytes: 2000, ..Config::default() }).await;
    let (token, t) = c.signup("ada@example.com", "Acme").await;
    let (other, ot) = c.signup("bob@example.com", "Bob's").await;
    let first = c.upload(&token, &t, vec![1u8; 1500]).await;
    assert_eq!(first.status, StatusCode::CREATED, "{:?}", first.body);
    // 1,500 + 1,500 doesn't fit: refused with a clear message, nothing kept.
    let full = c.upload(&token, &t, vec![2u8; 1500]).await;
    assert_eq!((full.status.as_u16(), full.body["error"].as_str()), (507, Some("storage_full")), "{:?}", full.body);
    let message = full.body["message"].as_str().unwrap();
    assert!(message.contains("Storage full") && message.contains("SCORMCRAFT_STORAGE_QUOTA_GB"), "{message}");
    let list = c.json("GET", &format!("/api/v1/tenants/{t}/assets"), Some(&token), Value::Null).await;
    assert_eq!(list.body["items"].as_array().unwrap().len(), 1);
    // Saving a course that no longer fits is refused the same way.
    let big = {
        let mut c = course();
        c["metadata"]["description"] = json!({ "en": "x".repeat(600) });
        c
    };
    let r = c.json("POST", &format!("/api/v1/tenants/{t}/courses"), Some(&token), big).await;
    assert_eq!((r.status.as_u16(), r.body["error"].as_str()), (507, Some("storage_full")), "{:?}", r.body);
    // Another organisation has its own room.
    assert_eq!(c.upload(&other, &ot, vec![3u8; 1500]).await.status, StatusCode::CREATED);
    // Deleting the file makes room again.
    let asset = first.body["id"].as_str().unwrap();
    let del = c.json("DELETE", &format!("/api/v1/tenants/{t}/assets/{asset}"), Some(&token), Value::Null).await;
    assert_eq!(del.status, StatusCode::NO_CONTENT);
    assert_eq!(c.upload(&token, &t, vec![4u8; 1500]).await.status, StatusCode::CREATED);
}

#[tokio::test]
async fn saved_revisions_count_toward_the_quota_and_pruning_frees_room() {
    let c = Client::new(Config { signup: Signup::Open, storage_quota_bytes: 8000, ..Config::default() }).await;
    c.state.db.set_retention(scormcraft_store::RetentionPolicy { keep_last: 2, daily_days: 0 });
    let (token, t) = c.signup("ada@example.com", "Acme").await;
    let tenant = scormcraft_core::Id::try_from(t.clone()).unwrap();
    let course_id = scormcraft_core::Id::try_from(id(1)).unwrap();
    let doc = |n: usize| {
        let mut d = course();
        d["metadata"]["description"] = json!({ "en": "y".repeat(n) });
        d
    };
    assert_eq!(c.json("POST", &format!("/api/v1/tenants/{t}/courses"), Some(&token), doc(400)).await.status, StatusCode::CREATED);
    let before = c.state.db.storage_used(&tenant).await.unwrap();
    assert!(before > 400, "{before}");
    // Save until the revisions fill the room: the next save frees old ones first.
    let mut revision = 1;
    for _ in 0..12 {
        let r = c.json("PUT", &format!("/api/v1/tenants/{t}/courses/{}", id(1)), Some(&token), json!({ "revision": revision, "course": doc(400) })).await;
        if r.status == StatusCode::OK {
            revision += 1;
        } else {
            panic!("save {revision} failed: {:?} {:?}", r.status, r.body);
        }
    }
    let kept = c.state.db.list_revisions(&tenant, &course_id).await.unwrap();
    assert!(kept.len() < 13, "old revisions were pruned to make room, {} kept", kept.len());
    assert_eq!(kept[0].revision, 13, "the newest is kept");
    assert!(c.state.db.storage_used(&tenant).await.unwrap() <= 8000);
}

#[tokio::test]
async fn uploads_are_rate_limited_per_user() {
    let limits = Limits { upload_per_user: Rate::new(2, Duration::from_secs(3600)), ..Limits::default() };
    let c = Client::new(Config { signup: Signup::Open, limits, ..Config::default() }).await;
    let (token, t) = c.signup("ada@example.com", "Acme").await;
    let (other, ot) = c.signup("bob@example.com", "Bob's").await;
    for _ in 0..2 {
        assert_eq!(c.upload(&token, &t, vec![1u8; 10]).await.status, StatusCode::CREATED);
    }
    assert_eq!(c.upload(&token, &t, vec![1u8; 10]).await.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(c.upload(&other, &ot, vec![1u8; 10]).await.status, StatusCode::CREATED, "another user is unaffected");
}

// ---------------------------------------------------------------------------
// Reviewer endpoints
// ---------------------------------------------------------------------------

async fn shared(config: Config) -> (Client, String, String, String) {
    let c = Client::new(Config { signup: Signup::Open, ..config }).await;
    let (token, t) = c.signup("ada@example.com", "Acme").await;
    assert_eq!(c.json("POST", &format!("/api/v1/tenants/{t}/courses"), Some(&token), course()).await.status, StatusCode::CREATED);
    let link = c
        .json("POST", &format!("/api/v1/tenants/{t}/courses/{}/review-links", id(1)), Some(&token), json!({ "name": "Grace", "email": "grace@example.com" }))
        .await;
    assert_eq!(link.status, StatusCode::CREATED, "{:?}", link.body);
    let review = link.body["token"].as_str().unwrap().to_owned();
    (c, token, t, review)
}

#[tokio::test]
async fn reviewer_requests_are_throttled_per_link() {
    let limits = Limits { review_view_per_link: Rate::new(3, Duration::from_secs(3600)), ..Limits::default() };
    let (c, _token, _t, review) = shared(Config { limits, ..Config::default() }).await;
    let page = format!("/api/v1/review/{review}");
    let comments = format!("/api/v1/review/{review}/comments");
    assert_eq!(c.get(&page).await.status, StatusCode::OK);
    assert_eq!(c.get(&comments).await.status, StatusCode::OK);
    assert_eq!(c.get(&format!("{page}/media/none.png")).await.status, StatusCode::NOT_FOUND, "counted, then not one of the course's files");
    let limited = c.get(&page).await;
    assert_eq!((limited.status, limited.body["error"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("rate_limited")));
    assert_eq!(c.get(&comments).await.status, StatusCode::TOO_MANY_REQUESTS, "the media and comments share the link's share");
}

#[tokio::test]
async fn reviewer_requests_are_throttled_per_address() {
    let limits = Limits { review_view_per_ip: Rate::new(2, Duration::from_secs(3600)), ..Limits::default() };
    let (c, token, t, first) = shared(Config { limits, ..Config::default() }).await;
    let second = c
        .json("POST", &format!("/api/v1/tenants/{t}/courses/{}/review-links", id(1)), Some(&token), json!({ "name": "Hal", "email": "hal@example.com" }))
        .await
        .body["token"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(c.get(&format!("/api/v1/review/{first}")).await.status, StatusCode::OK);
    assert_eq!(c.get(&format!("/api/v1/review/{second}")).await.status, StatusCode::OK);
    // Same address (the tests share one), a different link: still throttled.
    assert_eq!(c.get(&format!("/api/v1/review/{second}/comments")).await.status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn hosted_review_comments_are_cleaned_like_a_review_file() {
    let (c, token, t, review) = shared(Config::default()).await;
    let hostile = "  hello\u{0}\u{7} wor\u{202E}ld\u{2066}!\r\nline\u{200B}2  ";
    let r = c.json("POST", &format!("/api/v1/review/{review}/comments"), None, json!({ "body": hostile })).await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.body);
    // The same function the review-file path uses.
    let expected = scormcraft_export::clean_text(hostile);
    assert_eq!(expected, "hello world!\nline2");
    assert_eq!(r.body["body"], expected);
    let back = c.get(&format!("/api/v1/review/{review}/comments")).await;
    assert_eq!(back.body["items"][0]["body"], expected);
    let members = c.json("GET", &format!("/api/v1/tenants/{t}/courses/{}/comments", id(1)), Some(&token), Value::Null).await;
    assert_eq!(members.body["items"][0]["body"], expected);
    // A comment of nothing but control characters is empty, so refused.
    let empty = c.json("POST", &format!("/api/v1/review/{review}/comments"), None, json!({ "body": "\u{0}\u{202E} " })).await;
    assert_eq!(empty.status, StatusCode::UNPROCESSABLE_ENTITY);
    // Reviewer names are cleaned too, when a link is made.
    let link = c
        .json("POST", &format!("/api/v1/tenants/{t}/courses/{}/review-links", id(1)), Some(&token), json!({ "name": "Hal\u{202E}\u{0}9", "email": "hal@example.com" }))
        .await;
    assert_eq!(link.body["link"]["reviewerName"], "Hal9");
}

#[tokio::test]
async fn one_cleaning_function_for_every_way_in() {
    for s in ["plain", "a\u{0}b", "\u{202A}x\u{202C}", "tab\there", "cr\rlf\r\n", "\u{FEFF}bom", "zero\u{200D}width", "  padded  "] {
        assert_eq!(scormcraft_export::clean_text(s), scormcraft_core::text::clean_text(s), "{s:?}");
    }
}

// ---------------------------------------------------------------------------
// Housekeeping
// ---------------------------------------------------------------------------

#[tokio::test]
async fn maintenance_purges_expired_sessions_only() {
    let c = Client::new(Config { signup: Signup::Open, ..Config::default() }).await;
    let (token, _) = c.signup("ada@example.com", "Acme").await;
    let user = c.state.db.session_user(&scormcraft_auth::token_hash(&token)).await.unwrap();
    for i in 0..5 {
        let gone = scormcraft_core::now() - chrono::Duration::hours(1 + i);
        c.state.db.create_session(&user.id, &format!("expired-{i}"), gone).await.unwrap();
    }
    let (sessions, _) = c.state.run_maintenance().await.unwrap();
    assert_eq!(sessions, 5);
    assert_eq!(c.state.run_maintenance().await.unwrap().0, 0, "nothing left to purge");
    assert!(c.state.db.session_user(&scormcraft_auth::token_hash(&token)).await.is_ok(), "a live session stays");
}

#[tokio::test]
async fn maintenance_prunes_old_revisions_of_every_course() {
    let c = Client::new(Config { signup: Signup::Open, ..Config::default() }).await;
    c.state.db.set_retention(scormcraft_store::RetentionPolicy { keep_last: 3, daily_days: 0 });
    let (token, t) = c.signup("ada@example.com", "Acme").await;
    c.json("POST", &format!("/api/v1/tenants/{t}/courses"), Some(&token), course()).await;
    for n in 1..=9 {
        let r = c.json("PUT", &format!("/api/v1/tenants/{t}/courses/{}", id(1)), Some(&token), json!({ "revision": n, "course": course() })).await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    }
    let tenant = scormcraft_core::Id::try_from(t.clone()).unwrap();
    let course_id = scormcraft_core::Id::try_from(id(1)).unwrap();
    assert_eq!(c.state.db.list_revisions(&tenant, &course_id).await.unwrap().len(), 10);
    let (_, revisions) = c.state.run_maintenance().await.unwrap();
    assert_eq!(revisions, 7);
    let left: Vec<u64> = c.state.db.list_revisions(&tenant, &course_id).await.unwrap().iter().map(|r| r.revision).collect();
    assert_eq!(left, vec![10, 9, 8]);
    // Restoring a kept revision still works.
    assert!(c.state.db.get_revision(&tenant, &course_id, 9).await.is_ok());
}

/// Files to import are kept on disk while they arrive: slow ones take
/// neither an import slot nor, past two, anyone's room.
#[tokio::test]
async fn files_to_import_that_never_finish_do_not_stop_others() {
    let c = Client::new(Config { signup: Signup::Open, ..Config::default() }).await;
    let (ada, t1) = c.signup("ada@example.com", "Acme").await;
    let (bob, t2) = c.signup("bob@example.com", "Bolt").await;
    let import = |token: &str, t: &str, body: Body| {
        c.send(Request::post(format!("/api/v1/tenants/{t}/import")).header("authorization", format!("Bearer {token}")).body(body).unwrap())
    };
    let never = || {
        let some = futures_util::stream::iter([Ok::<_, std::io::Error>(vec![0u8; 1 << 20])]);
        Body::from_stream(futures_util::StreamExt::chain(some, futures_util::stream::pending()))
    };
    let mut first = std::pin::pin!(import(&ada, &t1, never()));
    let mut second = std::pin::pin!(import(&ada, &t1, never()));
    for sending in [&mut first, &mut second] {
        assert!(tokio::time::timeout(Duration::from_millis(300), sending).await.is_err());
    }
    assert_eq!(import(&ada, &t1, never()).await.status, StatusCode::TOO_MANY_REQUESTS);
    // Bob's is read, and refused only for what it is.
    let r = import(&bob, &t2, Body::from("not a course")).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{:?}", r.body);
}
