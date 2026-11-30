use std::collections::BTreeMap;

use scormcraft_core::schema::{Block, BlockKind, Course};
use scormcraft_core::Validate;
use scormcraft_theme_packs::ThemePack;
use serde_json::{json, Value};

use super::*;

fn pack(id: &str) -> ThemePack {
    let path = format!("{}/../theme-packs/packs/{id}/theme.json", env!("CARGO_MANIFEST_DIR"));
    ThemePack::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn sample(name: &str) -> Course {
    let path = format!("{}/../../examples/courses/{name}.json", env!("CARGO_MANIFEST_DIR"));
    Course::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn applied(course: &Course, pack: &ThemePack) -> Course {
    let a = apply_pack(course, pack, None);
    let mut c = course.clone();
    for scene in &mut c.scenes {
        for s in &mut scene.slides {
            if let Some(n) = a.slides.iter().find(|n| n.id() == s.id()) {
                *s = n.clone();
            }
        }
    }
    c.theme = a.theme;
    c.fonts = a.fonts;
    c
}

/// Blocks the layout drew rather than the course wrote: containers,
/// shapes, and the numbers and ticks it puts on items.
fn drawn(b: &Block) -> bool {
    matches!(b.kind, BlockKind::Container { .. } | BlockKind::Group { .. } | BlockKind::Shape { .. })
        || b.base.name.as_deref().is_some_and(|n| n.ends_with(" number") || n.ends_with(" check") || n == "Label")
}

/// The course's own texts on a slide, by id.
fn words(slide: &Slide) -> BTreeMap<String, String> {
    fn walk(bs: &[Block], out: &mut BTreeMap<String, String>) {
        for b in bs {
            if let BlockKind::Text { content, .. } = &b.kind {
                if !drawn(b) {
                    out.insert(b.id().to_string(), content.get("en").unwrap_or_default().to_owned());
                }
            }
            walk(&b.kind.children().into_iter().cloned().collect::<Vec<_>>(), out);
        }
    }
    let mut out = BTreeMap::new();
    walk(&slide.base.blocks, &mut out);
    out
}

/// A slide with the ids of what the layout drew blanked, for comparing
/// two layouts of the same content.
fn shape_of(slide: &Slide) -> Value {
    fn blank(v: &mut Value) {
        if let Some(o) = v.as_object_mut() {
            let ty = o.get("type").and_then(Value::as_str).unwrap_or("");
            let name = o.get("name").and_then(Value::as_str).unwrap_or("");
            if matches!(ty, "container" | "group" | "shape") || name.ends_with(" number") || name.ends_with(" check") {
                o.insert("id".into(), json!("_"));
            }
            if let Some(Value::Array(ch)) = o.get_mut("children") {
                ch.iter_mut().for_each(blank);
            }
        }
    }
    let mut v = serde_json::to_value(slide).unwrap();
    if let Some(Value::Array(bs)) = v.get_mut("blocks") {
        bs.iter_mut().for_each(blank);
    }
    v
}

#[test]
fn the_packs_layouts_pass_the_import_checks() {
    for id in ["soft-modern", "trail-guide"] {
        let p = pack(id);
        assert!(p.has_layouts(), "{id}");
        if let Err(e) = p.check() {
            panic!("{id}: {:?}", e.0.iter().take(5).collect::<Vec<_>>());
        }
    }
}

#[test]
fn changing_pack_changes_every_layout_and_never_a_word() {
    let (trail, soft) = (pack("trail-guide"), pack("soft-modern"));
    for name in ["workplace-safety", "phishing-awareness", "customer-service"] {
        let course = sample(name);
        let a = applied(&course, &trail);
        let b = applied(&a, &soft);
        let back = applied(&b, &trail);
        for (i, step) in [&a, &b, &back].into_iter().enumerate() {
            if let Err(e) = step.check() {
                panic!("{name} step {i}: {:?}", e.0.iter().take(3).collect::<Vec<_>>());
            }
        }
        for (((orig, s1), s2), s3) in course.slides().zip(a.slides()).zip(b.slides()).zip(back.slides()) {
            let what = format!("{name}/{}", orig.base.name);
            // Every word, with the id it had.
            let before = words(orig);
            for s in [s1, s2, s3] {
                let after = words(s);
                for (id, text) in &before {
                    assert_eq!(after.get(id), Some(text), "{what}: lost {text:?}");
                }
                assert_eq!(after.len(), before.len(), "{what}: words appeared from nowhere: {after:?}");
            }
            if before.is_empty() {
                continue;
            }
            // Each pack's own layout, named for the slide's category.
            let cat = |s: &Slide| scormcraft_theme_packs::layout::layout_category(s);
            assert!(cat(s1).is_some(), "{what}: not laid out");
            assert_eq!(cat(s1), cat(s2), "{what}: the category changed");
            assert_ne!(shape_of(s1), shape_of(s2), "{what}: Soft Modern looks like Trail Guide");
            // And back again: the same layout as the first time.
            assert_eq!(shape_of(s1), shape_of(s3), "{what}: the round trip changed the layout");
        }
    }
}

fn steps_slide(items: &[(&str, &str, &str)]) -> Slide {
    let mut blocks = vec![json!({ "id": "text-00000000-0000-4000-8000-000000000001", "type": "text", "name": "Title",
        "position": {"x":0,"y":0}, "size": {"width": 400, "height": 60}, "content": {"en": "<p>Four steps</p>"} })];
    for (i, (mark, title, body)) in items.iter().enumerate() {
        for (k, (part, text)) in [("mark", mark), ("title", title), ("body", body)].into_iter().enumerate() {
            if !text.is_empty() {
                blocks.push(json!({ "id": format!("text-00000000-0000-4000-8000-0000000{i}{k}010"), "type": "text",
                    "name": format!("Item {} {part}", i + 1), "position": {"x":0,"y":0}, "size": {"width": 400, "height": 40},
                    "content": {"en": format!("<p>{text}</p>")} }));
            }
        }
    }
    let root = json!({ "id": "container-00000000-0000-4000-8000-0000000000ff", "type": "container", "layout": "column",
        "name": "Layout: steps", "position": {"x":0,"y":0}, "size": {"width": 1280, "height": 720}, "children": blocks });
    serde_json::from_value(json!({ "id": "00000000-0000-4000-8000-0000000000aa", "type": "content", "name": "S", "blocks": [root] })).unwrap()
}

fn find<'a>(bs: &'a [Block], name: &str, out: &mut Vec<&'a Block>) {
    for b in bs {
        if b.base.name.as_deref() == Some(name) {
            out.push(b);
        }
        if let BlockKind::Container { children, .. } | BlockKind::Group { children } = &b.kind {
            find(children, name, out);
        }
    }
}

fn text_of(b: &Block) -> String {
    match &b.kind {
        BlockKind::Text { content, .. } => content.get("en").unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

#[test]
fn items_repeat_and_numbers_follow_the_layout() {
    let trail = pack("trail-guide");
    let layout = trail.layout(TemplateCategory::Steps).unwrap();
    let s = steps_slide(&[("", "Plan", "Pick a trail."), ("", "Check", "Weather."), ("", "Tell", "Someone."), ("", "Go", "Turn back on time."), ("", "Fifth", "")]);
    let out = relayout(&s, layout, StageSize::default()).unwrap();
    for n in 1..=5 {
        let mut hits = Vec::new();
        find(&out.base.blocks, &format!("Item {n}"), &mut hits);
        assert_eq!(hits.len(), 1, "item {n}");
    }
    // Trail Guide writes `01`.
    let mut num = Vec::new();
    find(&out.base.blocks, "Item 4 number", &mut num);
    assert_eq!(text_of(num[0]), "<p>04</p>");
    // An item without a body has no empty body slot.
    let mut body = Vec::new();
    find(&out.base.blocks, "Item 5 body", &mut body);
    assert!(body.is_empty());
}

#[test]
fn an_items_own_mark_takes_the_number_slot() {
    let trail = pack("trail-guide");
    let layout = trail.layout(TemplateCategory::Steps).unwrap();
    let s = steps_slide(&[("S", "Stop", "Stay where you are."), ("T", "Think", "What do you know?")]);
    let out = relayout(&s, layout, StageSize::default()).unwrap();
    let mut marks = Vec::new();
    find(&out.base.blocks, "Item 1 mark", &mut marks);
    assert_eq!(text_of(marks[0]), "<p>S</p>");
    let mut nums = Vec::new();
    find(&out.base.blocks, "Item 1 number", &mut nums);
    assert!(nums.is_empty(), "the mark is shown instead of a number");
}

#[test]
fn content_without_a_slot_is_kept() {
    // Soft Modern's divider has no items; a divider slide that has some keeps them.
    let soft = pack("soft-modern");
    let layout = soft.layout(TemplateCategory::Divider).unwrap();
    let s = steps_slide(&[("", "One", "First."), ("", "Two", "Second.")]);
    let out = relayout(&s, layout, StageSize::default()).unwrap();
    assert_eq!(words(&out).len(), words(&s).len());
}

#[test]
fn a_panel_for_items_goes_when_there_are_none() {
    let soft = pack("soft-modern");
    let layout = soft.layout(TemplateCategory::Summary).unwrap();
    let s = steps_slide(&[]);
    let out = relayout(&s, layout, StageSize::default()).unwrap();
    let v = serde_json::to_string(&out).unwrap();
    assert!(!v.contains("\"grid\""), "the tinted item panel is still there");
}

#[test]
fn labels_are_the_layouts_words_and_never_the_courses() {
    let label = |text: &str| json!({ "id": scormcraft_core::Id::with_prefix("text").to_string(), "type": "text", "name": "Label",
        "position": {"x": 40, "y": 8}, "size": {"width": 200, "height": 20}, "content": {"en": format!("<p>{text}</p>")} });
    let mut v = serde_json::to_value(pack("trail-guide").layout(TemplateCategory::Steps).unwrap()).unwrap();
    let blocks = v["blocks"].as_array_mut().unwrap();
    let root = blocks.iter().position(|b| b["name"] == "Layout: steps").unwrap();
    blocks[root]["children"].as_array_mut().unwrap().push(label("1 : 24 000"));
    blocks.insert(0, label("37°44′30″N"));
    let layout: Slide = serde_json::from_value(v).unwrap();

    let s = steps_slide(&[("", "Plan", "Pick a trail."), ("", "Tell", "Someone.")]);
    let once = relayout(&s, &layout, StageSize::default()).unwrap();
    let mut labels = Vec::new();
    find(&once.base.blocks, "Label", &mut labels);
    assert_eq!(labels.iter().map(|b| text_of(b)).collect::<Vec<_>>(), ["<p>37°44′30″N</p>", "<p>1 : 24 000</p>"]);
    // Laid out again, the labels are not taken for content: still two, and no extras.
    let twice = relayout(&once, &layout, StageSize::default()).unwrap();
    let mut again = Vec::new();
    find(&twice.base.blocks, "Label", &mut again);
    assert_eq!(again.len(), 2);
    let mut extra = Vec::new();
    find(&twice.base.blocks, "Extra", &mut extra);
    assert!(extra.is_empty(), "a label came back as content");
    assert_eq!(words(&twice), words(&s));
}

fn shapes(slide: &Slide) -> Vec<String> {
    fn walk(bs: &[Block], out: &mut Vec<String>) {
        for b in bs {
            if matches!(b.kind, BlockKind::Shape { .. }) {
                out.push(b.id().to_string());
            }
            walk(&b.kind.children().into_iter().cloned().collect::<Vec<_>>(), out);
        }
    }
    let mut out = Vec::new();
    walk(&slide.base.blocks, &mut out);
    out
}

#[test]
fn a_shape_the_author_adds_survives_a_change_of_theme() {
    let (trail, soft) = (pack("trail-guide"), pack("soft-modern"));
    let course = applied(&sample("workplace-safety"), &trail);
    // What Trail Guide drew is marked as its own.
    let first = course.slides().next().unwrap().clone();
    assert!(!shapes(&first).is_empty() && shapes(&first).iter().all(|id| id.starts_with("theme-")), "{:?}", shapes(&first));

    // The author draws a circle on the first slide.
    let mut edited = course.clone();
    let mine = json!({ "id": "shape-00000000-0000-4000-8000-00000000c1c1", "type": "shape", "shape": "circle",
        "position": { "x": 1100, "y": 40 }, "size": { "width": 80, "height": 80 }, "fill": "#ff0000" });
    edited.scenes[0].slides[0].base.blocks.push(serde_json::from_value(mine).unwrap());

    let swapped = applied(&edited, &soft);
    let back = applied(&swapped, &trail);
    for (what, c) in [("Soft Modern", &swapped), ("Trail Guide again", &back)] {
        let s = c.slides().next().unwrap();
        let ids = shapes(s);
        assert_eq!(ids.iter().filter(|id| id.ends_with("c1c1")).count(), 1, "{what}: the author's circle");
        // Every other shape is the new theme's; the old theme's are gone.
        assert!(ids.iter().filter(|id| !id.ends_with("c1c1")).all(|id| id.starts_with("theme-")), "{what}");
        assert!(!ids.iter().any(|id| shapes(&first).contains(id)), "{what}: the old theme's decoration stayed");
    }
}
