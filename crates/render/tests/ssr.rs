//! Render a slide to HTML and check what reaches the page.

use std::sync::Arc;

use dioxus::prelude::*;
use podium_core::schema::Course;
use podium_core::Id;
use podium_render::components::{Env, Stage, View};
use podium_render::css::BaseUrl;
use serde_json::json;

fn id(n: u32) -> String {
    format!("{n:08x}-0000-4000-8000-000000000000")
}

fn course() -> Course {
    let at = json!({ "x": 0, "y": 0 });
    let size = json!({ "width": 100, "height": 50 });
    serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "SSR" } },
        "scenes": [{ "id": id(2), "name": "S", "slides": [{
            "id": id(3), "name": "One", "type": "content",
            "blocks": [
                { "id": id(10), "type": "text", "position": at, "size": size,
                  "content": { "en": "<p>Hello <b>world</b><script>alert(1)</script></p>" } },
                { "id": id(11), "type": "image", "src": "media/cat.png", "alt": { "en": "A cat" },
                  "position": at, "size": size },
                { "id": id(12), "type": "embed", "html": "<script>parent.steal()</script>",
                  "position": at, "size": size },
                { "id": id(13), "type": "shape", "shape": "star", "position": at, "size": size, "visible": false }
            ]
        }]}]
    }))
    .unwrap()
}

#[component]
fn Harness(course: Arc<Course>, slide: Id) -> Element {
    let view = use_signal(View::default);
    let course = use_signal(|| course.clone());
    use_context_provider(|| Env {
        course,
        assets: BaseUrl("https://cdn.example.com/c1".into()),
        locale: "en".into(),
        view,
        emit: Callback::new(|_| {}),
        editing: false,
    });
    rsx! { Stage { slide_id: slide } }
}

#[test]
fn renders_safely() {
    let mut dom = VirtualDom::new_with_props(
        Harness,
        HarnessProps { course: Arc::new(course()), slide: Id::try_from(id(3)).unwrap() },
    );
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);

    assert!(html.contains("Hello <b>world</b>"), "{html}");
    assert!(!html.contains("<script>alert"), "text script survived: {html}");
    assert!(html.contains(r#"src="https://cdn.example.com/c1/media/cat.png""#), "{html}");
    assert!(html.contains(r#"alt="A cat""#), "{html}");
    let iframe = html.split("<iframe").nth(1).expect("embed iframe");
    assert!(iframe.contains(r#"sandbox="allow-scripts allow-popups""#), "{iframe}");
    assert!(!iframe.contains("allow-same-origin") && !iframe.contains("allow-forms"), "{iframe}");
    // The embed's own policy comes first, before any author markup.
    let srcdoc = iframe.split("srcdoc=\"").nth(1).expect("srcdoc").split('"').next().unwrap();
    assert!(srcdoc.starts_with("&#60;meta http-equiv=&#34;Content-Security-Policy&#34;"), "{srcdoc}");
    for rule in ["connect-src 'none'", "form-action 'none'", "base-uri 'none'", "default-src 'none'"] {
        assert!(podium_render::components::EMBED_CSP.contains(rule), "{rule}");
    }
    assert!(srcdoc.ends_with("&#60;script&#62;parent.steal()&#60;/script&#62;"), "{srcdoc}");
    assert!(!html.contains("podium-block-shape"), "hidden block rendered: {html}");
    assert!(html.contains("podium-block-text"), "{html}");
}

/// One block of every kind (and the variants `BlockContent` branches on:
/// provider video, grid and stacked containers), on one slide.
fn every_kind_course() -> Course {
    let geo = |mut b: serde_json::Value, n: u32| {
        b["id"] = json!(id(n));
        b["position"] = json!({ "x": n, "y": n });
        b["size"] = json!({ "width": 120, "height": 60 });
        b
    };
    let en = |s: &str| json!({ "en": s });
    let child = |n: u32| geo(json!({ "type": "shape", "shape": "circle" }), n);
    let mut spanned = child(44);
    spanned["colSpan"] = json!(2);
    let blocks = vec![
        geo(json!({ "type": "text", "content": en("<p>Hi</p>"), "style": { "fontSize": 20 } }), 10),
        geo(json!({ "type": "image", "src": "media/a.png", "alt": en("A & B"), "fit": "contain",
                    "filter": { "brightness": 1.2, "blendMode": "multiply" } }), 11),
        geo(json!({ "type": "video", "src": "media/v.mp4", "autoplay": true, "captions": { "en": "media/v.vtt" } }), 12),
        geo(json!({ "type": "video", "src": "https://youtu.be/dQw4w9WgXcQ", "provider": "youtube" }), 13),
        geo(json!({ "type": "audio", "src": "media/a.mp3", "autoplay": true }), 14),
        geo(json!({ "type": "audio", "src": "media/b.mp3", "showOnCanvas": true }), 15),
        geo(json!({ "type": "shape", "shape": "triangle" }), 16),
        geo(json!({ "type": "button", "label": en("Go <b>on</b>") }), 17),
        geo(json!({ "type": "button", "label": en("Styled"), "style": { "fontSize": 12, "color": "#ff0000" } }), 18),
        geo(json!({ "type": "hotspot", "shape": "circle", "feedback": en("Found") }), 19),
        geo(json!({ "type": "embed", "html": "<i>e</i>" }), 20),
        geo(json!({ "type": "slider", "min": 1, "max": 9, "step": 2, "defaultValue": 3, "label": en("Volume"), "showValue": false }), 21),
        geo(json!({ "type": "dial", "max": 90, "defaultValue": 45 }), 22),
        geo(json!({ "type": "marker", "label": en("Tip"), "content": en("<p>Body</p>") }), 23),
        geo(json!({ "type": "scroll-panel", "innerBlocks": [child(40)], "scrollDirection": "horizontal", "showScrollbar": false }), 24),
        geo(json!({ "type": "character", "characterId": id(90), "pose": "standing" }), 25),
        geo(json!({ "type": "svg", "src": "", "markup": "<svg a=\"1\"/>" }), 26),
        geo(json!({ "type": "svg", "src": "media/s.svg" }), 27),
        geo(json!({ "type": "group", "children": [child(41), child(42)] }), 28),
        geo(json!({ "type": "component-instance", "componentId": id(91) }), 29),
        geo(json!({ "type": "container", "layout": "grid", "cols": 3, "gutter": 4, "padding": 2,
                    "children": [child(43), spanned] }), 30),
        geo(json!({ "type": "container", "children": [child(45)] }), 31),
        geo(json!({ "type": "template-instance", "templateId": "hero", "templateVersion": "1.0.0",
                    "slots": { "a": child(46), "b": [child(47), child(48)] } }), 32),
    ];
    serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "Kinds" } },
        "components": [{ "id": id(91), "name": "C", "width": 240, "height": 120, "blocks": [child(49)] }],
        "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "One", "type": "content", "blocks": blocks }] }]
    }))
    .unwrap()
}

