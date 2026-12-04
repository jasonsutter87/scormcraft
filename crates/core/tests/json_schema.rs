//! `schema/course.schema.json`: the course format as a JSON Schema, made
//! from the types themselves so it can't drift from what SCORMCraft reads.
//! Editors and AI tools can check a course against it before importing.
//!
//! The schema checks shape: field names, types, enums. SCORMCraft's own
//! validation (`Validate`) also checks what JSON Schema can't, such as ids
//! that must point at something and text length caps per field.
//!
//! After changing the format, regenerate it:
//! `SCORMCRAFT_UPDATE_SCHEMA=1 cargo test -p scormcraft-core --test json_schema`

use std::path::{Path, PathBuf};

use scormcraft_core::schema::{Course, SCHEMA_VERSION};
use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn schema() -> Value {
    let mut s = serde_json::to_value(schemars::schema_for!(Course)).unwrap();
    let o = s.as_object_mut().unwrap();
    o.insert("$id".into(), format!("urn:scormcraft:course:{SCHEMA_VERSION}").into());
    o.insert("title".into(), format!("SCORMCraft course, format {SCHEMA_VERSION}").into());
    sorted(s)
}

/// `v` with every object's keys in order, so the file is the same whether
/// or not a build keeps JSON objects in insertion order. A timestamp that
/// defaults to "now" has no fixed default, so none is written.
fn sorted(v: Value) -> Value {
    match v {
        Value::Object(mut map) => {
            if map.get("format").and_then(Value::as_str) == Some("date-time") {
                map.remove("default");
            }
            let mut entries: Vec<(String, Value)> = map.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(entries.into_iter().map(|(k, v)| (k, sorted(v))).collect())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sorted).collect()),
        other => other,
    }
}

#[test]
fn the_committed_schema_is_current() {
    let path = root().join("schema/course.schema.json");
    let made = serde_json::to_string_pretty(&schema()).unwrap() + "\n";
    if std::env::var_os("SCORMCRAFT_UPDATE_SCHEMA").is_some() {
        std::fs::write(&path, &made).unwrap();
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == made,
        "schema/course.schema.json is out of date; run SCORMCRAFT_UPDATE_SCHEMA=1 cargo test -p scormcraft-core --test json_schema"
    );
}

#[test]
fn the_sample_courses_match_it() {
    let validator = jsonschema::validator_for(&schema()).expect("a valid JSON Schema");
    let dir = root().join("examples/courses");
    let mut checked = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(".json") || name.ends_with(".narration.json") {
            continue;
        }
        let course: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let errors: Vec<String> = validator.iter_errors(&course).map(|e| format!("{} at {}", e, e.instance_path())).take(5).collect();
        assert!(errors.is_empty(), "{name}: {errors:#?}");
        checked += 1;
    }
    assert!(checked >= 3, "found the sample courses");
}

#[test]
fn it_catches_a_wrong_shape() {
    let validator = jsonschema::validator_for(&schema()).unwrap();
    let mut course: Value =
        serde_json::from_str(&std::fs::read_to_string(root().join("examples/courses/workplace-safety.json")).unwrap()).unwrap();
    course["scenes"][0]["slides"][0]["blocks"][0]["position"] = "top left".into();
    assert!(!validator.is_valid(&course));
    let mut course2: Value =
        serde_json::from_str(&std::fs::read_to_string(root().join("examples/courses/workplace-safety.json")).unwrap()).unwrap();
    course2["scenes"][0]["slides"][0]["transition"]["type"] = "explode".into();
    assert!(!validator.is_valid(&course2), "an unknown transition is caught");
}

#[test]
fn no_sample_slide_is_near_the_thumbnail_limit() {
    use scormcraft_core::limits::{MAX_COURSE_BLOCKS, MAX_THUMBNAIL_OBJECTS};
    use scormcraft_core::schema::{expand::Expansion, Course};
    let mut checked = 0;
    for entry in std::fs::read_dir(root().join("examples/courses")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(".json") || name.ends_with(".narration.json") {
            continue;
        }
        let course: Course = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let ex = Expansion::of(&course);
        let sizes: Vec<u64> = course.slides().map(|s| ex.slide_size(&course, s)).collect();
        let most = sizes.iter().copied().max().unwrap_or(0);
        assert!(most * 4 < MAX_THUMBNAIL_OBJECTS as u64, "{name}: a slide draws {most} objects");
        assert!(sizes.iter().sum::<u64>() * 20 < MAX_COURSE_BLOCKS as u64, "{name}");
        checked += 1;
    }
    assert!(checked >= 3);
}
