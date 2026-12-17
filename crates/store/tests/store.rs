use std::sync::Arc;

use scormcraft_core::schema::{Course, LocalizedString};
use scormcraft_core::MimeType;
use scormcraft_store::*;

fn course(title: &str) -> Course {
    let id = |n: u32| format!("{n:08x}-0000-4000-8000-{:012x}", rand_suffix());
    serde_json::from_value(serde_json::json!({
        "id": id(1),
        "metadata": { "title": { "en": title } },
        "scenes": [{ "id": id(2), "name": "Scene 1", "slides": [
            { "id": id(3), "name": "Welcome", "type": "content" },
            { "id": id(4), "name": "Results", "type": "results" }
        ]}]
    }))
    .unwrap()
}

fn rand_suffix() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(1);
    N.fetch_add(1, Ordering::Relaxed)
}

async fn setup() -> (Database, Tenant) {
    let db = Database::in_memory().await.unwrap();
    let t = db.create_tenant("Acme Training", "acme").await.unwrap();
    (db, t)
}

#[tokio::test]
async fn course_lifecycle_with_revisions() {
    let (db, t) = setup().await;
    let rec = db.create_course(&t.id, course("Safety"), None).await.unwrap();
    assert_eq!(rec.revision, 1);

    let mut edited = rec.course.clone();
    edited.metadata.title = LocalizedString::single("en", "Safety 2");
    let rec2 = db.update_course(&t.id, &rec.id, 1, edited, None).await.unwrap();
    assert_eq!(rec2.revision, 2);

    let list = db.list_courses(&t.id).await.unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].title, "Safety 2");
    assert_eq!(list[0].slide_count, 2);

    let revs = db.list_revisions(&t.id, &rec.id).await.unwrap();
    assert_eq!(revs.iter().map(|r| r.revision).collect::<Vec<_>>(), [2, 1]);
    let v1 = db.get_revision(&t.id, &rec.id, 1).await.unwrap();
    assert_eq!(v1.metadata.title.get("en"), Some("Safety"));

    let idx = db.slide_index(&t.id, &rec.id).await.unwrap();
    assert_eq!(idx.iter().map(|s| s.kind.as_str()).collect::<Vec<_>>(), ["content", "results"]);

    db.delete_course(&t.id, &rec.id).await.unwrap();
    assert!(matches!(db.get_course(&t.id, &rec.id).await, Err(StoreError::NotFound)));
}

#[tokio::test]
async fn stale_saves_conflict() {
    let (db, t) = setup().await;
    let rec = db.create_course(&t.id, course("A"), None).await.unwrap();
    db.update_course(&t.id, &rec.id, 1, rec.course.clone(), None).await.unwrap();
    let err = db.update_course(&t.id, &rec.id, 1, rec.course.clone(), None).await.unwrap_err();
    assert!(matches!(err, StoreError::Conflict { expected: 1, current: 2 }));
}

#[tokio::test]
async fn invalid_courses_are_never_stored() {
    let (db, t) = setup().await;
    let mut c = course("A");
    c.scenes[0].slides[1].base.id = c.scenes[0].slides[0].base.id.clone();
    assert!(matches!(db.create_course(&t.id, c, None).await, Err(StoreError::Invalid(_))));
    assert!(db.list_courses(&t.id).await.unwrap().is_empty());
}

#[tokio::test]
async fn tenants_are_isolated() {
    let (db, t) = setup().await;
    let other = db.create_tenant("Other", "other").await.unwrap();
    let rec = db.create_course(&t.id, course("Private"), None).await.unwrap();
    assert!(matches!(db.get_course(&other.id, &rec.id).await, Err(StoreError::NotFound)));
    assert!(db.list_courses(&other.id).await.unwrap().is_empty());
    assert!(matches!(
        db.update_course(&other.id, &rec.id, 1, rec.course.clone(), None).await,
        Err(StoreError::NotFound)
    ));
    assert!(matches!(db.create_tenant("Dup", "acme").await, Err(StoreError::AlreadyExists)));
}

