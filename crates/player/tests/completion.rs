//! Rules a learner can't meet are told apart from those they can.

use std::sync::Arc;

use scormcraft_core::schema::Course;
use scormcraft_core::Id;
use scormcraft_player::completion::{blocker, outlook, Blocker, Outlook};
use serde_json::{json, Value};

fn id(n: u32) -> String {
    format!("{n:08x}-0000-4000-8000-000000000000")
}

fn iid(n: u32) -> Id {
    Id::try_from(id(n)).unwrap()
}

fn slide(n: u32, extra: Value) -> Value {
    let mut s = json!({ "id": id(n), "name": format!("slide {n}"), "type": "content" });
    s.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    s
}

fn course(slides: Vec<Value>, rules: Value, extra: Value) -> Course {
    let mut c = json!({
        "id": id(1),
        "metadata": { "title": { "en": "Test" } },
        "scenes": [{ "id": id(2), "name": "Scene", "slides": slides }],
        "variables": [{ "id": id(50), "name": "done", "type": "boolean", "defaultValue": false }],
        "completion": { "courseRules": rules }
    });
    c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    serde_json::from_value(c).unwrap()
}

/// What blocks the first rule, and what the rules come to.
fn check(c: &Course) -> (Option<Blocker>, Outlook) {
    (c.completion.as_ref().unwrap().course_rules.first().and_then(|r| blocker(c, r)), outlook(c))
}

fn quiz(n: u32) -> Value {
    json!({ "id": id(n), "name": "quiz", "type": "quiz", "question": {
        "id": id(n + 100), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true, "points": 10 } })
}

fn two() -> Vec<Value> {
    vec![slide(10, json!({})), slide(11, json!({}))]
}

fn done_is_true() -> Value {
    json!([{ "type": "custom", "variableId": id(50), "operator": "==", "value": true }])
}

#[test]
fn the_default_is_fine_and_no_rules_never_complete() {
    let mut c = course(two(), json!([]), json!({}));
    assert_eq!(outlook(&c), Outlook::Never);
    c.completion = None;
    assert_eq!(outlook(&c), Outlook::Fine);
    // A course of one slide is complete on opening: nothing to warn about.
    assert_eq!(outlook(&course(vec![slide(10, json!({}))], json!([{ "type": "allSlides" }]), json!({}))), Outlook::Fine);
}

#[test]
fn a_score_needs_questions() {
    let rule = json!([{ "type": "scoreAtLeast", "minimum": 80 }]);
    assert_eq!(check(&course(two(), rule.clone(), json!({}))), (Some(Blocker::NoQuestions), Outlook::Never));
    let mut slides = two();
    slides.push(quiz(12));
    assert_eq!(check(&course(slides.clone(), rule, json!({}))), (None, Outlook::Fine));
    assert_eq!(check(&course(slides, json!([{ "type": "scoreAtLeast", "minimum": 0 }]), json!({}))), (None, Outlook::AtOnce));
}

#[test]
fn slides_visited_cannot_pass_what_a_path_holds() {
    let rule = |n: u32| json!([{ "type": "slidesVisited", "minimum": n }]);
    assert_eq!(check(&course(two(), rule(2), json!({}))), (None, Outlook::Fine));
    assert_eq!(check(&course(two(), rule(3), json!({}))), (Some(Blocker::TooFewSlides { slides: 2 }), Outlook::Never));
    let path = json!({ "branchingPaths": [{ "id": id(70), "name": "short", "isDefault": true, "steps": [{ "sceneId": id(2), "slideId": id(10) }] }] });
    assert_eq!(check(&course(two(), rule(2), path)).0, Some(Blocker::TooFewSlides { slides: 1 }));
}

#[test]
fn a_variable_must_exist_and_be_changed_by_something() {
    assert_eq!(check(&course(two(), done_is_true(), json!({}))), (Some(Blocker::NeverSet), Outlook::Never));
    assert_eq!(check(&course(two(), done_is_true(), json!({ "variables": [] }))), (Some(Blocker::NoVariable), Outlook::Never));
    let set = |enabled: bool| {
        json!({ "triggers": [{ "id": id(60), "enabled": enabled, "event": { "type": "slideStart" },
            "actions": [{ "type": "setVariable", "variableId": id(50), "value": true, "operator": "set" }] }] })
    };
    assert_eq!(check(&course(vec![slide(10, json!({})), slide(11, set(true))], done_is_true(), json!({}))), (None, Outlook::Fine));
    // A switched-off trigger changes nothing.
    assert_eq!(check(&course(vec![slide(10, json!({})), slide(11, set(false))], done_is_true(), json!({}))).0, Some(Blocker::NeverSet));
    // Set on the first slide: complete before the learner has done a thing.
    assert_eq!(check(&course(vec![slide(10, set(true)), slide(11, json!({}))], done_is_true(), json!({}))), (None, Outlook::AtOnce));
}

#[test]
fn a_slide_that_cannot_finish_blocks_every_slide() {
    let stuck = slide(11, json!({ "completionRule": { "type": "interactionAttempted" } }));
    let c = course(vec![slide(10, json!({})), stuck.clone()], json!([{ "type": "allSlides" }]), json!({}));
    assert_eq!(check(&c), (Some(Blocker::Stuck(vec![iid(11)])), Outlook::Never));
    // Any of two, one of them possible.
    let mut c = course(vec![slide(10, json!({})), stuck], json!([{ "type": "allSlides" }, { "type": "percentViewed", "minimum": 100 }]), json!({}));
    assert_eq!(outlook(&c), Outlook::Never);
    c.completion.as_mut().unwrap().logic_operator = scormcraft_core::schema::RuleCombinator::Any;
    assert_eq!(outlook(&c), Outlook::Fine);
}

#[test]
fn the_player_agrees_that_a_fine_course_completes() {
    use scormcraft_player::{Input, Player};
    let c = course(two(), json!([{ "type": "percentViewed", "minimum": 100 }]), json!({}));
    assert_eq!(outlook(&c), Outlook::Fine);
    let mut p = Player::new(Arc::new(c), 1);
    p.handle(Input::Start);
    assert!(!p.state().completed);
    p.handle(Input::Next);
    assert!(p.state().completed);
}
