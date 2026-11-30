//! Play each imported Lectern example course from start to finish the way
//! a learner would: wait for the timeline, click everything, press Next.

use std::sync::Arc;

use scormcraft_player::{Effect, Input, Player, Refusal};

fn play(name: &str) -> (usize, bool) {
    let path = format!("{}/../lectern-import/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let course = Arc::new(scormcraft_lectern_import::import(&std::fs::read_to_string(path).unwrap()).unwrap().course);
    let mut p = Player::new(course, 1);
    p.handle(Input::Start);
    let mut entered = 1;
    for _ in 0..500 {
        for _ in 0..20 {
            entered += count(&p.handle(Input::Tick { ms: 1000.0 }));
        }
        let blocks: Vec<_> = p.current_slide().all_blocks().iter().map(|b| b.id().clone()).collect();
        for b in blocks {
            entered += count(&p.handle(Input::MediaEnded { block_id: b.clone() }));
        }
        let fx = p.handle(Input::Next);
        entered += count(&fx);
        if fx.iter().any(|e| matches!(e, Effect::Refused { reason: Refusal::AtEnd })) {
            break;
        }
    }
    (entered, p.state().completed)
}

fn count(fx: &[Effect]) -> usize {
    fx.iter().filter(|e| matches!(e, Effect::SlideEntered { .. })).count()
}

#[test]
fn every_example_course_plays_to_completion() {
    for (name, slides) in [
        ("sample-course.json", 4),
        ("Jedi-Training--Introduction-to-the-Jedi.lecture.json", 1),
        ("JediCourse-converted.lecture.json", 11),
        ("Simple_JediCourse.lectern.json", 11),
    ] {
        let (entered, completed) = play(name);
        assert!(entered >= slides, "{name}: entered {entered} of {slides} slides");
        assert!(completed, "{name}: not completed after {entered} slide entries");
    }
}
