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
    assert!(iframe.contains(r#"sandbox="allow-scripts allow-forms allow-popups""#), "{iframe}");
    assert!(!iframe.contains("allow-same-origin"), "{iframe}");
    assert!(!html.contains("podium-block-shape"), "hidden block rendered: {html}");
    assert!(html.contains("podium-block-text"), "{html}");
}
