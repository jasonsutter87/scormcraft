//! Every Lectern example course must import to a valid SCORMCraft course, and
//! the result must survive a JSON round trip.

use scormcraft_core::schema::Course;
use scormcraft_lectern_import::import;

fn check(name: &str, slides: usize) -> Vec<String> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap();
    let out = import(&json).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(out.course.slides().count(), slides, "{name}");
    let again = Course::from_json(&serde_json::to_string(&out.course).unwrap()).unwrap();
    assert_eq!(again, out.course, "{name} round trip");
    out.notes
}

#[test]
fn sample_course_imports_unchanged() {
    assert!(check("sample-course.json", 4).is_empty());
}

#[test]
fn jedi_introduction() {
    check("Jedi-Training--Introduction-to-the-Jedi.lecture.json", 1);
}

#[test]
fn jedi_converted_gets_unique_slide_ids() {
    let notes = check("JediCourse-converted.lecture.json", 11);
    assert!(notes.iter().any(|n| n.contains("replaced 11 invalid or duplicate ids")), "{notes:?}");
}

#[test]
fn simple_jedi_drops_triggers_storyline_lost_targets_for() {
    let notes = check("Simple_JediCourse.lectern.json", 11);
    assert!(notes.iter().any(|n| n.contains("dropped 38 triggers")), "{notes:?}");
}

/// Is `s[i..i + 36]` a UUID (8-4-4-4-12 hex digits)?
fn uuid_at(s: &[u8], i: usize) -> bool {
    s.len() >= i + 36
        && s[i..i + 36].iter().enumerate().all(|(j, b)| if [8, 13, 18, 23].contains(&j) { *b == b'-' } else { b.is_ascii_hexdigit() })
}

/// Replace each UUID in `out` that isn't in `input` (one the importer
/// minted) with a fixed one, numbered by first appearance.
fn pin_fresh_ids(out: &str, input: &str) -> String {
    let mut minted: Vec<String> = Vec::new();
    let (bytes, mut result, mut i) = (out.as_bytes(), String::new(), 0);
    while i < bytes.len() {
        if uuid_at(bytes, i) && !input.contains(&out[i..i + 36]) {
            let id = &out[i..i + 36];
            let n = minted.iter().position(|m| m == id).unwrap_or_else(|| {
                minted.push(id.to_owned());
                minted.len() - 1
            });
            result.push_str(&format!("ffffffff-0000-4000-8000-{n:012x}"));
            i += 36;
        } else {
            let ch = out[i..].chars().next().unwrap();
            result.push(ch);
            i += ch.len_utf8();
        }
    }
    result
}

/// Pins the importer's whole output (course, assets, notes) for every
/// fixture, with minted ids numbered. The files under `fixtures/imported`
/// are also valid SCORMCraft courses. Regenerate with `SCORMCRAFT_BLESS=1` only for
/// an intended change, and review the diff.
#[test]
fn every_fixture_imports_to_the_pinned_output() {
    for name in [
        "sample-course.json",
        "Jedi-Training--Introduction-to-the-Jedi.lecture.json",
        "JediCourse-converted.lecture.json",
        "Simple_JediCourse.lectern.json",
    ] {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
        let input = std::fs::read_to_string(format!("{dir}/{name}")).unwrap();
        let out = import(&input).unwrap();
        let doc = serde_json::json!({ "notes": out.notes, "assets": out.assets, "course": out.course });
        let got = pin_fresh_ids(&serde_json::to_string_pretty(&doc).unwrap(), &input) + "\n";
        let path = format!("{dir}/imported/{name}");
        if std::env::var_os("SCORMCRAFT_BLESS").is_some() {
            std::fs::write(&path, &got).unwrap();
        }
        let want = std::fs::read_to_string(&path).expect("pinned output missing; run with SCORMCRAFT_BLESS=1");
        assert!(got == want, "{name}: import output changed; diff against {path}");
    }
}
