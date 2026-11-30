//! The sample courses in `examples/courses/`, played through the real engine
//! the way a learner would: watch every module, take the 3-question exam,
//! pass with 80% or better.

use std::sync::Arc;

use scormcraft_core::schema::{Course, QuestionKind, SlideCompletionRule, SlideKind};
use scormcraft_player::{Answer, Effect, Input, Player, Refusal};

const COURSES: [&str; 3] = ["workplace-safety", "phishing-awareness", "customer-service"];
const TICK_MS: f64 = 100.0;

fn load(name: &str) -> Arc<Course> {
    let path = format!("{}/../../examples/courses/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    // from_json runs every structural and integrity check.
    Arc::new(Course::from_json(&json).unwrap_or_else(|e| panic!("{name}: {e}")))
}

fn started(course: &Arc<Course>) -> Player {
    let mut p = Player::new(course.clone(), 7);
    p.handle(Input::Start);
    p
}

fn refused(fx: &[Effect]) -> Option<Refusal> {
    fx.iter().find_map(|e| if let Effect::Refused { reason } = e { Some(*reason) } else { None })
}

fn is_quiz(p: &Player) -> bool {
    matches!(p.current_slide().kind, SlideKind::Quiz { .. })
}

fn is_results(p: &Player) -> bool {
    matches!(p.current_slide().kind, SlideKind::Results { .. })
}

/// Let the slide play until its completion rule holds, then press Next.
fn watch_then_next(p: &mut Player) -> Vec<Effect> {
    for _ in 0..1000 {
        if p.slide_complete(p.current_slide()) {
            break;
        }
        p.handle(Input::Tick { ms: TICK_MS });
    }
    assert!(p.slide_complete(p.current_slide()), "slide never completed by watching: {}", p.current_slide().base.name);
    let fx = p.handle(Input::Next);
    assert_eq!(refused(&fx), None, "Next refused after watching {}", p.current_slide().base.name);
    fx
}

/// Watch every training slide (and the exam instructions) up to the first question.
fn watch_training(p: &mut Player) -> usize {
    let mut watched = 0;
    while !is_quiz(p) {
        watch_then_next(p);
        watched += 1;
        assert!(watched < 50, "never reached the exam");
    }
    watched
}

fn correct_answer(kind: &QuestionKind) -> Answer {
    match kind {
        QuestionKind::MultipleChoice { choices, .. } => {
            Answer::Choices(choices.iter().filter(|c| c.correct).map(|c| c.id.clone()).collect())
        }
        QuestionKind::TrueFalse { correct_answer } => Answer::TrueFalse(*correct_answer),
        QuestionKind::FillInBlank { accepted_answers, .. } => Answer::Text(accepted_answers[0].value.clone()),
        other => panic!("sample courses should not use {other:?}"),
    }
}

fn wrong_answer(kind: &QuestionKind) -> Answer {
    match kind {
        QuestionKind::MultipleChoice { choices, .. } => {
            Answer::Choices(vec![choices.iter().find(|c| !c.correct).unwrap().id.clone()])
        }
        QuestionKind::TrueFalse { correct_answer } => Answer::TrueFalse(!correct_answer),
        QuestionKind::FillInBlank { .. } => Answer::Text("definitely not an accepted answer".into()),
        other => panic!("sample courses should not use {other:?}"),
    }
}

/// Answer the three questions; `wrong` lists the zero-based questions to miss.
/// Stops on the results slide.
fn take_exam(p: &mut Player, wrong: &[usize]) {
    let mut n = 0;
    while is_quiz(p) {
        let q = p.slide_questions()[0].clone();
        let answer = if wrong.contains(&n) { wrong_answer(&q.kind) } else { correct_answer(&q.kind) };
        let fx = p.handle(Input::Submit { id: q.base.id.clone(), answer });
        let graded = fx.iter().find_map(|e| if let Effect::Graded { grade, .. } = e { Some(grade.correct) } else { None });
        assert_eq!(graded, Some(!wrong.contains(&n)), "question {n} graded unexpectedly");
        let fx = p.handle(Input::Next);
        assert_eq!(refused(&fx), None, "Next refused after answering question {n}");
        n += 1;
    }
    assert_eq!(n, 3, "expected 3 exam questions");
    assert!(is_results(p), "exam should end on the results slide");
}

#[test]
fn courses_validate_and_are_configured_for_an_80_percent_exam() {
    for name in COURSES {
        let course = load(name);
        assert_eq!(course.scoring.passing_score, 80.0, "{name}");
        assert!(!course.navigation.allow_skip, "{name}");
        let quizzes: Vec<_> = course.slides().filter(|s| matches!(s.kind, SlideKind::Quiz { .. })).collect();
        assert_eq!(quizzes.len(), 3, "{name}: exam has 3 questions");
        let slides = course.slides().count();
        assert!((10..=14).contains(&slides), "{name}: {slides} slides");
        let Some(SlideKind::Results { retry_allowed, .. }) = course.slides().last().map(|s| s.kind.clone()) else {
            panic!("{name}: last slide is not a results slide");
        };
        assert!(retry_allowed, "{name}: results slide offers Retry");
        assert!(course.scenes[1].locked, "{name}: exam scene is locked until training is done");
    }
}

#[test]
fn question_types_are_mixed_with_a_multiple_response_or_fill_in() {
    let kinds = |name: &str| -> Vec<&'static str> {
        load(name)
            .slides()
            .filter_map(|s| match &s.kind {
                SlideKind::Quiz { question } => Some(match &question.kind {
                    QuestionKind::MultipleChoice { allow_multiple: true, .. } => "multiple-response",
                    QuestionKind::MultipleChoice { .. } => "multiple-choice",
                    QuestionKind::TrueFalse { .. } => "true-false",
                    QuestionKind::FillInBlank { .. } => "fill-in-blank",
                    _ => "other",
                }),
                _ => None,
            })
            .collect()
    };
    assert_eq!(kinds("workplace-safety"), ["multiple-choice", "multiple-response", "true-false"]);
    assert_eq!(kinds("phishing-awareness"), ["multiple-choice", "true-false", "fill-in-blank"]);
    assert_eq!(kinds("customer-service"), ["true-false", "multiple-choice", "multiple-response"]);
}

