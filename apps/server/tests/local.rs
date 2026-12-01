//! The desktop app's local profile (`scormcraft_server::ensure_profile`) and
//! the guarantee that the standalone server still wants a sign-in.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use scormcraft_auth::Role;
use scormcraft_server::{app, ensure_profile, AppState, Config, LOCAL_EMAIL, LOCAL_ORGANIZATION};
use scormcraft_store::{Database, LocalBlobStore, UserStore};
use tower::ServiceExt;

fn ttl() -> chrono::Duration {
    chrono::Duration::days(3650)
}

async fn count_users(db: &Database) -> usize {
    db.local_candidates().await.unwrap().len()
}

async fn signup(db: &Database, email: &str, name: &str, org: &str, slug: &str) -> scormcraft_store::User {
    let hash = scormcraft_auth::hash_password("correct horse battery").unwrap();
    db.create_account(email, name, &hash, org, &[slug.to_owned()]).await.unwrap().0
}

#[tokio::test]
async fn an_empty_database_gets_one_local_owner_and_a_session() {
    let db = Database::in_memory().await.unwrap();
    let p = ensure_profile(&db, ttl(), None).await.unwrap();
    assert!(p.created);
    assert_eq!(p.user.email, LOCAL_EMAIL);
    assert_eq!(count_users(&db).await, 1);
    let ms = db.memberships(&p.user.id).await.unwrap();
    assert_eq!(ms.len(), 1);
    assert_eq!(ms[0].tenant.name, LOCAL_ORGANIZATION);
    assert_eq!(ms[0].role, Role::Owner);
    let token = p.new_token.expect("a session");
    let who = db.session_user(&scormcraft_auth::token_hash(&token)).await.unwrap();
    assert_eq!(who.id, p.user.id);
}

#[tokio::test]
async fn starting_again_reuses_the_user_and_keeps_a_good_session() {
    let db = Database::in_memory().await.unwrap();
    let first = ensure_profile(&db, ttl(), None).await.unwrap();
    let token = first.new_token.unwrap();
    let again = ensure_profile(&db, ttl(), Some(&token)).await.unwrap();
    assert!(!again.created);
    assert_eq!(again.user.id, first.user.id);
    assert!(again.new_token.is_none(), "the session it has is still good");
    // A token that no longer works is replaced, still for the same user.
    let stale = ensure_profile(&db, ttl(), Some("not-a-session")).await.unwrap();
    assert_eq!(stale.user.id, first.user.id);
    assert!(stale.new_token.is_some());
    assert_eq!(count_users(&db).await, 1);
}

#[tokio::test]
async fn one_existing_user_is_used_not_a_second() {
    let db = Database::in_memory().await.unwrap();
    let ada = signup(&db, "ada@example.com", "Ada", "Acme", "acme").await;
    let p = ensure_profile(&db, ttl(), None).await.unwrap();
    assert!(!p.created);
    assert_eq!(p.user.id, ada.id);
    assert_eq!(count_users(&db).await, 1, "no second user");
    // Her organisation, and so her courses, are the ones the session sees.
    let ms = db.memberships(&p.user.id).await.unwrap();
    assert_eq!(ms.len(), 1);
    assert_eq!(ms[0].tenant.name, "Acme");
    let who = db.session_user(&scormcraft_auth::token_hash(&p.new_token.unwrap())).await.unwrap();
    assert_eq!(who.id, ada.id);
}

async fn add_course(db: &Database, tenant: &scormcraft_core::Id, user: &scormcraft_core::Id, n: u32) {
    use scormcraft_store::CourseStore;
    let id = format!("{n:08x}-0000-4000-8000-000000000000");
    let course: scormcraft_core::schema::Course = serde_json::from_value(serde_json::json!({
        "id": id,
        "metadata": { "title": { "en": "A course" } },
        "scenes": [{ "id": format!("{:08x}-0000-4000-8000-000000000001", n), "name": "Intro", "slides": [
            { "id": format!("{:08x}-0000-4000-8000-000000000002", n), "name": "Welcome", "type": "content" } ] }]
    }))
    .unwrap();
    db.create_course(tenant, course, Some(user)).await.unwrap();
}