#[tokio::test]
async fn assets_round_trip_through_disk() {
    let (db, t) = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let assets = Assets::new(db, Arc::new(LocalBlobStore::new(dir.path())));
    let up = NewAsset { name: "logo.png".into(), mime_type: MimeType::try_from("image/png").unwrap(), alt: None, tags: vec![] };
    let png: &[u8] = &[0x89, b'P', b'N', b'G'];
    let a = assets.create_asset(&t.id, up.clone(), &mut &png[..], 1024, None).await.unwrap();
    assert!(a.path.as_str().starts_with("media/") && a.path.as_str().ends_with(".png"));
    assert_eq!(a.size, 4);
    let (_, reader, len) = assets.open_asset(&t.id, &a.id).await.unwrap();
    assert_eq!((read_all(reader).await, len), (png.to_vec(), 4));
    let (by_path, _, _) = assets.open_asset_by_path(&t.id, a.path.as_str()).await.unwrap();
    assert_eq!(by_path.id, a.id);
    assert_eq!(assets.list_assets(&t.id).await.unwrap().len(), 1);

    let exe = NewAsset { mime_type: MimeType::try_from("application/x-msdownload").unwrap(), ..up };
    assert!(matches!(assets.create_asset(&t.id, exe, &mut &png[..], 1024, None).await, Err(StoreError::Invalid(_))));

    assets.delete_asset(&t.id, &a.id).await.unwrap();
    assert!(matches!(assets.open_asset(&t.id, &a.id).await, Err(StoreError::NotFound)));
}

/// Pins the record `create_asset` builds, and that a failed insert leaves no
/// blob behind.
#[tokio::test]
async fn created_asset_record_and_cleanup_on_a_failed_insert() {
    let (db, t) = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let assets = Assets::new(db, Arc::new(LocalBlobStore::new(dir.path())));
    let actor = scormcraft_core::Id::new();
    let up = NewAsset {
        name: "intro.mp3".into(),
        mime_type: MimeType::try_from("Audio/MPEG").unwrap(),
        alt: Some(serde_json::from_value(serde_json::json!({ "en": "Intro music" })).unwrap()),
        tags: vec!["music".into()],
    };
    let mp3: &[u8] = &[1, 2, 3];
    let a = assets.create_asset(&t.id, up.clone(), &mut &mp3[..], 1024, Some(&actor)).await.unwrap();
    assert_eq!(a.path.as_str(), format!("media/{}.mp3", a.id));
    assert_eq!(a.kind, scormcraft_core::schema::AssetType::Audio);
    assert_eq!((a.size, a.name.as_str(), a.tags.as_slice()), (3, "intro.mp3", ["music".to_string()].as_slice()));
    assert_eq!(a.tenant_id.as_ref(), Some(&t.id));
    assert_eq!(a.uploaded_by, Some(actor.to_string()));
    assert_eq!((a.dimensions, a.duration), (None, None));
    assert_eq!(a.created_at, a.updated_at);
    assert_eq!(assets.get_asset(&t.id, &a.id).await.unwrap(), a);

    // A tenant that doesn't exist fails the foreign key, after the blob was
    // written; the blob is removed again.
    let file_db = Database::open(&dir.path().join("fk.db").to_string_lossy(), None).await.unwrap();
    let blobs = dir.path().join("blobs");
    let assets = Assets::new(file_db, Arc::new(LocalBlobStore::new(&blobs)));
    let missing = scormcraft_core::Id::new();
    assert!(matches!(assets.create_asset(&missing, up, &mut &mp3[..], 1024, None).await, Err(StoreError::Db(_))));
    let left: Vec<_> = walk(&blobs);
    assert!(left.is_empty(), "blob left behind: {left:?}");
}

async fn read_all(mut r: BlobReader) -> Vec<u8> {
    use tokio::io::AsyncReadExt;
    let mut out = vec![];
    r.read_to_end(&mut out).await.unwrap();
    out
}

/// Uploads stream to storage; over the limit, empty, or failing mid-way,
/// nothing is kept.
#[tokio::test]
async fn uploads_are_bounded_and_leave_nothing_when_refused() {
    let (db, t) = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let assets = Assets::new(db, Arc::new(LocalBlobStore::new(dir.path())));
    let up = NewAsset { name: "a.png".into(), mime_type: MimeType::try_from("image/png").unwrap(), alt: None, tags: vec![] };
    let big = vec![7u8; 1025];
    let r = assets.create_asset(&t.id, up.clone(), &mut &big[..], 1024, None).await;
    assert!(matches!(r, Err(StoreError::TooLarge { limit: 1024 })), "{r:?}");
    let r = assets.create_asset(&t.id, up.clone(), &mut &b""[..], 1024, None).await;
    assert!(matches!(r, Err(StoreError::Invalid(_))), "{r:?}");
    // A source that fails part-way, like a client that disconnects.
    let failing = tokio::io::AsyncReadExt::chain(&b"partial"[..], Failing);
    let r = assets.create_asset(&t.id, up.clone(), &mut Box::pin(failing), 1024, None).await;
    assert!(matches!(r, Err(StoreError::Io(_))), "{r:?}");
    assert!(walk(dir.path()).is_empty(), "left behind: {:?}", walk(dir.path()));
    assert!(assets.list_assets(&t.id).await.unwrap().is_empty());
    // Exactly the limit is fine.
    let a = assets.create_asset(&t.id, up, &mut &big[..1024], 1024, None).await.unwrap();
    assert_eq!(a.size, 1024);
}