#[test]
fn watching_everything_and_answering_all_three_correctly_completes_and_passes() {
    for name in COURSES {
        let course = load(name);
        let mut p = started(&course);
        let watched = watch_training(&mut p);
        assert_eq!(watched, 8, "{name}: 7 training slides + exam instructions");
        assert!(!p.state().completed, "{name}: not complete before the exam");
        take_exam(&mut p, &[]);
        assert!(p.state().completed, "{name}: completed");
        assert_eq!(p.state().passed, Some(true), "{name}: passed");
        assert_eq!(p.score(), Some(100.0), "{name}");
        // Every slide of the route has been watched or answered.
        for s in course.slides() {
            assert!(p.state().completed_slides.contains(s.id()), "{name}: {} not completed", s.base.name);
        }
    }
}

#[test]
fn one_wrong_answer_is_67_percent_and_fails_but_can_be_retried_to_a_pass() {
    for name in COURSES {
        for missed in 0..3 {
            let course = load(name);
            let mut p = started(&course);
            watch_training(&mut p);
            take_exam(&mut p, &[missed]);
            let score = p.score().unwrap();
            assert!((score - 200.0 / 3.0).abs() < 0.5, "{name}: score {score}");
            assert!(score < 80.0);
            assert_eq!(p.state().passed, Some(false), "{name}: missing question {missed} must fail");

            // Retry restarts the exam at question 1 (no re-watching needed).
            let fx = p.handle(Input::Retry);
            assert_eq!(refused(&fx), None, "{name}: retry allowed");
            assert!(is_quiz(&p), "{name}: retry returns to the first question");
            assert_eq!(p.state().retries, 1);
            assert!(p.state().answers.is_empty(), "{name}: retry clears the old answers");
            take_exam(&mut p, &[]);
            assert_eq!(p.score(), Some(100.0));
            assert_eq!(p.state().passed, Some(true), "{name}: passes on the second try");
        }
    }
}

