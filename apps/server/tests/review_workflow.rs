//! The review workflow: reactions, per-slide approval, the review queue,
//! the review report and comparing revisions. Every route is tried as a
//! member with too little access and as another organisation.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use scormcraft_server::{app, AppState, Config, Signup};
use scormcraft_store::{Database, LocalBlobStore};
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

impl Res {
    fn text(&self) -> String {
        String::from_utf8(self.bytes.clone()).unwrap()
    }
}

impl Client {
    async fn new(config: Config) -> Self {
        let config = Config { signup: Signup::Open, ..config };
        let db = Database::in_memory().await.unwrap();
        let media = tempfile::tempdir().unwrap();
        let state = AppState::new(db, Arc::new(LocalBlobStore::new(media.path())), config).with_builtin_packs(vec![]);
        Self { app: app(state), _media: media }
    }

    async fn send(&self, req: Request<Body>) -> Res {
        let res = self.app.clone().oneshot(req).await.unwrap();
        let (status, headers) = (res.status(), res.headers().clone());
        let bytes = res.into_body().collect().await.unwrap().to_bytes().to_vec();
        Res { status, headers, body: serde_json::from_slice(&bytes).unwrap_or(Value::Null), bytes }
    }

    async fn json(&self, method: &str, uri: &str, token: Option<&str>, body: Value) -> Res {
        let mut req = Request::builder().method(method).uri(uri).header("content-type", "application/json");
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        self.send(req.body(Body::from(body.to_string())).unwrap()).await
    }

    async fn get(&self, uri: &str, token: &str) -> Res {
        self.send(Request::get(uri).header("authorization", format!("Bearer {token}")).body(Body::empty()).unwrap()).await
    }

    async fn signup(&self, email: &str, org: &str) -> (String, String) {
        let r = self
            .json("POST", "/api/v1/auth/signup", None, json!({ "email": email, "password": "correct horse battery", "name": "Ada", "organization": org }))
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.body);
        (r.body["token"].as_str().unwrap().to_owned(), r.body["me"]["tenants"][0]["id"].as_str().unwrap().to_owned())
    }

    /// `who` (signed in as `email`) joins organisation `t` as `role`.
    async fn join(&self, owner: &str, t: &str, email: &str, role: &str, who: &str) {
        let sent = self.json("POST", &format!("/api/v1/tenants/{t}/members"), Some(owner), json!({ "email": email, "role": role })).await;
        assert_eq!(sent.status, StatusCode::CREATED, "{:?}", sent.body);
        let token = sent.body["link"].as_str().unwrap().split_once('#').unwrap().1.to_owned();
        let r = self.json("POST", "/api/v1/invitations/accept", Some(who), json!({ "token": token })).await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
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
            { "id": id(3), "name": "Welcome", "type": "content" },
            { "id": id(4), "name": "Rules", "type": "content" }
        ]}]
    })
}

/// An organisation with a course, its owner, a member of each other role,
/// an outsider with an account of their own, and a link for Grace.
struct World {
    c: Client,
    owner: String,
    author: String,
    reviewer: String,
    viewer: String,
    outsider: String,
    t: String,
    grace: String,
}

impl World {
    fn course_uri(&self, tail: &str) -> String {
        format!("/api/v1/tenants/{}/courses/{}{tail}", self.t, id(1))
    }

    fn grace_uri(&self, tail: &str) -> String {
        format!("/api/v1/review/{}{tail}", self.grace)
    }
}

async fn world() -> World {
    world_with(Config::default()).await
}