struct Failing;

impl tokio::io::AsyncRead for Failing {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
        _: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Err(std::io::Error::other("connection reset")))
    }
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
    entries
        .flatten()
        .flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] })
        .collect()
}

#[tokio::test]
async fn file_database_persists_across_opens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scormcraft.db");
    let path = path.to_str().unwrap();
    let tenant = {
        let db = Database::open(path, None).await.unwrap();
        let t = db.create_tenant("Acme", "acme").await.unwrap();
        db.create_course(&t.id, course("Kept"), None).await.unwrap();
        t
    };
    let db = Database::open(path, None).await.unwrap();
    assert_eq!(db.list_courses(&tenant.id).await.unwrap()[0].title, "Kept");
}

#[tokio::test]
async fn users_memberships_and_sessions() {
    use scormcraft_auth::Role;
    let (db, t) = setup().await;
    let u = db.create_user("Ada@Example.com", "Ada", "$argon2id$fake").await.unwrap();
    assert_eq!(u.email, "ada@example.com");
    assert!(matches!(db.create_user("ada@example.com", "Again", "x").await, Err(StoreError::AlreadyExists)));
    let (found, hash) = db.find_login(" ADA@example.com").await.unwrap();
    assert_eq!((found.id.clone(), hash.as_str()), (u.id.clone(), "$argon2id$fake"));

    assert_eq!(db.member_role(&t.id, &u.id).await.unwrap(), None);
    db.add_member(&t.id, &u.id, Role::Author).await.unwrap();
    db.add_member(&t.id, &u.id, Role::Admin).await.unwrap();
    assert_eq!(db.member_role(&t.id, &u.id).await.unwrap(), Some(Role::Admin));
    assert_eq!(db.memberships(&u.id).await.unwrap()[0].tenant.slug, "acme");

    let later = scormcraft_core::now() + chrono::Duration::hours(1);
    db.create_session(&u.id, "live", later).await.unwrap();
    assert_eq!(db.session_user("live").await.unwrap().id, u.id);
    db.delete_session("live").await.unwrap();
    assert!(matches!(db.session_user("live").await, Err(StoreError::NotFound)));

    let earlier = scormcraft_core::now() - chrono::Duration::seconds(1);
    db.create_session(&u.id, "stale", earlier).await.unwrap();
    assert!(matches!(db.session_user("stale").await, Err(StoreError::NotFound)));
}

#[tokio::test]
async fn reopening_migrates_once_and_a_newer_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scormcraft.db");
    let path = path.to_str().unwrap();
    let db = Database::open(path, None).await.unwrap();
    db.create_tenant("Acme", "acme").await.unwrap();
    drop(db);
    // Reopening applies nothing new and keeps the data.
    let db = Database::open(path, None).await.unwrap();
    assert!(matches!(db.create_tenant("Acme", "acme").await, Err(StoreError::AlreadyExists)));
    drop(db);

    // A database a future build migrated further must not be used by this one.
    let raw = libsql::Builder::new_local(path).build().await.unwrap();
    raw.connect().unwrap().execute_batch("PRAGMA user_version = 999").await.unwrap();
    drop(raw);
    match Database::open(path, None).await {
        Err(StoreError::Corrupt(msg)) => assert!(msg.contains("newer"), "{msg}"),
        Err(e) => panic!("unexpected error {e}"),
        Ok(_) => panic!("opened a database from a newer build"),
    }
}

