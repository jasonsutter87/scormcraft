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

/// Each fade of a picture is a picture of its own, and each slide has its
/// master's words: neither may make a small course into a huge file.
#[test]
fn a_small_course_cannot_become_a_huge_file() {
    let mut x = 1u32;
    let mut noise = || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x.to_le_bytes()
    };
    let pic = image::RgbaImage::from_fn(1600, 900, |_, _| image::Rgba(noise()));
    let mut png = std::io::Cursor::new(Vec::new());
    pic.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let png = png.into_inner();
    let blocks: Vec<_> = (0..60)
        .map(|i| json!({ "id": id("block", i + 1), "type": "image", "src": "media/a.png", "alt": { "en": "x" }, "opacity": 0.2 + 0.01 * f64::from(i), "position": { "x": 0, "y": 0 }, "size": { "width": 1280, "height": 720 } }))
        .collect();
    let out = export(&course(json!({ "blocks": blocks })), Tool::PowerPoint, |_| Some(png.clone())).unwrap();
    assert!(out.bytes.len() < 160 << 20, "{} bytes", out.bytes.len());
    assert!(out.notes.iter().any(|n| n.contains("the last ones went in as they are")), "{:?}", out.notes);

    let words = format!("<p>{}</p>", "<b>a</b> <i>b</i> ".repeat(270));
    let text: Vec<_> = (0..50).map(|i| json!({ "id": id("block", i + 1), "type": "text", "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 50 }, "content": { "en": words } })).collect();
    let mut c = serde_json::to_value(course(json!({ "slideMasterId": id("master", 1) }))).unwrap();
    c["slideMasters"] = json!([{ "id": id("master", 1), "name": "M", "blocks": text }]);
    let first = c["scenes"][0]["slides"][0].clone();
    c["scenes"][0]["slides"] = (0..100)
        .map(|i| {
            let mut s = first.clone();
            s["id"] = json!(id("slide", i + 1));
            s
        })
        .collect();
    let c: Course = serde_json::from_value(c).unwrap();
    assert!(matches!(export(&c, Tool::PowerPoint, |_| None), Err(scormcraft_handoff::HandoffError::TooMuch)));
}
