use std::collections::BTreeMap;

use scormcraft_core::schema::{Block, BlockKind, Course, Slide};
use scormcraft_core::Validate;
use serde_json::json;

use super::*;

fn sample(name: &str) -> Course {
    let path = format!("{}/../../examples/courses/{name}.json", env!("CARGO_MANIFEST_DIR"));
    Course::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Every text on a slide, by id: what a reader sees.
fn texts(slide: &Slide) -> BTreeMap<String, String> {
    fn walk(bs: &[Block], out: &mut BTreeMap<String, String>) {
        for b in bs {
            match &b.kind {
                BlockKind::Text { content, .. } => {
                    out.insert(b.id().to_string(), content.get("en").unwrap_or_default().to_owned());
                }
                BlockKind::Container { children, .. } | BlockKind::Group { children } => walk(children, out),
                _ => {}
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(&slide.base.blocks, &mut out);
    out
}

/// Texts a design added (numbers and checks) don't count.
fn own(slide: &Slide) -> BTreeMap<String, String> {
    let added = |b: &Block| b.base.name.as_deref().is_some_and(|n| n.ends_with(" number") || n.ends_with(" check"));
    fn walk(bs: &[Block], skip: &dyn Fn(&Block) -> bool, out: &mut Vec<String>) {
        for b in bs {
            if skip(b) {
                out.push(b.id().to_string());
            }
            if let BlockKind::Container { children, .. } | BlockKind::Group { children } = &b.kind {
                walk(children, skip, out);
            }
        }
    }
    let mut skip = Vec::new();
    walk(&slide.base.blocks, &added, &mut skip);
    texts(slide).into_iter().filter(|(id, _)| !skip.contains(id)).collect()
}

fn with_slide(course: &Course, slide: Slide) -> Course {
    let mut c = course.clone();
    for scene in &mut c.scenes {
        for s in &mut scene.slides {
            if s.id() == slide.id() {
                *s = slide.clone();
            }
        }
    }
    c
}

#[test]
fn every_design_keeps_every_word_and_makes_a_valid_course() {
    for name in ["workplace-safety", "phishing-awareness", "customer-service"] {
        let course = sample(name);
        for slide in course.slides() {
            let before = texts(slide);
            if before.is_empty() {
                continue;
            }
            for d in DESIGNS {
                let out = redesign(slide, &course.theme, course.stage_size, d.id).unwrap_or_else(|e| panic!("{name}/{}: {e}", slide.base.name));
                assert_eq!(own(&out), before, "{name}/{} as {}: the same texts, same ids", slide.base.name, d.id);
                assert_eq!(current(&out), Some(d.id));
                let c = with_slide(&course, out);
                if let Err(e) = c.check() {
                    panic!("{name}/{} as {}: {:?}", slide.base.name, d.id, e.0.iter().take(3).collect::<Vec<_>>());
                }
            }
        }
    }
}

#[test]
fn switching_designs_and_back_is_lossless() {
    let course = sample("workplace-safety");
    let slide = course.slides().find(|s| s.base.name == "Spot the hazard").unwrap();
    let first = content::read(slide).unwrap();
    assert_eq!(first.items.len(), 4, "the four hazard cards");
    assert!(first.items.iter().all(|i| i.title.is_some() && i.body.len() == 1 && i.mark.is_some()));
    assert!(first.title.is_some() && first.eyebrow.is_some() && first.lead.is_some() && first.footer.is_some());

    let mut s = slide.clone();
    for d in ["bento", "steps", "split", "list", "grid"] {
        s = redesign(&s, &course.theme, course.stage_size, d).unwrap();
        let again = content::read(&s).unwrap();
        assert_eq!(again.items.len(), 4, "after {d}");
        let title = |c: &Content| c.title.as_ref().map(content::plain);
        assert_eq!(title(&again), title(&first), "after {d}");
    }
    assert_eq!(own(&s), texts(slide));
}

#[test]
fn a_freely_placed_slide_is_read_by_look() {
    let id = |n: u32| format!("{n:08x}-0000-4000-8000-000000000000");
    let t = |n: u32, y: u32, html: &str, size: f64, weight: &str| {
        json!({ "id": id(n), "type": "text", "content": { "en": html }, "position": { "x": 80, "y": y }, "size": { "width": 600, "height": 40 },
                "style": { "fontSize": size, "fontWeight": weight } })
    };
    let course: Course = serde_json::from_value(json!({
        "id": id(1), "metadata": { "title": { "en": "T" } },
        "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "One", "type": "content", "blocks": [
            t(14, 300, "Wear your gloves", 22.0, "700"),
            t(10, 40, "SAFETY", 14.0, "700"),
            t(11, 80, "Protect your hands", 44.0, "800"),
            t(12, 150, "Most cuts are avoidable.", 20.0, "400"),
            t(15, 340, "Every time you handle sheet metal.", 16.0, "400"),
            t(16, 400, "Keep blades sharp", 22.0, "700"),
            t(17, 440, "A dull blade slips.", 16.0, "400"),
            { "id": id(18), "type": "shape", "shape": "rectangle", "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 720 }, "fill": "#ff0000" }
        ]}]}]
    }))
    .unwrap();
    let slide = course.slides().next().unwrap();
    let c = content::read(slide).unwrap();
    let p = |v: &Option<serde_json::Value>| v.as_ref().map(content::plain);
    assert_eq!((p(&c.eyebrow), p(&c.title), p(&c.lead)), (Some("SAFETY".into()), Some("Protect your hands".into()), Some("Most cuts are avoidable.".into())));
    assert_eq!(c.items.len(), 2);
    assert_eq!(c.items[1].body.iter().map(content::plain).collect::<Vec<_>>(), ["A dull blade slips."]);
    assert_eq!(suggested(slide), Family::Content);

    let out = redesign(slide, &course.theme, course.stage_size, "cards").unwrap();
    assert_eq!(own(&out), texts(slide));
    assert!(with_slide(&course, out.clone()).check().is_ok());
    // The decoration is gone; a flow page at the corner replaces it, so the
    // slide reflows on a phone.
    assert_eq!(out.base.blocks.len(), 1);
    assert!(matches!(&out.base.blocks[0].kind, BlockKind::Container { layout, .. } if layout.is_flow()));
}