#[tokio::test]
async fn a_failed_signup_keeps_nothing() {
    let (db, _) = setup().await;
    // The only slug offered is taken, after the user row was written.
    let r = db.create_account("ada@example.com", "Ada", "$argon2id$fake", "Acme", &["acme".into()]).await;
    assert!(matches!(r, Err(StoreError::NoFreeSlug)), "{r:?}");
    assert!(matches!(db.find_login("ada@example.com").await, Err(StoreError::NotFound)), "orphan user left behind");
    // So the same email can sign up again.
    let (u, t) = db
        .create_account("ada@example.com", "Ada", "$argon2id$fake", "Acme", &["acme".into(), "acme-2".into()])
        .await
        .unwrap();
    assert_eq!(t.slug, "acme-2");
    assert_eq!(db.member_role(&t.id, &u.id).await.unwrap(), Some(scormcraft_auth::Role::Owner));
    // Validation happens before anything is written.
    let bad = db.create_account("not-an-email", "B", "x", "B", &["b".into()]).await;
    assert!(matches!(bad, Err(StoreError::Invalid(_))));
    let bad = db.create_account("b@example.com", "B", "x", "B", &["Not A Slug".into()]).await;
    assert!(matches!(bad, Err(StoreError::Invalid(_))));
    assert!(matches!(db.create_account("ada@example.com", "A", "x", "A", &["a".into()]).await, Err(StoreError::AlreadyExists)));
}

