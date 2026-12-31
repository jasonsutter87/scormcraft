//! A course written as a PowerPoint deck, read back by our own importer, and
//! the rules of the file PowerPoint is strict about.

mod common;

use std::collections::BTreeSet;

use common::{course, example, id, parts, words, PNG};
use scormcraft_core::schema::{BlockKind, Course, TransitionType, TriggerAction, TriggerEvent};
use scormcraft_handoff::{export, Exported, Tool};
use serde_json::json;

fn powerpoint(course: &Course) -> Exported {
    export(course, Tool::PowerPoint, |_| Some(PNG.to_vec())).unwrap()
}

#[test]
fn the_example_courses_come_back_with_their_words() {
    for name in ["customer-service", "hiking-safety", "phishing-awareness", "workplace-safety"] {
        let course = example(name);
        let back = scormcraft_pptx::import(&powerpoint(&course).bytes).unwrap_or_else(|e| panic!("{name}: {e}")).course;
        assert_eq!(course.slides().count(), back.slides().count(), "{name}");
        assert_eq!(course.stage_size, back.stage_size, "{name}");
        for (i, (was, is)) in words(&course).iter().zip(words(&back)).enumerate() {
            let lost: Vec<_> = was.difference(&is).collect();
            assert!(lost.is_empty(), "{name} slide {i} lost {lost:?}");
        }
    }
}

#[test]
fn every_part_is_sound_and_every_relationship_leads_somewhere() {
    let parts = parts(&powerpoint(&example("workplace-safety")).bytes);
    let types = String::from_utf8(parts["[Content_Types].xml"].clone()).unwrap();
    for (path, bytes) in parts.iter().filter(|(p, _)| p.ends_with(".xml") || p.ends_with(".rels")) {
        let doc = roxmltree::Document::parse(std::str::from_utf8(bytes).unwrap()).unwrap_or_else(|e| panic!("{path}: {e}"));
        if !path.ends_with(".rels") && path != "[Content_Types].xml" {
            assert!(types.contains(&format!("PartName=\"/{path}\"")), "{path} has no type");
        }
        // Ids are unique on a slide, for shapes and for steps of the timeline.
        for tag in ["cNvPr", "cTn"] {
            let ids: Vec<_> = doc.descendants().filter(|n| n.tag_name().name() == tag).filter_map(|n| n.attribute("id")).collect();
            assert_eq!(ids.len(), ids.iter().collect::<BTreeSet<_>>().len(), "{path}: {tag}");
        }
        if let Some((dir, file)) = path.strip_suffix(".rels").and_then(|p| p.split_once("_rels/")) {
            for r in doc.descendants().filter(|n| n.has_attribute("Target") && n.attribute("TargetMode") != Some("External")) {
                let mut at: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
                for step in r.attribute("Target").unwrap().split('/') {
                    if step == ".." { at.pop(); } else { at.push(step); }
                }
                assert!(parts.contains_key(&at.join("/")), "{path} names {}", at.join("/"));
            }
            assert!(file.is_empty() || parts.contains_key(&format!("{dir}{file}")), "{path} belongs to nothing");
        }
    }
}

#[test]
fn layers_links_animations_and_notes() {
    let (button, late, layer) = (id("block", 1), id("block", 2), id("layer", 1));
    let shape = |id: &str, x: u32| json!({ "id": id, "type": "shape", "shape": "rectangle", "position": { "x": x, "y": 10 }, "size": { "width": 100, "height": 50 }, "fill": "#ff0000" });
    let c = course(json!({
        "blocks": [shape(&button, 0), shape(&late, 200), { "id": id("block", 3), "type": "text", "position": { "x": 0, "y": 100 }, "size": { "width": 300, "height": 50 }, "content": { "en": "<p>Left: %Tries%</p>" } }],
        "layers": [{ "id": layer, "name": "Help", "blocks": [shape(&id("block", 4), 400)] }],
        "notes": "Say <hello> & wave",
        "transition": { "type": "slide-up", "duration": 800 },
        "timeline": { "duration": 5000, "entries": [
            { "id": id("entry", 1), "objectId": late, "animation": "slideRight", "startTime": 1000, "duration": 500 },
            { "id": id("entry", 2), "objectId": late, "animation": "slideOutRight", "startTime": 3000, "duration": 500 }
        ] },
        "triggers": [{ "id": id("trigger", 1), "event": { "type": "click", "targetId": button }, "actions": [{ "type": "showLayer", "layerId": layer }] }]
    }));
    let out = powerpoint(&c);
    let back = scormcraft_pptx::import(&out.bytes).unwrap().course;
    let slides: Vec<_> = back.slides().collect();
    let first = &slides[0].base;
    assert_eq!(first.notes.as_deref(), Some("Say <hello> & wave"));
    assert_eq!(first.transition.as_ref().map(|t| (t.kind, t.duration)), Some((TransitionType::SlideUp, 800.0)));
    let effects: Vec<_> = first.timeline.as_ref().unwrap().entries.iter().map(|e| (format!("{:?}", e.animation), e.start_time, e.duration)).collect();
    assert_eq!(effects, [("SlideRight".to_owned(), 1000.0, 500.0), ("SlideOutRight".to_owned(), 3000.0, 500.0)]);
    assert!(first.blocks.iter().any(|b| matches!(&b.kind, BlockKind::Text { content, .. } if content.0.values().any(|t| t.contains("Left: 3")))));
    // The layer is a hidden slide right after, and the click goes there.
    let xml = parts(&out.bytes);
    let layer = std::str::from_utf8(&xml["ppt/slides/slide2.xml"]).unwrap();
    assert!(layer.contains("show=\"0\"") && layer.contains("One: Help"));
    let click = first.triggers.iter().find(|t| matches!(t.event, TriggerEvent::Click { .. }));
    let goes = |a: &TriggerAction| matches!(a, TriggerAction::GoToSlide { .. });
    assert!(click.is_some_and(|t| t.actions.iter().any(goes)) || xml.values().any(|b| String::from_utf8_lossy(b).contains("hlinksldjump")));
}

