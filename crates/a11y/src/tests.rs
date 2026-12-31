use scormcraft_core::schema::Course;
use serde_json::{json, Value};

use super::*;

fn course(blocks: Value, extra: Value) -> Course {
    let id = |n: u32| format!("{n:08x}-0000-4000-8000-000000000000");
    let mut c = json!({
        "id": id(1), "metadata": { "title": { "en": "T" } },
        "theme": { "id": "t", "name": "T", "colors": { "background": "#ffffff", "text": "#111111", "primary": "#1d4ed8" } },
        "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "One", "type": "content", "blocks": blocks }] }]
    });
    if let (Value::Object(c), Value::Object(e)) = (&mut c, extra) {
        c.extend(e);
    }
    serde_json::from_value(c).unwrap()
}

fn block(n: u32, x: f64, kind: Value) -> Value {
    let mut b = json!({ "id": format!("{n:08x}-0000-4000-8000-0000000000bb"), "position": { "x": x, "y": 100 }, "size": { "width": 300, "height": 60 } });
    if let (Value::Object(b), Value::Object(k)) = (&mut b, kind) {
        b.extend(k);
    }
    b
}

fn rules(c: &Course) -> Vec<Rule> {
    check(c).into_iter().map(|f| f.rule).collect()
}

#[test]
fn pictures_need_alt_text_unless_decorative() {
    let img = |n, extra: Value| {
        let mut b = block(n, 0.0, json!({ "type": "image", "src": "media/a.png", "alt": { "en": "" } }));
        b.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        b
    };
    let c = course(json!([img(1, json!({})), img(2, json!({ "a11y": { "decorative": true } })), img(3, json!({ "alt": { "en": "A ladder" } }))]), json!({}));
    assert_eq!(rules(&c), [Rule::AltText]);
}

#[test]
fn contrast_is_checked_against_what_is_behind_the_text() {
    let text = |n, x, color: &str, size: f64| block(n, x, json!({ "type": "text", "content": { "en": "<p>Hello there</p>" }, "style": { "color": color, "fontSize": size } }));
    // Pale grey on white fails; dark on white passes; white on a dark card
    // drawn under it passes, though the slide is white.
    let card = block(9, 400.0, json!({ "type": "shape", "shape": "rectangle", "fill": "#111111" }));
    let c = course(json!([text(1, 0.0, "#cccccc", 16.0), text(2, 0.0, "var(--pd-text)", 16.0), card, text(3, 400.0, "#ffffff", 16.0)]), json!({}));
    let f = check(&c);
    assert_eq!(f.iter().map(|f| f.rule).collect::<Vec<_>>(), [Rule::Contrast]);
    assert!(f[0].message.contains("“Hello there”"), "{}", f[0].message);
    // Large text needs less.
    let c = course(json!([text(1, 0.0, "#888888", 30.0)]), json!({}));
    assert!(rules(&c).is_empty(), "3.5:1 is enough for large text at AA");
    // AAA asks for more.
    let c = course(json!([text(1, 0.0, "#666666", 16.0)]), json!({ "a11y": { "wcagLevel": "AAA" } }));
    assert_eq!(rules(&c), [Rule::Contrast]);
}

#[test]
fn a_translucent_badge_is_laid_over_what_is_behind_it() {
    // Indigo on a 12% white wash over a near-black slide is 4.2:1: the wash
    // matters, so the text fails where it would pass on the slide itself.
    let badge = |n, color: &str, wash: &str| {
        block(n, 0.0, json!({ "type": "text", "content": { "en": "<p>Security awareness</p>" }, "background": { "kind": "solid", "color": wash },
            "style": { "color": color, "fontSize": 14, "fontWeight": "700" } }))
    };
    let dark = json!({ "theme": { "id": "t", "name": "T", "colors": { "background": "#0F172A", "text": "#ffffff", "primary": "#1d4ed8" } } });
    let c = course(json!([badge(1, "#818CF8", "rgba(255,255,255,0.12)")]), dark.clone());
    assert_eq!(rules(&c), [Rule::Contrast]);
    let c = course(json!([badge(1, "#A5B4FC", "rgba(255,255,255,0.12)")]), dark.clone());
    assert!(rules(&c).is_empty());
    let c = course(json!([badge(1, "#818CF8", "transparent")]), dark);
    assert!(rules(&c).is_empty(), "nothing over the slide: 5.5:1");
}