#[tokio::test]
async fn the_last_owner_cannot_be_demoted() {
    use scormcraft_auth::Role;
    let db = Database::in_memory().await.unwrap();
    let (ada, t) = db.create_account("ada@example.com", "Ada", "x", "Acme", &["acme".into()]).await.unwrap();
    let err = db.add_member(&t.id, &ada.id, Role::Admin).await.unwrap_err();
    match err {
        StoreError::Invalid(e) => assert_eq!(e.0[0].path, "/role"),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(db.member_role(&t.id, &ada.id).await.unwrap(), Some(Role::Owner));
    // Re-asserting owner is fine; with a second owner either can step down.
    db.add_member(&t.id, &ada.id, Role::Owner).await.unwrap();
    let bob = db.create_user("bob@example.com", "Bob", "x").await.unwrap();
    db.add_member(&t.id, &bob.id, Role::Owner).await.unwrap();
    db.add_member(&t.id, &ada.id, Role::Viewer).await.unwrap();
    assert!(matches!(db.add_member(&t.id, &bob.id, Role::Admin).await, Err(StoreError::Invalid(_))));
}

#[tokio::test]
async fn an_invitation_is_taken_up_with_its_link_by_its_address_only() {
    use scormcraft_auth::Role;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scormcraft.db");
    let path = path.to_str().unwrap();
    let db = Database::open(path, None).await.unwrap();
    let acme = db.create_tenant("Acme", "acme").await.unwrap();
    let globex = db.create_tenant("Globex", "globex").await.unwrap();
    db.invite(&acme.id, " Bob@Example.com", Role::Viewer, "hash-a1").await.unwrap();
    // Inviting again: a new role and a new link; the old link is dead.
    db.invite(&acme.id, "bob@example.com", Role::Author, "hash-a2").await.unwrap();
    db.invite(&globex.id, "bob@example.com", Role::Admin, "hash-g").await.unwrap();
    assert_eq!(db.invitation_role(&acme.id, "BOB@example.com").await.unwrap(), Some(Role::Author));
    assert!(matches!(db.invite(&acme.id, "nope", Role::Viewer, "hash-x").await, Err(StoreError::Invalid(_))));

    // Signing up with the address joins nothing: anyone could have.
    let (bob, own) = db.create_account("bob@example.com", "Bob", "x", "Bob's", &["bobs".into()]).await.unwrap();
    assert_eq!(db.member_role(&own.id, &bob.id).await.unwrap(), Some(Role::Owner));
    assert_eq!(db.member_role(&acme.id, &bob.id).await.unwrap(), None);

    // Another account can't use Bob's link.
    let (eve, _) = db.create_account("eve@example.com", "Eve", "x", "Eve's", &["eves".into()]).await.unwrap();
    assert!(matches!(db.accept_invitation("hash-a2", &eve.id).await, Err(StoreError::Invalid(_))));
    assert!(matches!(db.accept_invitation("hash-a1", &bob.id).await, Err(StoreError::NotFound)), "replaced");
    assert_eq!(db.accept_invitation("hash-a2", &bob.id).await.unwrap(), (acme.id.clone(), Role::Author));
    assert_eq!(db.member_role(&acme.id, &bob.id).await.unwrap(), Some(Role::Author));
    assert!(matches!(db.accept_invitation("hash-a2", &bob.id).await, Err(StoreError::NotFound)), "used up");
    assert_eq!(db.invitation_role(&acme.id, "bob@example.com").await.unwrap(), None);

    // An invitation older than INVITATION_DAYS is not honoured.
    let raw = libsql::Builder::new_local(path).build().await.unwrap();
    let old = (scormcraft_core::now() - chrono::Duration::days(INVITATION_DAYS + 1)).to_rfc3339();
    raw.connect()
        .unwrap()
        .execute("UPDATE invitations SET created_at = ?1 WHERE tenant_id = ?2", [old.as_str(), globex.id.as_str()])
        .await
        .unwrap();
    assert!(matches!(db.accept_invitation("hash-g", &bob.id).await, Err(StoreError::NotFound)));
}

#[tokio::test]
async fn course_ids_are_unique_per_tenant() {
    let (db, acme) = setup().await;
    let globex = db.create_tenant("Globex", "globex").await.unwrap();
    let c = course("Shared");
    let a = db.create_course(&acme.id, c.clone(), None).await.unwrap();
    // The same id in another tenant is a separate course.
    let g = db.create_course(&globex.id, c.clone(), None).await.unwrap();
    assert_eq!(a.id, g.id);
    let mut edited = c.clone();
    edited.metadata.title = LocalizedString::single("en", "Globex's");
    db.update_course(&globex.id, &g.id, 1, edited, None).await.unwrap();
    assert_eq!(db.get_course(&acme.id, &a.id).await.unwrap().course.metadata.title.get("en"), Some("Shared"));
    assert_eq!(db.list_revisions(&acme.id, &a.id).await.unwrap().len(), 1);
    assert_eq!(db.list_revisions(&globex.id, &g.id).await.unwrap().len(), 2);
    assert_eq!(db.list_courses(&acme.id).await.unwrap()[0].slide_count, 2);
    assert_eq!(db.slide_index(&globex.id, &g.id).await.unwrap().len(), 2);
    assert_eq!(db.get_revision(&acme.id, &a.id, 1).await.unwrap().metadata.title.get("en"), Some("Shared"));
    assert!(matches!(db.get_revision(&acme.id, &a.id, 2).await, Err(StoreError::NotFound)));
    // Within a tenant ids stay unique, deleted courses included.
    assert!(matches!(db.create_course(&acme.id, c.clone(), None).await, Err(StoreError::AlreadyExists)));
    db.delete_course(&acme.id, &a.id).await.unwrap();
    assert!(matches!(db.create_course(&acme.id, c, None).await, Err(StoreError::AlreadyExists)));
    assert_eq!(db.get_course(&globex.id, &g.id).await.unwrap().revision, 2);
}

#[tokio::test]
async fn a_new_password_replaces_the_old_and_signs_out_everywhere() {
    let (db, _) = setup().await;
    let u = db.create_user("ada@example.com", "Ada", "$argon2id$old").await.unwrap();
    let later = scormcraft_core::now() + chrono::Duration::hours(1);
    db.create_session(&u.id, "phone", later).await.unwrap();
    db.create_session(&u.id, "laptop", later).await.unwrap();

    assert_eq!(db.set_password(" ADA@example.com", "$argon2id$new").await.unwrap().id, u.id);
    assert_eq!(db.find_login("ada@example.com").await.unwrap().1, "$argon2id$new");
    for s in ["phone", "laptop"] {
        assert!(matches!(db.session_user(s).await, Err(StoreError::NotFound)), "{s}");
    }
    assert!(matches!(db.set_password("nobody@example.com", "x").await, Err(StoreError::NotFound)));
}

#[tokio::test]
async fn a_user_changes_their_own_name_email_and_password() {
    let (db, _) = setup().await;
    let u = db.create_user("ada@example.com", "Ada", "$argon2id$old").await.unwrap();
    db.create_user("bob@example.com", "Bob", "x").await.unwrap();

    let renamed = db.update_user(&u.id, Some("  Ada Lovelace "), None).await.unwrap();
    assert_eq!((renamed.name.as_str(), renamed.email.as_str()), ("Ada Lovelace", "ada@example.com"));
    let moved = db.update_user(&u.id, None, Some(" Ada@Analytical.org")).await.unwrap();
    assert_eq!(moved.email, "ada@analytical.org");
    assert_eq!(db.find_login("ada@analytical.org").await.unwrap().0.id, u.id);
    assert!(matches!(db.update_user(&u.id, None, Some("BOB@example.com")).await, Err(StoreError::AlreadyExists)));
    assert!(matches!(db.update_user(&u.id, Some(" "), None).await, Err(StoreError::Invalid(_))));
    assert!(matches!(db.update_user(&u.id, None, Some("not an email")).await, Err(StoreError::Invalid(_))));
    assert_eq!(db.get_user(&u.id).await.unwrap().name, "Ada Lovelace");

    let later = scormcraft_core::now() + chrono::Duration::hours(1);
    db.create_session(&u.id, "phone", later).await.unwrap();
    db.create_session(&u.id, "laptop", later).await.unwrap();
    db.change_password(&u.id, "$argon2id$new", "laptop").await.unwrap();
    assert_eq!(db.find_login("ada@analytical.org").await.unwrap().1, "$argon2id$new");
    assert!(matches!(db.session_user("phone").await, Err(StoreError::NotFound)));
    assert_eq!(db.session_user("laptop").await.unwrap().id, u.id);
}

#[tokio::test]
async fn members_are_listed_removed_and_invitations_withdrawn() {
    use scormcraft_auth::Role;
    let db = Database::in_memory().await.unwrap();
    let (ada, t) = db.create_account("ada@example.com", "Ada", "x", "Acme", &["acme".into()]).await.unwrap();
    let bob = db.create_user("bob@example.com", "Bob", "x").await.unwrap();
    db.add_member(&t.id, &bob.id, Role::Author).await.unwrap();
    db.invite(&t.id, "Cy@Example.com", Role::Reviewer, "hash-cy").await.unwrap();

    let members = db.members(&t.id).await.unwrap();
    let names: Vec<_> = members.iter().map(|m| (m.user.name.as_str(), m.role)).collect();
    assert_eq!(names, [("Ada", Role::Owner), ("Bob", Role::Author)], "owners first");
    let invites = db.invitations(&t.id).await.unwrap();
    assert_eq!(invites.len(), 1);
    assert_eq!((invites[0].email.as_str(), invites[0].role), ("cy@example.com", Role::Reviewer));

    // The last owner stays; anyone else can go.
    match db.remove_member(&t.id, &ada.id).await.unwrap_err() {
        StoreError::Invalid(e) => assert_eq!(e.0[0].path, "/user"),
        other => panic!("unexpected {other:?}"),
    }
    db.remove_member(&t.id, &bob.id).await.unwrap();
    assert!(matches!(db.remove_member(&t.id, &bob.id).await, Err(StoreError::NotFound)));
    assert_eq!(db.members(&t.id).await.unwrap().len(), 1);

    db.cancel_invitation(&t.id, "cy@example.com").await.unwrap();
    assert!(db.invitations(&t.id).await.unwrap().is_empty());
    assert!(matches!(db.cancel_invitation(&t.id, "cy@example.com").await, Err(StoreError::NotFound)));
}

#[tokio::test]
async fn a_members_access_turns_off_and_on_and_an_owner_always_keeps_it() {
    use scormcraft_auth::Role;
    let db = Database::in_memory().await.unwrap();
    let (ada, t) = db.create_account("ada@example.com", "Ada", "x", "Acme", &["acme".into()]).await.unwrap();
    let bob = db.create_user("bob@example.com", "Bob", "x").await.unwrap();
    db.add_member(&t.id, &bob.id, Role::Author).await.unwrap();

    db.set_member_access(&t.id, &bob.id, false).await.unwrap();
    assert_eq!(db.member_access(&t.id, &bob.id).await.unwrap(), Some((Role::Author, true)));
    assert!(db.members(&t.id).await.unwrap().iter().any(|m| m.user.id == bob.id && m.suspended));
    assert!(db.memberships(&bob.id).await.unwrap()[0].suspended);
    // A role change keeps it off.
    db.add_member(&t.id, &bob.id, Role::Reviewer).await.unwrap();
    assert_eq!(db.member_access(&t.id, &bob.id).await.unwrap(), Some((Role::Reviewer, true)));
    db.set_member_access(&t.id, &bob.id, true).await.unwrap();
    assert_eq!(db.member_access(&t.id, &bob.id).await.unwrap(), Some((Role::Reviewer, false)));

    // The only owner can't be turned off, nor demoted or removed while the
    // other owner's access is off.
    let only = db.set_member_access(&t.id, &ada.id, false).await.unwrap_err();
    assert!(matches!(only, StoreError::Invalid(ref e) if e.0[0].path == "/user"), "{only:?}");
    db.add_member(&t.id, &bob.id, Role::Owner).await.unwrap();
    db.set_member_access(&t.id, &bob.id, false).await.unwrap();
    assert!(matches!(db.add_member(&t.id, &ada.id, Role::Admin).await, Err(StoreError::Invalid(_))));
    assert!(matches!(db.remove_member(&t.id, &ada.id).await, Err(StoreError::Invalid(_))));
    // An owner whose access is off can go while another keeps it.
    db.remove_member(&t.id, &bob.id).await.unwrap();

    let stranger = db.create_user("cy@example.com", "Cy", "x").await.unwrap();
    assert!(matches!(db.set_member_access(&t.id, &stranger.id, false).await, Err(StoreError::NotFound)));
    assert_eq!(db.member_access(&t.id, &stranger.id).await.unwrap(), None);
}

#[cfg(unix)]
#[tokio::test]
async fn an_owner_only_blob_store_makes_private_folders_and_files() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("media");
    let store = LocalBlobStore::owner_only(&root);
    store.put("a/b/clip.mp3", &mut &[1u8, 2, 3][..]).await.unwrap();
    assert_eq!(mode(&root), 0o700);
    assert_eq!(mode(&root.join("a")), 0o700);
    assert_eq!(mode(&root.join("a/b")), 0o700);
    assert_eq!(mode(&root.join("a/b/clip.mp3")), 0o600);
    assert_eq!(read_all(store.open("a/b/clip.mp3").await.unwrap().0).await, vec![1, 2, 3]);
}

