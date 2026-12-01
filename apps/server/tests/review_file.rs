//! Review without accounts: the review copy and importing a comments file.

use std::io::Read;
use std::sync::Arc;

use scormcraft_core::schema::Course;
use scormcraft_core::Id;
use scormcraft_server::{ensure_profile, import_review_file, local_session_ttl, review_copy, AppState, Config};
use scormcraft_store::{CourseStore, Database, LocalBlobStore, ReviewStore, User};
use serde_json::{json, Value};

struct Env {
    state: AppState,
    tenant: Id,
    user: User,
    course: Course,
    _dirs: Vec<tempfile::TempDir>,
}

const PAGE: &str = r#"<html><head><link rel="preload" as="script" href="/./assets/p.js" crossorigin></head><body><div id="main"></div><script type="module" async src="/./assets/p.js"></script></body></html>"#;

async fn env() -> Env {
    let db = Database::in_memory().await.unwrap();
    let media = tempfile::tempdir().unwrap();
    let player = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(player.path().join("assets")).unwrap();
    std::fs::write(player.path().join("index.html"), PAGE).unwrap();
    std::fs::write(player.path().join("assets/p.js"), r#"init({module_or_path:"/./assets/p_bg.wasm"});export{init as default};"#).unwrap();
    std::fs::write(player.path().join("assets/p_bg.wasm"), b"\0asm\x01\0\0\0").unwrap();
    let config = Config { player_dir: Some(player.path().to_owned()), ..Config::default() };
    let state = AppState::new(db.clone(), Arc::new(LocalBlobStore::new(media.path())), config).with_builtin_packs(vec![]);
    let profile = ensure_profile(&db, local_session_ttl(), None).await.unwrap();
    let tenant = scormcraft_store::UserStore::memberships(&db, &profile.user.id).await.unwrap()[0].tenant.id.clone();
    let path = format!("{}/../../examples/courses/workplace-safety.json", env!("CARGO_MANIFEST_DIR"));
    let course = Course::from_json(&std::fs::read_to_string(path).unwrap()).unwrap();
    db.create_course(&tenant, course.clone(), Some(&profile.user.id)).await.unwrap();
    Env { state, tenant, user: profile.user, course, _dirs: vec![media, player] }
}

/// A moment `minutes` before the first time this is asked: comments must be
/// dated within the time the course has existed, so the tests' dates follow
/// the clock, but stay the same for the whole test run.
fn when(minutes: i64) -> String {
    static ANCHOR: std::sync::OnceLock<chrono::DateTime<chrono::Utc>> = std::sync::OnceLock::new();
    let anchor = *ANCHOR.get_or_init(|| chrono::DateTime::from_timestamp_millis(chrono::Utc::now().timestamp_millis()).unwrap());
    (anchor - chrono::Duration::minutes(minutes)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn comments_file(e: &Env, revision: u64) -> Value {
    let slides: Vec<_> = e.course.slides().map(|s| s.id().as_str().to_owned()).collect();
    json!({
        "format": "scormcraft-review", "version": 1,
        "course": { "id": e.course.id.as_str(), "revision": revision, "title": "T" },
        "reviewer": { "name": "Priya" },
        "exportedAt": when(0),
        "comments": [
            { "id": "a1", "slideId": slides[0], "x": 0.25, "y": 0.5, "text": "Typo in the title", "createdAt": when(5) },
            { "id": "b2", "slideId": slides[1], "x": null, "y": null, "text": "<b>bold</b> & <script>alert(1)</script>", "createdAt": when(4) },
            { "id": "c3", "slideId": null, "x": null, "y": null, "text": "Lovely overall", "createdAt": when(3) }
        ]
    })
}

async fn import(e: &Env, v: &Value) -> Result<scormcraft_server::ImportReport, String> {
    import_review_file(&e.state, &e.tenant, &e.course.id, &e.user, v.to_string().as_bytes()).await
}

#[tokio::test]
async fn export_makes_a_review_copy_with_the_layer_and_nothing_else() {
    let e = env().await;
    let copy = review_copy(&e.state, &e.tenant, &e.course.id).await.unwrap();
    assert!(copy.name.ends_with("-review"));
    let paths: Vec<&str> = copy.files.iter().map(|(p, _)| p.as_str()).collect();
    for want in ["index.html", "scormcraft/course.json", "scormcraft-review/review.js", "scormcraft-review/data.js", "assets/p.js", "assets/p_bg.wasm", "README-review.txt"] {
        assert!(paths.contains(&want), "missing {want}: {paths:?}");
    }
    // The course and the player only: no database, session or other course.
    for p in &paths {
        assert!(["index.html", "README-review.txt"].contains(p) || ["assets/", "scormcraft/", "scormcraft-review/"].iter().any(|d| p.starts_with(d)), "{p}");
        assert!(!p.contains(".db") && !p.contains("session"), "{p}");
    }
    let data = String::from_utf8(copy.files.iter().find(|(p, _)| p == "scormcraft-review/data.js").unwrap().1.clone()).unwrap();
    assert!(data.contains(e.course.id.as_str()) && data.contains("\"revision\":1"));
    // A zip of it opens.
    let zip = copy.zip().unwrap();
    let mut a = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
    assert_eq!(a.len(), copy.files.len());
    let mut s = String::new();
    a.by_name("index.html").unwrap().read_to_string(&mut s).unwrap();
    assert!(s.contains("review.js"));
}

#[tokio::test]
async fn comments_round_trip_into_the_review_model() {
    let e = env().await;
    let r = import(&e, &comments_file(&e, 1)).await.unwrap();
    assert_eq!((r.added, r.already_there, r.missing_slide, r.revision_differs), (3, 0, 0, None));
    let all = e.state.db.comments(&e.tenant, &e.course.id).await.unwrap();
    assert_eq!(all.len(), 3);
    let first = all.iter().find(|c| c.body == "Typo in the title").unwrap();
    assert_eq!(first.author_name, "Priya");
    assert!(first.link_id.is_some() && first.user_id.is_none(), "shows as a reviewer's comment");
    assert_eq!((first.x, first.y), (Some(0.25), Some(0.5)));
    assert_eq!(first.slide_id.as_ref(), e.course.slides().next().map(|s| s.id()));
    assert_eq!(first.created_at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true), when(5), "keeps when the reviewer wrote it");
    assert!(all.iter().any(|c| c.slide_id.is_none() && c.body == "Lovely overall"));
}

#[tokio::test]
async fn importing_the_same_file_twice_adds_nothing() {
    let e = env().await;
    let file = comments_file(&e, 1);
    import(&e, &file).await.unwrap();
    let again = import(&e, &file).await.unwrap();
    assert_eq!((again.added, again.already_there), (0, 3));
    assert!(again.summary().starts_with("Nothing new"));
    assert_eq!(e.state.db.comments(&e.tenant, &e.course.id).await.unwrap().len(), 3);
    // One link holds a reviewer's comments, however many files.
    assert_eq!(e.state.db.review_links(&e.tenant, &e.course.id).await.unwrap().len(), 1);
    // A later file from the same reviewer with one new comment adds only that.
    let mut more = comments_file(&e, 1);
    more["comments"].as_array_mut().unwrap().push(json!({ "id": "d4", "slideId": null, "x": null, "y": null, "text": "One more", "createdAt": when(1) }));
    let r = import(&e, &more).await.unwrap();
    assert_eq!((r.added, r.already_there), (1, 3));
    assert_eq!(e.state.db.comments(&e.tenant, &e.course.id).await.unwrap().len(), 4);
}

#[tokio::test]
async fn imported_links_are_withdrawn_and_cannot_open_anything() {
    let e = env().await;
    import(&e, &comments_file(&e, 1)).await.unwrap();
    let links = e.state.db.review_links(&e.tenant, &e.course.id).await.unwrap();
    assert_eq!(links.len(), 1);
    assert!(!links[0].is_live());
    assert_eq!(links[0].reviewer_email, scormcraft_server::IMPORTED_EMAIL);
}

#[tokio::test]
async fn other_courses_a_different_revision_and_missing_slides() {
    let e = env().await;
    // A file for another course is refused, and nothing is stored.
    let mut other = comments_file(&e, 1);
    other["course"]["id"] = json!(Id::new().as_str());
    let err = import(&e, &other).await.unwrap_err();
    assert!(err.contains("different course"), "{err}");
    assert!(e.state.db.comments(&e.tenant, &e.course.id).await.unwrap().is_empty());
    // A different revision still imports, with a warning.
    let r = import(&e, &comments_file(&e, 9)).await.unwrap();
    assert_eq!((r.added, r.revision_differs), (3, Some((9, 1))));
    assert!(r.summary().contains("version 9"));
    // A comment on a slide the course doesn't have is left out and counted.
    let mut gone = comments_file(&e, 1);
    gone["reviewer"]["name"] = json!("Sam");
    gone["comments"][0]["slideId"] = json!(Id::new().as_str());
    let r = import(&e, &gone).await.unwrap();
    assert_eq!((r.added, r.missing_slide), (2, 1));
}

#[tokio::test]
async fn malformed_and_oversized_files_are_rejected_clearly() {
    let e = env().await;
    let run = |bytes: Vec<u8>| {
        let e = &e;
        async move { import_review_file(&e.state, &e.tenant, &e.course.id, &e.user, &bytes).await }
    };
    assert!(run(b"hello".to_vec()).await.unwrap_err().contains("isn't JSON"));
    assert!(run(b"{}".to_vec()).await.unwrap_err().contains("isn't a SCORMCraft review"));
    assert!(run(vec![b'x'; 2 * 1024 * 1024]).await.unwrap_err().contains("never over 1024 KiB"));
    let mut bad = comments_file(&e, 1);
    bad["comments"][0]["x"] = json!(7);
    assert!(run(bad.to_string().into_bytes()).await.unwrap_err().contains("between 0 and 1"));
    let mut extra = comments_file(&e, 1);
    extra["comments"][0]["onclick"] = json!("x");
    assert!(run(extra.to_string().into_bytes()).await.is_err());
    assert!(e.state.db.comments(&e.tenant, &e.course.id).await.unwrap().is_empty(), "a refused file stores nothing");
}

#[tokio::test]
async fn html_in_comments_is_kept_as_plain_text() {
    let e = env().await;
    let mut f = comments_file(&e, 1);
    f["comments"][2]["text"] = json!("<img src=x onerror=alert(1)>\u{202E}\u{0}ok");
    import(&e, &f).await.unwrap();
    let all = e.state.db.comments(&e.tenant, &e.course.id).await.unwrap();
    // Control and direction-override characters are gone; the markup is just text,
    // which the studio draws as text (see the studio's `comment_text_is_escaped`).
    assert!(all.iter().any(|c| c.body == "<img src=x onerror=alert(1)>ok"));
}

/// Not a test of behaviour: with `SCORMCRAFT_PLAYER_DIR` (a built player) and
/// `SCORMCRAFT_REVIEW_OUT` set, writes a review copy of the sample course
/// there, for trying it in a real browser. Skipped otherwise.
#[tokio::test]
async fn writes_a_copy_for_trying_in_a_browser() {
    let (Some(player), Some(out)) = (std::env::var_os("SCORMCRAFT_PLAYER_DIR"), std::env::var_os("SCORMCRAFT_REVIEW_OUT")) else { return };
    let e = env().await;
    let mut state = e.state.clone();
    let config = Config { player_dir: Some(player.into()), ..Config::default() };
    state.config = Arc::new(config);
    let copy = review_copy(&state, &e.tenant, &e.course.id).await.unwrap();
    for (path, bytes) in &copy.files {
        let target = std::path::Path::new(&out).join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, bytes).unwrap();
    }
    std::fs::write(std::path::Path::new(&out).join("course-id.txt"), e.course.id.as_str()).unwrap();
}

/// With `SCORMCRAFT_REVIEW_FILE` set to a comments file a browser exported
/// from a review copy of the sample course, imports it (twice) and checks it.
#[tokio::test]
async fn imports_a_file_exported_by_a_real_browser() {
    let Some(path) = std::env::var_os("SCORMCRAFT_REVIEW_FILE") else { return };
    let e = env().await;
    let bytes = std::fs::read(path).unwrap();
    let first = import_review_file(&e.state, &e.tenant, &e.course.id, &e.user, &bytes).await.unwrap();
    let second = import_review_file(&e.state, &e.tenant, &e.course.id, &e.user, &bytes).await.unwrap();
    assert!(first.added >= 2, "{first:?}");
    assert_eq!((second.added, second.already_there), (0, first.added));
    for c in e.state.db.comments(&e.tenant, &e.course.id).await.unwrap() {
        println!("IMPORTED {} | slide {:?} | pin {:?},{:?} | {}", c.author_name, c.slide_id.map(|s| s.to_string()), c.x, c.y, c.body);
    }
}

#[tokio::test]
async fn impossible_dates_are_refused_and_nothing_is_stored() {
    let e = env().await;
    for bad in ["9999-12-31T00:00:00Z", "1970-01-01T00:00:00Z", "2001-01-01T00:00:00Z"] {
        let mut f = comments_file(&e, 1);
        f["comments"][1]["createdAt"] = json!(bad);
        let err = import(&e, &f).await.unwrap_err();
        assert!(err.contains("not a time this course has existed"), "{bad}: {err}");
    }
    let mut f = comments_file(&e, 1);
    f["exportedAt"] = json!("9999-12-31T00:00:00Z");
    assert!(import(&e, &f).await.unwrap_err().contains("export date"));
    assert!(e.state.db.comments(&e.tenant, &e.course.id).await.unwrap().is_empty());
    assert!(e.state.db.review_links(&e.tenant, &e.course.id).await.unwrap().is_empty(), "no link made either");
}

#[tokio::test]
async fn reviewers_imported_into_one_course_are_capped() {
    let e = env().await;
    for i in 0..scormcraft_server::MAX_IMPORTED_REVIEWERS {
        let mut f = comments_file(&e, 1);
        f["reviewer"]["name"] = json!(format!("Reviewer {i}"));
        import(&e, &f).await.unwrap();
    }
    let mut f = comments_file(&e, 1);
    f["reviewer"]["name"] = json!("One too many");
    assert!(import(&e, &f).await.unwrap_err().contains("most it keeps"));
    // An existing reviewer can still add comments.
    let mut again = comments_file(&e, 1);
    again["reviewer"]["name"] = json!("Reviewer 0");
    assert!(import(&e, &again).await.is_ok());
    assert_eq!(e.state.db.review_links(&e.tenant, &e.course.id).await.unwrap().len(), scormcraft_server::MAX_IMPORTED_REVIEWERS);
}
