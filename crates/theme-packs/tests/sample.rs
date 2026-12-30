//! The sample pack under `testdata/`, read the way the server reads an upload.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use scormcraft_theme_packs::archive::to_zip;
use scormcraft_theme_packs::{Package, PackError, TemplateCategory};

fn read_dir(dir: &Path, base: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            read_dir(&p, base, out);
        } else {
            out.insert(p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read(&p).unwrap());
        }
    }
}

/// The files of `testdata/sample`, keyed by their path in the zip.
pub fn sample_files() -> BTreeMap<String, Vec<u8>> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testdata/sample");
    let mut files = BTreeMap::new();
    read_dir(&dir, &dir, &mut files);
    files
}

#[test]
fn the_sample_pack_is_valid_and_round_trips_through_a_zip() {
    let package = Package::from_files(sample_files()).expect("sample pack is valid");
    assert_eq!(package.pack.id, "sample-pack");
    assert_eq!(package.pack.templates.len(), 4);
    assert_eq!(package.pack.colorways.len(), 2);
    let cats: Vec<_> = package.pack.templates.iter().map(|t| t.category).collect();
    assert_eq!(cats, [TemplateCategory::Cover, TemplateCategory::Divider, TemplateCategory::Checklist, TemplateCategory::Quiz]);
    assert_eq!(
        package.pack.referenced_files().into_iter().collect::<Vec<_>>(),
        ["fonts/SampleSans.woff2", "media/dot.png"]
    );

    let again = Package::from_zip(&to_zip(&package)).expect("zip reads back");
    assert_eq!(again.pack, package.pack);
    assert_eq!(again.files, package.files);
}

#[test]
fn applying_a_colourway_merges_its_palette_and_records_the_pack() {
    let pack = Package::from_files(sample_files()).unwrap().pack;
    let lagoon = pack.themed(Some("lagoon"));
    assert_eq!(lagoon.colors.accent.as_str(), "#2a9d8f");
    assert_eq!(lagoon.colors.primary.as_str(), "#0b3c49");
    assert_eq!(lagoon.colors.palette["tint"].as_str(), "#e0f4f1");
    let r = lagoon.pack.unwrap();
    assert_eq!((r.id.as_str(), r.version.as_str(), r.colorway.as_deref()), ("sample-pack", "1.0.0", Some("lagoon")));
    // No colourway named: the first one.
    assert_eq!(pack.themed(None).pack.unwrap().colorway.as_deref(), Some("sunrise"));
    // An unknown one leaves the theme as the pack wrote it.
    assert_eq!(pack.themed(Some("nope")).colors.accent.as_str(), "#fca311");
}

fn with_manifest(edit: impl FnOnce(&mut serde_json::Value)) -> Result<Package, PackError> {
    let mut files = sample_files();
    let mut v: serde_json::Value = serde_json::from_slice(&files["theme.json"]).unwrap();
    edit(&mut v);
    files.insert("theme.json".into(), serde_json::to_vec(&v).unwrap());
    Package::from_files(files)
}

fn issues(r: Result<Package, PackError>) -> String {
    r.expect_err("should be refused").issues().iter().map(|i| i.to_string()).collect::<Vec<_>>().join("\n")
}