#[test]
fn a_learner_cannot_skip_the_training() {
    for name in COURSES {
        let course = load(name);
        let mut p = started(&course);
        let exam_first = course.slides().find(|s| matches!(s.kind, SlideKind::Quiz { .. })).unwrap().id().clone();
        let results = course.slides().last().unwrap().id().clone();
        let training: Vec<_> = course.scenes[0].slides.iter().map(|s| (s.id().clone(), s.base.completion_rule.clone())).collect();

        for (i, (id, rule)) in training.iter().enumerate() {
            assert_eq!(p.current_slide().id(), id, "{name}: slide {i}");
            let Some(SlideCompletionRule::Duration { minimum_ms }) = rule else {
                panic!("{name}: training slide {i} needs a duration completion rule");
            };
            assert!(*minimum_ms >= 3000, "{name}: slide {i} plays for at least a few seconds");

            // Next, the exam and the results are all out of reach straight away.
            assert_eq!(refused(&p.handle(Input::Next)), Some(Refusal::SlideIncomplete), "{name}: slide {i}");
            assert_eq!(refused(&p.handle(Input::GoToSlide { slide_id: exam_first.clone() })), Some(Refusal::NotVisited));
            assert_eq!(refused(&p.handle(Input::GoToSlide { slide_id: results.clone() })), Some(Refusal::NotVisited));

            // Still blocked one tick before the slide has played out.
            p.handle(Input::Tick { ms: *minimum_ms as f64 - 100.0 });
            assert_eq!(refused(&p.handle(Input::Next)), Some(Refusal::SlideIncomplete), "{name}: slide {i} early");

            p.handle(Input::Tick { ms: 100.0 });
            assert_eq!(refused(&p.handle(Input::Next)), None, "{name}: slide {i} once played");
        }
        assert_eq!(p.current_slide().base.name, "Exam instructions");
    }
}

#[test]
fn the_exam_cannot_be_passed_without_answering_and_each_question_has_one_attempt() {
    for name in COURSES {
        let course = load(name);
        let mut p = started(&course);
        watch_training(&mut p);

        // Nothing answered: not completed, no pass, and Next is blocked on a question.
        assert_eq!(refused(&p.handle(Input::Next)), Some(Refusal::SlideIncomplete), "{name}");
        assert!(!p.state().completed);
        assert_eq!(p.state().passed, None);

        // One attempt: a wrong answer cannot be swapped for the right one.
        let q = p.slide_questions()[0].clone();
        p.handle(Input::Submit { id: q.base.id.clone(), answer: wrong_answer(&q.kind) });
        let fx = p.handle(Input::Submit { id: q.base.id.clone(), answer: correct_answer(&q.kind) });
        assert_eq!(refused(&fx), Some(Refusal::NoAttemptsLeft), "{name}");

        // Going back to rewatch the training is fine, but not back into the exam questions.
        assert_eq!(refused(&p.handle(Input::Prev)), Some(Refusal::BackNotAllowed), "{name}");
    }
}

#[test]
fn answers_alone_do_not_complete_the_course() {
    // The exam is unreachable until the training has played, so nothing is scored or completed.
    let course = load("workplace-safety");
    let mut p = started(&course);
    let first_quiz = course.slides().find(|s| matches!(s.kind, SlideKind::Quiz { .. })).unwrap().id().clone();
    assert_eq!(refused(&p.handle(Input::GoToSlide { slide_id: first_quiz })), Some(Refusal::NotVisited));
    assert_eq!(p.score(), Some(0.0));
    assert!(!p.state().completed);
    assert_eq!(p.state().passed, None);
    assert_eq!(p.state().visited.len(), 1, "only the title slide has been visited");
}

/// Before any answer the score is a plain zero (never -0) and nothing counts
/// as answered, so an LMS isn't told the learner failed.
#[test]
fn nothing_is_scored_before_the_first_answer() {
    for name in ["workplace-safety", "phishing-awareness", "customer-service"] {
        let p = started(&load(name));
        assert!(!p.has_scored_answers(), "{name}");
        let score = p.score().unwrap();
        assert!(score == 0.0 && score.is_sign_positive(), "{name}: {score}");
    }
}
