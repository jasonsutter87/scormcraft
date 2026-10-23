//! Every Lectern example course must import to a valid Podium course, and
//! the result must survive a JSON round trip.

use podium_core::schema::Course;
use podium_lectern_import::import;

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