#[tokio::test]
async fn several_users_pick_the_real_one_with_the_most_courses() {
    let db = Database::in_memory().await.unwrap();
    // The real account came first and has courses; a tool made a `.local`
    // account later, with more recent activity and one course of its own.
    let real = signup(&db, "jason@example.com", "Jason", "Jason", "jason").await;
    let tool = signup(&db, "claudeagent@podium.local", "Docs tool", "Docs", "docs").await;
    let real_tenant = db.memberships(&real.id).await.unwrap()[0].tenant.id.clone();
    let tool_tenant = db.memberships(&tool.id).await.unwrap()[0].tenant.id.clone();
    add_course(&db, &real_tenant, &real.id, 1).await;
    add_course(&db, &real_tenant, &real.id, 2).await;
    add_course(&db, &tool_tenant, &tool.id, 3).await;
    let p = ensure_profile(&db, ttl(), None).await.unwrap();
    assert_eq!(p.picked_among, 2);
    assert_eq!(p.user.id, real.id);
    assert_eq!(count_users(&db).await, 2, "neither account is created, changed or removed");
    // Even with more courses, a `.local` account loses to a real one.
    add_course(&db, &tool_tenant, &tool.id, 4).await;
    add_course(&db, &tool_tenant, &tool.id, 5).await;
    assert_eq!(ensure_profile(&db, ttl(), None).await.unwrap().user.id, real.id);
}

#[tokio::test]
async fn among_real_accounts_the_most_courses_then_the_earliest_wins() {
    let db = Database::in_memory().await.unwrap();
    let first = signup(&db, "a@example.com", "A", "A Co", "a").await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let second = signup(&db, "b@example.com", "B", "B Co", "b").await;
    // A tie: the earliest account.
    assert_eq!(ensure_profile(&db, ttl(), None).await.unwrap().user.id, first.id);
    let t = db.memberships(&second.id).await.unwrap()[0].tenant.id.clone();
    add_course(&db, &t, &second.id, 1).await;
    assert_eq!(ensure_profile(&db, ttl(), None).await.unwrap().user.id, second.id);
}

#[tokio::test]
async fn a_user_with_no_organisation_is_given_one() {
    let db = Database::in_memory().await.unwrap();
    let hash = scormcraft_auth::hash_password("correct horse battery").unwrap();
    let u = db.create_user("lone@example.com", "Lone", &hash).await.unwrap();
    let p = ensure_profile(&db, ttl(), None).await.unwrap();
    assert_eq!(p.user.id, u.id);
    assert_eq!(db.memberships(&u.id).await.unwrap().len(), 1);
}

async fn standalone() -> axum::Router {
    let db = Database::in_memory().await.unwrap();
    let media = tempfile::tempdir().unwrap();
    let state = AppState::new(db, Arc::new(LocalBlobStore::new(media.keep())), Config::default()).with_builtin_packs(vec![]);
    app(state)
}

async fn status(router: &axum::Router, method: &str, uri: &str) -> StatusCode {
    let req = Request::builder().method(method).uri(uri).header("content-type", "application/json").body(Body::from("{}")).unwrap();
    let res = router.clone().oneshot(req).await.unwrap();
    let s = res.status();
    let _ = res.into_body().collect().await;
    s
}

#[tokio::test]
async fn the_standalone_server_still_requires_sign_in() {
    let router = standalone().await;
    // A fresh server has no users, and asking for the account says "sign in".
    assert_eq!(status(&router, "GET", "/api/v1/me").await, StatusCode::UNAUTHORIZED);
    assert_eq!(status(&router, "GET", "/api/v1/tenants/00000000-0000-4000-8000-000000000000/courses").await, StatusCode::UNAUTHORIZED);
    // No route offers a session for nothing: these guesses are all unknown or refused.
    for path in ["/api/v1/auth/local", "/api/v1/auth/desktop", "/api/v1/local", "/api/v1/auth/session", "/api/v1/auth/guest"] {
        for method in ["GET", "POST"] {
            let s = status(&router, method, path).await;
            assert!(matches!(s, StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED), "{method} {path} gave {s}");
        }
    }
}

#[tokio::test]
async fn the_local_profile_cannot_be_signed_in_to_with_a_password() {
    let db = Database::in_memory().await.unwrap();
    ensure_profile(&db, ttl(), None).await.unwrap();
    let media = tempfile::tempdir().unwrap();
    let router = app(AppState::new(db, Arc::new(LocalBlobStore::new(media.path())), Config::default()).with_builtin_packs(vec![]));
    for password in ["", "password", "correct horse battery", LOCAL_EMAIL] {
        let body = serde_json::json!({ "email": LOCAL_EMAIL, "password": password });
        let req = Request::post("/api/v1/auth/login").header("content-type", "application/json").body(Body::from(body.to_string())).unwrap();
        let mut req = req;
        req.extensions_mut().insert(axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 1))));
        let res = router.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "password {password:?}");
    }
}