#[tokio::test]
async fn concurrent_uploads_cannot_overshoot_the_quota() {
    let (db, t) = setup().await;
    db.set_storage_quota(3_000);
    let dir = tempfile::tempdir().unwrap();
    let assets = Arc::new(Assets::new(db.clone(), Arc::new(LocalBlobStore::new(dir.path()))));
    let mut tasks = Vec::new();
    for _ in 0..12 {
        let (assets, tenant) = (assets.clone(), t.id.clone());
        tasks.push(tokio::spawn(async move {
            let up = NewAsset { name: "a.png".into(), mime_type: MimeType::try_from("image/png").unwrap(), alt: None, tags: vec![] };
            let data = vec![9u8; 1_000];
            assets.create_asset(&tenant, up, &mut &data[..], 1_000, None).await.is_ok()
        }));
    }
    let mut ok = 0;
    for t in tasks {
        ok += usize::from(t.await.unwrap());
    }
    assert!(ok <= 3, "{ok} uploads accepted under a quota of 3 files");
    assert!(db.storage_used(&t.id).await.unwrap() <= 3_000);
}

#[tokio::test]
async fn an_asset_is_kept_when_a_course_was_saved_since_it_was_looked_for() {
    let (db, t) = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let assets = Assets::new(db.clone(), Arc::new(LocalBlobStore::new(dir.path())));
    let up = NewAsset { name: "a.png".into(), mime_type: MimeType::try_from("image/png").unwrap(), alt: None, tags: vec![] };
    let a = assets.create_asset(&t.id, up, &mut &[9u8; 10][..], 1_000, None).await.unwrap();
    let before = assets.courses_version(&t.id).await.unwrap();
    let saved = db.create_course(&t.id, course("One"), None).await.unwrap();
    assert!(!assets.delete_asset_at(&t.id, &a.id, before).await.unwrap());
    let made = assets.courses_version(&t.id).await.unwrap();
    db.update_course(&t.id, &saved.id, 1, saved.course, None).await.unwrap();
    assert!(!assets.delete_asset_at(&t.id, &a.id, made).await.unwrap());
    let now = assets.courses_version(&t.id).await.unwrap();
    db.delete_course(&t.id, &saved.id).await.unwrap();
    assert!(assets.delete_asset_at(&t.id, &a.id, now).await.unwrap(), "a deleted course uses nothing new");
    assert!(matches!(assets.delete_asset_at(&t.id, &a.id, now).await, Err(StoreError::NotFound)));
}