#[test]
fn a_trigger_on_the_layout_refuses_the_redesign() {
    let course = sample("workplace-safety");
    let mut slide = course.slides().find(|s| s.base.name == "Spot the hazard").unwrap().clone();
    let card = match &slide.base.blocks[1].kind {
        BlockKind::Container { children, .. } => children[0].id().clone(),
        _ => panic!("the page"),
    };
    slide.base.triggers = vec![serde_json::from_value(json!({
        "id": "00000000-0000-4000-8000-0000000000f1",
        "event": { "type": "click", "targetId": card },
        "actions": [{ "type": "goToSlide", "slideId": slide.id() }]
    }))
    .unwrap()];
    assert_eq!(redesign(&slide, &course.theme, course.stage_size, "cards"), Err(Refusal::Interactions));
}

#[test]
fn cards_placed_side_by_side_keep_their_own_words() {
    let id = |n: u32| format!("{n:08x}-0000-4000-8000-000000000000");
    let t = |n: u32, x: u32, y: u32, w: u32, html: &str, size: f64, weight: &str| {
        json!({ "id": id(n), "type": "text", "content": { "en": html }, "position": { "x": x, "y": y }, "size": { "width": w, "height": 40 },
                "style": { "fontSize": size, "fontWeight": weight } })
    };
    let mut blocks = vec![t(10, 80, 80, 800, "How this course works", 42.0, "800")];
    for (k, (title, body)) in [("Watch every module", "Five short modules."), ("Take the exam", "Three questions."), ("Score 80% or better", "All three right.")].iter().enumerate() {
        let x = 104 + 380 * k as u32;
        let n = 20 + 10 * k as u32;
        blocks.push(t(n, x, 264, 52, &(k + 1).to_string(), 22.0, "800"));
        blocks.push(t(n + 1, x, 330, 320, title, 22.0, "700"));
        blocks.push(t(n + 2, x, 370, 320, body, 17.0, "400"));
    }
    let course: Course = serde_json::from_value(json!({
        "id": id(1), "metadata": { "title": { "en": "T" } },
        "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "One", "type": "content", "blocks": blocks }]}]
    }))
    .unwrap();
    let c = content::read(course.slides().next().unwrap()).unwrap();
    let words = |i: &Item| (i.mark.as_ref().map(content::plain), i.title.as_ref().map(content::plain), i.body.iter().map(content::plain).collect::<Vec<_>>());
    assert_eq!(
        c.items.iter().map(words).collect::<Vec<_>>(),
        [
            (Some("1".into()), Some("Watch every module".into()), vec!["Five short modules.".to_owned()]),
            (Some("2".into()), Some("Take the exam".into()), vec!["Three questions.".to_owned()]),
            (Some("3".into()), Some("Score 80% or better".into()), vec!["All three right.".to_owned()]),
        ]
    );
}