async fn world_with(config: Config) -> World {
    let c = Client::new(config).await;
    let (owner, t) = c.signup("ada@example.com", "Acme").await;
    let (author, _) = c.signup("amy@example.com", "Amy's").await;
    let (reviewer, _) = c.signup("rob@example.com", "Rob's").await;
    let (viewer, _) = c.signup("val@example.com", "Val's").await;
    let (outsider, _) = c.signup("eve@example.com", "Eve's").await;
    c.join(&owner, &t, "amy@example.com", "author", &author).await;
    c.join(&owner, &t, "rob@example.com", "reviewer", &reviewer).await;
    c.join(&owner, &t, "val@example.com", "viewer", &viewer).await;
    assert_eq!(c.json("POST", &format!("/api/v1/tenants/{t}/courses"), Some(&owner), course()).await.status, StatusCode::CREATED);
    let link = c
        .json("POST", &format!("/api/v1/tenants/{t}/courses/{}/review-links", id(1)), Some(&owner), json!({ "name": "Grace", "email": "grace@example.com" }))
        .await;
    let grace = link.body["token"].as_str().unwrap().to_owned();
    World { c, owner, author, reviewer, viewer, outsider, t, grace }
}

// ---------------------------------------------------------------------------
// Reactions
// ---------------------------------------------------------------------------

#[tokio::test]
async fn reactions_are_given_counted_and_taken_back_by_members_and_reviewers() {
    let w = world().await;
    let thread = w.c.json("POST", &w.grace_uri("/comments"), None, json!({ "body": "Typo", "slideId": id(3) })).await.body["id"].as_str().unwrap().to_owned();

    // A member and the reviewer both like it.
    let react = w.c.json("PUT", &w.course_uri(&format!("/comments/{thread}/reactions")), Some(&w.owner), json!({ "reaction": "thumbs_up", "on": true })).await;
    assert_eq!(react.status, StatusCode::OK, "{:?}", react.body);
    assert_eq!(react.body, json!([{ "reaction": "thumbs_up", "count": 1, "mine": true }]));
    let theirs = w.c.json("PUT", &w.grace_uri(&format!("/comments/{thread}/reactions")), None, json!({ "reaction": "thumbs_up", "on": true })).await;
    assert_eq!(theirs.body, json!([{ "reaction": "thumbs_up", "count": 2, "mine": true }]));

    // Each side sees the count, and "mine" is about the one asking.
    let member_view = w.c.get(&w.course_uri("/comments"), &w.reviewer).await;
    assert_eq!(member_view.body["items"][0]["reactions"], json!([{ "reaction": "thumbs_up", "count": 2, "mine": false }]));
    let reviewer_view = w.c.send(Request::get(w.grace_uri("/comments")).body(Body::empty()).unwrap()).await;
    assert_eq!(reviewer_view.body["items"][0]["reactions"], json!([{ "reaction": "thumbs_up", "count": 2, "mine": true }]));

    // Taking it back.
    let off = w.c.json("PUT", &w.course_uri(&format!("/comments/{thread}/reactions")), Some(&w.owner), json!({ "reaction": "thumbs_up", "on": false })).await;
    assert_eq!(off.body, json!([{ "reaction": "thumbs_up", "count": 1, "mine": false }]));

    // Only the fixed set, and never text.
    for bad in ["<script>", "", "THUMBS_UP", "\u{1F44D}"] {
        let r = w.c.json("PUT", &w.course_uri(&format!("/comments/{thread}/reactions")), Some(&w.owner), json!({ "reaction": bad, "on": true })).await;
        assert!(r.status.is_client_error() && r.status != StatusCode::FORBIDDEN, "{bad}: {}", r.status);
    }
}

