use scormcraft_store::*;
use scormcraft_theme_packs::ThemePack;
use serde_json::json;

fn pack(id: &str, version: &str) -> ThemePack {
    serde_json::from_value(json!({
        "scormcraftThemePack": 1, "id": id, "name": "Field Manual", "version": version,
        "theme": { "id": id, "name": "Field Manual", "colors": { "palette": { "tint": "#fff1e6" } } },
        "colorways": [{ "id": "housing", "name": "Housing", "palette": { "accent": "#f4a259" } }],
        "fonts": [{ "id": "00000009-0000-4000-8000-000000000000", "family": "Archivo", "source": "uploaded",
                    "url": "media/00000001-0000-4000-8000-000000000001.woff2" }]
    }))
    .unwrap()
}

#[tokio::test]
async fn packs_are_per_tenant_and_replaced_by_id() {
    let db = Database::in_memory().await.unwrap();
    let acme = db.create_tenant("Acme", "acme").await.unwrap();
    let globex = db.create_tenant("Globex", "globex").await.unwrap();

    let first = db.put_theme_pack(&acme.id, pack("field-manual", "1.0.0"), false).await.unwrap();
    assert!(!first.builtin);
    db.put_theme_pack(&acme.id, pack("another", "1.0.0"), true).await.unwrap();
    assert_eq!(db.list_theme_packs(&acme.id).await.unwrap().iter().map(|r| r.pack.id.as_str()).collect::<Vec<_>>(), ["another", "field-manual"]);
    assert!(db.list_theme_packs(&globex.id).await.unwrap().is_empty(), "another tenant sees none");
    assert!(matches!(db.get_theme_pack(&globex.id, "field-manual").await, Err(StoreError::NotFound)));

    // The same id replaces the pack and keeps when it was first stored.
    let second = db.put_theme_pack(&acme.id, pack("field-manual", "1.1.0"), false).await.unwrap();
    assert_eq!(second.pack.version, "1.1.0");
    assert_eq!(second.created_at, first.created_at);
    assert!(second.updated_at >= first.updated_at);
    assert_eq!(db.list_theme_packs(&acme.id).await.unwrap().len(), 2);

    // The pack round-trips unchanged.
    assert_eq!(db.get_theme_pack(&acme.id, "field-manual").await.unwrap().pack, pack("field-manual", "1.1.0"));

    db.delete_theme_pack(&acme.id, "field-manual").await.unwrap();
    assert!(matches!(db.delete_theme_pack(&acme.id, "field-manual").await, Err(StoreError::NotFound)));
    assert!(matches!(db.delete_theme_pack(&globex.id, "another").await, Err(StoreError::NotFound)));
}

#[tokio::test]
async fn a_pack_is_checked_before_it_is_stored() {
    let db = Database::in_memory().await.unwrap();
    let t = db.create_tenant("Acme", "acme").await.unwrap();
    let mut bad = pack("field-manual", "1.0.0");
    bad.version = "one".into();
    assert!(matches!(db.put_theme_pack(&t.id, bad, false).await, Err(StoreError::Invalid(_))));
    // A font that still points into the zip means the server forgot to upload it.
    let mut unrewritten = pack("field-manual", "1.0.0");
    unrewritten.fonts[0].url = Some("https://example.com/f.woff2".into());
    assert!(matches!(db.put_theme_pack(&t.id, unrewritten, false).await, Err(StoreError::Invalid(_))));
    assert!(db.list_theme_packs(&t.id).await.unwrap().is_empty());
}

#[tokio::test]
async fn deleting_a_built_in_pack_is_remembered() {
    let db = Database::in_memory().await.unwrap();
    let acme = db.create_tenant("Acme", "acme").await.unwrap();
    let globex = db.create_tenant("Globex", "globex").await.unwrap();
    db.put_theme_pack(&acme.id, pack("shipped", "1.0.0"), true).await.unwrap();
    db.put_theme_pack(&acme.id, pack("own", "1.0.0"), false).await.unwrap();
    db.put_theme_pack(&globex.id, pack("shipped", "1.0.0"), true).await.unwrap();

    db.delete_theme_pack(&acme.id, "shipped").await.unwrap();
    db.delete_theme_pack(&acme.id, "own").await.unwrap();
    assert_eq!(db.removed_builtin_packs(&acme.id).await.unwrap(), ["shipped"], "only the built-in is remembered");
    assert!(db.removed_builtin_packs(&globex.id).await.unwrap().is_empty());

    // Deleting it again after a reinstall doesn't fail on the existing record.
    db.put_theme_pack(&acme.id, pack("shipped", "1.0.0"), true).await.unwrap();
    db.delete_theme_pack(&acme.id, "shipped").await.unwrap();
    assert_eq!(db.removed_builtin_packs(&acme.id).await.unwrap(), ["shipped"]);
}

#[tokio::test]
async fn an_organisation_keeps_so_many_packs_and_they_count_as_storage() {
    let db = Database::in_memory().await.unwrap();
    let acme = db.create_tenant("Acme", "acme").await.unwrap();
    let globex = db.create_tenant("Globex", "globex").await.unwrap();
    db.put_theme_pack(&acme.id, pack("shipped", "1.0.0"), true).await.unwrap();
    assert_eq!(db.storage_used(&acme.id).await.unwrap(), 0, "a shipped pack isn't the organisation's");
    db.put_theme_pack(&acme.id, pack("p0", "1.0.0"), false).await.unwrap();
    let one = db.storage_used(&acme.id).await.unwrap();
    assert_eq!(one, serde_json::to_string(&pack("p0", "1.0.0")).unwrap().len() as u64);
    db.put_theme_pack(&acme.id, pack("p0", "1.1.0"), false).await.unwrap();
    assert_eq!(db.storage_used(&acme.id).await.unwrap(), one, "replacing a pack doesn't count it twice");

    for i in 1..MAX_TENANT_PACKS {
        db.put_theme_pack(&acme.id, pack(&format!("p{i}"), "1.0.0"), false).await.unwrap();
    }
    assert!(matches!(db.put_theme_pack(&acme.id, pack("one-more", "1.0.0"), false).await, Err(StoreError::Invalid(_))));
    db.put_theme_pack(&acme.id, pack("p0", "1.2.0"), false).await.expect("a pack it has can still be updated");
    db.put_theme_pack(&globex.id, pack("one-more", "1.0.0"), false).await.expect("another organisation has room");
    db.delete_theme_pack(&acme.id, "p1").await.unwrap();
    db.put_theme_pack(&acme.id, pack("one-more", "1.0.0"), false).await.expect("deleting one makes room");

    let versions = db.theme_pack_versions(&acme.id).await.unwrap();
    assert_eq!(versions.iter().find(|v| v.id == "p0").map(|v| (v.version.as_str(), v.builtin)), Some(("1.2.0", false)));
    assert!(versions.iter().any(|v| v.id == "shipped" && v.builtin));
}