#[test]
fn a_file_someone_has_worked_on_is_told_apart() {
    let c = example("workplace-safety");
    for tool in [Tool::PowerPoint, Tool::Storyline] {
        let made = export(&c, tool, |_| None).unwrap().bytes;
        assert!(scormcraft_handoff::is_untouched(std::io::Cursor::new(&made), tool));
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (path, bytes) in parts(&made) {
            z.start_file(&path, zip::write::SimpleFileOptions::default()).unwrap();
            let saved = String::from_utf8_lossy(&bytes).replace("<Application>SCORMCraft", "<Application>Microsoft Office PowerPoint").replace("2026-01-01T", "2026-02-02T");
            std::io::Write::write_all(&mut z, saved.as_bytes()).unwrap();
        }
        let saved = z.finish().unwrap().into_inner();
        assert!(!scormcraft_handoff::is_untouched(std::io::Cursor::new(&saved), tool), "{tool:?}");
    }
}

/// What an author can put in a course that is small, and what comes out big.
#[test]
fn a_little_text_cannot_become_a_lot_of_file() {
    // Values that name each other: each goes in once, as it is, and not whole.
    let mut c = serde_json::to_value(course(json!({
        "blocks": [{ "id": id("block", 1), "type": "text", "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 50 }, "content": { "en": "<p>50% of %a% and %no% 9%</p>" } }]
    })))
    .unwrap();
    let var = |n: u32, name: &str, value: String| json!({ "id": id("variable", n), "name": name, "type": "string", "defaultValue": value });
    c["variables"] = json!([var(1, "a", "%b%".repeat(1_600)), var(2, "b", "%c%".repeat(1_600)), var(3, "c", "x".repeat(4_800))]);
    let c: Course = serde_json::from_value(c).unwrap();
    let xml = parts(&powerpoint(&c).bytes);
    let slide = std::str::from_utf8(&xml["ppt/slides/slide1.xml"]).unwrap();
    assert!(slide.contains("50% of %b%%b%") && slide.contains(" and %no% 9%"), "{slide}");
    assert!(slide.len() < 10_000, "{}", slide.len());

    // Every action of a trigger on a group's state lists the whole group.
    let part = |n: u32| json!({ "id": id("block", n), "type": "shape", "shape": "rectangle", "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 }, "fill": "#ff0000" });
    let group = id("group", 1);
    let act = json!({ "type": "setState", "targetId": group, "state": "hover" });
    let triggers: Vec<_> = (1..=100).map(|n| json!({ "id": id("trigger", n), "event": { "type": "stateChange", "targetId": group, "state": "hover" }, "actions": vec![act.clone(); 20] })).collect();
    let c = course(json!({
        "blocks": [{ "id": group, "type": "group", "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 50 }, "children": (1..=400).map(part).collect::<Vec<_>>() }],
        "triggers": triggers
    }));
    assert!(matches!(export(&c, Tool::Storyline, |_| None), Err(scormcraft_handoff::HandoffError::TooMuch)));

    // One picture shown in ever so many ways is opened so many times only.
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(64, 64).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let png = png.into_inner();
    let shown = |n: u32| json!({ "id": id("block", n), "type": "image", "src": "media/a.png", "alt": { "en": "x" }, "opacity": 0.1 + 0.005 * f64::from(n), "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 100 } });
    let out = export(&course(json!({ "blocks": (1..=100).map(shown).collect::<Vec<_>>() })), Tool::PowerPoint, |_| Some(png.clone())).unwrap();
    assert_eq!(parts(&out.bytes).keys().filter(|p| p.starts_with("ppt/media/")).count(), 41, "forty ways, and the picture itself");
}