#[test]
fn small_text_is_flagged_when_the_course_sets_a_minimum() {
    let small = block(1, 0.0, json!({ "type": "text", "content": { "en": "<p>Fine print</p>" }, "style": { "fontSize": 11, "color": "#111111" } }));
    assert!(rules(&course(json!([small.clone()]), json!({}))).is_empty(), "no minimum set");
    assert_eq!(rules(&course(json!([small]), json!({ "a11y": { "minimumFontSize": 14 } }))), [Rule::TextSize]);
}

#[test]
fn controls_need_names_and_videos_captions() {
    let c = course(
        json!([
            block(1, 0.0, json!({ "type": "hotspot" })),
            block(2, 0.0, json!({ "type": "hotspot", "a11y": { "ariaLabel": "Fire exit" } })),
            block(3, 0.0, json!({ "type": "video", "src": "media/v.mp4" })),
        ]),
        json!({}),
    );
    assert_eq!(rules(&c), [Rule::Name, Rule::Captions]);
}

#[test]
fn the_sample_courses_pass_aa() {
    for name in ["workplace-safety", "phishing-awareness", "customer-service"] {
        let path = format!("{}/../../examples/courses/{name}.json", env!("CARGO_MANIFEST_DIR"));
        let c = Course::from_json(&std::fs::read_to_string(path).unwrap()).unwrap();
        let f = check(&c);
        assert!(f.is_empty(), "{name}: {:#?}", f.iter().take(5).collect::<Vec<_>>());
    }
}

#[test]
fn the_player_raises_text_to_the_minimum() {
    let text = |n, size: f64| block(n, 0.0, json!({ "type": "text", "content": { "en": "<p>Hi</p>" }, "style": { "fontSize": size } }));
    let card = block(9, 0.0, json!({ "type": "container", "children": [text(2, 10.0)] }));
    let sizes = |c: &Course| {
        let mut out = Vec::new();
        for b in c.slides().flat_map(|s| s.all_blocks()) {
            if let BlockKind::Text { style, .. } = &b.kind {
                out.push(style.font_size);
            }
        }
        out
    };
    let mut c = course(json!([text(1, 11.0), card, text(3, 20.0)]), json!({}));
    enforce_minimum_text(&mut c);
    assert_eq!(sizes(&c), [11.0, 10.0, 20.0], "no accessibility settings, no change");
    c.a11y = Some(A11yConfig { minimum_font_size: 16.0, ..Default::default() });
    enforce_minimum_text(&mut c);
    assert_eq!(sizes(&c), [16.0, 16.0, 20.0]);
}

#[test]
fn in_a_flow_layout_siblings_do_not_sit_on_each_other() {
    // A list: a dark divider, then a row of text. In a column the layout
    // places them one after another; their stored positions (all the same
    // here) mean nothing, so the text is on the page, not on the divider.
    let rule = block(1, 0.0, json!({ "type": "container", "layout": "free", "fill": "#111111", "children": [] }));
    let text = block(2, 0.0, json!({ "type": "text", "content": { "en": "<p>Two</p>" }, "style": { "color": "#111111", "fontSize": 18 } }));
    let column = |layout: &str| block(3, 0.0, json!({ "type": "container", "layout": layout, "children": [rule.clone(), text.clone()] }));
    assert!(rules(&course(json!([column("column")]), json!({}))).is_empty(), "dark text on the white page");
    // Placed freely, the same blocks do overlap, and the text is on the divider.
    assert_eq!(rules(&course(json!([column("free")]), json!({}))), [Rule::Contrast]);
}