#[test]
fn bad_packs_are_refused_with_where_and_why() {
    let text = issues(with_manifest(|v| v["id"] = "Not An Id".into()));
    assert!(text.contains("/id"), "{text}");
    let text = issues(with_manifest(|v| v["version"] = "1.0".into()));
    assert!(text.contains("/version"), "{text}");
    let text = issues(with_manifest(|v| v["scormcraftThemePack"] = 2.into()));
    assert!(text.contains("format 1"), "{text}");
    let text = issues(with_manifest(|v| v["templates"][0]["category"] = "hero".into()));
    assert!(text.contains("/templates/0/category"), "{text}");
    let text = issues(with_manifest(|v| v["temlpates"] = serde_json::json!([])));
    assert!(text.contains("temlpates"), "a misspelt key is an error, not silently dropped: {text}");
    // A template slide is checked as a slide in a course.
    let text = issues(with_manifest(|v| v["templates"][3]["slide"]["question"]["choices"][0]["correct"] = false.into()));
    assert!(text.contains("/templates/3/slide/question/choices"), "{text}");
    let text = issues(with_manifest(|v| v["templates"][0]["slide"]["blocks"][0]["fill"] = "red".into()));
    assert!(text.contains("color") || text.contains("fill"), "{text}");
    let text = issues(with_manifest(|v| {
        v["templates"][0]["slide"]["triggers"] = serde_json::json!([{ "id": "00000001-0000-4000-8000-000000000001",
            "event": { "type": "click", "targetId": "00000001-0000-4000-8000-0000000000ff" }, "actions": [] }]);
    }));
    assert!(text.contains("/templates/0/slide/triggers"), "a trigger on a block that isn't there: {text}");
    // Quiz pools need a course pool.
    let text = issues(with_manifest(|v| {
        v["templates"][0]["slide"]["type"] = "quiz-pool".into();
        v["templates"][0]["slide"]["poolId"] = "00000001-0000-4000-8000-0000000000aa".into();
    }));
    assert!(text.contains("quiz-pool"), "{text}");
    // Fonts must be uploaded files in the pack; Google is never loaded.
    let text = issues(with_manifest(|v| v["fonts"][0]["source"] = "google".into()));
    assert!(text.contains("uploaded"), "{text}");
    let text = issues(with_manifest(|v| v["fonts"][0]["url"] = "https://fonts.googleapis.com/css".into()));
    assert!(text.contains("/fonts/0/url"), "{text}");
    // Duplicate ids.
    let text = issues(with_manifest(|v| v["colorways"][1]["id"] = "sunrise".into()));
    assert!(text.contains("duplicate colorway id"), "{text}");
    let text = issues(with_manifest(|v| v["theme"]["pack"] = serde_json::json!({ "id": "x", "version": "1.0.0" })));
    assert!(text.contains("/theme/pack"), "{text}");
}

#[test]
fn missing_and_fake_files_are_refused() {
    let mut files = sample_files();
    files.remove("media/dot.png");
    let text = Package::from_files(files).unwrap_err().to_string();
    assert!(text.contains("media/dot.png is used but isn't in the zip"), "{text}");

    let mut files = sample_files();
    files.insert("fonts/SampleSans.woff2".into(), b"<html>not a font</html>".to_vec());
    assert!(Package::from_files(files).unwrap_err().to_string().contains("doesn't look like its file type"));

    let mut files = sample_files();
    files.remove("theme.json");
    assert!(matches!(Package::from_files(files), Err(PackError::NoManifest(_))));
}

#[test]
fn zips_are_read_defensively() {
    use std::io::Write;
    let zip_with = |names: &[&str]| {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        for n in names {
            w.start_file(*n, opts).unwrap();
            w.write_all(b"x").unwrap();
        }
        w.finish().unwrap().into_inner()
    };
    for bad in ["../evil.png", "media/../../evil.png", "/abs.png", "C:\\x.png"] {
        let err = Package::from_zip(&zip_with(&["theme.json", bad])).unwrap_err();
        assert!(matches!(err, PackError::UnsafePath(_)), "{bad}: {err}");
    }
    assert!(matches!(Package::from_zip(b"not a zip"), Err(PackError::NotAZip(_))));
    // Clutter and unrelated files are ignored, so a pack made in Finder works.
    let mut files = sample_files();
    let mut package = Package::from_files(files.clone()).unwrap();
    files.clear();
    package.files.insert("__MACOSX/._theme.json".into(), vec![1]);
    package.files.insert(".DS_Store".into(), vec![1]);
    package.files.insert("README.md".into(), b"hi".to_vec());
    let again = Package::from_zip(&to_zip(&package)).unwrap();
    assert!(!again.files.keys().any(|k| k.contains("DS_Store") || k.contains("MACOSX") || k == "README.md"));
}

