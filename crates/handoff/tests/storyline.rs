//! A course written as a Storyline project, read back by our own importer.
//! It shows that nothing is lost on the way that both ends know about; only
//! Storyline can show that Storyline opens it.

mod common;

use std::collections::BTreeSet;

use common::{course, example, id, parts, words, PNG};
use scormcraft_core::schema::{BlockKind, Course, ShapeKind, TriggerAction, TriggerEvent};
use scormcraft_handoff::{Exported, Tool};
use serde_json::json;

fn storyline(course: &Course, load: &dyn Fn(&scormcraft_core::MediaSrc) -> Option<Vec<u8>>) -> Result<Exported, scormcraft_handoff::HandoffError> {
    scormcraft_handoff::export(course, Tool::Storyline, load)
}

#[test]
fn the_example_courses_come_back_with_their_words() {
    for name in ["customer-service", "hiking-safety", "phishing-awareness", "workplace-safety"] {
        let course = example(name);
        let out = storyline(&course, &|_| Some(PNG.to_vec())).unwrap();
        let back = scormcraft_story::import(&out.bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        let shape = |c: &Course| c.scenes.iter().map(|s| (s.name.clone(), s.slides.iter().map(|s| s.base.name.clone()).collect::<Vec<_>>())).collect::<Vec<_>>();
        assert_eq!(shape(&course), shape(&back.course), "{name}");
        assert_eq!(course.stage_size, back.course.stage_size, "{name}");
        for (i, (was, is)) in words(&course).iter().zip(words(&back.course)).enumerate() {
            let lost: Vec<_> = was.difference(&is).collect();
            assert!(lost.is_empty(), "{name} slide {i} lost {lost:?}\n{:?}", out.notes);
        }
    }
}

#[test]
fn every_part_is_sound_and_everything_named_is_there() {
    for name in ["customer-service", "workplace-safety"] {
        let out = storyline(&example(name), &|_| Some(PNG.to_vec())).unwrap();
        let parts = parts(&out.bytes);
        let mut guids: BTreeSet<String> = BTreeSet::new();
        let mut named: Vec<(String, String)> = Vec::new();
        for (path, bytes) in parts.iter().filter(|(p, _)| !p.starts_with("story/media/") && !p.ends_with(".jpg")) {
            let text = std::str::from_utf8(bytes).unwrap().trim_start_matches('\u{feff}');
            let doc = roxmltree::Document::parse(text).unwrap_or_else(|e| panic!("{path}: {e}"));
            for n in doc.descendants().filter(|n| n.is_element()) {
                if n.has_tag_name(("http://schemas.openxmlformats.org/package/2006/relationships", "Relationship")) {
                    let target = n.attribute("Target").unwrap().trim_start_matches('/');
                    assert!(parts.contains_key(target), "{path} names {target}");
                }
                if path.starts_with("story/slides/slide") {
                    if let Some(g) = n.attribute("g") {
                        assert!(guids.insert(g.to_owned()), "{path}: {g} is used twice");
                    }
                }
                for a in n.attributes().filter(|a| matches!(a.name(), "jumpG" | "lightBoxG" | "showG" | "hideG" | "setStateG" | "shapeG" | "parentG")) {
                    if !a.value().starts_with("00000000") {
                        named.push((path.clone(), a.value().to_owned()));
                    }
                }
            }
        }
        for (path, g) in named {
            assert!(guids.contains(&g), "{path} names {g}, which nothing is");
        }
    }
}

#[test]
fn places_looks_and_triggers_survive() {
    let (group, box_, words, layer) = (id("block", 1), id("block", 2), id("block", 3), id("layer", 1));
    let c = course(json!({
        "blocks": [{
            "id": group, "type": "group", "position": { "x": 100, "y": 50 }, "size": { "width": 300, "height": 200 }, "rotation": 90,
            "children": [
                { "id": box_, "type": "shape", "shape": "circle", "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 100 }, "fill": "#ff8800" },
                { "id": words, "type": "text", "position": { "x": 0, "y": 150 }, "size": { "width": 300, "height": 50 }, "content": { "en": "<p>Tries: %Tries%</p>" } }
            ]
        }],
        "layers": [{ "id": layer, "name": "Help", "blocks": [] }],
        "triggers": [
            { "id": id("trigger", 1), "event": { "type": "click", "targetId": group },
              "conditions": [{ "variableId": "variable-00000000-0000-4000-8000-000000000001", "operator": ">=", "value": 2 }],
              "actions": [{ "type": "showLayer", "layerId": layer }, { "type": "goToSlide", "slideId": "slide-00000000-0000-4000-8000-000000000002" }] }
        ]
    }));
    let out = storyline(&c, &|_| None).unwrap();
    let back = scormcraft_story::import(&out.bytes).unwrap().course;
    let slide = back.slides().next().unwrap();
    let round = slide.base.blocks.iter().find(|b| matches!(&b.kind, BlockKind::Shape { shape: ShapeKind::Circle, .. })).expect("the circle");
    // A quarter turn about the group's middle (250, 150) takes the circle from its top left to its top right.
    let near = |a: f64, b: f64| (a - b).abs() < 0.1;
    assert!(near(round.base.position.x, 250.0) && near(round.base.position.y, 0.0), "{:?}", round.base.position);
    assert!(near(round.base.rotation, 90.0));
    assert_eq!(round.base.fill.as_ref().unwrap().as_str(), "#ff8800");
    // The click is on both parts of the group, with both things it does.
    let clicks: Vec<_> = slide.base.triggers.iter().filter(|t| matches!(t.event, TriggerEvent::Click { .. })).collect();
    assert_eq!(clicks.len(), 4, "{clicks:?}");
    assert!(clicks.iter().all(|t| t.conditions.len() == 1));
    assert_eq!(clicks.iter().filter(|t| matches!(t.actions[0], TriggerAction::ShowLayer { .. })).count(), 2);
    assert_eq!(back.variables[0].name, "Tries");
}

#[test]
fn the_same_course_is_the_same_file() {
    let c = example("workplace-safety");
    let load = |_: &scormcraft_core::MediaSrc| Some(PNG.to_vec());
    assert!(storyline(&c, &load).unwrap() == storyline(&c, &load).unwrap());
}

#[test]
fn hostile_text_stays_text() {
    let c = course(json!({ "name": "\"><x a=\"", "notes": "</note><evil/>", "blocks": [
        { "id": id("block", 1), "type": "text", "name": "]]><y/>", "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 50 }, "content": { "en": "<p>a &lt;/fmtText&gt; b &#1; c</p>" } }
    ] }));
    let out = storyline(&c, &|_| None).unwrap();
    for (path, bytes) in parts(&out.bytes).iter().filter(|(p, _)| p.ends_with(".xml")) {
        let doc = std::str::from_utf8(bytes).unwrap().trim_start_matches('\u{feff}').to_owned();
        let doc = roxmltree::Document::parse(&doc).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert!(!doc.descendants().any(|n| matches!(n.tag_name().name(), "x" | "y" | "evil")), "{path}");
    }
    let back = scormcraft_story::import(&out.bytes).unwrap().course;
    let slide = back.slides().next().unwrap();
    assert_eq!(slide.base.notes.as_deref(), Some("</note><evil/>"));
}

#[test]
fn states_keep_their_looks() {
    let look = |x: f64| json!({ "id": id("block", 9), "type": "shape", "shape": "circle", "position": { "x": x, "y": 4 }, "size": { "width": 8, "height": 8 }, "fill": "#00ff00" });
    let c = course(json!({ "background": { "color": "#123456" }, "blocks": [
        { "id": id("block", 1), "type": "shape", "shape": "rectangle", "position": { "x": 200, "y": 100 }, "size": { "width": 100, "height": 50 }, "fill": "#0000ff", "initialState": "visited",
          "states": [
            { "name": "hover", "overrides": { "fill": "#ff0000" } },
            { "name": "visited", "overrides": { "extras": { "width": 100, "height": 50, "blocks": [look(90.0)] } } },
            { "name": "Mine" }
          ] }
    ] }));
    let out = storyline(&c, &|_| None).unwrap();
    assert!(out.notes.is_empty(), "{:?}", out.notes);
    let back = scormcraft_story::import(&out.bytes).unwrap().course;
    let block = &back.slides().next().unwrap().base.blocks[0];
    assert_eq!(block.base.initial_state, "visited");
    let names: Vec<_> = block.base.states.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["hover", "visited", "Mine"]);
    let of = |i: usize| block.base.states[i].overrides.clone().unwrap_or_default();
    assert_eq!(of(0)["fill"], "#ff0000");
    let extra = &of(1)["extras"]["blocks"][0];
    assert_eq!((&extra["position"]["x"], &extra["shape"]), (&json!(90.0), &json!("circle")));
    assert!(of(2).is_empty());
    let own = back.slides().next().unwrap().base.background.as_ref();
    let shown = own.or(back.slide_masters.first().and_then(|m| m.background.as_ref())).unwrap();
    assert_eq!(shown.color.as_ref().unwrap().as_str(), "#123456");
}