#[test]
fn what_is_behind_text_follows_the_order_the_player_paints_in() {
    let white = |n, x: f64| block(n, x, json!({ "type": "text", "content": { "en": "<p>Hello there</p>" }, "style": { "color": "#ffffff", "fontSize": 16 } }));
    let with = |mut b: Value, extra: Value| {
        b.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        b
    };
    let dark = |n| block(n, 0.0, json!({ "type": "shape", "shape": "rectangle", "fill": "#111111" }));
    let fails = |blocks: Value| rules(&course(blocks, json!({}))).contains(&Rule::Contrast);
    assert!(fails(json!([white(1, 0.0)])), "white on a white slide");
    // A filled text box is read on its own fill.
    assert!(!fails(json!([with(white(1, 0.0), json!({ "fill": "#111111" }))])));
    // Over a picture nobody can say, so nothing is said.
    let photo = block(2, 0.0, json!({ "type": "image", "src": "media/a.png", "alt": { "en": "A photo" } }));
    assert!(!fails(json!([photo, white(1, 0.0)])));
    assert!(fails(json!([white(1, 0.0), photo])), "the picture is drawn after it");
    // A shape inside a group before it, and layer order over list order.
    assert!(!fails(json!([block(2, -20.0, json!({ "type": "group", "children": [with(dark(3), json!({ "position": { "x": 20, "y": 0 } }))] })), white(1, 0.0)])));
    assert!(!fails(json!([with(white(1, 0.0), json!({ "layerOrder": 2 })), with(dark(2), json!({ "layerOrder": 1 }))])));
    // A panel that only shows on a trigger doesn't help text that is always there, only text that comes with it.
    let panel = with(dark(2), json!({ "initialState": "hidden" }));
    assert!(fails(json!([panel, white(1, 0.0)])));
    assert!(!fails(json!([panel, with(white(1, 0.0), json!({ "initialState": "hidden" }))])));
    // Drawn with a picture from the start.
    let tile = json!({ "fill": "#ffffff", "initialState": "photo", "states": [{ "name": "photo", "overrides": { "background": { "kind": "image", "src": "media/a.png" } } }] });
    assert!(!fails(json!([with(white(1, 0.0), tile)])));
}

#[test]
fn a_layer_is_read_on_the_slide_below_it() {
    let white = block(1, 0.0, json!({ "type": "text", "content": { "en": "<p>Hello there</p>" }, "style": { "color": "#ffffff", "fontSize": 16 } }));
    let dark = block(2, 0.0, json!({ "type": "shape", "shape": "rectangle", "fill": "#111111" }));
    let fails = |extra: Value| {
        let mut layer = json!({ "id": "000000aa-0000-4000-8000-000000000000", "name": "L", "blocks": [white] });
        layer.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let mut c = serde_json::to_value(course(json!([dark]), json!({}))).unwrap();
        c["scenes"][0]["slides"][0]["layers"] = json!([layer]);
        rules(&serde_json::from_value(c).unwrap()).contains(&Rule::Contrast)
    };
    assert!(!fails(json!({})), "over the slide's dark shape");
    assert!(fails(json!({ "hideBaseObjects": true })), "the shape is gone and the slide is white");
    assert!(!fails(json!({ "hideBaseObjects": true, "isDialog": true })), "a dimmed slide isn't guessed at");
}

#[test]
fn text_is_read_on_what_the_slides_master_draws() {
    let words = |n, y: f64, color: &str| {
        let mut b = block(n, 0.0, json!({ "type": "text", "content": { "en": "<p>Hello there</p>" }, "style": { "color": color, "fontSize": 16 } }));
        b["position"]["y"] = json!(y);
        b
    };
    let id = "0000000a-0000-4000-8000-000000000000";
    let panel = block(9, 0.0, json!({ "type": "shape", "shape": "rectangle", "fill": "#ffffff" }));
    let masters = json!({ "slideMasters": [{ "id": id, "name": "M", "background": { "color": "#000033" }, "blocks": [panel] }] });
    // White reads on the master's dark background, dark on its white panel.
    let mut c = course(json!([words(1, 400.0, "#ffffff"), words(2, 100.0, "#111111")]), masters);
    assert_eq!(rules(&c), [Rule::Contrast], "white on the theme's white");
    c.scenes[0].slides[0].base.slide_master_id = Some(scormcraft_core::Id::try_from(id).unwrap());
    assert_eq!(rules(&c), []);
}

