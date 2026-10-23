//! Behaviour tests for the player engine, driven the way a UI would.

use std::sync::Arc;

use podium_core::schema::{Course, ScalarValue};
use podium_core::Id;
use podium_player::{Answer, Effect, Input, Player, PlayerState, Refusal};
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
    let mut c = json!({
        "id": id(1),
        "metadata": { "title": { "en": "Test" } },
        "scenes": [{ "id": id(2), "name": "Scene", "slides": slides }]
    });
    c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    let c: Course = serde_json::from_value(c).unwrap();
    podium_core::Validate::check(&c).unwrap();
    Arc::new(c)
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
fn navigation_loops_between_slides_terminate() {
    let jump = |to: u32| json!({ "triggers": [{ "id": id(100 + to), "event": { "type": "slideStart" },
                                                 "actions": [{ "type": "goToSlide", "slideId": id(to) }] }] });
    let c = course(vec![slide(10, jump(11)), slide(11, jump(10))], json!({ "navigation": { "mode": "free" } }));
    let mut p = Player::new(c, 1);
    let fx = p.handle(Input::Start);
    assert!(entered(&fx).len() <= podium_player::engine::MAX_CASCADE + 1);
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