/// Pins the markup of every block kind. Regenerate the fixture with
/// `PODIUM_BLESS=1` only for an intended rendering change, and review the diff.
#[test]
fn every_block_kind_renders_as_pinned() {
    let mut dom = VirtualDom::new_with_props(
        Harness,
        HarnessProps { course: Arc::new(every_kind_course()), slide: Id::try_from(id(3)).unwrap() },
    );
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom).replace("><", ">\n<");
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/every_block_kind.html");
    if std::env::var_os("PODIUM_BLESS").is_some() {
        std::fs::write(path, &html).unwrap();
    }
    let want = std::fs::read_to_string(path).expect("fixture missing; run with PODIUM_BLESS=1");
    assert!(html == want, "rendering changed; diff against {path}:\n{html}");
}

/// The studio canvas: every block at rest, or the slide at a moment.
#[component]
fn EditingHarness(course: Arc<Course>, slide: Id, timed: bool, at_ms: f64) -> Element {
    let view = use_signal(|| View { slide_ms: at_ms, timed, ..View::default() });
    let course = use_signal(|| course.clone());
    use_context_provider(|| Env {
        course,
        assets: BaseUrl("https://cdn.example.com/c1".into()),
        locale: "en".into(),
        view,
        emit: Callback::new(|_| {}),
        editing: true,
    });
    rsx! { Stage { slide_id: slide } }
}

#[test]
fn editing_shows_every_block_unless_timed() {
    let course: Course = serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "Timed" } },
        "scenes": [{ "id": id(2), "name": "S", "slides": [{
            "id": id(3), "name": "One", "type": "content",
            "blocks": [{ "id": id(10), "type": "shape", "shape": "star", "startSec": 5,
                         "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } }]
        }]}]
    }))
    .unwrap();
    let render = |timed: bool, at_ms: f64| {
        let props = EditingHarnessProps { course: Arc::new(course.clone()), slide: Id::try_from(id(3)).unwrap(), timed, at_ms };
        let mut dom = VirtualDom::new_with_props(EditingHarness, props);
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    };
    assert!(render(false, 0.0).contains("podium-block-shape"), "at rest, a later block still shows");
    assert!(!render(true, 0.0).contains("podium-block-shape"), "timed at 0 s, it hasn't appeared yet");
    assert!(render(true, 6000.0).contains("podium-block-shape"), "timed at 6 s, it has");
}