#[test]
fn a_skin_is_checked_at_its_smallest() {
    let with = |zone: Value, display: Value| {
        let mut next = json!({ "action": "next", "rect": { "x": 0.0, "y": 0.0, "width": 60.0, "height": 60.0 }, "keys": ["PageDown"] });
        next.as_object_mut().unwrap().extend(zone.as_object().unwrap().clone());
        let mut show = json!({ "shows": "title", "rect": { "x": 0.0, "y": 0.0, "width": 60.0, "height": 60.0 }, "color": "#ffffff", "background": "#111111" });
        show.as_object_mut().unwrap().extend(display.as_object().unwrap().clone());
        let mut c = serde_json::to_value(course(json!([]), json!({}))).unwrap();
        // Shown at 0.4 of its size at least.
        c["theme"]["player"] = json!({ "skin": { "name": "S", "art": "media/a.svg", "width": 1600.0, "height": 1000.0,
            "screen": { "x": 200.0, "y": 100.0, "width": 1200.0, "height": 675.0 }, "zones": [next], "displays": [show] } });
        rules(&serde_json::from_value(c).unwrap())
    };
    assert_eq!(with(json!({}), json!({})), []);
    assert_eq!(with(json!({ "rect": { "x": 0.0, "y": 0.0, "width": 90.0, "height": 59.0 } }), json!({})), [Rule::TargetSize]);
    assert_eq!(with(json!({ "keys": ["n", "Space"] }), json!({})), [Rule::CharacterKeys]);
    assert_eq!(with(json!({}), json!({ "background": "#aaaaaa" })), [Rule::Contrast]);
    assert_eq!(with(json!({}), json!({ "shows": "progress", "background": "#dddddd" })), [Rule::PartContrast]);
    assert_eq!(with(json!({}), json!({ "shows": "progress", "background": "#888888" })), []);
}

#[test]
fn text_must_be_read_through_a_skins_filter() {
    let with = |color: &str, size: f64, filter: Value| {
        let text = block(1, 0.0, json!({ "type": "text", "content": { "en": "<p>Hello there</p>" }, "style": { "color": color, "fontSize": size } }));
        let mut c = serde_json::to_value(course(json!([text]), json!({}))).unwrap();
        c["theme"]["player"] = json!({ "skin": { "name": "S", "art": "media/a.svg", "width": 1600.0, "height": 1000.0,
            "screen": { "x": 160.0, "y": 100.0, "width": 1280.0, "height": 720.0 }, "filter": filter,
            "zones": [{ "action": "next", "rect": { "x": 0.0, "y": 0.0, "width": 90.0, "height": 90.0 } }] } });
        let c: Course = serde_json::from_value(c).unwrap();
        assert!(color_problems(&c).is_empty(), "the course's own colours are fine");
        rules(&c)
    };
    let shades = json!({ "shades": ["#000000", "#555555", "#aaaaaa", "#ffffff"] });
    assert_eq!(with("#111111", 20.0, shades.clone()), []);
    // 5.7:1 on white, and still 7.5:1 as the second shade; one more is too light.
    assert_eq!(with("#666666", 20.0, shades), []);
    assert_eq!(with("#666666", 20.0, json!({ "shades": ["#000000", "#aaaaaa", "#ffffff"] })), [Rule::Contrast]);
    assert_eq!(with("#111111", 24.0, json!({ "pixels": 2.0 })), []);
    assert_eq!(with("#111111", 23.0, json!({ "pixels": 2.0 })), [Rule::TextSize]);
    assert_eq!(with("#666666", 20.0, json!({ "scanlines": 0.3 })), []);
}
