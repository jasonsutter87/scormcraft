//! What a course's JavaScript may do to it.

use std::sync::Arc;

use scormcraft_core::schema::{Course, ScalarValue};
use scormcraft_core::Id;
use scormcraft_player::script::{has_scripts, Call};
use scormcraft_player::{Effect, Input, Player};
use serde_json::{json, Value};

fn id(n: u32) -> String {
    format!("{n:08x}-0000-4000-8000-000000000000")
}

fn iid(n: u32) -> Id {
    Id::try_from(id(n)).unwrap()
}

fn course() -> Arc<Course> {
    let button = |n: u32, name: &str| {
        json!({ "id": id(n), "name": name, "type": "button", "label": { "en": "Go" },
                "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } })
    };
    let c: Course = serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "Test" } },
        "script": "function f() {}",
        "variables": [
            { "id": id(20), "name": "Tries", "type": "number", "defaultValue": 0 },
            { "id": id(21), "name": "Won", "type": "boolean", "defaultValue": false },
            { "id": id(22), "name": "Results.ScorePercent", "type": "number", "defaultValue": 0, "system": true },
        ],
        "scenes": [{ "id": id(2), "name": "Scene", "slides": [
            { "id": id(10), "name": "One", "type": "content", "blocks": [button(30, "Start"), button(31, "Prize")],
              "layers": [{ "id": id(40), "name": "Hint", "blocks": [] }],
              "triggers": [
                { "id": id(50), "event": { "type": "click", "targetId": id(30) }, "actions": [{ "type": "runJavaScript", "code": "f()" }] },
                { "id": id(51), "event": { "type": "variableChange", "variableId": id(20) }, "actions": [{ "type": "showLayer", "layerId": id(40) }] },
              ] },
            { "id": id(11), "name": "Two", "type": "content", "blocks": [button(32, "Start")] },
        ] }]
    }))
    .unwrap();
    Arc::new(c)
}

fn started() -> Player {
    let mut p = Player::new(course(), 1);
    p.handle(Input::Start);
    p
}

fn calls(v: Value) -> Vec<Call> {
    serde_json::from_value(v).unwrap()
}

fn problems(fx: &[Effect]) -> Vec<&str> {
    fx.iter().filter_map(|e| if let Effect::ScriptProblem { message } = e { Some(message.as_str()) } else { None }).collect()
}

#[test]
fn a_trigger_hands_its_script_to_the_host() {
    assert!(has_scripts(&course()));
    let fx = started().handle(Input::Click { block_id: iid(30) });
    assert!(fx.iter().any(|e| matches!(e, Effect::RunJavaScript { code } if code == "f()")));
}

#[test]
fn a_script_does_what_triggers_do_and_sets_them_off() {
    let mut p = started();
    let fx = p.handle(Input::Script { slide_id: iid(10), calls: calls(json!([{ "do": "set", "name": "Tries", "value": 2 }, { "do": "state", "object": "Prize", "state": "hidden" }])) });
    assert!(problems(&fx).is_empty(), "{fx:?}");
    assert_eq!(p.state().layers, [iid(40)]);
    let world = p.script_world();
    assert_eq!((world.slide.as_str(), &world.variables["Tries"], world.objects["Prize"].as_str()), ("One", &ScalarValue::Number(2.0), "hidden"));
    assert_eq!(world.objects["Start"], "normal");
}

#[test]
fn a_script_is_told_what_it_can_not_do() {
    let mut p = started();
    let fx = p.handle(Input::Script {
        slide_id: iid(10),
        calls: calls(json!([
            { "do": "set", "name": "Results.ScorePercent", "value": 100 },
            { "do": "set", "name": "Tries", "value": "many" },
            { "do": "set", "name": "Nothing", "value": 1 },
            { "do": "state", "object": "Nobody", "state": "hidden" },
            { "do": "state", "object": "Prize", "state": "sideways" },
            { "do": "showLayer", "layer": "Nowhere" },
            { "do": "goTo", "slide": "Three" },
        ])),
    });
    assert_eq!(problems(&fx).len(), 7, "{fx:?}");
    assert!(p.state().layers.is_empty());
}

#[test]
fn what_comes_after_the_slide_is_left_belongs_to_no_other_slide() {
    let mut p = started();
    let asked = calls(json!([{ "do": "next" }, { "do": "state", "object": "Start", "state": "hidden" }, { "do": "next" }, { "do": "set", "name": "Won", "value": true }]));
    p.handle(Input::Script { slide_id: iid(10), calls: asked });
    let world = p.script_world();
    assert_eq!((world.slide.as_str(), world.objects["Start"].as_str(), &world.variables["Won"]), ("Two", "normal", &ScalarValue::Bool(true)));
}