#[tokio::test]
async fn reactions_need_the_comment_permission_and_the_right_organisation() {
    let w = world().await;
    let thread = w.c.json("POST", &w.grace_uri("/comments"), None, json!({ "body": "Typo" })).await.body["id"].as_str().unwrap().to_owned();
    let uri = w.course_uri(&format!("/comments/{thread}/reactions"));
    let body = json!({ "reaction": "heart", "on": true });

    assert_eq!(w.c.json("PUT", &uri, Some(&w.viewer), body.clone()).await.status, StatusCode::FORBIDDEN, "a viewer can't react");
    assert_eq!(w.c.json("PUT", &uri, Some(&w.outsider), body.clone()).await.status, StatusCode::NOT_FOUND, "another organisation");
    assert_eq!(w.c.json("PUT", &uri, None, body.clone()).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(w.c.json("PUT", &uri, Some(&w.reviewer), body.clone()).await.status, StatusCode::OK, "a reviewer member can");
    assert_eq!(w.c.json("PUT", &uri, Some(&w.author), body).await.status, StatusCode::OK, "so can an author");
}

#[tokio::test]
async fn a_reviewer_reacts_only_inside_their_own_threads() {
    let w = world().await;
    let note = w.c.json("POST", &w.course_uri("/comments"), Some(&w.owner), json!({ "body": "Team note" })).await.body["id"].as_str().unwrap().to_owned();
    let other = w
        .c
        .json("POST", &w.course_uri("/review-links"), Some(&w.owner), json!({ "name": "Hugo", "email": "hugo@example.com" }))
        .await
        .body["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let theirs = w.c.json("POST", &format!("/api/v1/review/{other}/comments"), None, json!({ "body": "Mine" })).await.body["id"].as_str().unwrap().to_owned();

    let body = json!({ "reaction": "eyes", "on": true });
    assert_eq!(w.c.json("PUT", &w.grace_uri(&format!("/comments/{note}/reactions")), None, body.clone()).await.status, StatusCode::NOT_FOUND);
    assert_eq!(w.c.json("PUT", &w.grace_uri(&format!("/comments/{theirs}/reactions")), None, body.clone()).await.status, StatusCode::NOT_FOUND);
    let wrong = format!("/api/v1/review/{}/comments/{note}/reactions", "0".repeat(64));
    assert_eq!(w.c.json("PUT", &wrong, None, body).await.status, StatusCode::UNAUTHORIZED);
}

// ---------------------------------------------------------------------------
// Approval
// ---------------------------------------------------------------------------

async fn set(w: &World, who: &str, slide: u32, status: &str) -> Res {
    // Looking at the course as it is now.
    let now = w.c.get(&w.course_uri(""), &w.owner).await.body["revision"].as_u64().unwrap();
    set_seen(w, who, slide, status, now).await
}

async fn set_seen(w: &World, who: &str, slide: u32, status: &str, revision: u64) -> Res {
    w.c.json("PUT", &w.course_uri(&format!("/slides/{}/approval", id(slide))), Some(who), json!({ "status": status, "revision": revision })).await
}

#[tokio::test]
async fn an_approval_is_for_the_slide_the_reviewer_saw() {
    let w = world().await;
    let mut edited = course();
    edited["scenes"][0]["slides"][0]["name"] = json!("Swapped");
    let saved = w.c.json("PUT", &w.course_uri(""), Some(&w.author), json!({ "revision": 1, "course": edited })).await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.body);

    // The reviewer still has revision 1 open.
    let r = set_seen(&w, &w.reviewer, 3, "approved", 1).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{:?}", r.body);
    assert_eq!(r.body["currentRevision"], 2);
    // A slide that didn't change can be approved from there.
    assert_eq!(set_seen(&w, &w.reviewer, 4, "approved", 1).await.status, StatusCode::OK);
    // A revision that never was shows nothing about what they saw.
    assert_eq!(set_seen(&w, &w.reviewer, 3, "approved", 99).await.status, StatusCode::CONFLICT);
    assert_eq!(set_seen(&w, &w.reviewer, 3, "approved", 2).await.status, StatusCode::OK);
    // Not saying which is refused.
    let r = w.c.json("PUT", &w.course_uri(&format!("/slides/{}/approval", id(3))), Some(&w.reviewer), json!({ "status": "approved" })).await;
    assert!(r.status.is_client_error());
}

#[tokio::test]
async fn reading_the_queue_and_commenting_are_throttled_per_person() {
    let w = world().await;
    let queue = format!("/api/v1/tenants/{}/review-queue", w.t);
    for _ in 0..30 {
        assert_eq!(w.c.get(&queue, &w.viewer).await.status, StatusCode::OK);
    }
    assert_eq!(w.c.get(&queue, &w.viewer).await.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(w.c.get(&w.course_uri("/compare?from=1&to=1"), &w.viewer).await.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(w.c.get(&queue, &w.owner).await.status, StatusCode::OK, "someone else isn't held up");

    let mut last = StatusCode::OK;
    for _ in 0..130 {
        last = w.c.json("POST", &w.course_uri("/comments"), Some(&w.reviewer), json!({ "body": "x" })).await.status;
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn slides_move_through_review_with_a_progress_summary() {
    let w = world().await;
    let start = w.c.get(&w.course_uri("/approvals"), &w.owner).await;
    assert_eq!(start.body["summary"], json!({ "total": 2, "draft": 2, "inReview": 0, "approved": 0, "changesRequested": 0 }));
    assert_eq!(start.body["slides"][0]["status"], "draft");

    assert_eq!(set(&w, &w.author, 3, "in_review").await.status, StatusCode::OK);
    assert_eq!(set(&w, &w.author, 4, "in_review").await.status, StatusCode::OK);
    let approved = set(&w, &w.reviewer, 3, "approved").await;
    assert_eq!(approved.status, StatusCode::OK, "{:?}", approved.body);
    let asked = set(&w, &w.reviewer, 4, "changes_requested").await;
    assert_eq!(asked.body["summary"], json!({ "total": 2, "draft": 0, "inReview": 0, "approved": 1, "changesRequested": 1 }));
    assert_eq!(asked.body["slides"][0]["setBy"], "Ada");

    // Back to draft clears it.
    assert_eq!(set(&w, &w.author, 4, "draft").await.body["summary"]["draft"], 1);

    // A slide that isn't in the course is refused.
    assert_eq!(set(&w, &w.owner, 9, "approved").await.status, StatusCode::UNPROCESSABLE_ENTITY);
    // As is a status that doesn't exist.
    assert!(set(&w, &w.owner, 3, "published").await.status.is_client_error());
}

#[tokio::test]
async fn approval_routes_check_role_and_organisation() {
    let w = world().await;
    // Viewers read but don't change anything.
    assert_eq!(w.c.get(&w.course_uri("/approvals"), &w.viewer).await.status, StatusCode::OK);
    assert_eq!(set(&w, &w.viewer, 3, "approved").await.status, StatusCode::FORBIDDEN);
    assert_eq!(set(&w, &w.viewer, 3, "in_review").await.status, StatusCode::FORBIDDEN);
    // A reviewer can approve and ask for changes but doesn't send slides to review.
    assert_eq!(set(&w, &w.reviewer, 3, "in_review").await.status, StatusCode::FORBIDDEN);
    assert_eq!(set(&w, &w.reviewer, 3, "draft").await.status, StatusCode::FORBIDDEN);
    assert_eq!(set(&w, &w.reviewer, 3, "approved").await.status, StatusCode::OK);
    // Another organisation sees and changes nothing.
    assert_eq!(w.c.get(&w.course_uri("/approvals"), &w.outsider).await.status, StatusCode::NOT_FOUND);
    assert_eq!(set(&w, &w.outsider, 3, "approved").await.status, StatusCode::NOT_FOUND);
    // No session.
    let anon = w.c.json("PUT", &w.course_uri(&format!("/slides/{}/approval", id(3))), None, json!({ "status": "approved", "revision": 1 })).await;
    assert_eq!(anon.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn editing_an_approved_slide_puts_it_back_in_review() {
    let w = world().await;
    set(&w, &w.owner, 3, "approved").await;
    set(&w, &w.owner, 4, "changes_requested").await;

    // Edit both slides and save.
    let mut edited = course();
    edited["scenes"][0]["slides"][0]["name"] = json!("Welcome!");
    edited["scenes"][0]["slides"][1]["name"] = json!("Rules!");
    let saved = w.c.json("PUT", &w.course_uri(""), Some(&w.owner), json!({ "revision": 1, "course": edited })).await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.body);

    let after = w.c.get(&w.course_uri("/approvals"), &w.owner).await;
    assert_eq!(after.body["slides"][0]["status"], "in_review");
    assert_eq!(after.body["slides"][0]["resetByEdit"], true);
    assert_eq!(after.body["summary"]["approved"], 0);
    // A slide with changes requested stays so: its reviewer decides when it is done.
    assert_eq!(after.body["slides"][1]["status"], "changes_requested");

    // Approving the edited slide stands until it is edited again.
    set(&w, &w.owner, 3, "approved").await;
    let again = w.c.get(&w.course_uri("/approvals"), &w.owner).await;
    assert_eq!((again.body["slides"][0]["status"].clone(), again.body["slides"][0]["resetByEdit"].clone()), (json!("approved"), json!(false)));
    // Editing a different slide leaves it alone.
    let mut other = course();
    other["scenes"][0]["slides"][0]["name"] = json!("Welcome!");
    other["scenes"][0]["slides"][1]["name"] = json!("Rules, again");
    assert_eq!(w.c.json("PUT", &w.course_uri(""), Some(&w.owner), json!({ "revision": 2, "course": other })).await.status, StatusCode::OK);
    assert_eq!(w.c.get(&w.course_uri("/approvals"), &w.owner).await.body["slides"][0]["status"], "approved");
}

// ---------------------------------------------------------------------------
// Queue
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_queue_lists_courses_waiting_on_review_for_this_organisation_only() {
    let w = world().await;
    let queue = format!("/api/v1/tenants/{}/review-queue", w.t);
    assert!(w.c.get(&queue, &w.owner).await.body["items"].as_array().unwrap().is_empty(), "nothing is waiting yet");

    set(&w, &w.owner, 3, "in_review").await;
    set(&w, &w.owner, 4, "changes_requested").await;
    w.c.json("POST", &w.grace_uri("/comments"), None, json!({ "body": "Hm" })).await;
    let q = w.c.get(&queue, &w.viewer).await;
    assert_eq!(q.status, StatusCode::OK);
    let item = &q.body["items"][0];
    assert_eq!(item["title"], "Safety 101");
    assert_eq!(item["summary"]["changesRequested"], 1);
    assert_eq!(item["summary"]["inReview"], 1);
    assert_eq!(item["openThreads"], 1);

    // A course with everything approved and nothing open drops off.
    set(&w, &w.owner, 3, "approved").await;
    set(&w, &w.owner, 4, "approved").await;
    let thread = w.c.get(&w.course_uri("/comments"), &w.owner).await.body["items"][0]["id"].as_str().unwrap().to_owned();
    w.c.json("PUT", &w.course_uri(&format!("/comments/{thread}/resolved")), Some(&w.owner), json!({ "resolved": true })).await;
    assert!(w.c.get(&queue, &w.owner).await.body["items"].as_array().unwrap().is_empty());

    // Another organisation sees none of it, and can't read this one's queue.
    set(&w, &w.owner, 3, "in_review").await;
    assert_eq!(w.c.get(&queue, &w.outsider).await.status, StatusCode::NOT_FOUND);
    let (zed, theirs) = w.c.signup("zed@example.com", "Zed's").await;
    let own = w.c.get(&format!("/api/v1/tenants/{theirs}/review-queue"), &zed).await;
    assert!(own.body["items"].as_array().unwrap().is_empty(), "their own organisation's queue is empty");
}

// ---------------------------------------------------------------------------
// Report
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_report_downloads_as_html_and_csv_with_reviewer_text_as_plain_text() {
    let w = world().await;
    set(&w, &w.owner, 3, "approved").await;
    let nasty = "<script>alert(1)</script> & \"quotes\"";
    let thread = w.c.json("POST", &w.grace_uri("/comments"), None, json!({ "body": nasty, "slideId": id(4) })).await.body["id"].as_str().unwrap().to_owned();
    w.c.json("POST", &w.grace_uri("/comments"), None, json!({ "body": "=HYPERLINK(\"http://evil\",\"x\")" })).await;
    w.c.json("POST", &w.course_uri("/comments"), Some(&w.owner), json!({ "body": "Fixed it", "parentId": thread })).await;
    w.c.json("PUT", &w.grace_uri(&format!("/comments/{thread}/reactions")), None, json!({ "reaction": "heart", "on": true })).await;

    let html = w.c.get(&w.course_uri("/review-report"), &w.viewer).await;
    assert_eq!(html.status, StatusCode::OK);
    assert!(html.headers["content-type"].to_str().unwrap().starts_with("text/html"));
    assert!(html.headers["content-disposition"].to_str().unwrap().starts_with("attachment"));
    assert_eq!(html.headers["x-content-type-options"], "nosniff");
    let page = html.text();
    assert!(!page.contains("<script>alert"), "reviewer text must be escaped");
    assert!(page.contains("&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;quotes&quot;"));
    assert!(page.contains("1 of 2 slides approved") && page.contains("Fixed it"));

    let csv = w.c.get(&w.course_uri("/review-report?format=csv"), &w.viewer).await;
    assert!(csv.headers["content-type"].to_str().unwrap().starts_with("text/csv"));
    let sheet = csv.text();
    assert!(sheet.starts_with("slide,slide_status,kind,author,from_reviewer,date,resolved,reactions,text\r\n"));
    assert!(sheet.contains("'=HYPERLINK"), "a formula is neutralised: {sheet}");
    assert!(sheet.contains("heart x1") && sheet.contains("Welcome,Approved"), "{sheet}");

    assert_eq!(w.c.get(&w.course_uri("/review-report?format=pdf"), &w.owner).await.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(w.c.get(&w.course_uri("/review-report"), &w.outsider).await.status, StatusCode::NOT_FOUND);
    let anon = w.c.send(Request::get(w.course_uri("/review-report")).body(Body::empty()).unwrap()).await;
    assert_eq!(anon.status, StatusCode::UNAUTHORIZED);
}

// ---------------------------------------------------------------------------
// Compare
// ---------------------------------------------------------------------------

#[tokio::test]
async fn two_revisions_are_compared_slide_by_slide() {
    let w = world().await;
    let mut next = course();
    next["metadata"]["title"]["en"] = json!("Safety 102");
    next["scenes"][0]["slides"][0]["name"] = json!("Hello");
    next["scenes"][0]["slides"].as_array_mut().unwrap().push(json!({ "id": id(5), "name": "Quiz", "type": "content" }));
    assert_eq!(w.c.json("PUT", &w.course_uri(""), Some(&w.owner), json!({ "revision": 1, "course": next })).await.status, StatusCode::OK);

    let diff = w.c.get(&w.course_uri("/compare?from=1&to=2"), &w.viewer).await;
    assert_eq!(diff.status, StatusCode::OK, "{:?}", diff.body);
    assert_eq!(diff.body["courseFields"], json!(["metadata"]));
    assert_eq!(diff.body["unchanged"], 1);
    let slides = diff.body["slides"].as_array().unwrap();
    let find = |n: &str| slides.iter().find(|s| s["name"] == n).unwrap_or_else(|| panic!("{n} in {slides:?}"));
    assert_eq!((find("Hello")["change"].clone(), find("Hello")["fields"].clone()), (json!("changed"), json!(["name"])));
    assert_eq!(find("Quiz")["change"], "added");

    // Going the other way, the added slide is removed.
    let back = w.c.get(&w.course_uri("/compare?from=2&to=1"), &w.owner).await;
    assert!(back.body["slides"].as_array().unwrap().iter().any(|s| s["name"] == "Quiz" && s["change"] == "removed"));

    // Revisions that don't exist, another organisation, a bad query.
    assert_eq!(w.c.get(&w.course_uri("/compare?from=1&to=9"), &w.owner).await.status, StatusCode::NOT_FOUND);
    assert_eq!(w.c.get(&w.course_uri("/compare?from=1&to=2"), &w.outsider).await.status, StatusCode::NOT_FOUND);
    assert!(w.c.get(&w.course_uri("/compare?from=x"), &w.owner).await.status.is_client_error());
}

#[tokio::test]
async fn reordering_slides_marks_the_moved_one_not_those_it_passed() {
    let w = world().await;
    let mut three = course();
    three["scenes"][0]["slides"].as_array_mut().unwrap().push(json!({ "id": id(5), "name": "Quiz", "type": "content" }));
    w.c.json("PUT", &w.course_uri(""), Some(&w.owner), json!({ "revision": 1, "course": three.clone() })).await;
    // Quiz goes to the front.
    let slides = three["scenes"][0]["slides"].as_array_mut().unwrap();
    let quiz = slides.pop().unwrap();
    slides.insert(0, quiz);
    w.c.json("PUT", &w.course_uri(""), Some(&w.owner), json!({ "revision": 2, "course": three })).await;
    let diff = w.c.get(&w.course_uri("/compare?from=2&to=3"), &w.owner).await;
    let moved: Vec<_> = diff.body["slides"].as_array().unwrap().iter().filter(|s| s["change"] == "moved").map(|s| s["name"].clone()).collect();
    assert_eq!(moved, vec![json!("Quiz")]);
    assert_eq!(diff.body["unchanged"], 2);
}

// ---------------------------------------------------------------------------
// Exports
// ---------------------------------------------------------------------------

fn fake_player() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    std::fs::write(dir.path().join("index.html"), "<html><head></head><body><script src=\"/./assets/p.js\"></script></body></html>").unwrap();
    std::fs::write(dir.path().join("assets/p.js"), "// player").unwrap();
    dir
}

#[tokio::test]
async fn review_data_does_not_reach_any_export() {
    use std::io::Read;
    let player = fake_player();
    let w = world_with(Config { player_dir: Some(player.path().into()), ..Config::default() }).await;
    let marker = "ZEBRA-REVIEW-MARKER";
    let thread = w.c.json("POST", &w.grace_uri("/comments"), None, json!({ "body": format!("{marker} comment"), "slideId": id(3) })).await.body["id"].as_str().unwrap().to_owned();
    w.c.json("POST", &w.course_uri("/comments"), Some(&w.owner), json!({ "body": format!("{marker} reply"), "parentId": thread })).await;
    w.c.json("PUT", &w.course_uri(&format!("/comments/{thread}/reactions")), Some(&w.owner), json!({ "reaction": "heart", "on": true })).await;
    set(&w, &w.owner, 3, "approved").await;
    set(&w, &w.owner, 4, "changes_requested").await;

    for format in ["scorm12", "scorm2004", "xapi", "cmi5", "imscc", "web"] {
        let r = w.c.get(&w.course_uri(&format!("/export?format={format}")), &w.owner).await;
        assert_eq!(r.status, StatusCode::OK, "{format}");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(r.bytes)).unwrap();
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).unwrap();
            let name = f.name().unwrap().into_owned();
            let mut text = String::new();
            // Binary files can't hold the marker as text; read lossily.
            let mut raw = Vec::new();
            f.read_to_end(&mut raw).unwrap();
            text.push_str(&String::from_utf8_lossy(&raw));
            for needle in [marker, "changes_requested", "changesRequested", "in_review", "reactions", "slide_approvals", "Grace"] {
                assert!(!text.contains(needle), "{format}: {name} holds review data ({needle})");
            }
        }
    }
}