#[test]
fn paths_can_be_replaced_throughout() {
    let pack = Package::from_files(sample_files()).unwrap().pack;
    let map: BTreeMap<String, String> = [
        ("media/dot.png".to_owned(), "media/11111111-1111-4111-8111-111111111111.png".to_owned()),
        ("fonts/SampleSans.woff2".to_owned(), "media/22222222-2222-4222-8222-222222222222.woff2".to_owned()),
    ]
    .into();
    let stored = pack.with_paths_replaced(&map);
    let json = stored.to_json();
    assert!(!json.contains("media/dot.png") && !json.contains("fonts/SampleSans"), "{json}");
    assert_eq!(stored.fonts[0].url.as_deref(), Some("media/22222222-2222-4222-8222-222222222222.woff2"));
    assert!(stored.check_stored().is_ok());
}

#[test]
fn templates_preview_and_translate() {
    use scormcraft_core::schema::{BlockKind, StageSize};
    let pack = Package::from_files(sample_files()).unwrap().pack;
    let theme = pack.themed(Some("lagoon"));
    let fonts = scormcraft_theme_packs::font_registry(&pack.fonts);
    assert_eq!(fonts.len(), 1);
    let course = scormcraft_theme_packs::preview_course(&pack.templates[0].slide, &theme, &fonts, vec![], StageSize::default());
    assert_eq!(course.slides().count(), 1);
    assert_eq!(course.theme.colors.accent.as_str(), "#2a9d8f");
    assert!(course.fonts.len() == 1 && course.stage_size == StageSize::default());

    // English text is filed under the course's language; nothing else changes.
    let es = scormcraft_theme_packs::in_locale(&pack.templates[0].slide, "es");
    let texts: Vec<_> = es
        .all_blocks()
        .into_iter()
        .filter_map(|b| match &b.kind {
            BlockKind::Text { content, .. } => Some(content.get("es").is_some() && content.get("en").is_none()),
            _ => None,
        })
        .collect();
    assert!(!texts.is_empty() && texts.iter().all(|x| *x), "{texts:?}");
    assert_eq!(scormcraft_theme_packs::in_locale(&pack.templates[0].slide, "en"), pack.templates[0].slide);
}

#[test]
fn the_starter_pack_is_valid_and_lays_out_every_category() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/themes/starter");
    let mut files = BTreeMap::new();
    read_dir(&dir, &dir, &mut files);
    let package = Package::from_zip(&to_zip(&Package::from_files(files).expect("the starter pack is valid"))).unwrap();
    assert!(package.pack.schema.is_some(), "the starter names the schema");
    for category in [
        TemplateCategory::Cover,
        TemplateCategory::Divider,
        TemplateCategory::Concept,
        TemplateCategory::Steps,
        TemplateCategory::Checklist,
        TemplateCategory::Quiz,
        TemplateCategory::Summary,
    ] {
        assert!(package.pack.layout(category).is_some(), "no layout for {category:?}");
    }
}

#[test]
fn builtin_packs_are_all_valid() {
    for r in scormcraft_theme_packs::builtin::packages() {
        if let Err((id, e)) = r {
            panic!("built-in pack {id} is invalid: {e}\n{:?}", e.issues());
        }
    }
}

#[test]
fn the_json_schema_describes_the_pack() {
    // No JSON Schema validator is a dependency, so check the schema names
    // exactly the fields the format has, at the top level and per template.
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../../docs/themes/theme-pack.schema.json")).expect("schema is JSON");
    let pack: serde_json::Value = serde_json::from_slice(&sample_files()["theme.json"]).unwrap();
    let keys = |v: &serde_json::Value| -> Vec<String> { v.as_object().unwrap().keys().cloned().collect() };
    let mut top = keys(&schema["properties"]);
    top.sort();
    let mut actual = keys(&pack);
    actual.sort();
    assert_eq!(top, actual);
    let template = &schema["$defs"]["template"]["properties"];
    let mut t = keys(template);
    t.sort();
    let mut actual_t = keys(&pack["templates"][0]);
    actual_t.sort();
    assert_eq!(t, actual_t);
    for category in TemplateCategory::ALL {
        let name = serde_json::to_value(category).unwrap();
        assert!(schema["$defs"]["template"]["properties"]["category"]["enum"].as_array().unwrap().contains(&name), "{name}");
    }
}
