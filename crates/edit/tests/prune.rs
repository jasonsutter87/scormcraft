//! Removing blocks, layers, slides and scenes leaves a course that still
//! validates, and one undo restores it exactly.

use scormcraft_core::schema::Course;
use scormcraft_core::{Id, Validate};
use scormcraft_edit::{apply, remove_blocks, remove_layer, remove_scene, remove_slide, History, Op};
use serde_json::{json, Value};

fn id(n: u32) -> String {
    format!("{n:08x}-0000-4000-8000-000000000000")
}

fn iid(n: u32) -> Id {
    Id::try_from(id(n)).unwrap()
}

fn block(n: u32, extra: Value) -> Value {
    let mut b = json!({ "id": id(n), "type": "shape", "shape": "rectangle",
        "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } });
    b.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    b
}

/// Slide 3 holds blocks 10..=13 (12 inside group 11), layer 20 with block
/// 21 and a cue point, triggers and timeline entries aimed at them all.
/// Slide 4 points at slide 3, layer-less; scene 5 is a second scene.
fn raw() -> Value {
    let on = |t: u32, event: Value, actions: Value| json!({ "id": id(t), "event": event, "actions": actions });
    json!({
        "id": id(1),
        "metadata": { "title": { "en": "Prune" } },
        "scenes": [
            { "id": id(2), "name": "A", "slides": [
                { "id": id(3), "name": "One", "type": "content",
                  "blocks": [
                    block(10, json!({ "motionPaths": [{ "id": id(60), "objectId": id(10), "type": "line" }] })),
                    block(11, json!({ "type": "group", "children": [block(12, json!({}))] })),
                    block(13, json!({ "type": "button", "label": { "en": "Go" },
                                      "action": { "type": "goToSlide", "target": id(4) } })),
                    block(14, json!({ "type": "hotspot", "action": { "type": "showLayer", "target": id(20) } })),
                  ],
                  "layers": [{ "id": id(20), "name": "L", "blocks": [block(21, json!({}))],
                               "timeline": { "cuePoints": [{ "id": id(30), "time": 5 }] } }],
                  "timeline": { "entries": [
                      { "objectId": id(10), "startTime": 0, "duration": 1 },
                      { "objectId": id(12), "startTime": 0, "duration": 1 },
                      { "objectId": id(13), "startTime": 0, "duration": 1 } ] },
                  "triggers": [
                    on(40, json!({ "type": "click", "targetId": id(10) }), json!([{ "type": "nextSlide" }])),
                    on(41, json!({ "type": "click", "targetId": id(13) }),
                       json!([{ "type": "showLayer", "layerId": id(20) }, { "type": "setState", "targetId": id(10), "state": "hover" },
                              { "type": "playMedia", "objectId": id(13) }])),
                    on(42, json!({ "type": "slideStart" }), json!([{ "type": "setState", "targetId": id(12), "state": "hover" }])),
                    on(43, json!({ "type": "timelineReach", "cuePointId": id(30) }), json!([{ "type": "nextSlide" }])),
                    on(44, json!({ "type": "slideEnd" }), json!([{ "type": "hideLayer", "layerId": id(20) }, { "type": "nextSlide" }])),
                  ],
                  "freeformInteraction": { "type": "pick-one", "choices": [
                      { "blockId": id(10), "correct": true }, { "blockId": id(13) }, { "blockId": id(21) }] } },
                { "id": id(4), "name": "Two", "type": "content",
                  "triggers": [on(45, json!({ "type": "slideStart" }),
                                  json!([{ "type": "goToSlide", "slideId": id(3) }, { "type": "goToScene", "sceneId": id(2) }]))] }
            ]},
            { "id": id(5), "name": "B", "slides": [
                { "id": id(6), "name": "Three", "type": "content",
                  "triggers": [on(46, json!({ "type": "slideStart" }), json!([{ "type": "goToSlide", "slideId": id(4) }]))] },
                { "id": id(7), "name": "Quiz", "type": "quiz", "question": {
                    "id": id(70), "type": "true-false", "correctAnswer": true, "prompt": { "en": "?" },
                    "remediation": { "slideId": id(3) } } }
            ]}
        ],
        "branchingPaths": [
            { "id": id(80), "name": "P", "steps": [{ "sceneId": id(5), "slideId": id(7) }, { "sceneId": id(2), "slideId": id(3) }] },
            { "id": id(81), "name": "Q", "steps": [{ "sceneId": id(2) }] }
        ]
    })
}

fn course() -> Course {
    let c = Course::from_value(raw()).expect("fixture is valid");
    c.check().unwrap();
    c
}

/// Apply `op` to `c`, require the result to validate, then undo it and
/// require the original back.
fn apply_checked(c: &mut Course, op: Op) {
    let original = c.clone();
    let undo = apply(c, op).expect("removal applies");
    if let Err(e) = c.check() {
        panic!("invalid after removal: {e}");
    }
    apply(c, undo).expect("undo applies");
    assert_eq!(*c, original, "undo restores the course");
    // Leave `c` as it was; callers inspect via a fresh apply when needed.
}

fn after(c: &Course, op: Op) -> Course {
    let mut c = c.clone();
    apply(&mut c, op).expect("removal applies");
    c.check().unwrap_or_else(|e| panic!("invalid after removal: {e}"));
    c
}

#[test]
fn deleting_blocks_removes_what_pointed_at_them() {
    let c = course();
    let op = remove_blocks(&c, &[iid(10), iid(13)]);
    let mut probe = c.clone();
    apply_checked(&mut probe, op.clone());

    let c = after(&c, op);
    let slide = c.find_slide(&iid(3)).unwrap();
    // Timeline: only the entry for the group's child remains.
    let entries = &slide.base.timeline.as_ref().unwrap().entries;
    assert_eq!(entries.iter().map(|e| e.object_id.clone()).collect::<Vec<_>>(), vec![iid(12)]);
    // Triggers: 40 (click on 10) and 41 (click on 13) are gone; 42 stays.
    let triggers: Vec<_> = slide.base.triggers.iter().map(|t| t.id.clone()).collect();
    assert_eq!(triggers, vec![iid(42), iid(43), iid(44)]);
    // The freeform interaction keeps the one choice left... which is too few, so it goes.
    assert!(slide.base.freeform_interaction.is_none());
    // The group and the hotspot survive.
    assert!(slide.base.blocks.iter().any(|b| b.id() == &iid(11)));
}

#[test]
fn a_trigger_keeps_its_other_actions() {
    let c = course();
    // Block 13 is the click target of trigger 41; removing 21 (layer block)
    // changes nothing there, but removing the layer's block 10 does not
    // touch 41's layer action either.
    let c = after(&c, remove_blocks(&c, &[iid(10)]));
    let t41 = c.find_slide(&iid(3)).unwrap().base.triggers.iter().find(|t| t.id == iid(41)).unwrap();
    assert_eq!(t41.actions.len(), 2, "setState on the removed block is dropped, the rest stay");
}

#[test]
fn a_selected_container_and_its_child_remove_once() {
    let c = course();
    let op = remove_blocks(&c, &[iid(12), iid(11), iid(99)]);
    let c = after(&c, op);
    let slide = c.find_slide(&iid(3)).unwrap();
    assert!(slide.base.blocks.iter().all(|b| b.id() != &iid(11)));
    assert_eq!(slide.base.timeline.as_ref().unwrap().entries.len(), 2);
    assert!(slide.base.triggers.iter().all(|t| t.id != iid(42)), "the trigger on the removed child is gone");
}

#[test]
fn deleting_a_layer_clears_its_references() {
    let c = course();
    let op = remove_layer(&c, &iid(3), &iid(20));
    let mut probe = c.clone();
    apply_checked(&mut probe, op.clone());

    let c = after(&c, op);
    let slide = c.find_slide(&iid(3)).unwrap();
    assert!(slide.base.layers.is_empty());
    let ids: Vec<_> = slide.base.triggers.iter().map(|t| t.id.clone()).collect();
    // 41 keeps its other actions, 43 reacted to the layer's cue point, 44 keeps nextSlide.
    assert_eq!(ids, vec![iid(40), iid(41), iid(42), iid(44)]);
    // The hotspot that showed the layer no longer has an action.
    let hotspot = slide.base.blocks.iter().find(|b| b.id() == &iid(14)).unwrap();
    assert!(matches!(&hotspot.kind, scormcraft_core::schema::BlockKind::Hotspot { action: None, .. }));
}

#[test]
fn deleting_a_slide_repairs_triggers_buttons_branches_and_remediation() {
    let c = course();
    let op = remove_slide(&c, &iid(3));
    let mut probe = c.clone();
    apply_checked(&mut probe, op.clone());

    let c = after(&c, op);
    // Slide 4's trigger keeps only the goToScene action.
    let t = &c.find_slide(&iid(4)).unwrap().base.triggers[0];
    assert_eq!(t.actions.len(), 1);
    // Branch P loses its second step, Q is untouched.
    assert_eq!(c.branching_paths[0].steps.len(), 1);
    assert_eq!(c.branching_paths.len(), 2);
    // The quiz's remediation slide is gone.
    let scormcraft_core::schema::SlideKind::Quiz { question } = &c.find_slide(&iid(7)).unwrap().kind else { panic!() };
    assert!(question.base.remediation.is_none());
}

#[test]
fn deleting_a_slide_clears_buttons_that_went_to_it() {
    let c = course();
    let c = after(&c, remove_slide(&c, &iid(4)));
    let slide = c.find_slide(&iid(3)).unwrap();
    let button = slide.base.blocks.iter().find(|b| b.id() == &iid(13)).unwrap();
    assert!(matches!(&button.kind, scormcraft_core::schema::BlockKind::Button { action: None, .. }));
    // Slide 6's trigger had one action, aimed at slide 4: the trigger goes.
    assert!(c.find_slide(&iid(6)).unwrap().base.triggers.is_empty());
}

#[test]
fn deleting_a_scene_repairs_what_pointed_into_it() {
    let c = course();
    let op = remove_scene(&c, &iid(2));
    let mut probe = c.clone();
    apply_checked(&mut probe, op.clone());

    let c = after(&c, op);
    // Branch Q only had a step in the scene: it goes. P keeps its first step.
    assert_eq!(c.branching_paths.len(), 1);
    assert_eq!(c.branching_paths[0].steps.len(), 1);
    assert!(c.find_slide(&iid(6)).unwrap().base.triggers.is_empty());
}

#[test]
fn a_removal_and_its_repairs_undo_in_one_step() {
    let mut c = course();
    let original = c.clone();
    let mut history = History::default();
    history.apply(&mut c, remove_blocks(&original, &[iid(10), iid(13)]), None).unwrap();
    assert_ne!(c, original);
    history.undo(&mut c).unwrap();
    assert_eq!(c, original);
    history.redo(&mut c).unwrap();
    c.check().unwrap();
}

#[test]
fn removing_nothing_that_exists_changes_nothing() {
    let c = course();
    assert_eq!(after(&c, remove_blocks(&c, &[iid(98), iid(99)])), c);
}

#[test]
fn deleting_what_the_storyline_style_triggers_name_removes_them() {
    let mut v = raw();
    let on = |t: u32, event: Value, extra: Value| {
        let mut t = json!({ "id": id(t), "event": event, "actions": [{ "type": "nextSlide" }] });
        t.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        t
    };
    let extra = [
        on(47, json!({ "type": "layerStart", "layerId": id(20) }), json!({})),
        on(48, json!({ "type": "stateChange", "targetId": id(10) }), json!({})),
        on(49, json!({ "type": "slideStart" }), json!({ "stateConditions": [{ "targetId": id(13), "state": "visited" }] })),
        json!({ "id": id(50), "event": { "type": "slideStart" }, "actions": [{ "type": "openLightbox", "slideId": id(4) }] }),
    ];
    v["scenes"][0]["slides"][0]["triggers"].as_array_mut().unwrap().extend(extra);
    let c = Course::from_value(v).expect("valid");
    c.check().unwrap();
    let left = |c: &Course| -> Vec<Id> {
        let ours = |t: &Id| (47..=50).any(|n| *t == iid(n));
        c.find_slide(&iid(3)).unwrap().base.triggers.iter().map(|t| t.id.clone()).filter(ours).collect()
    };
    assert_eq!(left(&after(&c, remove_layer(&c, &iid(3), &iid(20)))), vec![iid(48), iid(49), iid(50)]);
    assert_eq!(left(&after(&c, remove_blocks(&c, &[iid(10)]))), vec![iid(47), iid(49), iid(50)]);
    assert_eq!(left(&after(&c, remove_blocks(&c, &[iid(13)]))), vec![iid(47), iid(48), iid(50)]);
    assert_eq!(left(&after(&c, remove_slide(&c, &iid(4)))), vec![iid(47), iid(48), iid(49)]);
}

#[test]
fn deleting_a_feedback_layer_gives_the_question_its_message_back() {
    let c = Course::from_value(json!({ "id": id(1), "metadata": { "title": { "en": "T" } }, "scenes": [{ "id": id(2), "name": "S", "slides": [{
        "id": id(3), "name": "Q", "type": "quiz", "layers": [{ "id": id(20), "name": "Right" }, { "id": id(21), "name": "Wrong" }],
        "question": { "id": id(4), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true,
            "feedback": { "incorrect": { "en": "No" }, "correctLayer": id(20), "incorrectLayer": id(21) } } }] }] }))
    .unwrap();
    let feedback = |c: &Course| match &c.slides().next().unwrap().kind {
        scormcraft_core::schema::SlideKind::Quiz { question } => question.base.feedback.clone().unwrap(),
        _ => panic!("not a quiz"),
    };
    let now = feedback(&after(&c, remove_layer(&c, &iid(3), &iid(21))));
    assert_eq!((now.correct_layer, now.incorrect_layer), (Some(iid(20)), None));
    assert!(now.incorrect.is_some(), "the words stay");
    // A copy of the slide shows its own layers.
    let copy = scormcraft_edit::slide_with_fresh_ids(c.slides().next().unwrap());
    let scormcraft_core::schema::SlideKind::Quiz { question } = &copy.kind else { panic!() };
    assert_eq!(question.base.feedback.as_ref().unwrap().correct_layer, Some(copy.base.layers[0].id.clone()));
}
