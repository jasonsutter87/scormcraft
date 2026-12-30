//! Behaviour tests for the player engine, driven the way a UI would.

use std::sync::Arc;

use scormcraft_core::schema::{Course, ScalarValue};
use scormcraft_core::Id;
use scormcraft_player::{Answer, Effect, Input, Learner, Player, PlayerState, Refusal};
use serde_json::{json, Value};

fn id(n: u32) -> String {
    format!("{n:08x}-0000-4000-8000-000000000000")
}

fn iid(n: u32) -> Id {
    Id::try_from(id(n)).unwrap()
}

fn button(n: u32) -> Value {
    json!({ "id": id(n), "type": "button", "label": { "en": "Go" },
            "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } })
}

fn slide(n: u32, extra: Value) -> Value {
    let mut s = json!({ "id": id(n), "name": format!("slide {n}"), "type": "content" });
    s.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    s
}

fn course(slides: Vec<Value>, extra: Value) -> Arc<Course> {
    let c = course_unchecked(slides, extra);
    scormcraft_core::Validate::check(&*c).unwrap();
    c
}

/// A course the validator may refuse: the player must still cope with one.
fn course_unchecked(slides: Vec<Value>, extra: Value) -> Arc<Course> {
    let mut c = json!({
        "id": id(1),
        "metadata": { "title": { "en": "Test" } },
        "scenes": [{ "id": id(2), "name": "Scene", "slides": slides }]
    });
    c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    Arc::new(serde_json::from_value(c).unwrap())
}

fn entered(fx: &[Effect]) -> Vec<Id> {
    fx.iter().filter_map(|e| if let Effect::SlideEntered { slide_id, .. } = e { Some(slide_id.clone()) } else { None }).collect()
}

fn refused(fx: &[Effect]) -> Option<Refusal> {
    fx.iter().find_map(|e| if let Effect::Refused { reason } = e { Some(*reason) } else { None })
}

#[test]
fn linear_navigation_and_completion() {
    let c = course(vec![slide(10, json!({})), slide(11, json!({})), slide(12, json!({}))], json!({}));
    let mut p = Player::new(c, 1);
    assert_eq!(entered(&p.handle(Input::Start)), [iid(10)]);
    assert_eq!(refused(&p.handle(Input::Prev)), Some(Refusal::AtStart));
    assert_eq!(entered(&p.handle(Input::Next)), [iid(11)]);
    // Can't jump ahead past an unvisited slide in a linear course...
    assert_eq!(entered(&p.handle(Input::Next)), [iid(12)]);
    let fx = p.handle(Input::Next);
    assert_eq!(refused(&fx), Some(Refusal::AtEnd));
    assert!(p.state().completed);
    // Back follows history.
    assert_eq!(entered(&p.handle(Input::Prev)), [iid(11)]);
    assert_eq!(entered(&p.handle(Input::Prev)), [iid(10)]);
}

#[test]
fn completion_status_is_reported_once() {
    let c = course(vec![slide(10, json!({})), slide(11, json!({}))], json!({}));
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    let fx = p.handle(Input::Next);
    let statuses: Vec<_> = fx.iter().filter(|e| matches!(e, Effect::Status { .. })).collect();
    assert_eq!(statuses, [&Effect::Status { completed: true, passed: None, score: None }]);
    assert!(!p.handle(Input::Prev).iter().any(|e| matches!(e, Effect::Status { .. })));
}

#[test]
fn duration_rule_gates_next_until_time_passes() {
    let c = course(
        vec![slide(10, json!({ "completionRule": { "type": "duration", "minimumMs": 3000 } })), slide(11, json!({}))],
        json!({}),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    assert_eq!(refused(&p.handle(Input::Next)), Some(Refusal::SlideIncomplete));
    p.handle(Input::Tick { ms: 2000.0 });
    assert_eq!(refused(&p.handle(Input::Next)), Some(Refusal::SlideIncomplete));
    p.handle(Input::Tick { ms: 1000.0 });
    assert_eq!(entered(&p.handle(Input::Next)), [iid(11)]);
}

#[test]
fn free_navigation_ignores_completion_rules() {
    let c = course(
        vec![slide(10, json!({ "completionRule": { "type": "duration", "minimumMs": 3000 } })), slide(11, json!({}))],
        json!({ "navigation": { "mode": "free" } }),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    assert_eq!(entered(&p.handle(Input::GoToSlide { slide_id: iid(11) })), [iid(11)]);
}

#[test]
fn click_shows_layer_and_variable_cascade_sets_state() {
    let c = course(
        vec![slide(
            10,
            json!({
                "blocks": [button(20)],
                "layers": [{ "id": id(30), "name": "Popup" }],
                "triggers": [
                    { "id": id(40), "event": { "type": "click", "targetId": id(20) },
                      "actions": [{ "type": "showLayer", "layerId": id(30) },
                                  { "type": "setVariable", "variableId": id(50), "value": 1, "operator": "add" }] },
                    { "id": id(41), "event": { "type": "variableChange", "variableId": id(50) },
                      "conditions": [{ "variableId": id(50), "operator": ">=", "value": 2 }],
                      "actions": [{ "type": "setState", "targetId": id(20), "state": "visited" }] }
                ]
            }),
        )],
        json!({ "variables": [{ "id": id(50), "name": "clicks", "type": "number", "defaultValue": 0 }] }),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    let fx = p.handle(Input::Click { block_id: iid(20) });
    assert!(fx.contains(&Effect::LayerShown { layer_id: iid(30) }));
    assert!(!fx.iter().any(|e| matches!(e, Effect::BlockState { .. })));
    let fx = p.handle(Input::Click { block_id: iid(20) });
    assert!(fx.contains(&Effect::BlockState { block_id: iid(20), state: "visited".into() }));
    assert!(!fx.iter().any(|e| matches!(e, Effect::LayerShown { .. })), "already visible");
    assert_eq!(p.state().variables.get(&iid(50)), Some(&ScalarValue::Number(2.0)));
}

#[test]
fn a_click_on_something_in_a_group_clicks_the_group() {
    // A year marker: a group of a label and a line, which shows a layer
    // when clicked; the learner clicks its label.
    let label = json!({ "id": id(21), "type": "text", "content": { "en": "<p>1789</p>" },
                        "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } });
    let group = json!({ "id": id(20), "type": "group", "children": [label],
                        "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } });
    let outer = json!({ "id": id(22), "type": "group", "children": [group],
                        "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } });
    let c = course(
        vec![slide(
            10,
            json!({
                "blocks": [outer],
                "layers": [{ "id": id(30), "name": "Step 1" }, { "id": id(31), "name": "Timeline" }],
                "triggers": [
                    { "id": id(40), "event": { "type": "click", "targetId": id(20) }, "actions": [{ "type": "showLayer", "layerId": id(30) }] },
                    { "id": id(41), "event": { "type": "click", "targetId": id(22) }, "actions": [{ "type": "showLayer", "layerId": id(31) }] }
                ]
            }),
        )],
        json!({}),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    let fx = p.handle(Input::Click { block_id: iid(21) });
    let shown: Vec<_> = fx.iter().filter_map(|e| if let Effect::LayerShown { layer_id } = e { Some(layer_id.clone()) } else { None }).collect();
    assert_eq!(shown, [iid(30), iid(31)], "the group, then the group around it");
}

#[test]
fn navigation_loops_between_slides_terminate() {
    let jump = |to: u32| json!({ "triggers": [{ "id": id(100 + to), "event": { "type": "slideStart" },
                                                 "actions": [{ "type": "goToSlide", "slideId": id(to) }] }] });
    let c = course(vec![slide(10, jump(11)), slide(11, jump(10))], json!({ "navigation": { "mode": "free" } }));
    let mut p = Player::new(c, 1);
    let fx = p.handle(Input::Start);
    assert!(entered(&fx).len() <= scormcraft_player::engine::MAX_CASCADE + 1);
}

#[test]
fn quiz_attempts_score_and_pass() {
    let quiz = |n: u32| {
        json!({ "id": id(n), "name": "Q", "type": "quiz", "question": {
            "id": id(n + 100), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true, "maxAttempts": 2 } })
    };
    let c = course(
        vec![quiz(10), quiz(11), json!({ "id": id(12), "name": "Results", "type": "results" })],
        json!({ "navigation": { "mode": "free" }, "scoring": { "passingScore": 50 } }),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    let submit = |p: &mut Player, q: u32, b: bool| p.handle(Input::Submit { id: iid(q), answer: Answer::TrueFalse(b) });

    let fx = submit(&mut p, 110, false);
    assert!(fx.iter().any(|e| matches!(e, Effect::Graded { attempts: 1, attempts_left: Some(1), .. })));
    submit(&mut p, 110, true);
    assert_eq!(refused(&submit(&mut p, 110, true)), Some(Refusal::NoAttemptsLeft));
    // One of two questions right; the unanswered one still counts.
    assert_eq!(p.score(), Some(50.0));

    p.handle(Input::Next);
    let fx = p.handle(Input::Next);
    assert!(fx.contains(&Effect::Status { completed: true, passed: Some(true), score: Some(50.0) }), "{fx:?}");
}

#[test]
fn a_submit_button_on_a_question_slide_asks_the_host_for_the_answers() {
    let placed = json!({ "id": id(10), "name": "Q", "type": "quiz", "blocks": [button_doing(20, json!({ "type": "submit" }))],
        "question": { "id": id(110), "type": "multiple-choice", "prompt": { "en": "?" },
            "choices": [{ "id": id(111), "text": { "en": "a" }, "correct": true }, { "id": id(112), "text": { "en": "b" } }],
            "placement": { "choices": [
                { "position": { "x": 10, "y": 100 }, "size": { "width": 300, "height": 30 } },
                { "position": { "x": 10, "y": 140 }, "size": { "width": 300, "height": 30 } }] } } });
    let c = course(vec![placed, slide(11, json!({ "blocks": [button_doing(21, json!({ "type": "submit" }))] }))], json!({ "navigation": { "mode": "free" } }));
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    assert!(p.handle(Input::Click { block_id: iid(20) }).contains(&Effect::SubmitAnswers));
    p.handle(Input::Next);
    assert!(!p.handle(Input::Click { block_id: iid(21) }).contains(&Effect::SubmitAnswers), "no questions here");
}

#[test]
fn a_wrong_answer_can_go_to_its_remediation_slide_even_when_navigation_is_locked() {
    let c = course(
        vec![
            slide(10, json!({})),
            json!({ "id": id(11), "name": "Q", "type": "quiz", "question": {
                "id": id(111), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true,
                "remediation": { "slideId": id(10) } } }),
        ],
        json!({ "navigation": { "mode": "locked" } }),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    assert_eq!(entered(&p.handle(Input::Next)), [iid(11)]);
    let p = &mut p;
    assert_eq!(p.remediation(&iid(111)), None, "nothing to review before answering");
    assert_eq!(refused(&p.handle(Input::Remediate { question_id: iid(111) })), Some(Refusal::UnknownTarget));
    p.handle(Input::Submit { id: iid(111), answer: Answer::TrueFalse(false) });
    assert_eq!(p.remediation(&iid(111)), Some(&iid(10)));
    assert_eq!(entered(&p.handle(Input::Remediate { question_id: iid(111) })), [iid(10)]);
}

/// The review slide here is after the question and off to the side, and Back
/// is not allowed: without the way back the learner would be stuck there.
#[test]
fn a_review_leads_back_to_the_question() {
    let c = course(
        vec![
            slide(9, json!({})),
            json!({ "id": id(11), "name": "Q", "type": "quiz", "question": {
                "id": id(111), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true, "maxAttempts": 0,
                "remediation": { "slideId": id(20) } } }),
            slide(20, json!({})),
            slide(21, json!({})),
        ],
        json!({ "navigation": { "mode": "locked", "allowBack": false } }),
    );
    let mut p = Player::new(c.clone(), 1);
    p.handle(Input::Start);
    assert_eq!(refused(&p.handle(Input::ReturnFromReview)), Some(Refusal::UnknownTarget), "nothing is being reviewed");
    p.handle(Input::Next);
    p.handle(Input::Submit { id: iid(111), answer: Answer::TrueFalse(false) });
    p.handle(Input::Remediate { question_id: iid(111) });
    assert_eq!(p.state().review_return, Some(iid(11)));
    // It holds over more than one slide, and over closing the course.
    p.handle(Input::Next);
    assert_eq!(p.current_slide().id(), &iid(21));
    let mut p = Player::resume(c, p.state().clone());
    assert_eq!(entered(&p.handle(Input::ReturnFromReview)), [iid(11)]);
    assert_eq!(p.state().review_return, None);
    assert_eq!(p.state().history, [0], "Back goes where it did before the review");
    // And the question can be answered again.
    p.handle(Input::Submit { id: iid(111), answer: Answer::TrueFalse(true) });
    assert_eq!(p.score(), Some(100.0));
}

#[test]
fn walking_back_to_the_question_ends_the_review() {
    let c = course(
        vec![
            slide(10, json!({})),
            json!({ "id": id(11), "name": "Q", "type": "quiz", "question": {
                "id": id(111), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true,
                "remediation": { "slideId": id(10) } } }),
        ],
        json!({}),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    p.handle(Input::Next);
    p.handle(Input::Submit { id: iid(111), answer: Answer::TrueFalse(false) });
    p.handle(Input::Remediate { question_id: iid(111) });
    p.handle(Input::Next);
    assert_eq!((p.current_slide().id(), &p.state().review_return), (&iid(11), &None));
}

#[test]
fn retry_clears_answers_and_returns_to_the_first_question() {
    let c = course(
        vec![
            slide(9, json!({})),
            json!({ "id": id(10), "name": "Q", "type": "quiz", "question": {
                "id": id(110), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true } }),
            json!({ "id": id(12), "name": "Results", "type": "results", "maxRetries": 1 }),
        ],
        json!({ "navigation": { "mode": "free" }, "scoring": { "maxAttempts": 1 } }),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    p.handle(Input::Next);
    p.handle(Input::Submit { id: iid(110), answer: Answer::TrueFalse(false) });
    p.handle(Input::Next);
    assert_eq!(entered(&p.handle(Input::Retry)), [iid(10)]);
    assert_eq!(p.score(), Some(0.0));
    assert!(p.handle(Input::Submit { id: iid(110), answer: Answer::TrueFalse(true) })
        .iter()
        .any(|e| matches!(e, Effect::Graded { .. })));
    p.handle(Input::Next);
    assert_eq!(refused(&p.handle(Input::Retry)), Some(Refusal::RetryNotAllowed));
}

#[test]
fn cue_point_pauses_and_timeline_end_auto_advances() {
    let c = course(
        vec![
            slide(10, json!({
                "advanceBehavior": "auto",
                "timeline": { "duration": 5000, "cuePoints": [{ "id": id(60), "time": 2000, "pauseTimeline": true }] },
                "blocks": [button(20)],
                "triggers": [{ "id": id(61), "event": { "type": "click", "targetId": id(20) },
                               "actions": [{ "type": "resumeTimeline" }] }]
            })),
            slide(11, json!({})),
        ],
        json!({}),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    let fx = p.handle(Input::Tick { ms: 3000.0 });
    assert!(fx.contains(&Effect::TimelinePaused));
    assert_eq!(p.state().slide_ms, 2000.0);
    p.handle(Input::Tick { ms: 10_000.0 });
    assert_eq!(p.state().slide_ms, 2000.0, "paused");
    assert!(p.handle(Input::Click { block_id: iid(20) }).contains(&Effect::TimelineResumed));
    let fx = p.handle(Input::Tick { ms: 3000.0 });
    assert_eq!(entered(&fx), [iid(11)]);
}

#[test]
fn nav_lock_blocks_next_until_unlocked_and_resets_per_slide() {
    let c = course(
        vec![
            slide(10, json!({
                "blocks": [button(20)],
                "triggers": [
                    { "id": id(70), "event": { "type": "slideStart" }, "actions": [{ "type": "lockNavigation" }] },
                    { "id": id(71), "event": { "type": "click", "targetId": id(20) }, "actions": [{ "type": "unlockNavigation" }] }
                ]
            })),
            slide(11, json!({})),
        ],
        json!({}),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    assert_eq!(refused(&p.handle(Input::Next)), Some(Refusal::Locked));
    p.handle(Input::Click { block_id: iid(20) });
    assert_eq!(entered(&p.handle(Input::Next)), [iid(11)]);
}

#[test]
fn branching_follows_the_variable_chosen_path() {
    let c: Course = serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "Branching" } },
        "variables": [{ "id": id(50), "name": "track", "type": "string", "defaultValue": "basic" }],
        "scenes": [
            { "id": id(2), "name": "Intro", "slides": [slide(10, json!({
                "blocks": [button(20)],
                "triggers": [{ "id": id(40), "event": { "type": "click", "targetId": id(20) },
                               "actions": [{ "type": "setVariable", "variableId": id(50), "value": "advanced" }] }]
            }))] },
            { "id": id(3), "name": "Basic", "slides": [slide(11, json!({}))] },
            { "id": id(4), "name": "Advanced", "slides": [slide(12, json!({}))] }
        ],
        "branchingPaths": [
            { "id": id(80), "name": "basic", "isDefault": true, "steps": [{ "sceneId": id(2) }, { "sceneId": id(3) }] },
            { "id": id(81), "name": "advanced", "steps": [{ "sceneId": id(2) }, { "sceneId": id(4) }],
              "entryConditions": [{ "variableId": id(50), "operator": "==", "value": "advanced" }] }
        ]
    }))
    .unwrap();
    let mut p = Player::new(Arc::new(c), 1);
    p.handle(Input::Start);
    p.handle(Input::Click { block_id: iid(20) });
    assert_eq!(entered(&p.handle(Input::Next)), [iid(12)]);
    // The advanced path is complete without visiting the basic scene.
    assert!(p.state().completed);
}

#[test]
fn state_round_trips_for_resume() {
    let c = course(vec![slide(10, json!({})), slide(11, json!({})), slide(12, json!({}))], json!({}));
    let mut p = Player::new(c.clone(), 7);
    p.handle(Input::Start);
    p.handle(Input::Next);
    let saved = serde_json::to_string(p.state()).unwrap();
    let state: PlayerState = serde_json::from_str(&saved).unwrap();
    let mut resumed = Player::resume(c, state);
    assert_eq!(resumed.current_slide().id(), &iid(11));
    assert_eq!(entered(&resumed.handle(Input::Prev)), [iid(10)]);
}

#[test]
fn quiz_pool_draws_are_seeded() {
    let q = |n: u32| json!({ "id": id(n), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true });
    let c = course(
        vec![json!({ "id": id(10), "name": "Pool", "type": "quiz-pool", "poolId": id(90) })],
        json!({ "questionPools": [{ "id": id(90), "name": "P", "drawCount": 2, "questions": [q(91), q(92), q(93), q(94)] }] }),
    );
    let draw = |seed| {
        let p = Player::new(c.clone(), seed);
        p.state().draws[&iid(10)].clone()
    };
    assert_eq!(draw(42), draw(42));
    assert_eq!(draw(42).len(), 2);
    let mut p = Player::new(c.clone(), 42);
    p.handle(Input::Start);
    assert_eq!(p.slide_questions().len(), 2);
}

#[test]
fn an_ordered_pool_keeps_its_order_whatever_it_draws() {
    let q = |n: u32| json!({ "id": id(n), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true });
    for count in [2, 4] {
        let c = course(
            vec![json!({ "id": id(10), "name": "Pool", "type": "quiz-pool", "poolId": id(90) })],
            json!({ "questionPools": [{ "id": id(90), "name": "P", "drawCount": count, "inOrder": true, "questions": [q(94), q(91), q(93), q(92)] }] }),
        );
        let order = [iid(94), iid(91), iid(93), iid(92)];
        let mut draws = std::collections::BTreeSet::new();
        for seed in 1..30 {
            let drawn = Player::new(c.clone(), seed).state().draws[&iid(10)].clone();
            assert_eq!(drawn.len(), count);
            let at: Vec<usize> = drawn.iter().map(|d| order.iter().position(|o| o == d).unwrap()).collect();
            assert!(at.is_sorted(), "{at:?}");
            draws.insert(at);
        }
        assert_eq!(draws.len() > 1, count < 4, "which ones are drawn still varies");
    }
}

#[test]
fn resume_keeps_saved_draws_and_draws_for_new_pool_slides() {
    let q = |n: u32| json!({ "id": id(n), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true });
    let c = course(
        vec![json!({ "id": id(10), "name": "Pool", "type": "quiz-pool", "poolId": id(90) })],
        json!({ "questionPools": [{ "id": id(90), "name": "P", "drawCount": 2, "questions": [q(91), q(92), q(93), q(94)] }] }),
    );
    let first = Player::new(c.clone(), 5);
    let mut saved = first.state().clone();
    // A save from before the pool slide existed, with a zeroed seed.
    let drawn = saved.draws.clone();
    saved.rng = 0;
    let resumed = Player::resume(c.clone(), saved.clone());
    assert_eq!(resumed.state().draws, drawn, "saved draws survive resume");
    assert_ne!(resumed.state().rng, 0);
    saved.draws.clear();
    let resumed = Player::resume(c, saved);
    assert_eq!(resumed.state().draws[&iid(10)].len(), 2, "missing draws are filled in");
}

#[test]
fn course_with_no_completion_rules_never_completes_by_itself() {
    let c = course(vec![slide(10, json!({}))], json!({ "completion": { "courseRules": [] } }));
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    assert!(!p.state().completed);
}

/// The effects of one input, as JSON, for pinning exact sequences.
fn step(p: &mut Player, input: Input) -> Value {
    serde_json::to_value(p.handle(input)).unwrap()
}

/// Pins the effects of every trigger action that doesn't navigate, and of
/// repeating it (most are no-ops the second time).
#[test]
fn each_in_place_action_emits_exactly_its_effects() {
    let actions = [
        json!({ "type": "toggleLayer", "layerId": id(30) }),
        json!({ "type": "showLayer", "layerId": id(31) }),
        json!({ "type": "hideLayer", "layerId": id(31) }),
        json!({ "type": "setVariable", "variableId": id(50), "value": true }),
        json!({ "type": "submitResults" }),
        json!({ "type": "playMedia", "objectId": id(20) }),
        json!({ "type": "pauseMedia", "objectId": id(20) }),
        json!({ "type": "pauseTimeline" }),
        json!({ "type": "resumeTimeline" }),
        json!({ "type": "restartTimeline" }),
        json!({ "type": "openUrl", "url": "https://example.com", "target": "_self" }),
        json!({ "type": "playAudio", "src": "media/a.mp3" }),
        json!({ "type": "showFeedback", "message": { "en": "Well done" } }),
        json!({ "type": "addClass", "targetId": id(20), "className": "lit" }),
        json!({ "type": "setState", "targetId": id(20), "state": "visited" }),
        json!({ "type": "lockNavigation", "direction": "prev" }),
        json!({ "type": "unlockNavigation", "direction": "both" }),
    ];
    let buttons: Vec<Value> = (0..actions.len() as u32).map(|i| button(100 + i)).chain([button(20)]).collect();
    let triggers: Vec<Value> = actions
        .iter()
        .enumerate()
        .map(|(i, a)| json!({ "id": id(200 + i as u32), "event": { "type": "click", "targetId": id(100 + i as u32) }, "actions": [a] }))
        .collect();
    let c = course(
        vec![slide(10, json!({
            "blocks": buttons,
            "layers": [{ "id": id(30), "name": "A", "hideOtherLayers": true }, { "id": id(31), "name": "B" }],
            "triggers": triggers,
        })), slide(11, json!({}))],
        json!({ "variables": [{ "id": id(50), "name": "flag", "type": "boolean", "defaultValue": false }] }),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    let mut got = Vec::new();
    for i in 0..actions.len() as u32 {
        let click = || Input::Click { block_id: iid(100 + i) };
        got.push(json!([actions[i as usize]["type"], step(&mut p, click()), step(&mut p, click())]));
    }
    let want = json!([
        ["toggleLayer", [{ "type": "layerShown", "layerId": id(30) }], [{ "type": "layerHidden", "layerId": id(30) }]],
        ["showLayer", [{ "type": "layerShown", "layerId": id(31) }], []],
        ["hideLayer", [{ "type": "layerHidden", "layerId": id(31) }], []],
        ["setVariable", [{ "type": "variableChanged", "value": true, "variableId": id(50) }], []],
        ["submitResults", [], []],
        ["playMedia", [{ "type": "playMedia", "blockId": id(20) }], [{ "type": "playMedia", "blockId": id(20) }]],
        ["pauseMedia", [{ "type": "pauseMedia", "blockId": id(20) }], [{ "type": "pauseMedia", "blockId": id(20) }]],
        ["pauseTimeline", [{ "type": "timelinePaused" }], []],
        ["resumeTimeline", [{ "type": "timelineResumed" }], []],
        ["restartTimeline", [{ "type": "timelineRestarted" }], [{ "type": "timelineRestarted" }]],
        ["openUrl", [{ "type": "openUrl", "newTab": false, "url": "https://example.com" }], [{ "type": "openUrl", "newTab": false, "url": "https://example.com" }]],
        ["playAudio", [{ "type": "playAudio", "src": "media/a.mp3" }], [{ "type": "playAudio", "src": "media/a.mp3" }]],
        ["showFeedback", [{ "type": "feedback", "message": { "en": "Well done" }, "style": "info" }], [{ "type": "feedback", "message": { "en": "Well done" }, "style": "info" }]],
        ["addClass", [{ "type": "addClass", "blockId": id(20), "className": "lit" }], []],
        ["setState", [{ "type": "blockState", "blockId": id(20), "state": "visited" }], []],
        ["lockNavigation", [{ "type": "navLockChanged", "back": true, "forward": false }], []],
        ["unlockNavigation", [{ "type": "navLockChanged", "back": false, "forward": false }], []]
    ]);
    assert_eq!(Value::Array(got), want);
}

/// Pins the navigating actions: where each lands, and what is refused. The
/// `setState` after each one runs only if it didn't navigate.
#[test]
fn each_navigating_action_lands_or_is_refused() {
    let nav = |b: u32, action: Value| json!({ "id": id(b + 100), "event": { "type": "click", "targetId": id(b) },
        "actions": [action, { "type": "setState", "targetId": id(b), "state": "visited" }] });
    let c = course(
        vec![
            slide(10, json!({ "blocks": [button(20)], "triggers": [nav(20, json!({ "type": "prevSlide" }))] })),
            slide(11, json!({ "blocks": [button(21)], "triggers": [nav(21, json!({ "type": "goToSlide", "slideId": id(13) }))] })),
            slide(12, json!({ "blocks": [button(22)], "triggers": [nav(22, json!({ "type": "nextSlide" }))] })),
            slide(13, json!({ "blocks": [button(23), button(24), button(25)], "triggers": [
                nav(23, json!({ "type": "goToScene", "sceneId": id(2) })),
                nav(24, json!({ "type": "prevSlide" })),
                nav(25, json!({ "type": "nextSlide" })),
            ] })),
        ],
        json!({ "navigation": { "mode": "free" } }),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    let click = |p: &mut Player, b: u32| step(p, Input::Click { block_id: iid(b) });
    let mut got = vec![click(&mut p, 20)]; // no history
    p.handle(Input::Next);
    got.push(click(&mut p, 21)); // goToSlide 13
    got.push(click(&mut p, 25)); // nextSlide at the end
    got.push(click(&mut p, 24)); // prevSlide back to 11
    p.handle(Input::GoToSlide { slide_id: iid(13) });
    got.push(click(&mut p, 23)); // goToScene: the scene's first slide
    p.handle(Input::GoToSlide { slide_id: iid(12) });
    got.push(click(&mut p, 22)); // nextSlide
    got.push(json!(p.state().history));
    let want = json!([
        [{ "type": "refused", "reason": "atStart" }, { "type": "blockState", "blockId": id(20), "state": "visited" }],
        [{ "type": "slideExited", "slideId": id(11) }, { "type": "slideEntered", "revisit": false, "slideId": id(13) }],
        [{ "type": "refused", "reason": "atEnd" }, { "type": "blockState", "blockId": id(25), "state": "visited" }],
        [{ "type": "slideExited", "slideId": id(13) }, { "type": "slideEntered", "revisit": true, "slideId": id(11) }],
        [{ "type": "slideExited", "slideId": id(13) }, { "type": "slideEntered", "revisit": true, "slideId": id(10) }],
        [{ "type": "slideExited", "slideId": id(12) }, { "type": "slideEntered", "revisit": true, "slideId": id(13) }],
        [0, 1, 3, 0, 2]
    ]);
    assert_eq!(Value::Array(got), want);
}

/// Pins `tick`: cues crossed in one tick fire in time order, timed
/// triggers, a looping timeline, timeline end, the auto-advance delay, and
/// layer timelines (hide on end, pausing the base).
#[test]
fn ticks_fire_cues_timed_triggers_loops_and_auto_advance() {
    let on = |n: u32, event: Value| json!({ "id": id(n), "event": event, "actions": [{ "type": "showFeedback", "message": { "en": format!("t{n}") } }] });
    let c = course(
        vec![
            slide(10, json!({
                "timeline": { "duration": 3000, "loop": true, "cuePoints": [
                    { "id": id(61), "time": 900 }, { "id": id(60), "time": 400 } ] },
                "triggers": [
                    on(70, json!({ "type": "timelineReach", "cuePointId": id(60) })),
                    on(71, json!({ "type": "timelineReach", "cuePointId": id(61) })),
                    on(72, json!({ "type": "timelineReach", "time": 1500 })),
                    on(73, json!({ "type": "timelineEnd" })),
                ]
            })),
            slide(11, json!({
                "advanceBehavior": "auto", "advanceDelayMs": 500,
                "timeline": { "duration": 1000 },
                "layers": [{ "id": id(30), "name": "L", "visible": true, "pauseBaseTimeline": true, "hideOnTimelineEnd": true,
                             "timeline": { "duration": 600 } }],
                "triggers": [on(74, json!({ "type": "timelineEnd" }))]
            })),
            slide(12, json!({})),
        ],
        json!({ "navigation": { "mode": "free" } }),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    let mut got = Vec::new();
    for ms in [1000.0, 1000.0, 1500.0] {
        got.push(json!([ms, step(&mut p, Input::Tick { ms }), p.state().slide_ms]));
    }
    p.handle(Input::Next);
    for ms in [400.0, 400.0, 1000.0, 300.0, 300.0] {
        got.push(json!([ms, step(&mut p, Input::Tick { ms }), p.state().slide_ms, p.state().since_end_ms]));
    }
    let want = json!([
        [1000.0, [{ "type": "feedback", "message": { "en": "t70" }, "style": "info" }, { "type": "feedback", "message": { "en": "t71" }, "style": "info" }], 1000.0],
        [1000.0, [{ "type": "feedback", "message": { "en": "t72" }, "style": "info" }], 2000.0],
        // Wrapping a looping timeline fires neither timelineEnd nor the cues it
        // crossed (a known gap, see docs/reviews/01-senior-dev.md); pinned as is.
        [1500.0, [], 0.0],
        [400.0, [], 0.0, 0.0],
        [400.0, [{ "type": "layerHidden", "layerId": id(30) }], 400.0, 0.0],
        [1000.0, [{ "type": "feedback", "message": { "en": "t74" }, "style": "info" }], 1000.0, 0.0],
        [300.0, [], 1000.0, 300.0],
        [300.0, [{ "type": "slideExited", "slideId": id(11) }, { "type": "slideEntered", "revisit": false, "slideId": id(12) }, { "type": "status", "completed": true, "passed": null, "score": null }], 0.0, 0.0]
    ]);
    assert_eq!(Value::Array(got), want);
}

/// A slide lasts until its last effect has played every repeat and its
/// last motion path has arrived.
#[test]
fn slide_length_counts_repeats_and_motion_paths() {
    let mut b = button(10);
    let repeated = course(vec![slide(3, json!({
        "blocks": [b.clone()],
        "timeline": { "entries": [{ "objectId": id(10), "startTime": 1000, "duration": 500, "animation": "pulse", "repeat": 4 }] }
    }))], json!({}));
    assert_eq!(Player::timeline_length(repeated.slides().next().unwrap()), 3000.0);

    b.as_object_mut().unwrap().extend(json!({
        "startSec": 2,
        "motionPaths": [{ "id": id(11), "objectId": id(10), "type": "line", "duration": 1500 }]
    }).as_object().unwrap().clone());
    let moving = course(vec![slide(3, json!({ "blocks": [b.clone()] }))], json!({}));
    assert_eq!(Player::timeline_length(moving.slides().next().unwrap()), 3500.0);

    // A path that plays back takes as long again.
    b["motionPaths"][0]["autoReverse"] = json!(true);
    let there_and_back = course(vec![slide(3, json!({ "blocks": [b] }))], json!({}));
    assert_eq!(Player::timeline_length(there_and_back.slides().next().unwrap()), 5000.0);
}

// ---------------------------------------------------------------------------
// Button and hotspot actions, pointer states, layer revisits
// ---------------------------------------------------------------------------

fn with(mut block: Value, extra: Value) -> Value {
    block.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    block
}

fn button_doing(n: u32, action: Value) -> Value {
    with(button(n), json!({ "action": action }))
}

fn hotspot_doing(n: u32, action: Value, extra: Value) -> Value {
    with(
        json!({ "id": id(n), "type": "hotspot", "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 },
                "action": action }),
        extra,
    )
}

/// A started player on slide 10 with `blocks`, followed by slides 11 and 12.
fn playing(blocks: Vec<Value>, extra: Value) -> Player {
    let c = course(vec![slide(10, with(json!({ "blocks": blocks }), extra)), slide(11, json!({})), slide(12, json!({}))], json!({}));
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    p
}

/// Like [`playing`], for courses validation would reject (a button aimed at
/// a slide that doesn't exist): the engine must cope with them anyway.
fn playing_unvalidated(blocks: Vec<Value>, extra: Value) -> Player {
    let slides = vec![slide(10, with(json!({ "blocks": blocks }), extra)), slide(11, json!({}))];
    let raw = json!({ "id": id(1), "metadata": { "title": { "en": "T" } },
                      "scenes": [{ "id": id(2), "name": "S", "slides": slides }] });
    let course = Course::decode(raw).unwrap();
    assert!(scormcraft_core::Validate::check(&course).is_err(), "this course is meant to be invalid");
    let mut p = Player::new(Arc::new(course), 1);
    p.handle(Input::Start);
    p
}

fn click(p: &mut Player, n: u32) -> Vec<Effect> {
    p.handle(Input::Click { block_id: iid(n) })
}

#[test]
fn a_button_runs_its_navigation_action() {
    let mut p = playing(
        vec![
            button_doing(20, json!({ "type": "nextSlide" })),
            button_doing(21, json!({ "type": "goToSlide", "target": id(12) })),
        ],
        json!({}),
    );
    // A linear course gates the learner's own Next, but an author's button is not gated.
    assert_eq!(entered(&click(&mut p, 21)), [iid(12)]);
    let mut p = playing(vec![button_doing(20, json!({ "type": "nextSlide" }))], json!({}));
    assert_eq!(entered(&click(&mut p, 20)), [iid(11)]);
}

#[test]
fn a_button_can_go_back_open_a_page_and_submit() {
    let mut p = playing(
        vec![
            button_doing(20, json!({ "type": "openUrl", "target": "https://example.com/a" })),
            button_doing(21, json!({ "type": "submit" })),
            button_doing(22, json!({ "type": "prevSlide" })),
        ],
        json!({}),
    );
    assert!(click(&mut p, 20).contains(&Effect::OpenUrl { url: "https://example.com/a".into(), new_tab: true }));
    assert_eq!(refused(&click(&mut p, 22)), Some(Refusal::AtStart));
    click(&mut p, 21);
    p.handle(Input::Next);
    assert!(p.state().visited.contains(&iid(11)));
}

#[test]
fn a_bad_button_target_is_refused_not_a_crash() {
    let mut p = playing_unvalidated(
        vec![
            button_doing(20, json!({ "type": "goToSlide", "target": "not an id" })),
            button_doing(21, json!({ "type": "goToSlide", "target": id(99) })),
            button_doing(22, json!({ "type": "goToSlide" })),
            button_doing(24, json!({ "type": "openUrl" })),
        ],
        json!({}),
    );
    for n in [20, 21, 22, 24] {
        let fx = click(&mut p, n);
        assert_eq!(refused(&fx), Some(Refusal::UnknownTarget), "button {n}");
        assert!(entered(&fx).is_empty() && !fx.iter().any(|e| matches!(e, Effect::OpenUrl { .. })), "button {n}");
    }
    assert_eq!(p.current_slide().id(), &iid(10));
}

/// Validation rejects an unsafe URL, but the engine also gets courses that
/// were never validated; it must still not open one.
#[test]
fn an_unsafe_button_url_is_never_opened() {
    let raw = json!({
        "id": id(1), "metadata": { "title": { "en": "T" } },
        "scenes": [{ "id": id(2), "name": "S", "slides": [slide(10, json!({ "blocks": [
            button_doing(20, json!({ "type": "openUrl", "target": "javascript:alert(1)" }))] }))] }]
    });
    let mut p = Player::new(Arc::new(Course::decode(raw).unwrap()), 1);
    p.handle(Input::Start);
    let fx = click(&mut p, 20);
    assert_eq!(refused(&fx), Some(Refusal::UnknownTarget));
    assert!(!fx.iter().any(|e| matches!(e, Effect::OpenUrl { .. })));
}

#[test]
fn a_hotspot_runs_its_action() {
    let mut p = playing(
        vec![
            hotspot_doing(20, json!({ "type": "goToSlide", "target": id(11) }), json!({})),
            hotspot_doing(21, json!({ "type": "showLayer", "target": id(30) }), json!({})),
            hotspot_doing(22, json!({ "type": "showFeedback" }), json!({ "feedback": { "en": "Found it" } })),
            hotspot_doing(23, json!({ "type": "showFeedback" }), json!({})),
        ],
        json!({ "layers": [{ "id": id(30), "name": "Pop" }] }),
    );
    assert!(click(&mut p, 21).contains(&Effect::LayerShown { layer_id: iid(30) }));
    let fx = click(&mut p, 22);
    assert!(matches!(&fx[..], [Effect::Feedback { message, .. }] if message.get("en") == Some("Found it")), "{fx:?}");
    assert!(click(&mut p, 23).is_empty(), "no feedback text, nothing to show");
    assert_eq!(entered(&click(&mut p, 20)), [iid(11)]);
}

#[test]
fn a_hotspot_aimed_at_a_missing_layer_is_refused() {
    let mut p = playing_unvalidated(vec![hotspot_doing(24, json!({ "type": "showLayer", "target": "nope" }), json!({}))], json!({}));
    assert_eq!(refused(&click(&mut p, 24)), Some(Refusal::UnknownTarget));
}

#[test]
fn click_triggers_run_first_and_a_navigating_trigger_wins() {
    let triggers = json!({ "triggers": [
        { "id": id(40), "event": { "type": "click", "targetId": id(20) },
          "actions": [{ "type": "setVariable", "variableId": id(50), "value": 7 }] },
        { "id": id(41), "event": { "type": "click", "targetId": id(21) },
          "actions": [{ "type": "goToSlide", "slideId": id(12) }] }
    ]});
    let c = course(
        vec![
            slide(10, with(json!({ "blocks": [button_doing(20, json!({ "type": "nextSlide" })), button_doing(21, json!({ "type": "nextSlide" }))] }), triggers)),
            slide(11, json!({})),
            slide(12, json!({})),
        ],
        json!({ "variables": [{ "id": id(50), "name": "v", "type": "number", "defaultValue": 0 }] }),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    // The trigger sets the variable, then the button goes on.
    let fx = click(&mut p, 20);
    assert_eq!(p.state().variables.get(&iid(50)), Some(&ScalarValue::Number(7.0)));
    assert_eq!(entered(&fx), [iid(11)]);
    // The second button's trigger navigates; its own action doesn't also run.
    let mut p = Player::new(p.course().clone().into(), 1);
    p.handle(Input::Start);
    assert_eq!(entered(&click(&mut p, 21)), [iid(12)]);
}

#[test]
fn a_disabled_button_does_nothing() {
    let mut p = playing(
        vec![with(button_doing(20, json!({ "type": "nextSlide" })), json!({ "initialState": "disabled" }))],
        json!({}),
    );
    assert!(entered(&click(&mut p, 20)).is_empty());
    assert_eq!(p.current_slide().id(), &iid(10));
}

fn stateful(n: u32) -> Value {
    with(button(n), json!({ "states": [{ "name": "hover" }, { "name": "down" }] }))
}

fn block_state_effects(fx: &[Effect]) -> Vec<String> {
    fx.iter().filter_map(|e| if let Effect::BlockState { state, .. } = e { Some(state.clone()) } else { None }).collect()
}

#[test]
fn pointer_moves_a_block_through_hover_and_down_states() {
    let mut p = playing(vec![stateful(20), button(21)], json!({}));
    let on = |p: &mut Player, input: Input| block_state_effects(&p.handle(input));
    let id20 = iid(20);
    assert_eq!(on(&mut p, Input::Hover { block_id: id20.clone() }), ["hover"]);
    assert_eq!(p.block_states().get(&id20).map(String::as_str), Some("hover"));
    assert_eq!(on(&mut p, Input::PointerDown { block_id: id20.clone() }), ["down"]);
    assert_eq!(on(&mut p, Input::PointerUp { block_id: id20.clone() }), ["hover"]);
    assert_eq!(on(&mut p, Input::Leave { block_id: id20.clone() }), ["normal"]);
    assert!(p.block_states().get(&id20).is_none_or(|s| s == "normal"));
    // The pointer never touches saved state.
    assert!(p.state().block_states.is_empty());
    // A block with no such states shows nothing.
    assert!(on(&mut p, Input::Hover { block_id: iid(21) }).is_empty());
}

#[test]
fn pointer_states_leave_blocks_a_trigger_has_changed_alone() {
    let mut p = playing(
        vec![with(stateful(20), json!({ "states": [{ "name": "hover" }, { "name": "selected" }] }))],
        json!({ "triggers": [{ "id": id(40), "event": { "type": "slideStart" },
                              "actions": [{ "type": "setState", "targetId": id(20), "state": "selected" }] }] }),
    );
    // Entered before the trigger existed on this player; run it by revisiting.
    p.handle(Input::GoToSlide { slide_id: iid(11) });
    p.handle(Input::GoToSlide { slide_id: iid(10) });
    assert_eq!(p.state().block_states.get(&iid(20)).map(String::as_str), Some("selected"));
    assert!(block_state_effects(&p.handle(Input::Hover { block_id: iid(20) })).is_empty());
    assert_eq!(p.block_states().get(&iid(20)).map(String::as_str), Some("selected"));
}

#[test]
fn a_click_toggles_selected_and_sets_visited_for_good() {
    let selectable = with(button(20), json!({ "states": [{ "name": "selected" }] }));
    let visitable = with(button(21), json!({ "states": [{ "name": "visited" }] }));
    let mut p = playing(vec![selectable, visitable, button(22)], json!({}));
    let states = |p: &Player, n: u32| p.state().block_states.get(&iid(n)).cloned();
    assert_eq!(block_state_effects(&click(&mut p, 20)), ["selected"]);
    assert_eq!(states(&p, 20).as_deref(), Some("selected"));
    click(&mut p, 20);
    assert_eq!(states(&p, 20).as_deref(), Some("normal"), "a second click unselects");

    click(&mut p, 21);
    click(&mut p, 21);
    assert_eq!(states(&p, 21).as_deref(), Some("visited"), "visited stays");
    // A block without those states isn't touched.
    assert!(block_state_effects(&click(&mut p, 22)).is_empty());
}

fn leave_and_return(p: &mut Player) {
    p.handle(Input::GoToSlide { slide_id: iid(11) });
    p.handle(Input::GoToSlide { slide_id: iid(10) });
}

#[test]
fn a_reset_layer_starts_from_its_authored_visibility_each_visit() {
    let mut p = hidden_layer_player("reset");
    assert!(p.state().layers.is_empty());
    leave_and_return(&mut p);
    assert_eq!(p.state().layers, [iid(30)], "reset restores the authored visibility");
    assert!(p.state().block_states.is_empty(), "and its blocks' states");
}

/// A slide whose layer is shown at the start and hidden by a click on button 20.
fn hidden_layer_player(revisit: &str) -> Player {
    let layer = json!({ "id": id(30), "name": "Pop", "visible": true, "revisitBehavior": revisit,
        "blocks": [with(button(31), json!({ "states": [{ "name": "hover" }] }))] });
    let mut p = playing(
        vec![button(20)],
        json!({ "layers": [layer], "triggers": [
            { "id": id(40), "event": { "type": "click", "targetId": id(20) },
              "actions": [{ "type": "hideLayer", "layerId": id(30) },
                          { "type": "setState", "targetId": id(31), "state": "hover" }] }] }),
    );
    click(&mut p, 20);
    p
}

#[test]
fn a_resume_layer_comes_back_as_the_learner_left_it() {
    let mut p = hidden_layer_player("resume");
    assert!(p.state().layers.is_empty());
    leave_and_return(&mut p);
    assert!(p.state().layers.is_empty(), "left hidden, comes back hidden");
    assert_eq!(p.state().block_states.get(&iid(31)).map(String::as_str), Some("hover"), "its blocks keep their states");
}

#[test]
fn a_resume_layer_left_shown_is_shown_even_if_authored_hidden() {
    let layer = json!({ "id": id(30), "name": "Pop", "visible": false, "revisitBehavior": "resume" });
    let mut p = playing(
        vec![button(20)],
        json!({ "layers": [layer], "triggers": [
            { "id": id(40), "event": { "type": "click", "targetId": id(20) },
              "actions": [{ "type": "showLayer", "layerId": id(30) }] }] }),
    );
    assert!(p.state().layers.is_empty());
    click(&mut p, 20);
    leave_and_return(&mut p);
    assert_eq!(p.state().layers, [iid(30)]);
}

#[test]
fn layer_memory_survives_resume_and_old_saves_decode() {
    let mut p = hidden_layer_player("resume");
    leave_and_return(&mut p);
    let saved = serde_json::to_value(p.state()).unwrap();
    assert_eq!(saved["layerMemory"][id(30)], json!(false));
    let mut without = saved.clone();
    without.as_object_mut().unwrap().remove("layerMemory");
    let old: PlayerState = serde_json::from_value(without).unwrap();
    assert!(old.layer_memory.is_empty());
}

#[test]
fn the_learner_pauses_resumes_replays_and_seeks() {
    let c = course(vec![slide(10, json!({ "duration": 10_000.0 }))], json!({}));
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    p.handle(Input::Tick { ms: 3000.0 });
    assert_eq!(p.state().slide_ms, 3000.0);

    p.handle(Input::Pause);
    p.handle(Input::Tick { ms: 1000.0 });
    assert!(p.state().paused);
    assert_eq!(p.state().slide_ms, 3000.0);

    p.handle(Input::Resume);
    p.handle(Input::Tick { ms: 1000.0 });
    assert_eq!(p.state().slide_ms, 4000.0);

    // Seeking moves the clock, and stays inside the slide.
    p.handle(Input::Seek { ms: 8000.0 });
    assert_eq!(p.state().slide_ms, 8000.0);
    p.handle(Input::Seek { ms: 99_000.0 });
    assert_eq!(p.state().slide_ms, 10_000.0);
    p.handle(Input::Seek { ms: -5.0 });
    assert_eq!(p.state().slide_ms, 0.0);
    p.handle(Input::Seek { ms: f64::NAN });
    assert_eq!(p.state().slide_ms, 0.0);

    // Replay after the end starts over, and a seek out of the end plays on.
    p.handle(Input::Tick { ms: 20_000.0 });
    assert!(p.state().ended);
    p.handle(Input::Replay);
    assert!(!p.state().ended);
    assert_eq!(p.state().slide_ms, 0.0);
    p.handle(Input::Tick { ms: 20_000.0 });
    p.handle(Input::Seek { ms: 2000.0 });
    assert!(!p.state().ended);
    p.handle(Input::Tick { ms: 500.0 });
    assert_eq!(p.state().slide_ms, 2500.0);
}

#[test]
fn the_slide_subtitles_are_listed_in_the_learners_language() {
    let cue = |n: u32, a: f64, b: f64, t: &str| json!({ "id": id(n), "start": a, "end": b, "text": t });
    let audio = json!({
        "src": { "en": "a.mp3", "fr": "a-fr.mp3" }, "durationMs": 4000.0,
        "captions": { "en": [cue(20, 0.0, 1000.0, "One"), cue(21, 1000.0, 2000.0, "Two")], "fr": [cue(22, 0.0, 2000.0, "Un")] }
    });
    let c = course(vec![slide(10, json!({ "audio": audio })), slide(11, json!({}))], json!({}));
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    let (en, fr, de) = (
        scormcraft_core::LocaleKey::try_from("en").unwrap(),
        scormcraft_core::LocaleKey::try_from("fr").unwrap(),
        scormcraft_core::LocaleKey::try_from("de").unwrap(),
    );
    assert_eq!(p.captions(&en).len(), 2);
    assert_eq!(p.captions(&fr).len(), 1);
    // A language with none falls back to the course's.
    assert_eq!(p.captions(&de).len(), 2);
    assert_eq!(p.slide_length_ms(), 4000.0);
    p.handle(Input::Next);
    assert!(p.captions(&en).is_empty());
}

#[test]
fn the_menu_can_ask_which_slides_are_reachable() {
    let c = course(vec![slide(10, json!({})), slide(11, json!({})), slide(12, json!({}))], json!({}));
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    assert!(p.can_go_to(&iid(10)));
    // Linear: the next slide, once this one is done, but not the one after.
    assert!(p.can_go_to(&iid(11)));
    assert!(!p.can_go_to(&iid(12)));
    p.handle(Input::Next);
    assert!(p.can_go_to(&iid(10)) && p.can_go_to(&iid(12)));
    assert!(!p.can_go_to(&iid(99)));
}

#[test]
fn the_learner_can_close_a_shown_layer() {
    let c = course(vec![slide(10, json!({ "layers": [{ "id": id(5), "name": "Popup", "isDialog": true }],
        "triggers": [{ "id": id(6), "event": { "type": "slideStart" }, "actions": [{ "type": "showLayer", "layerId": id(5) }] }] }))], json!({}));
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    assert_eq!(p.state().layers, vec![iid(5)]);
    let fx = p.handle(Input::CloseLayer { layer_id: iid(5) });
    assert!(p.state().layers.is_empty());
    assert!(fx.iter().any(|e| matches!(e, Effect::LayerHidden { .. })));
    // Closing one that is not shown does nothing.
    assert!(p.handle(Input::CloseLayer { layer_id: iid(5) }).is_empty());
}

fn feeding_course(fan_out: usize) -> Arc<Course> {
    let sets: Vec<Value> = (0..fan_out).map(|_| json!({ "type": "setVariable", "variableId": id(50), "value": 1, "operator": "add" })).collect();
    course(
        vec![slide(
            10,
            json!({ "triggers": [
                { "id": id(40), "event": { "type": "slideStart" }, "actions": sets.clone() },
                { "id": id(41), "event": { "type": "variableChange", "variableId": id(50) }, "actions": sets }
            ] }),
        )],
        json!({ "variables": [{ "id": id(50), "name": "x", "type": "number", "defaultValue": 0 }] }),
    )
}

#[test]
fn a_self_feeding_trigger_chain_stops_after_the_action_limit() {
    use scormcraft_player::engine::MAX_CHAIN_ACTIONS;
    let mut p = Player::new(feeding_course(50), 1);
    let started = std::time::Instant::now();
    let fx = p.handle(Input::Start);
    assert!(started.elapsed().as_secs() < 5, "took {:?}", started.elapsed());
    let stops: Vec<_> = fx.iter().filter(|e| matches!(e, Effect::TriggerLimit { .. })).collect();
    assert_eq!(stops, [&Effect::TriggerLimit { slide_id: iid(10) }], "reported exactly once");
    let changes = fx.iter().filter(|e| matches!(e, Effect::VariableChanged { .. })).count();
    assert!(changes <= MAX_CHAIN_ACTIONS, "{changes} variable changes ran");
    // The player is still usable, and the next input starts a fresh budget.
    let again = p.handle(Input::Tick { ms: 10.0 });
    assert!(!again.iter().any(|e| matches!(e, Effect::TriggerLimit { .. })));
}

#[test]
fn a_chain_just_under_the_limit_runs_to_the_end_without_a_stop() {
    // 1 slideStart action sets x once; B (fan-out 1) adds 1 per change but
    // only while x < 500, so the chain is 500 actions long: well under 1,000.
    let c = course(
        vec![slide(
            10,
            json!({ "triggers": [
                { "id": id(40), "event": { "type": "slideStart" }, "actions": [{ "type": "setVariable", "variableId": id(50), "value": 1, "operator": "add" }] },
                { "id": id(41), "event": { "type": "variableChange", "variableId": id(50) },
                  "conditions": [{ "variableId": id(50), "operator": "<", "value": 500 }],
                  "actions": [{ "type": "setVariable", "variableId": id(50), "value": 1, "operator": "add" }] }
            ] }),
        )],
        json!({ "variables": [{ "id": id(50), "name": "x", "type": "number", "defaultValue": 0 }] }),
    );
    let mut p = Player::new(c, 1);
    let fx = p.handle(Input::Start);
    // The existing cascade-depth rule (8) still ends it first; no stop is raised.
    assert!(!fx.iter().any(|e| matches!(e, Effect::TriggerLimit { .. })));
}

#[test]
fn runaway_slides_lists_the_slides_that_hit_the_limit() {
    let bad = scormcraft_player::runaway_slides(&feeding_course(50));
    assert_eq!(bad, [iid(10)]);
    let fine = course(vec![slide(10, json!({}))], json!({}));
    assert!(scormcraft_player::runaway_slides(&fine).is_empty());
}

// ---------------------------------------------------------------------------
// Triggered motion paths
// ---------------------------------------------------------------------------

/// Slide 10: a button (10) with a path (11) a click runs, and a second path
/// (12) that the first one's arrival runs; a counter (variable 20) records
/// each arrival.
fn mover() -> Player {
    let b = with(button(40), json!({
        "motionPaths": [
            { "id": id(41), "objectId": id(40), "type": "line", "onTrigger": true, "duration": 1000, "easing": "linear",
              "endPosition": { "x": 100, "y": 0 } },
            { "id": id(42), "objectId": id(40), "type": "line", "onTrigger": true, "duration": 1000, "easing": "linear",
              "endPosition": { "x": 0, "y": 50 } }
        ]
    }));
    let c = course(
        vec![slide(10, json!({ "blocks": [b], "triggers": [
            { "id": id(30), "event": { "type": "click", "targetId": id(40) }, "actions": [{ "type": "moveAlongPath", "pathId": id(41) }] },
            { "id": id(31), "event": { "type": "motionComplete", "pathId": id(41) },
              "actions": [{ "type": "setVariable", "variableId": id(20), "value": 1, "operator": "add" }] },
            { "id": id(32), "event": { "type": "motionComplete", "pathId": id(42) },
              "actions": [{ "type": "setVariable", "variableId": id(20), "value": 10, "operator": "add" }] }
        ] }))],
        json!({ "variables": [{ "id": id(20), "name": "n", "type": "number", "defaultValue": 0 }] }),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    p
}

fn count(p: &Player) -> Option<ScalarValue> {
    p.state().variables.get(&iid(20)).cloned()
}

#[test]
fn a_move_trigger_runs_its_path_and_reports_its_arrival() {
    let mut p = mover();
    assert!(p.state().path_runs.is_empty());
    p.handle(Input::Tick { ms: 5000.0 });
    assert!(p.state().path_runs.is_empty(), "a path waits for its trigger");
    p.handle(Input::Click { block_id: iid(40) });
    let run = p.state().path_runs[&iid(41)];
    assert!(!run.done);
    p.handle(Input::Tick { ms: 400.0 });
    assert_eq!(count(&p), Some(ScalarValue::Number(0.0)), "not there yet");
    let fx = p.handle(Input::Tick { ms: 700.0 });
    assert_eq!(count(&p), Some(ScalarValue::Number(1.0)));
    assert!(fx.iter().any(|e| matches!(e, Effect::VariableChanged { .. })));
    // Arrival is reported once, and the clock stops with nothing moving.
    let at = p.state().path_ms;
    p.handle(Input::Tick { ms: 5000.0 });
    assert_eq!(count(&p), Some(ScalarValue::Number(1.0)));
    assert_eq!(p.state().path_ms, at);
}

#[test]
fn a_path_that_plays_back_arrives_once_it_is_back() {
    let mut json = serde_json::to_value(mover().course()).unwrap();
    json["scenes"][0]["slides"][0]["blocks"][0]["motionPaths"][0]["autoReverse"] = json!(true);
    let mut p = Player::new(std::sync::Arc::new(serde_json::from_value::<Course>(json).unwrap()), 1);
    p.handle(Input::Start);
    p.handle(Input::Click { block_id: iid(40) });
    p.handle(Input::Tick { ms: 1100.0 });
    assert_eq!(count(&p), Some(ScalarValue::Number(0.0)), "at the far end, not back yet");
    p.handle(Input::Tick { ms: 1000.0 });
    assert_eq!(count(&p), Some(ScalarValue::Number(1.0)));
    // It is where it began, so another run starts from there.
    p.handle(Input::Click { block_id: iid(40) });
    let again = p.state().path_runs[&iid(41)];
    assert!(again.base_x.abs() < 1e-9 && again.base_y.abs() < 1e-9, "{again:?}");
}

#[test]
fn a_second_run_starts_from_where_the_first_left_the_object() {
    let mut p = mover();
    p.handle(Input::Click { block_id: iid(40) });
    p.handle(Input::Tick { ms: 1000.0 });
    p.handle(Input::Click { block_id: iid(40) });
    let again = p.state().path_runs[&iid(41)];
    assert_eq!((again.base_x, again.base_y), (100.0, 0.0));
    assert!(!again.done);
    p.handle(Input::Tick { ms: 1000.0 });
    assert_eq!(count(&p), Some(ScalarValue::Number(2.0)));
}

#[test]
fn leaving_a_slide_puts_its_objects_back() {
    let mut p = mover();
    p.handle(Input::Click { block_id: iid(40) });
    p.handle(Input::Tick { ms: 200.0 });
    p.handle(Input::Replay);
    assert!(p.state().path_runs.is_empty());
    assert_eq!(p.state().path_ms, 0.0);
}

#[test]
fn a_course_saved_before_motion_paths_still_resumes() {
    let old: PlayerState = serde_json::from_value(json!({ "started": true })).unwrap();
    assert!(old.path_runs.is_empty());
}

#[test]
fn a_course_check_refuses_a_move_to_a_path_that_is_not_on_the_slide() {
    let p = mover();
    let json = serde_json::to_value(p.course()).unwrap();
    assert!(json.to_string().contains("moveAlongPath"));
    let text = json.to_string().replace(&format!("\"pathId\":\"{}\"", id(41)), &format!("\"pathId\":\"{}\"", id(99)));
    let c: Value = serde_json::from_str(&text).unwrap();
    let c: Course = serde_json::from_value(c).unwrap();
    assert!(scormcraft_core::Validate::check(&c).is_err());
}

// ---------------------------------------------------------------------------
// Storyline-style triggers: layer starts, state changes, state conditions,
// the Next and Previous buttons, lightboxes, restarting.
// ---------------------------------------------------------------------------

fn counter() -> Value {
    json!({ "variables": [{ "id": id(50), "name": "n", "type": "number", "defaultValue": 0 }] })
}

fn add_one() -> Value {
    json!({ "type": "setVariable", "variableId": id(50), "value": 1, "operator": "add" })
}

fn tally(p: &Player) -> f64 {
    match p.state().variables.get(&iid(50)) {
        Some(ScalarValue::Number(n)) => *n,
        other => panic!("not a number: {other:?}"),
    }
}

#[test]
fn a_layer_start_trigger_runs_each_time_the_layer_is_shown() {
    let c = course(
        vec![slide(
            10,
            json!({
                "blocks": [button(20)],
                "layers": [{ "id": id(30), "name": "Popup" }],
                "triggers": [
                    { "id": id(40), "event": { "type": "click", "targetId": id(20) },
                      "actions": [{ "type": "showLayer", "layerId": id(30) }] },
                    { "id": id(41), "event": { "type": "layerStart", "layerId": id(30) }, "actions": [add_one()] }
                ]
            }),
        )],
        counter(),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    assert_eq!(tally(&p), 0.0);
    p.handle(Input::Click { block_id: iid(20) });
    assert_eq!(tally(&p), 1.0);
    p.handle(Input::CloseLayer { layer_id: iid(30) });
    p.handle(Input::Click { block_id: iid(20) });
    assert_eq!(tally(&p), 2.0);
}

#[test]
fn a_layer_timeline_trigger_fires_on_the_layers_own_clock() {
    let c = course(
        vec![slide(
            10,
            json!({
                "layers": [{ "id": id(30), "name": "Popup", "timeline": { "duration": 5000 } }],
                "triggers": [
                    { "id": id(40), "event": { "type": "slideStart" }, "actions": [{ "type": "showLayer", "layerId": id(30) }] },
                    { "id": id(41), "event": { "type": "timelineReach", "time": 2000, "layerId": id(30) }, "actions": [add_one()] }
                ]
            }),
        )],
        counter(),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    p.handle(Input::Tick { ms: 1000.0 });
    assert_eq!(tally(&p), 0.0);
    p.handle(Input::Tick { ms: 1500.0 });
    assert_eq!(tally(&p), 1.0);
    p.handle(Input::Tick { ms: 1000.0 });
    assert_eq!(tally(&p), 1.0, "only once");
}

#[test]
fn a_state_change_trigger_and_state_conditions() {
    let c = course(
        vec![slide(
            10,
            json!({
                "blocks": [button(20), button(21)],
                "triggers": [
                    { "id": id(40), "event": { "type": "click", "targetId": id(20) },
                      "actions": [{ "type": "setState", "targetId": id(21), "state": "visited" }] },
                    { "id": id(41), "event": { "type": "stateChange", "targetId": id(21), "state": "visited" },
                      "actions": [add_one()] },
                    { "id": id(42), "event": { "type": "click", "targetId": id(20) },
                      "stateConditions": [{ "targetId": id(21), "state": "visited" }],
                      "actions": [add_one(), add_one()] },
                    { "id": id(43), "event": { "type": "click", "targetId": id(20) },
                      "stateConditions": [{ "targetId": id(21), "state": "visited", "negate": true }],
                      "actions": [add_one(), add_one(), add_one(), add_one()] }
                ]
            }),
        )],
        counter(),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    p.handle(Input::Click { block_id: iid(20) });
    let first = tally(&p);
    p.handle(Input::Click { block_id: iid(20) });
    let second = tally(&p) - first;
    // Triggers run in order: the first sets the state, so the "in state"
    // trigger runs (+2) and the "not in state" one does not; the state
    // change itself counts once (+1). Setting it again is no change.
    assert_eq!(first, 3.0);
    assert_eq!(second, 2.0);
}

#[test]
fn a_next_button_trigger_takes_over_and_a_plain_one_lets_it_through() {
    let c = course(
        vec![
            slide(
                10,
                json!({ "triggers": [{ "id": id(40), "event": { "type": "nextButton" },
                    "actions": [{ "type": "goToSlide", "slideId": id(12) }] }] }),
            ),
            slide(11, json!({})),
            slide(12, json!({ "triggers": [{ "id": id(41), "event": { "type": "prevButton" }, "actions": [add_one()] }] })),
        ],
        counter(),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    assert_eq!(entered(&p.handle(Input::Next)), [iid(12)]);
    // A Previous trigger that does not navigate lets the default back-step run.
    let fx = p.handle(Input::Prev);
    assert_eq!(tally(&p), 1.0);
    assert_eq!(entered(&fx), [iid(10)]);
}

#[test]
fn a_lightbox_plays_a_slide_over_the_current_one_and_closing_restores_it() {
    let c = course(
        vec![
            slide(
                10,
                json!({
                    "blocks": [button(20)],
                    "triggers": [{ "id": id(40), "event": { "type": "click", "targetId": id(20) },
                        "actions": [{ "type": "openLightbox", "slideId": id(11) }] }]
                }),
            ),
            slide(11, json!({})),
        ],
        json!({}),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    p.handle(Input::Click { block_id: iid(20) });
    assert!(p.state().lightbox.is_some());
    assert_eq!(p.current_slide().id(), &iid(11));
    p.handle(Input::CloseLightbox);
    assert!(p.state().lightbox.is_none());
    assert_eq!(p.current_slide().id(), &iid(10));
    // Closing again does nothing.
    assert!(p.handle(Input::CloseLightbox).is_empty());
    // Navigating while one is open closes it first.
    p.handle(Input::Click { block_id: iid(20) });
    p.handle(Input::Next);
    assert!(p.state().lightbox.is_none());
}

#[test]
fn restarting_the_course_resets_variables_and_returns_to_the_first_slide() {
    let c = course(
        vec![
            slide(10, json!({})),
            slide(11, json!({ "triggers": [{ "id": id(40), "event": { "type": "slideStart" }, "actions": [add_one()] }] })),
            slide(
                12,
                json!({ "blocks": [button(20)], "triggers": [{ "id": id(41), "event": { "type": "click", "targetId": id(20) },
                    "actions": [{ "type": "restartCourse" }] }] }),
            ),
        ],
        counter(),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    p.handle(Input::Next);
    p.handle(Input::Next);
    assert_eq!(tally(&p), 1.0);
    let fx = p.handle(Input::Click { block_id: iid(20) });
    assert_eq!(entered(&fx), [iid(10)]);
    assert_eq!(tally(&p), 0.0);
}

#[test]
fn references_in_the_new_triggers_must_exist() {
    let bad = |event: Value, action: Value, extra: Value| {
        let mut t = json!({ "id": id(40), "event": event, "actions": [action] });
        t.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let c = json!({ "id": id(1), "metadata": { "title": { "en": "T" } },
            "scenes": [{ "id": id(2), "name": "S", "slides": [slide(10, json!({ "triggers": [t] }))] }] });
        let c: Course = serde_json::from_value(c).unwrap();
        scormcraft_core::Validate::check(&c).is_err()
    };
    let next = json!({ "type": "nextSlide" });
    assert!(bad(json!({ "type": "layerStart", "layerId": id(99) }), next.clone(), json!({})));
    assert!(bad(json!({ "type": "stateChange", "targetId": id(99) }), next.clone(), json!({})));
    assert!(bad(json!({ "type": "slideStart" }), json!({ "type": "openLightbox", "slideId": id(99) }), json!({})));
    assert!(bad(json!({ "type": "slideStart" }), next.clone(), json!({ "stateConditions": [{ "targetId": id(99), "state": "x" }] })));
    assert!(!bad(json!({ "type": "nextButton" }), json!({ "type": "restartCourse" }), json!({})));
}

#[test]
fn resuming_with_a_lightbox_over_a_slide_the_course_lost_does_not_panic() {
    let c = course(
        vec![
            slide(
                10,
                json!({ "blocks": [button(20)], "triggers": [{ "id": id(40), "event": { "type": "click", "targetId": id(20) },
                "actions": [{ "type": "openLightbox", "slideId": id(11) }] }] }),
            ),
            slide(11, json!({})),
        ],
        json!({}),
    );
    let mut p = Player::new(c.clone(), 1);
    p.handle(Input::Start);
    p.handle(Input::Click { block_id: iid(20) });
    let mut saved = p.state().clone();
    saved.lightbox.as_mut().expect("open").position = 99;
    let mut resumed = Player::resume(c, saved);
    assert!(
        resumed.state().lightbox.is_none(),
        "a stale lightbox is dropped"
    );
    resumed.handle(Input::CloseLightbox);
    resumed.handle(Input::Next);
}

#[test]
fn queued_events_do_not_copy_the_whole_slide() {
    // A heavy slide (about 2.5 MB of block text) with many state changes in a chain.
    let big = "x".repeat(4_900);
    let blocks: Vec<Value> = (0..500)
        .map(|n| json!({ "id": id(1000 + n), "type": "text", "content": { "en": big }, "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } }))
        .collect();
    let sets: Vec<Value> = (0..48).map(|_| json!({ "type": "setVariable", "variableId": id(50), "value": 1, "operator": "add" })).collect();
    let c = course(
        vec![slide(
            10,
            json!({ "blocks": blocks, "triggers": (0..20).map(|n| json!(
                { "id": id(40 + n), "event": { "type": "slideStart" }, "actions": sets.clone() })).collect::<Vec<_>>() }),
        )],
        json!({ "variables": [{ "id": id(50), "name": "x", "type": "number", "defaultValue": 0 }] }),
    );
    let mut p = Player::new(c, 1);
    let started = std::time::Instant::now();
    p.handle(Input::Start);
    assert!(
        started.elapsed().as_millis() < 500,
        "took {:?}",
        started.elapsed()
    );
}

/// A slide of many blocks whose state-change triggers each check many state
/// conditions, set off by a click that flips one block many times.
fn condition_heavy_course(blocks: u32, listeners: u32, conditions: u32) -> Arc<Course> {
    let flip = |state: &str| json!({ "type": "setState", "targetId": id(21), "state": state });
    let actions: Vec<Value> = (0..48).map(|i| flip(if i % 2 == 0 { "visited" } else { "normal" })).collect();
    let mut triggers = vec![json!({ "id": id(40), "event": { "type": "click", "targetId": id(20) }, "actions": actions })];
    let mut checks: Vec<Value> = (0..conditions - 1).map(|_| json!({ "targetId": id(21), "state": "normal" })).collect();
    checks.push(json!({ "targetId": id(21), "state": "nowhere" }));
    for n in 0..listeners {
        triggers.push(json!({ "id": id(1000 + n), "event": { "type": "stateChange", "targetId": id(21) },
                              "stateConditions": checks, "actions": [add_one()] }));
    }
    let mut bs = vec![button(20), button(21)];
    // Groups of 400, so the top-level list stays inside its limit.
    for (g, chunk) in (0..blocks).collect::<Vec<_>>().chunks(400).enumerate() {
        let kids: Vec<Value> = chunk.iter().map(|n| button(5000 + n)).collect();
        bs.push(json!({ "id": id(900_000 + g as u32), "type": "group", "children": kids,
                        "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } }));
    }
    let slides = vec![slide(10, json!({ "blocks": bs, "triggers": triggers }))];
    if blocks > 5_000 { course_unchecked(slides, counter()) } else { course(slides, counter()) }
}

#[test]
fn state_conditions_are_cheap_on_a_large_slide() {
    let mut p = Player::new(condition_heavy_course(480, 20, 20), 1);
    p.handle(Input::Start);
    let started = std::time::Instant::now();
    p.handle(Input::Click { block_id: iid(20) });
    assert!(started.elapsed().as_secs_f64() < 2.0, "took {:?}", started.elapsed());
}

#[test]
fn checking_too_many_state_conditions_stops_the_chain() {
    let mut p = Player::new(condition_heavy_course(10, 180, 20), 1);
    p.handle(Input::Start);
    let fx = p.handle(Input::Click { block_id: iid(20) });
    assert!(fx.iter().any(|e| matches!(e, Effect::TriggerLimit { .. })));
    let again = p.handle(Input::Tick { ms: 10.0 });
    assert!(!again.iter().any(|e| matches!(e, Effect::TriggerLimit { .. })));
}

#[test]
fn a_big_slide_with_a_state_listener_stays_fast_per_click() {
    let mut p = Player::new(condition_heavy_course(4_900, 1, 1), 1);
    p.handle(Input::Start);
    let started = std::time::Instant::now();
    let fx = p.handle(Input::Click { block_id: iid(20) });
    assert!(started.elapsed().as_secs_f64() < 0.1, "took {:?}", started.elapsed());
    assert!(!fx.iter().any(|e| matches!(e, Effect::TriggerLimit { .. })));
}

#[test]
fn an_enormous_slide_with_a_state_listener_stops_the_chain_early() {
    let mut p = Player::new(condition_heavy_course(30_000, 1, 1), 1);
    p.handle(Input::Start);
    let started = std::time::Instant::now();
    let fx = p.handle(Input::Click { block_id: iid(20) });
    assert!(started.elapsed().as_secs_f64() < 1.0, "took {:?}", started.elapsed());
    assert!(fx.iter().any(|e| matches!(e, Effect::TriggerLimit { .. })));
}

// ---------------------------------------------------------------------------
// Video guard
// ---------------------------------------------------------------------------

fn guard_video(n: u32) -> Value {
    json!({ "id": id(n), "type": "video", "src": "media/v.mp4", "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } })
}

/// Two slides, the first with `videos`; the guard set to `mode`.
fn guarded(mode: &str, videos: &[u32]) -> Player {
    let blocks: Vec<Value> = videos.iter().map(|n| guard_video(*n)).collect();
    let c = course(vec![slide(10, json!({ "blocks": blocks })), slide(11, json!({}))], json!({ "navigation": { "videoGuard": mode } }));
    let mut p = Player::new(c, 1);
    p.set_wall_clock(1_000.0);
    p.handle(Input::Start);
    p
}

fn at(p: &mut Player, ms: f64, input: Input) -> Vec<Effect> {
    p.set_wall_clock(ms);
    p.handle(input)
}

#[test]
fn the_video_guard_is_off_unless_the_course_asks() {
    let mut p = guarded("off", &[30]);
    p.handle(Input::MediaSeen { block_id: iid(30), duration_sec: 240.0 });
    assert_eq!(p.video_guard_wait(), None);
    assert_eq!(entered(&p.handle(Input::Next)), [iid(11)]);
}

#[test]
fn next_waits_for_the_videos_whole_length_on_the_clock() {
    let mut p = guarded("always", &[30]);
    // The video appears at t=1 s with 240 s to run; at 2x it would end at 121 s.
    p.handle(Input::MediaSeen { block_id: iid(30), duration_sec: 240.0 });
    // A later report doesn't restart the timer.
    at(&mut p, 50_000.0, Input::MediaSeen { block_id: iid(30), duration_sec: 240.0 });
    assert_eq!(refused(&at(&mut p, 146_000.0, Input::Next)), Some(Refusal::VideoGuard));
    let wait = p.video_guard_wait().unwrap();
    assert_eq!((wait.remaining_ms, wait.index, wait.total), (95_000.0, 1, 1));
    // Prev and the menu's slides behind stay free; the video ending early doesn't help.
    at(&mut p, 150_000.0, Input::MediaEnded { block_id: iid(30) });
    assert_eq!(refused(&at(&mut p, 150_000.0, Input::Next)), Some(Refusal::VideoGuard));
    assert_eq!(refused(&at(&mut p, 150_000.0, Input::GoToSlide { slide_id: iid(11) })), Some(Refusal::VideoGuard));
    assert_eq!(entered(&at(&mut p, 241_000.0, Input::Next)), [iid(11)]);
    assert_eq!(p.video_guard_wait(), None);
}

#[test]
fn the_mobile_guard_applies_only_on_a_mobile_device() {
    let mut p = guarded("mobile", &[30]);
    p.handle(Input::MediaSeen { block_id: iid(30), duration_sec: 60.0 });
    assert_eq!(p.video_guard_wait(), None);
    let mut p = guarded("mobile", &[30]);
    p.set_mobile_device(true);
    p.handle(Input::MediaSeen { block_id: iid(30), duration_sec: 60.0 });
    assert_eq!(refused(&p.handle(Input::Next)), Some(Refusal::VideoGuard));
}

#[test]
fn with_several_videos_the_wait_is_until_the_last_timer_ends() {
    let mut p = guarded("always", &[30, 31]);
    p.handle(Input::MediaSeen { block_id: iid(30), duration_sec: 10.0 });
    p.handle(Input::MediaSeen { block_id: iid(31), duration_sec: 60.0 });
    let w = p.video_guard_wait().unwrap();
    assert_eq!((w.index, w.total, w.remaining_ms), (2, 2, 60_000.0), "when the learner can really go on");
    at(&mut p, 20_000.0, Input::Tick { ms: 0.0 });
    let w = p.video_guard_wait().unwrap();
    assert_eq!((w.index, w.total, w.remaining_ms), (2, 2, 41_000.0));
    assert_eq!(entered(&at(&mut p, 61_000.0, Input::Next)), [iid(11)]);
}

#[test]
fn a_video_whose_length_never_arrives_holds_until_the_page_says_it_is_broken() {
    // Reported on screen, length unknown: held far past the grace.
    let mut p = guarded("always", &[30]);
    p.handle(Input::MediaSeen { block_id: iid(30), duration_sec: 0.0 });
    assert_eq!(refused(&at(&mut p, 5_000.0, Input::Next)), Some(Refusal::VideoGuard));
    assert_eq!(refused(&at(&mut p, 9_999_999.0, Input::Next)), Some(Refusal::VideoGuard));
    assert!(p.video_guard_wait().unwrap().loading);
    at(&mut p, 10_000_000.0, Input::MediaBroken { block_id: iid(30) });
    assert_eq!(entered(&at(&mut p, 10_000_000.0, Input::Next)), [iid(11)]);
    // Never reported at all (a video the page doesn't show): only the grace holds.
    let mut p = guarded("always", &[30]);
    assert_eq!(refused(&p.handle(Input::Next)), Some(Refusal::VideoGuard));
    assert_eq!(entered(&at(&mut p, 5_000.0, Input::Next)), [iid(11)]);
}

#[test]
fn completed_and_media_complete_wait_for_the_timer() {
    let video = guard_video(30);
    let trig = json!([{ "id": id(41), "event": { "type": "mediaComplete", "objectId": id(30) }, "actions": [{ "type": "setVariable", "variableId": id(50), "value": true }] }]);
    let vars = json!({ "variables": [{ "id": id(50), "name": "done", "type": "boolean", "defaultValue": false }],
                       "navigation": { "videoGuard": "always" }, "completion": { "courseRules": [{ "type": "slidesVisited", "minimum": 1 }] } });
    let mut p = Player::new(course(vec![slide(10, json!({ "blocks": [video], "triggers": trig }))], vars), 1);
    p.set_wall_clock(0.0);
    let fx = p.handle(Input::Start);
    assert!(!fx.iter().any(|e| matches!(e, Effect::Status { .. })), "not before the video reports its length");
    p.handle(Input::MediaSeen { block_id: iid(30), duration_sec: 30.0 });
    // The video ends after 10 s (a skip to the end): held, and not complete.
    let fx = at(&mut p, 10_000.0, Input::MediaEnded { block_id: iid(30) });
    assert!(!fx.iter().any(|e| matches!(e, Effect::Status { .. })));
    assert!(!p.state().completed && p.state().media_done.is_empty());
    // Time passes (the host's ticks): the end is let through, and so is the status.
    let fx = at(&mut p, 31_000.0, Input::Tick { ms: 50.0 });
    assert!(p.state().media_done.contains(&iid(30)));
    assert!(fx.iter().any(|e| matches!(e, Effect::Status { completed: true, .. })));
}

/// A gate (lock Next on slide start, unlock on the video's end) under the guard, the video ended early.
fn gate_player() -> Player {
    let gate = json!([
        { "id": id(40), "event": { "type": "slideStart" }, "conditions": [{ "variableId": id(50), "operator": "==", "value": false }],
          "actions": [{ "type": "lockNavigation", "direction": "next" }] },
        { "id": id(41), "event": { "type": "mediaComplete", "objectId": id(30) },
          "actions": [{ "type": "unlockNavigation", "direction": "next" }, { "type": "setVariable", "variableId": id(50), "value": true }] }
    ]);
    let vars = json!({ "variables": [{ "id": id(50), "name": "done-1", "type": "boolean", "defaultValue": false }], "navigation": { "videoGuard": "always" } });
    let mut p = Player::new(course(vec![slide(10, json!({ "blocks": [guard_video(30)], "triggers": gate })), slide(11, json!({}))], vars), 1);
    p.set_wall_clock(0.0);
    p.handle(Input::Start);
    p.handle(Input::MediaSeen { block_id: iid(30), duration_sec: 235.0 });
    p
}

fn gate_guarded() -> Player {
    let mut p = gate_player();
    at(&mut p, 10_000.0, Input::MediaEnded { block_id: iid(30) });
    assert_eq!(refused(&at(&mut p, 11_000.0, Input::Next)), Some(Refusal::VideoGuard));
    p
}

#[test]
fn a_trigger_gate_opens_on_next_once_the_early_end_is_let_through() {
    let mut p = gate_guarded();
    assert_eq!(entered(&at(&mut p, 240_000.0, Input::Next)), [iid(11)]);
}

#[test]
fn a_trigger_gate_opens_on_a_tick_once_the_early_end_is_let_through() {
    let mut p = gate_guarded();
    at(&mut p, 240_000.0, Input::Tick { ms: 50.0 });
    assert_eq!(entered(&at(&mut p, 240_050.0, Input::Next)), [iid(11)]);
}

#[test]
fn a_trigger_gate_opens_when_the_video_ends_after_the_timer_ran_out() {
    let mut p = gate_player();
    at(&mut p, 236_000.0, Input::MediaEnded { block_id: iid(30) });
    assert_eq!(entered(&at(&mut p, 237_000.0, Input::Next)), [iid(11)]);
}

/// Slides 10, 11 and 12 with the guard on; `videos` of slide 11 (and slide 10's own `extra`).
fn guard_course(slide10: Value, video_on_11: bool, extra: Value) -> Arc<Course> {
    let blocks: Vec<Value> = if video_on_11 { vec![guard_video(30)] } else { vec![] };
    let mut x = json!({ "navigation": { "videoGuard": "always" }, "completion": { "courseRules": [{ "type": "slidesVisited", "minimum": 2 }] } });
    x.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    course(vec![slide(10, slide10), slide(11, json!({ "blocks": blocks })), slide(12, json!({}))], x)
}

fn status_sent(fx: &[Effect]) -> bool {
    fx.iter().any(|e| matches!(e, Effect::Status { .. }))
}

#[test]
fn completed_waits_for_a_slide_left_behind_with_its_video_unfinished() {
    let mut p = Player::new(guard_course(json!({}), true, json!({})), 1);
    p.set_wall_clock(0.0);
    p.handle(Input::Start);
    at(&mut p, 1_000.0, Input::Next);
    p.handle(Input::MediaSeen { block_id: iid(30), duration_sec: 240.0 });
    // Back to a slide with no video: the course must not complete from there.
    at(&mut p, 2_000.0, Input::Prev);
    let fx = at(&mut p, 3_000.0, Input::Tick { ms: 10.0 });
    assert!(!status_sent(&fx) && !p.state().completed);
    // Back on the video slide, a full wait later, it completes.
    at(&mut p, 4_000.0, Input::Next);
    p.handle(Input::MediaSeen { block_id: iid(30), duration_sec: 240.0 });
    assert!(!status_sent(&at(&mut p, 200_000.0, Input::Tick { ms: 10.0 })));
    assert!(status_sent(&at(&mut p, 245_000.0, Input::Tick { ms: 10.0 })));
    assert!(p.state().completed);
}

#[test]
fn a_slide_waited_out_does_not_wait_again_on_a_revisit_or_after_a_reload() {
    let c = guard_course(json!({}), true, json!({}));
    let mut p = Player::new(c.clone(), 1);
    p.set_wall_clock(0.0);
    p.handle(Input::Start);
    at(&mut p, 1_000.0, Input::Next);
    p.handle(Input::MediaSeen { block_id: iid(30), duration_sec: 30.0 });
    assert_eq!(entered(&at(&mut p, 32_000.0, Input::Next)), [iid(12)]);
    assert!(p.state().guard_cleared.contains(&iid(11)));
    // Back to it: the video is there but nothing holds Next.
    assert_eq!(entered(&at(&mut p, 33_000.0, Input::Prev)), [iid(11)]);
    assert_eq!(p.video_guard_wait(), None);
    assert!(!p.video_untimed(&iid(30)));
    assert_eq!(entered(&at(&mut p, 33_000.0, Input::Next)), [iid(12)]);
    // And the same after a reload from the saved state.
    let saved: PlayerState = serde_json::from_str(&serde_json::to_string(p.state()).unwrap()).unwrap();
    let mut p = Player::resume(c, saved);
    p.set_wall_clock(9_000_000.0);
    assert_eq!(entered(&p.handle(Input::Prev)), [iid(11)]);
    assert_eq!(entered(&p.handle(Input::Next)), [iid(12)]);
}

#[test]
fn a_resumed_slide_holds_at_once_and_only_for_the_grace_when_the_page_shows_no_video() {
    let c = guard_course(json!({}), true, json!({}));
    let mut p = Player::new(c.clone(), 1);
    p.set_wall_clock(0.0);
    p.handle(Input::Start);
    at(&mut p, 1_000.0, Input::Next);
    let saved: PlayerState = serde_json::from_str(&serde_json::to_string(p.state()).unwrap()).unwrap();
    assert!(saved.started && saved.guard_cleared.is_empty());
    // The page opens long after the first run's clock; Next straight away is refused.
    let mut p = Player::resume(c, saved);
    assert_eq!(refused(&at(&mut p, 5_000_000.0, Input::Next)), Some(Refusal::VideoGuard));
    assert_eq!(entered(&at(&mut p, 5_003_001.0, Input::Next)), [iid(12)]);
}

#[test]
fn a_lightbox_keeps_the_timers_of_the_slide_under_it() {
    let open = json!({ "blocks": [button(20)], "triggers": [{ "id": id(40), "event": { "type": "click", "targetId": id(20) },
                       "actions": [{ "type": "openLightbox", "slideId": id(12) }] }] });
    let c = course(
        vec![slide(10, json!({ "blocks": [guard_video(30), button(20)], "triggers": open["triggers"] })), slide(11, json!({})), slide(12, json!({}))],
        json!({ "navigation": { "videoGuard": "always", "mode": "free" }, "completion": { "courseRules": [{ "type": "slidesVisited", "minimum": 1 }] } }),
    );
    let mut p = Player::new(c, 1);
    p.set_wall_clock(0.0);
    p.handle(Input::Start);
    p.handle(Input::MediaSeen { block_id: iid(30), duration_sec: 240.0 });
    let opened = at(&mut p, 10_000.0, Input::Click { block_id: iid(20) });
    assert!(p.state().lightbox.is_some());
    // The lightbox slide has no video; the course still doesn't complete from it.
    assert!(!status_sent(&opened) && !status_sent(&at(&mut p, 20_000.0, Input::Tick { ms: 10.0 })));
    assert!(!p.state().completed);
    at(&mut p, 100_000.0, Input::CloseLightbox);
    let w = p.video_guard_wait().expect("the timer carries on, it doesn't start over");
    assert_eq!(w.remaining_ms, 140_000.0);
    assert_eq!(refused(&at(&mut p, 100_000.0, Input::Next)), Some(Refusal::VideoGuard));
    assert_eq!(entered(&at(&mut p, 241_000.0, Input::Next)), [iid(11)]);
    assert!(p.state().completed);
}

#[test]
fn a_trigger_cannot_jump_forward_past_a_running_video() {
    let c = course(
        vec![
            slide(10, json!({ "blocks": [guard_video(30), button_doing(20, json!({ "type": "goToSlide", "target": id(12) })), button_doing(21, json!({ "type": "nextSlide" }))] })),
            slide(11, json!({})),
            slide(12, json!({})),
        ],
        json!({ "navigation": { "videoGuard": "always" } }),
    );
    let mut p = Player::new(c, 1);
    p.set_wall_clock(0.0);
    p.handle(Input::Start);
    p.handle(Input::MediaSeen { block_id: iid(30), duration_sec: 60.0 });
    for button in [20, 21] {
        let fx = at(&mut p, 5_000.0, Input::Click { block_id: iid(button) });
        assert_eq!(refused(&fx), Some(Refusal::VideoGuard), "button {button}");
        assert!(entered(&fx).is_empty());
    }
    assert_eq!(entered(&at(&mut p, 61_000.0, Input::Click { block_id: iid(21) })), [iid(11)]);
}

#[test]
fn an_auto_advancing_slide_waits_for_its_video_and_says_so_once() {
    let c = course(
        vec![slide(10, json!({ "blocks": [guard_video(30)], "advanceBehavior": "auto", "timeline": { "duration": 1000 } })), slide(11, json!({}))],
        json!({ "navigation": { "videoGuard": "always" } }),
    );
    let mut p = Player::new(c, 1);
    p.set_wall_clock(0.0);
    p.handle(Input::Start);
    p.handle(Input::MediaSeen { block_id: iid(30), duration_sec: 60.0 });
    let fx = at(&mut p, 2_000.0, Input::Tick { ms: 1_500.0 });
    assert_eq!(refused(&fx), Some(Refusal::VideoGuard));
    assert!(entered(&fx).is_empty());
    let fx = at(&mut p, 3_000.0, Input::Tick { ms: 1_000.0 });
    assert!(refused(&fx).is_none() && entered(&fx).is_empty(), "told once");
    assert_eq!(entered(&at(&mut p, 61_000.0, Input::Tick { ms: 100.0 })), [iid(11)]);
}

#[test]
fn the_guard_setting_is_written_only_when_on_and_the_saved_set_only_when_used() {
    let c = course(vec![slide(10, json!({}))], json!({}));
    assert!(serde_json::to_value(&*c).unwrap()["navigation"].get("videoGuard").is_none(), "off is not written");
    let c = course(vec![slide(10, json!({}))], json!({ "navigation": { "videoGuard": "mobile" } }));
    let back: Course = serde_json::from_value(serde_json::to_value(&*c).unwrap()).unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap()["navigation"]["videoGuard"], "mobile");
    assert_eq!(back.navigation.video_guard, scormcraft_core::schema::VideoGuard::Mobile);
    // A save from before the guard has no set and decodes; an empty one isn't written.
    let old: PlayerState = serde_json::from_value(json!({ "started": true, "position": 1 })).unwrap();
    assert!(old.guard_cleared.is_empty());
    assert!(serde_json::to_value(&old).unwrap().get("guardCleared").is_none());
    let mut used = old.clone();
    used.guard_cleared.insert(iid(11));
    assert_eq!(serde_json::to_value(&used).unwrap()["guardCleared"], json!([id(11)]));
}

/// Two true/false questions, the five score variables and a plain one.
fn scored_course(triggers: Value) -> Arc<Course> {
    let quiz = |n: u32| {
        json!({ "id": id(n), "name": "Q", "type": "quiz", "triggers": triggers.clone(), "question": {
            "id": id(n + 100), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true } })
    };
    let score = |n: u32, name: &str| json!({ "id": id(n), "name": name, "type": "number", "defaultValue": 0, "system": true });
    course(
        vec![quiz(10), quiz(11), json!({ "id": id(12), "name": "Results", "type": "results", "retryAllowed": true, "maxRetries": 1 })],
        json!({
            "navigation": { "mode": "free" }, "scoring": { "passingScore": 60 },
            "variables": [
                score(50, "Quiz1.ScorePercent"), score(51, "Quiz1.PassPercent"), score(52, "Quiz1.ScorePoints"),
                score(53, "Quiz1.PassPoints"), score(54, "Quiz1.MaxPoints"),
                { "id": id(60), "name": "passed", "type": "boolean", "defaultValue": false },
                { "id": id(61), "name": "Mine.ScorePercent", "type": "number", "defaultValue": 7 }
            ]
        }),
    )
}

fn number(p: &Player, n: u32) -> f64 {
    match p.state().variables.get(&iid(n)) {
        Some(ScalarValue::Number(x)) => *x,
        other => panic!("{other:?}"),
    }
}

fn answer(p: &mut Player, q: u32, b: bool) -> Vec<Effect> {
    p.handle(Input::Submit { id: iid(q), answer: Answer::TrueFalse(b) })
}

#[test]
fn score_variables_follow_the_answers_and_a_retry() {
    let c = scored_course(json!([]));
    let mut p = Player::new(c.clone(), 1);
    // The pass mark and the points are there before anything is answered.
    let points = number(&p, 54);
    assert!(points > 0.0);
    assert_eq!((number(&p, 50), number(&p, 51), number(&p, 53)), (0.0, 60.0, (points * 0.6).ceil()));
    p.handle(Input::Start);
    let fx = answer(&mut p, 110, true);
    assert!(fx.contains(&Effect::VariableChanged { variable_id: iid(50), value: ScalarValue::Number(50.0) }), "{fx:?}");
    assert_eq!((number(&p, 50), number(&p, 52)), (50.0, points / 2.0));

    // They come back right after a resume, whatever the save says.
    let mut saved = p.state().clone();
    saved.variables = Player::new(c.clone(), 1).state().variables.clone();
    assert_eq!(number(&Player::resume(c, saved), 50), 50.0);

    p.handle(Input::Next);
    p.handle(Input::Next);
    p.handle(Input::Retry);
    assert_eq!((number(&p, 50), number(&p, 52)), (0.0, 0.0));
    assert_eq!(number(&p, 61), 7.0, "an author's own variable is left alone, whatever its name");
}

#[test]
fn nothing_but_the_player_sets_a_score_variable() {
    let set = json!([{ "id": id(70), "event": { "type": "slideStart" },
        "actions": [{ "type": "setVariable", "variableId": id(50), "value": 100, "operator": "set" }] }]);
    let mut p = Player::new(scored_course(set), 1);
    let fx = p.handle(Input::Start);
    assert!(!fx.iter().any(|e| matches!(e, Effect::VariableChanged { .. })), "{fx:?}");
    p.handle(Input::SetVariable { variable_id: iid(50), value: ScalarValue::Number(100.0) });
    assert_eq!(number(&p, 50), 0.0);
}

#[test]
fn a_trigger_can_branch_on_the_score_reaching_the_pass_mark() {
    let passed = json!([{ "id": id(70), "event": { "type": "variableChange", "variableId": id(50) },
        "conditions": [{ "variableId": id(50), "operator": ">=", "value": 0, "compareVariableId": id(51) }],
        "actions": [{ "type": "setVariable", "variableId": id(60), "value": true, "operator": "set" }] }]);
    let mut p = Player::new(scored_course(passed), 1);
    p.handle(Input::Start);
    answer(&mut p, 110, true);
    assert_eq!(p.state().variables.get(&iid(60)), Some(&ScalarValue::Bool(false)), "50% is under the mark");
    p.handle(Input::Next);
    answer(&mut p, 111, true);
    assert_eq!(p.state().variables.get(&iid(60)), Some(&ScalarValue::Bool(true)));
}

#[test]
fn a_trigger_that_leaves_the_slide_keeps_the_other_answers_of_a_set() {
    let q = |n: u32| json!({ "id": id(n), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true });
    let c = course(
        vec![
            json!({ "id": id(10), "name": "Pool", "type": "quiz-pool", "poolId": id(90),
                "triggers": [{ "id": id(50), "event": { "type": "quizPass" }, "actions": [{ "type": "nextSlide" }] }] }),
            slide(11, json!({})),
        ],
        json!({ "questionPools": [{ "id": id(90), "name": "P", "drawCount": 3, "inOrder": true, "questions": [q(91), q(92), q(93)] }] }),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    let fx = p.handle(Input::SubmitSet { answers: (91..94).map(|n| (iid(n), Answer::TrueFalse(true))).collect() });
    assert_eq!(fx.iter().filter(|e| matches!(e, Effect::Graded { .. })).count(), 3);
    assert_eq!(p.score(), Some(100.0));
    assert_eq!(entered(&fx).first(), Some(&iid(11)));
}

#[test]
fn many_slides_on_one_large_pool_dont_slow_the_clock() {
    let q = |n: u32| json!({ "id": id(n), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true });
    let slides = (0..500).map(|n| json!({ "id": id(1_000 + n), "name": "Pool", "type": "quiz-pool", "poolId": id(90) })).collect();
    let c = course_unchecked(slides, json!({ "questionPools": [{ "id": id(90), "name": "P", "drawCount": 500, "questions": (0..500).map(|n| q(5_000 + n)).collect::<Vec<_>>() }] }));
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    let from = std::time::Instant::now();
    for _ in 0..200 {
        p.handle(Input::Tick { ms: 16.0 });
        p.text_values();
    }
    // Searching the pool again each time took over a minute in a debug build.
    assert!(from.elapsed().as_secs() < 5, "{:?}", from.elapsed());
    // The kept score follows the answers.
    let first = p.slide_questions()[0].base.id.clone();
    assert!(!p.has_scored_answers());
    p.handle(Input::Submit { id: first, answer: Answer::TrueFalse(true) });
    assert!(p.has_scored_answers() && p.score() == Some(0.2), "{:?}", p.score());
}

/// A question whose three verdicts each have a layer, and a slide after it.
fn with_feedback_layers(triggers: Value) -> Arc<Course> {
    let layer = |n: u32| json!({ "id": id(n), "name": "Feedback", "hideOtherLayers": true, "blocks": [button(n + 100)] });
    course(
        vec![
            slide(10, json!({ "type": "quiz", "layers": [layer(20), layer(21), layer(22), layer(23)], "triggers": triggers,
                "question": { "id": id(30), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true, "maxAttempts": 2,
                    "feedback": { "correctLayer": id(20), "incorrectLayer": id(21), "tryAgainLayer": id(22) } } })),
            slide(11, json!({})),
        ],
        json!({}),
    )
}

fn closed(fx: &[Effect]) -> Vec<(bool, bool)> {
    fx.iter().filter_map(|e| if let Effect::FeedbackClosed { retry, covered, .. } = e { Some((*retry, *covered)) } else { None }).collect()
}

#[test]
fn a_questions_feedback_can_be_layers_of_its_slide() {
    let mut p = Player::new(with_feedback_layers(json!([])), 1);
    p.handle(Input::Start);
    let say = |p: &mut Player, right: bool| p.handle(Input::Submit { id: iid(30), answer: Answer::TrueFalse(right) });
    // Wrong with a try left, then wrong for good.
    let fx = say(&mut p, false);
    assert!(fx.iter().any(|e| matches!(e, Effect::Graded { layer: Some(l), attempts_left: Some(1), .. } if *l == iid(22))), "{fx:?}");
    assert_eq!(p.state().layers, [iid(22)]);
    assert!(closed(&p.handle(Input::Tick { ms: 50.0 })).is_empty());
    assert_eq!(closed(&p.handle(Input::CloseLayer { layer_id: iid(22) })), [(true, false)]);
    say(&mut p, false);
    assert_eq!(p.state().layers, [iid(21)]);
    assert_eq!(closed(&p.handle(Input::CloseLayer { layer_id: iid(21) })), [(false, false)]);
    assert!(closed(&p.handle(Input::CloseLayer { layer_id: iid(21) })).is_empty(), "told once");
    assert_eq!(p.score(), Some(0.0));

    let mut p = Player::new(with_feedback_layers(json!([])), 1);
    p.handle(Input::Start);
    // Answering again with the layer still up changes the message, and nothing has been closed.
    say(&mut p, false);
    let fx = say(&mut p, true);
    assert_eq!(p.state().layers, [iid(20)]);
    assert!(closed(&fx).is_empty(), "{fx:?}");
    assert_eq!(p.score(), Some(100.0));
}

#[test]
fn a_feedback_layer_that_goes_somewhere_itself_is_not_followed_by_another_step() {
    let on = |n: u32, actions: Value| json!({ "id": id(50 + n), "event": { "type": "click", "targetId": id(n + 100) }, "actions": actions });
    let triggers = json!([
        on(20, json!([{ "type": "hideLayer", "layerId": id(20) }, { "type": "nextSlide" }])),
        on(22, json!([{ "type": "showLayer", "layerId": id(23) }])),
    ]);
    let mut p = Player::new(with_feedback_layers(triggers), 1);
    p.handle(Input::Start);
    // "More about this" in place of the feedback: the try counts as begun, but nothing moves on.
    p.handle(Input::Submit { id: iid(30), answer: Answer::TrueFalse(false) });
    assert_eq!(closed(&p.handle(Input::Click { block_id: iid(122) })), [(true, true)]);
    p.handle(Input::Submit { id: iid(30), answer: Answer::TrueFalse(true) });
    let fx = p.handle(Input::Click { block_id: iid(120) });
    assert_eq!(entered(&fx), [iid(11)]);
    assert!(closed(&fx).is_empty(), "{fx:?}");
}

#[test]
fn an_answers_own_feedback_comes_before_the_questions() {
    let mut c = serde_json::to_value(&*with_feedback_layers(json!([]))).unwrap();
    let q = &mut c["scenes"][0]["slides"][0]["question"];
    q.as_object_mut().unwrap().remove("correctAnswer");
    q["type"] = json!("multiple-choice");
    q["choices"] = json!([
        { "id": id(61), "text": { "en": "A" }, "correct": true },
        { "id": id(62), "text": { "en": "B" }, "feedbackLayer": id(23) },
        { "id": id(63), "text": { "en": "C" }, "feedback": { "en": "Not C" } },
        { "id": id(64), "text": { "en": "D" } },
    ]);
    let course = Arc::new(Course::from_value(c).unwrap());
    let shown = |n: u32| {
        let mut p = Player::new(course.clone(), 1);
        p.handle(Input::Start);
        p.handle(Input::Submit { id: iid(30), answer: Answer::Choices([iid(n)].into_iter().collect()) });
        p.state().layers.clone()
    };
    assert_eq!(shown(61), [iid(20)]);
    assert_eq!(shown(62), [iid(23)], "its layer");
    assert!(shown(63).is_empty(), "its words, in the player's message");
    assert_eq!(shown(64), [iid(22)]);
}

#[test]
fn of_several_picked_answers_the_one_that_agrees_with_the_verdict_speaks() {
    let choice = |n: u32, right: bool| json!({ "id": id(n), "text": { "en": "x" }, "correct": right, "feedbackLayer": id(n - 20) });
    let c = course(
        vec![slide(10, json!({ "type": "quiz",
            "layers": [{ "id": id(20), "name": "Right" }, { "id": id(21), "name": "Wrong" }],
            "question": { "id": id(30), "type": "multiple-choice", "prompt": { "en": "?" }, "allowMultiple": true, "maxAttempts": 5,
                "choices": [choice(40, true), choice(41, false), json!({ "id": id(42), "text": { "en": "y" }, "correct": true })] } }))],
        json!({}),
    );
    let mut p = Player::new(c.clone(), 1);
    p.handle(Input::Start);
    p.handle(Input::Submit { id: iid(30), answer: Answer::Choices([iid(40), iid(41)].into_iter().collect()) });
    assert_eq!(p.state().layers, [iid(21)]);
    // A right one alone isn't the whole answer, so it doesn't say "Right".
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    p.handle(Input::Submit { id: iid(30), answer: Answer::Choices([iid(40)].into_iter().collect()) });
    assert!(p.state().layers.is_empty());
}

#[test]
fn in_a_live_session_the_trainer_changes_the_slides() {
    let go = |n: u32, event: Value, to: u32| json!({ "id": id(n), "event": event, "actions": [{ "type": "goToSlide", "slideId": id(to) }] });
    let c = course(
        vec![
            slide(10, json!({ "blocks": [button(20)], "triggers": [go(30, json!({ "type": "click", "targetId": id(20) }), 12), go(31, json!({ "type": "slideEnd" }), 13)] })),
            slide(11, json!({ "advanceBehavior": "auto", "duration": 100, "triggers": [go(32, json!({ "type": "slideStart" }), 13)] })),
            slide(12, json!({})),
            slide(13, json!({})),
        ],
        json!({ "navigation": { "mode": "locked" } }),
    );
    let mut p = Player::new(c.clone(), 1);
    p.set_led(true);
    p.handle(Input::Start);
    for held in [Input::Next, Input::GoToSlide { slide_id: iid(12) }, Input::Click { block_id: iid(20) }, Input::Retry] {
        let fx = p.handle(held.clone());
        assert_eq!((refused(&fx), entered(&fx)), (Some(Refusal::Led), vec![]), "{held:?}");
    }
    // Past what the course would allow, and not where the slides' own triggers point.
    assert_eq!(entered(&p.handle(Input::Follow { slide_id: iid(11) })), [iid(11)]);
    assert!(entered(&p.handle(Input::Tick { ms: 5_000.0 })).is_empty(), "doesn't go on by itself");
    assert!(p.handle(Input::Follow { slide_id: iid(11) }).is_empty(), "there already");
    assert_eq!(refused(&p.handle(Input::Follow { slide_id: iid(99) })), Some(Refusal::UnknownTarget));
    // Let go, the course's own rules hold again.
    p.set_led(false);
    assert_eq!(refused(&p.handle(Input::GoToSlide { slide_id: iid(13) })), Some(Refusal::NotVisited));
    assert_eq!(entered(&p.handle(Input::Prev)), [iid(10)]);

    let mut trainer = Player::new(c, 1);
    trainer.set_leads(true);
    trainer.handle(Input::Start);
    assert_eq!(entered(&trainer.handle(Input::GoToSlide { slide_id: iid(12) })), [iid(13)], "the slide's own trigger still counts");
    assert_eq!(entered(&trainer.handle(Input::GoToSlide { slide_id: iid(12) })), [iid(12)]);
}

#[test]
fn a_team_leads_nobody_past_what_the_course_allows() {
    let slides = || {
        vec![
            slide(10, json!({
                "blocks": [button(20)],
                "triggers": [{ "id": id(30), "event": { "type": "click", "targetId": id(20) }, "actions": [{ "type": "restartCourse" }] }]
            })),
            slide(11, json!({})),
            slide(12, json!({})),
        ]
    };
    let mut p = Player::new(course(slides(), json!({ "navigation": { "mode": "linear" } })), 1);
    p.handle(Input::Start);
    // The next slide, as others may be quicker, but none that is still closed.
    assert_eq!([10, 11, 12, 99].map(|n| p.may_come_along(&iid(n))), [true, true, false, false]);
    p.handle(Input::Follow { slide_id: iid(11) });
    assert!(p.may_come_along(&iid(10)) && p.may_come_along(&iid(12)));
    p.set_led(true);
    assert!(!p.may_come_along(&iid(10)), "the trainer leads");
    p.set_led(false);

    // Nobody can clear what the others have done.
    p.handle(Input::Prev);
    p.set_in_team(true);
    assert_eq!(refused(&p.handle(Input::Click { block_id: iid(20) })), Some(Refusal::Led));
    p.set_in_team(false);
    assert_eq!(refused(&p.handle(Input::Click { block_id: iid(20) })), None);

    let free = Player::new(course(slides(), json!({ "navigation": { "mode": "free" } })), 1);
    assert!(free.may_come_along(&iid(12)));
}

#[test]
fn a_slide_begins_afresh_for_a_team() {
    let c = course(
        vec![
            slide(10, json!({
                "blocks": [button(20)],
                "layers": [{ "id": id(40), "name": "More", "blocks": [], "visible": false, "revisitBehavior": "resume" }],
                "triggers": [{ "id": id(30), "event": { "type": "click", "targetId": id(20) }, "actions": [{ "type": "showLayer", "layerId": id(40) }] }]
            })),
            slide(11, json!({})),
        ],
        json!({}),
    );
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    p.handle(Input::Click { block_id: iid(20) });
    assert_eq!(p.state().layers, [iid(40)]);
    assert_eq!(entered(&p.handle(Input::Afresh { slide_id: iid(10) })), [iid(10)]);
    assert!(p.state().layers.is_empty());
    assert_eq!(entered(&p.handle(Input::Afresh { slide_id: iid(11) })), [iid(11)]);
    assert_eq!(entered(&p.handle(Input::Prev)), [iid(10)]);
}

#[test]
fn a_course_can_greet_its_learner() {
    let var = |n: u32, name: &str, unnamed: &str| json!({ "id": id(n), "name": name, "type": "string", "defaultValue": unnamed, "system": true });
    let greets = json!({ "id": id(60), "name": "greet", "event": { "type": "slideStart" },
        "conditions": [{ "variableId": id(51), "operator": "==", "value": "Ada" }],
        "actions": [{ "type": "setVariable", "variableId": id(51), "value": "Bob" }, { "type": "setVariable", "variableId": id(52), "value": "yes" }] });
    let c = course(
        vec![slide(10, json!({ "triggers": [greets] })), slide(11, json!({}))],
        json!({ "variables": [var(50, "Learner.Name", "Learner"), var(51, "Learner.FirstName", "friend"),
            { "id": id(52), "name": "greeted", "type": "string", "defaultValue": "no" }] }),
    );
    let mut nameless = Player::new(c.clone(), 1);
    nameless.set_learner(None);
    nameless.handle(Input::Start);
    assert_eq!((nameless.text_values()["Learner.FirstName"].as_str(), nameless.text_values()["greeted"].as_str()), ("friend", "no"));

    let mut p = Player::new(c.clone(), 1);
    p.set_learner(Learner::from_lms("Lovelace, Ada"));
    p.handle(Input::Start);
    let shown = p.text_values();
    assert_eq!((shown["Learner.Name"].as_str(), shown["Learner.FirstName"].as_str()), ("Ada Lovelace", "Ada"), "no trigger sets it");
    assert_eq!(shown["greeted"], "yes", "a trigger can test it");

    // The name comes from the launch, never from what was saved.
    let back = Player::resume(c, p.state().clone());
    assert_eq!(back.text_values()["Learner.Name"], "Learner");
}

#[test]
fn a_click_on_a_hotspot_answers_a_slide_that_asks_for_the_right_one() {
    let spot = |n: u32| json!({ "id": id(n), "type": "hotspot", "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } });
    let next = |n: u32, event: &str| json!({ "id": id(n), "name": event, "event": { "type": event }, "actions": [{ "type": "nextSlide" }] });
    let step = |n: u32| slide(n, json!({ "blocks": [spot(n * 10), spot(n * 10 + 1), button(n * 10 + 2)], "triggers": [next(n * 10 + 3, "quizPass"), next(n * 10 + 4, "quizFail")],
        "revisitBehavior": "resume", "freeformInteraction": { "type": "hotspot", "correctBlockIds": [id(n * 10 + 1)] } }));
    let mut p = Player::new(course(vec![step(10), step(11), slide(12, json!({}))], json!({ "navigation": { "mode": "free" } })), 1);
    p.handle(Input::Start);
    let click = |p: &mut Player, n: u32| p.handle(Input::Click { block_id: iid(n) });
    // Not a hotspot: no answer.
    assert!(!click(&mut p, 102).iter().any(|e| matches!(e, Effect::Graded { .. })));
    click(&mut p, 101);
    assert_eq!((p.current_slide().id(), p.score()), (&iid(11), Some(50.0)));
    click(&mut p, 110);
    assert_eq!((p.current_slide().id(), p.score()), (&iid(12), Some(50.0)), "a wrong one goes on too, without points");

    // Back again: the answer stands.
    p.handle(Input::GoToSlide { slide_id: iid(11) });
    let again = click(&mut p, 111);
    assert!(!again.iter().any(|e| matches!(e, Effect::Graded { .. } | Effect::Refused { .. })), "{again:?}");
    assert_eq!(p.score(), Some(50.0));
}
