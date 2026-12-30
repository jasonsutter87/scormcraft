//! Render a slide to HTML and check what reaches the page.

use std::sync::Arc;

use dioxus::prelude::*;
use scormcraft_core::schema::Course;
use scormcraft_core::Id;
use scormcraft_render::components::{Env, Reflow, Stage, View};
use scormcraft_render::css::BaseUrl;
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
        assert!(scormcraft_render::components::EMBED_CSP.contains(rule), "{rule}");
    }
    assert!(srcdoc.ends_with("&#60;script&#62;parent.steal()&#60;/script&#62;"), "{srcdoc}");
    assert!(!html.contains("scormcraft-block-shape"), "hidden block rendered: {html}");
    assert!(html.contains("scormcraft-block-text"), "{html}");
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
        geo(json!({ "type": "chart", "title": en("Sales"), "series": [{ "label": en("2026") }], "rows": [
            { "label": en("North"), "values": [12.5] }, { "label": en("R&D"), "values": [7] }] }), 34),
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
/// `SCORMCRAFT_BLESS=1` only for an intended rendering change, and review the diff.
#[test]
fn every_block_kind_renders_as_pinned() {
    let mut dom = VirtualDom::new_with_props(
        Harness,
        HarnessProps { course: Arc::new(every_kind_course()), slide: Id::try_from(id(3)).unwrap() },
    );
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom).replace("><", ">\n<");
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/every_block_kind.html");
    if std::env::var_os("SCORMCRAFT_BLESS").is_some() {
        std::fs::write(path, &html).unwrap();
    }
    let want = std::fs::read_to_string(path).expect("fixture missing; run with SCORMCRAFT_BLESS=1");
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
    assert!(render(false, 0.0).contains("scormcraft-block-shape"), "at rest, a later block still shows");
    assert!(!render(true, 0.0).contains("scormcraft-block-shape"), "timed at 0 s, it hasn't appeared yet");
    assert!(render(true, 6000.0).contains("scormcraft-block-shape"), "timed at 6 s, it has");
}

#[test]
fn a_hotspot_is_tinted_in_the_editor_and_invisible_to_learners() {
    let course: Course = serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "Spots" } },
        "scenes": [{ "id": id(2), "name": "S", "slides": [{
            "id": id(3), "name": "One", "type": "content",
            "blocks": [{ "id": id(10), "type": "hotspot", "position": { "x": 0, "y": 0 }, "size": { "width": 50, "height": 50 } }]
        }]}]
    }))
    .unwrap();
    let props = EditingHarnessProps { course: Arc::new(course.clone()), slide: Id::try_from(id(3)).unwrap(), timed: false, at_ms: 0.0 };
    let mut dom = VirtualDom::new_with_props(EditingHarness, props);
    dom.rebuild_in_place();
    let editing = dioxus_ssr::render(&dom);
    assert!(editing.contains("outline:1px dashed") && editing.contains("rgba(37,99,235"), "{editing}");
    let mut dom = VirtualDom::new_with_props(Harness, HarnessProps { course: Arc::new(course), slide: Id::try_from(id(3)).unwrap() });
    dom.rebuild_in_place();
    let playing = dioxus_ssr::render(&dom);
    assert!(playing.contains("aria-label=\"Hotspot\"") && !playing.contains("dashed"), "{playing}");
}

/// A shape with a hover state that recolours and moves it.
fn stateful_course() -> Course {
    serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "States" } },
        "scenes": [{ "id": id(2), "name": "S", "slides": [{
            "id": id(3), "name": "One", "type": "content",
            "blocks": [{ "id": id(10), "type": "shape", "shape": "rectangle", "fill": "#00ff00",
                         "position": { "x": 5, "y": 5 }, "size": { "width": 10, "height": 10 },
                         "states": [{ "name": "hover", "overrides": { "fill": "#ff0000", "x": 40, "opacity": 0.5 } }] }]
        }]}]
    }))
    .unwrap()
}

#[component]
fn StateHarness(state: Option<String>, preview: Option<String>, editing: bool) -> Element {
    let states = state.map(|s| [(Id::try_from(id(10)).unwrap(), s)].into()).unwrap_or_default();
    let view = use_signal(|| View { states, ..View::default() });
    let course = use_signal(|| Arc::new(stateful_course()));
    let shown = use_signal(|| preview.map(|p| (Id::try_from(id(10)).unwrap(), p)));
    use_context_provider(|| scormcraft_render::components::StatePreview(shown));
    use_context_provider(|| Env {
        course,
        assets: BaseUrl("https://cdn.example.com/c1".into()),
        locale: "en".into(),
        view,
        emit: Callback::new(|_| {}),
        editing,
    });
    rsx! { Stage { slide_id: Id::try_from(id(3)).unwrap() } }
}

fn render_state(state: Option<&str>, preview: Option<&str>, editing: bool) -> String {
    let props = StateHarnessProps { state: state.map(String::from), preview: preview.map(String::from), editing };
    let mut dom = VirtualDom::new_with_props(StateHarness, props);
    dom.rebuild_in_place();
    dioxus_ssr::render(&dom)
}

#[test]
fn a_block_in_a_state_is_painted_with_its_overrides() {
    let normal = render_state(None, None, false);
    assert!(normal.contains("left:5px") && normal.contains("#00ff00") && normal.contains("state-normal"), "{normal}");

    let hover = render_state(Some("hover"), None, false);
    assert!(hover.contains("left:40px") && hover.contains("#ff0000") && hover.contains("opacity:0.5"), "{hover}");
    assert!(hover.contains("state-hover") && !hover.contains("#00ff00"), "{hover}");

    // A state the block doesn't define changes nothing but the class.
    let other = render_state(Some("glowing"), None, false);
    assert!(other.contains("left:5px") && other.contains("state-glowing"), "{other}");
}

#[test]
fn the_studio_can_preview_a_state_only_while_editing() {
    let editing = render_state(None, Some("hover"), true);
    assert!(editing.contains("left:40px") && editing.contains("state-hover"), "{editing}");
    let playing = render_state(None, Some("hover"), false);
    assert!(playing.contains("left:5px"), "the player ignores previews: {playing}");
}

/// A slide of things a learner might meet, for the keyboard checks.
fn keyboard_course() -> Course {
    let geo = |mut b: serde_json::Value, n: u32| {
        b["id"] = json!(id(n));
        b["position"] = json!({ "x": 0, "y": 0 });
        b["size"] = json!({ "width": 100, "height": 50 });
        b
    };
    let en = |s: &str| json!({ "en": s });
    serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "Keys" } },
        "scenes": [{ "id": id(2), "name": "S", "slides": [{
            "id": id(3), "name": "One", "type": "content",
            "blocks": [
                geo(json!({ "type": "button", "label": en("Go") }), 10),
                geo(json!({ "type": "hotspot", "shape": "rectangle" }), 11),
                geo(json!({ "type": "hotspot", "shape": "rectangle", "feedback": en("Found it"),
                            "a11y": { "ariaLabel": "The red door" } }), 12),
                geo(json!({ "type": "marker", "label": en("Tip"), "content": en("<p>Body</p>") }), 13),
                geo(json!({ "type": "text", "content": en("<p>Click me</p>") }), 14),
                geo(json!({ "type": "shape", "shape": "star" }), 15),
                geo(json!({ "type": "text", "content": en("<p>Plain</p>") }), 16),
                geo(json!({ "type": "text", "content": en("<p>Ornament</p>"), "a11y": { "decorative": true } }), 17),
                geo(json!({ "type": "button", "label": en("Off"), "initialState": "disabled" }), 18),
                geo(json!({ "type": "video", "src": "https://youtu.be/dQw4w9WgXcQ", "provider": "youtube" }), 19),
            ],
            "triggers": [
                { "id": id(30), "event": { "type": "click", "targetId": id(14) }, "actions": [{ "type": "nextSlide" }] },
                { "id": id(31), "event": { "type": "click", "targetId": id(15) }, "actions": [{ "type": "nextSlide" }] },
                { "id": id(32), "event": { "type": "click", "targetId": id(16) }, "enabled": false, "actions": [{ "type": "nextSlide" }] },
            ]
        }]}]
    }))
    .unwrap()
}

/// The markup of one block, from its `data-id` to the next.
fn block_html(html: &str, n: u32) -> String {
    let start = html.find(&format!("data-id=\"{}\"", id(n))).expect("block rendered");
    let from = html[..start].rfind("<div").unwrap();
    let after = start + "data-id=".len();
    let end = html[after..].find("data-id=").map(|i| after + i).unwrap_or(html.len());
    html[from..end].to_owned()
}

#[test]
fn what_a_learner_can_click_is_reachable_by_keyboard() {
    let mut dom = VirtualDom::new_with_props(
        Harness,
        HarnessProps { course: Arc::new(keyboard_course()), slide: Id::try_from(id(3)).unwrap() },
    );
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);

    // Real controls are real buttons, each with a name.
    let button = block_html(&html, 10);
    assert!(button.contains("<button") && button.contains("type=\"button\"") && button.contains(">Go<"), "{button}");
    let bare = block_html(&html, 11);
    assert!(bare.contains("<button") && bare.contains("aria-label=\"Hotspot\""), "an unnamed hotspot still has a name: {bare}");
    assert!(!bare.contains("rgba(37,99,235"), "a learner never sees a hotspot: {bare}");
    let named = block_html(&html, 12);
    assert!(named.contains("aria-label=\"The red door\""), "the author's label wins: {named}");
    let marker = block_html(&html, 13);
    assert!(marker.contains("<button") && marker.contains("aria-label=\"Tip\"") && marker.contains("aria-expanded=\"false\""), "{marker}");

    // A text block or shape with a click trigger becomes a focusable button.
    let text = block_html(&html, 14);
    assert!(text.contains("tabindex=\"0\"") && text.contains("role=\"button\""), "{text}");
    let shape = block_html(&html, 15);
    assert!(shape.contains("tabindex=\"0\"") && shape.contains("role=\"button\"") && shape.contains("aria-label=\"Clickable shape\""), "{shape}");

    // Nothing else grows a tab stop: no trigger, or a trigger that is off.
    let plain = block_html(&html, 16);
    assert!(!plain.contains("tabindex") && !plain.contains("role=\"button\""), "{plain}");
    assert!(!html.contains("tabindex=\"1") && !html.contains("tabindex=\"2"), "no positive tabindex");

    // Decorative and disabled blocks leave the focus order; others don't.
    assert!(block_html(&html, 17).contains("inert=\"true\""));
    assert!(block_html(&html, 18).contains("inert=\"true\""));
    assert!(!button.contains("inert"), "{button}");

    // A video frame has a title to be named by.
    assert!(block_html(&html, 19).contains("title=\"Video\""));
}

#[test]
fn the_studio_canvas_is_not_in_the_tab_order() {
    let props = EditingHarnessProps { course: Arc::new(keyboard_course()), slide: Id::try_from(id(3)).unwrap(), timed: false, at_ms: 0.0 };
    let mut dom = VirtualDom::new_with_props(EditingHarness, props);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("class=\"scormcraft-stage\"") && html.contains("inert=\"true\""), "{html}");
    // The stage is inert as a whole, so no block grows a tab stop of its own.
    assert!(!html.contains("tabindex"), "{html}");
}

/// A themed course: a palette, an uploaded font, and blocks that use both.
fn themed_course() -> Course {
    serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "Themed" } },
        "theme": { "id": "t", "name": "T",
            "colors": { "accent": "#f4a259", "palette": { "tint": "#fff1e6", "ink": "#101820" } },
            "fonts": { "heading": "Archivo", "body": "Archivo" },
            "pack": { "id": "field-manual", "version": "1.0.0", "colorway": "housing" } },
        "fonts": { "archivo": { "id": id(90), "family": "Archivo", "source": "uploaded",
            "url": "media/archivo.woff2", "weights": ["400", "900"] } },
        "scenes": [{ "id": id(2), "name": "S", "slides": [{
            "id": id(3), "name": "One", "type": "content",
            "background": { "color": "var(--pd-tint)" },
            "blocks": [
                { "id": id(10), "type": "shape", "shape": "rectangle", "fill": "var(--pd-accent)",
                  "border": { "width": 2, "style": "solid", "color": "var(--pd-ink)" },
                  "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } },
                { "id": id(11), "type": "text", "position": { "x": 0, "y": 20 }, "size": { "width": 100, "height": 40 },
                  "content": { "en": "<p>Hi <span style=\"color:var(--pd-accent)\">there</span></p>" },
                  "style": { "color": "var(--pd-ink)", "fontFamily": "var(--pd-font-heading)" } },
                { "id": id(12), "type": "shape", "shape": "star", "background": { "kind": "linear-gradient", "angle": 90,
                    "stops": [{ "color": "var(--pd-accent)", "offset": 0 }, { "color": "var(--pd-tint)", "offset": 1 }] },
                  "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } }
            ]
        }]}]
    }))
    .unwrap()
}

#[test]
fn theme_colours_reach_the_css_and_the_stage_defines_them() {
    let mut dom = VirtualDom::new_with_props(
        Harness,
        HarnessProps { course: Arc::new(themed_course()), slide: Id::try_from(id(3)).unwrap() },
    );
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    // The stage root defines every colour, the palette last so it wins.
    let root = html.split('>').next().unwrap();
    for want in ["--pd-primary:#0066cc;", "--pd-accent:#f4a259;", "--pd-tint:#fff1e6;", "--pd-ink:#101820;", "--pd-text-light:#666666;"] {
        assert!(root.contains(want), "{want} missing from {root}");
    }
    assert!(root.contains("--pd-font-heading:&#34;Archivo&#34;, sans-serif;"), "{root}");
    // A block's own box gets the colours as values: Dioxus wipes a shorthand
    // written with a variable when it updates the style (a themed button lost
    // its fill as soon as the player animated it). Inside the block, and the
    // slide background, they stay references for the browser to resolve.
    assert!(html.contains("background:#f4a259;border:2px solid #101820;"), "shape fill and border: {html}");
    assert!(!html.contains("background:var(--pd-accent);"), "no variable left in a block box: {html}");
    assert!(html.contains("color:var(--pd-ink);"), "text colour: {html}");
    assert!(html.contains("font-family:var(--pd-font-heading);"), "theme font: {html}");
    assert!(html.contains("background:var(--pd-tint);"), "slide background: {html}");
    assert!(html.contains("linear-gradient(90deg, #f4a259 0%, #fff1e6 100%)"), "gradient: {html}");
    // Rich text may use them too: the sanitiser re-checks the value.
    assert!(html.contains(r#"<span style="color:var(--pd-accent)">there</span>"#), "{html}");
    // Nothing is drawn with SVG presentation attributes, where var() would not resolve.
    assert!(!html.contains("fill=\"var(") && !html.contains("stroke=\"var("), "{html}");
}

#[test]
fn uploaded_fonts_are_declared_without_google() {
    let mut dom = VirtualDom::new_with_props(
        Harness,
        HarnessProps { course: Arc::new(themed_course()), slide: Id::try_from(id(3)).unwrap() },
    );
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(
        html.contains(r#"@font-face{font-family:"Archivo";src:url("https://cdn.example.com/c1/media/archivo.woff2") format("woff2");font-weight:400 900;font-style:normal;font-display:swap}"#),
        "{html}"
    );
    assert!(!html.contains("googleapis") && !html.contains("gstatic"), "{html}");
    // A course without uploaded fonts declares none.
    let mut dom = VirtualDom::new_with_props(Harness, HarnessProps { course: Arc::new(course()), slide: Id::try_from(id(3)).unwrap() });
    dom.rebuild_in_place();
    assert!(!dioxus_ssr::render(&dom).contains("@font-face"));
}

#[test]
fn a_bad_theme_reference_is_rejected_before_it_can_render() {
    for bad in ["var(--pd-accent, red)", "var(--x)", "var(--pd-accent);color:red"] {
        let doc = json!({ "id": id(10), "type": "shape", "shape": "star", "fill": bad,
            "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } });
        assert!(serde_json::from_value::<scormcraft_core::schema::Block>(doc).is_err(), "{bad}");
    }
}

/// A fully flow slide: a root column filling the stage, a header row, a
/// card grid with explicit columns and a legacy 12-column grid.
fn flow_course() -> Course {
    let at = json!({ "x": 0, "y": 0 });
    let en = |s: &str| json!({ "en": s });
    let text = |n: u32, s: &str, flow: serde_json::Value| {
        json!({ "id": id(n), "type": "text", "content": en(s), "position": at,
                "size": { "width": 200, "height": 40 }, "flow": flow })
    };
    let card = |n: u32| {
        json!({ "id": id(n), "type": "container", "layout": "column", "gap": 8, "padding": 12,
                "position": at, "size": { "width": 100, "height": 100 },
                "background": { "kind": "solid", "color": "#ffffff" },
                "border": { "width": 1, "radius": 8 }, "shadow": { "blur": 6 }, "clipContent": true,
                "flow": { "width": "fill", "height": "hug" },
                "children": [text(n + 1, "Card", json!({ "width": "fill", "height": "hug" }))] })
    };
    let mut late = text(14, "Late", json!({}));
    late["startSec"] = json!(5);
    let mut wide = card(25);
    wide["colSpan"] = json!(2);
    wide["flow"]["rowSpan"] = json!(2);
    let root = json!({
        "id": id(10), "type": "container", "layout": "column", "gap": 24,
        "paddingSides": { "top": 40, "right": 60, "bottom": 40, "left": 60 },
        "position": at, "size": { "width": 1280, "height": 720 },
        "children": [
            { "id": id(11), "type": "container", "layout": "row", "gap": 16, "align": "center",
              "justify": "space-between", "wrap": true, "position": at, "size": { "width": 100, "height": 60 },
              "flow": { "width": "fill", "height": { "fixed": 60 } },
              "children": [
                text(12, "Title", json!({ "grow": 1, "height": "hug" })),
                text(13, "Step 1", json!({ "width": "hug", "height": "hug", "alignSelf": "end", "minWidth": 80, "maxWidth": 300 })),
                late,
              ] },
            { "id": id(20), "type": "container", "layout": "grid", "rowGap": 20, "columnGap": 10,
              "columns": [{ "fr": 1 }, { "fr": 2 }, { "px": 90 }, "auto"], "align": "stretch",
              "position": at, "size": { "width": 100, "height": 300 },
              "flow": { "width": "fill", "height": "fill", "grow": 1 },
              "children": [card(21), card(23), wide] },
            { "id": id(30), "type": "container", "layout": "grid", "cols": 3, "gutter": 4, "padding": 2,
              "position": at, "size": { "width": 100, "height": 50 },
              "children": [text(31, "Old", json!({}))] },
        ]
    });
    serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "Flow" } },
        "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "One", "type": "content", "blocks": [root] }] }]
    }))
    .unwrap()
}

fn render_flow(timed: bool, at_ms: f64) -> String {
    let props = EditingHarnessProps { course: Arc::new(flow_course()), slide: Id::try_from(id(3)).unwrap(), timed, at_ms };
    let mut dom = VirtualDom::new_with_props(EditingHarness, props);
    dom.rebuild_in_place();
    dioxus_ssr::render(&dom)
}

/// The tag that opens the block with this `data-id`, up to its `style`.
fn open_tag(html: &str, n: u32) -> String {
    let at = html.find(&format!("data-id=\"{}\"", id(n))).expect("block rendered");
    let from = html[..at].rfind("<div").unwrap();
    html[from..].split('>').next().unwrap().to_owned()
}

#[test]
fn flow_containers_become_flex_and_grid() {
    let html = render_flow(false, 0.0);
    let root = open_tag(&html, 10);
    // The root is placed absolutely; the stack rules sit on the same box.
    for part in ["position:absolute;", "display:flex;flex-direction:column;", "gap:24px;", "align-items:flex-start;",
                 "justify-content:flex-start;", "padding:40px 60px 40px 60px;"] {
        assert!(root.contains(part), "{part} missing from {root}");
    }
    let header = open_tag(&html, 11);
    for part in ["position:relative;", "align-self:stretch;", "height:60px;", "flex-direction:row;", "flex-wrap:wrap;",
                 "align-items:center;", "justify-content:space-between;"] {
        assert!(header.contains(part), "{part} missing from {header}");
    }
    assert!(!header.contains("left:") && !header.contains("position:absolute"), "{header}");
    let title = open_tag(&html, 12);
    assert!(title.contains("flex-grow:1;") && title.contains("height:fit-content;") && title.contains("width:200px;"), "{title}");
    let step = open_tag(&html, 13);
    for part in ["width:fit-content;", "align-self:flex-end;", "min-width:80px;", "max-width:300px;"] {
        assert!(step.contains(part), "{part} missing from {step}");
    }
    let grid = open_tag(&html, 20);
    for part in ["display:grid;", "grid-template-columns:minmax(0, 1fr) minmax(0, 2fr) 90px auto;", "gap:16px;",
                 "row-gap:20px;", "column-gap:10px;", "align-items:stretch;"] {
        assert!(grid.contains(part), "{part} missing from {grid}");
    }
    assert!(grid.contains("flex:1 1 0;min-height:0;") && grid.contains("flex-grow:1;"), "{grid}");
    // Explicit columns place children one per cell unless they span.
    assert!(open_tag(&html, 21).contains("grid-column:span 1;"));
    let wide = open_tag(&html, 25);
    assert!(wide.contains("grid-column:span 2;") && wide.contains("grid-row:span 2;"), "{wide}");
    let card = open_tag(&html, 21);
    for part in ["background:#ffffff;", "border:1px solid #000000;border-radius:8px;", "overflow:hidden;", "padding:12px;"] {
        assert!(card.contains(part), "{part} missing from {card}");
    }
    // The older 12-column grid keeps its tracks, and its children fill the row.
    let old = open_tag(&html, 30);
    assert!(old.contains("grid-template-columns:repeat(3, 1fr);gap:4px;") && old.contains("padding:2px;"), "{old}");
    let old_child = open_tag(&html, 31);
    assert!(old_child.contains("grid-column:span 3;") && !old_child.contains("width:200px"), "{old_child}");
}

#[test]
fn flow_children_still_follow_the_timeline() {
    assert!(!render_flow(true, 0.0).contains(&id(14)), "a timed child waits for its start");
    let later = render_flow(true, 6000.0);
    let tag = open_tag(&later, 14);
    assert!(tag.contains("position:relative;") && !tag.contains("position:absolute"), "{tag}");
}

/// Pins the markup of the flow slide. Regenerate with `SCORMCRAFT_BLESS=1` only
/// for an intended rendering change, and review the diff.
#[test]
fn flow_slide_renders_as_pinned() {
    let html = render_flow(false, 0.0).replace("><", ">\n<");
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/flow_slide.html");
    if std::env::var_os("SCORMCRAFT_BLESS").is_some() {
        std::fs::write(path, &html).unwrap();
    }
    let want = std::fs::read_to_string(path).expect("fixture missing; run with SCORMCRAFT_BLESS=1");
    assert!(html == want, "rendering changed; diff against {path}:\n{html}");
}

/// A one-slide course holding `blocks`, and the slide's HTML.
fn render_blocks(blocks: serde_json::Value) -> String {
    let c: Course = serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "SSR" } },
        "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "One", "type": "content", "blocks": blocks,
            "layers": [{ "id": id(5), "name": "Popup", "isDialog": true }] }] }]
    }))
    .unwrap();
    let mut dom = VirtualDom::new_with_props(Harness, HarnessProps { course: Arc::new(c), slide: Id::try_from(id(3)).unwrap() });
    dom.rebuild_in_place();
    dioxus_ssr::render(&dom)
}

#[test]
fn a_video_with_chapters_gets_a_chapter_panel() {
    let at = json!({ "x": 0, "y": 0 });
    let size = json!({ "width": 800, "height": 450 });
    let html = render_blocks(json!([{ "id": id(10), "type": "video", "src": "v.mp4", "position": at, "size": size,
        "chapters": [{ "atSec": 0.0, "title": "Why it matters" }, { "atSec": 75.0, "title": "Three ways" }] }]));
    assert!(html.contains("Chapters and transcript"), "{html}");
    assert!(html.contains("Why it matters") && html.contains("1:15"), "{html}");
    // The video keeps its own controls.
    assert!(html.contains("<video") && html.contains("controls"), "{html}");

    // Without chapters or captions it stays a plain video.
    let plain = render_blocks(json!([{ "id": id(10), "type": "video", "src": "v.mp4", "position": at, "size": size }]));
    assert!(!plain.contains("Chapters and transcript"), "{plain}");
}

#[test]
fn audio_on_the_canvas_is_a_player_with_a_transcript_only_when_it_has_captions() {
    let at = json!({ "x": 0, "y": 0 });
    let size = json!({ "width": 900, "height": 300 });
    let html = render_blocks(json!([{ "id": id(10), "type": "audio", "src": "a.mp3", "showOnCanvas": true, "position": at, "size": size,
        "captions": { "en": "captions/a.en.vtt" } }]));
    assert!(html.contains("Audio player") && html.contains("Back 10 seconds") && html.contains(r#"aria-label="Transcript""#), "{html}");
    assert!(html.contains("https://cdn.example.com/c1/captions/a.en.vtt"), "{html}");
    let bare = render_blocks(json!([{ "id": id(10), "type": "audio", "src": "a.mp3", "showOnCanvas": true, "position": at, "size": size }]));
    assert!(bare.contains("Audio player") && !bare.contains(r#"aria-label="Transcript""#), "{bare}");
    // Off the canvas it is a hidden element and nothing more.
    let hidden = render_blocks(json!([{ "id": id(10), "type": "audio", "src": "a.mp3", "position": at, "size": size }]));
    assert!(hidden.contains("display:none") && !hidden.contains("Audio player"), "{hidden}");
}

#[test]
fn a_dialog_layer_gets_a_close_button_unless_the_course_closes_it() {
    // render_blocks has no triggers and the layer is shown only when the view says so.
    let c = |triggers: serde_json::Value| -> Course {
        serde_json::from_value(json!({
            "id": id(1), "metadata": { "title": { "en": "SSR" } },
            "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "One", "type": "content",
                "layers": [{ "id": id(5), "name": "Popup", "isDialog": true }], "triggers": triggers }] }]
        }))
        .unwrap()
    };
    let html = |course: Course| {
        #[component]
        fn Shown(course: Arc<Course>) -> Element {
            let view = use_signal(|| View { layers: vec![Id::try_from(id(5)).unwrap()], ..Default::default() });
            let course = use_signal(|| course.clone());
            use_context_provider(|| Env {
                course,
                assets: BaseUrl(String::new()),
                locale: "en".into(),
                view,
                emit: Callback::new(|_| {}),
                editing: false,
            });
            rsx! { Stage { slide_id: Id::try_from(id(3)).unwrap() } }
        }
        let mut dom = VirtualDom::new_with_props(Shown, ShownProps { course: Arc::new(course) });
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    };
    let open = html(c(json!([])));
    assert!(open.contains(r#"role="dialog""#) && open.contains(r#"aria-modal="true""#) && open.contains("scormcraft-layer-close"), "{open}");
    // Slide and layer each stack their own objects, so the slide's never
    // show through the layer.
    assert_eq!(open.matches("isolation:isolate").count(), 2, "{open}");
    let own = html(c(json!([{ "id": id(6), "event": { "type": "slideStart" }, "actions": [{ "type": "hideLayer", "layerId": id(5) }] }])));
    assert!(own.contains(r#"role="dialog""#) && !own.contains("scormcraft-layer-close"), "{own}");
    // A question waits behind its feedback, so that can always be closed too.
    let feedback = |triggers: serde_json::Value| {
        let mut c = serde_json::to_value(c(triggers)).unwrap();
        let slide = &mut c["scenes"][0]["slides"][0];
        slide["type"] = json!("quiz");
        slide["question"] = json!({ "id": id(30), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true, "feedback": { "correctLayer": id(5) } });
        slide["layers"][0]["isDialog"] = json!(false);
        slide["layers"][0]["blocks"] = json!([{ "id": id(31), "type": "button", "label": { "en": "On" }, "position": { "x": 0, "y": 0 }, "size": { "width": 90, "height": 40 } }]);
        html(serde_json::from_value(c).unwrap())
    };
    assert!(feedback(json!([])).contains("scormcraft-layer-close"));
    let goes = json!([{ "id": id(6), "event": { "type": "click", "targetId": id(31) }, "actions": [{ "type": "nextSlide" }] }]);
    assert!(!feedback(goes).contains("scormcraft-layer-close"));
}

#[component]
fn PhoneHarness(course: Arc<Course>, slide: Id) -> Element {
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
    use_context_provider(|| Reflow { width: 480.0, min_height: 800.0 });
    rsx! { Stage { slide_id: slide } }
}

fn render_phone(course: Course) -> String {
    let props = PhoneHarnessProps { course: Arc::new(course), slide: Id::try_from(id(3)).unwrap() };
    let mut dom = VirtualDom::new_with_props(PhoneHarness, props);
    dom.rebuild_in_place();
    dioxus_ssr::render(&dom)
}

#[test]
fn a_reflowed_flow_slide_is_a_phone_wide_page() {
    let html = render_phone(flow_course());
    let stage = html[html.find("scormcraft-stage").unwrap()..].split('>').next().unwrap().to_owned();
    assert!(stage.contains("width:480px;min-height:800px;") && !stage.contains("height:720px"), "{stage}");

    // The root fills the width and grows; its padding is capped for the phone.
    let root = open_tag(&html, 10);
    for part in [scormcraft_render::flow::REFLOW_ROOT_CSS, "flex-direction:column;", "gap:24px;", "padding:24px 24px 24px 24px;"] {
        assert!(root.contains(part), "{part} missing from {root}");
    }
    assert!(!root.contains("position:absolute"), "{root}");

    // A row that wraps keeps its items side by side.
    let header = open_tag(&html, 11);
    assert!(header.contains("flex-direction:row;") && header.contains("flex-wrap:wrap;"), "{header}");

    // Grids become one column, whatever their columns or spans were.
    for n in [20, 30] {
        let grid = open_tag(&html, n);
        assert!(grid.contains("grid-template-columns:minmax(0, 1fr);"), "{grid}");
    }
    for n in [21, 25, 31] {
        let cell = open_tag(&html, n);
        assert!(cell.contains("width:100%;") && cell.contains("grid-column:1 / -1;") && !cell.contains("span"), "{cell}");
    }
    // A card grows to fit its text instead of keeping a fixed height.
    let card = open_tag(&html, 21);
    assert!(card.contains("height:fit-content;") && !card.contains("height:100px"), "{card}");
}

#[test]
fn a_reflowed_row_that_does_not_wrap_stacks() {
    let at = json!({ "x": 0, "y": 0 });
    let text = |n: u32| json!({ "id": id(n), "type": "text", "content": { "en": "Side" }, "position": at, "size": { "width": 500, "height": 200 } });
    let picture = json!({ "id": id(14), "type": "shape", "shape": "rectangle", "position": at, "size": { "width": 300, "height": 120 } });
    let badge = json!({ "id": id(15), "type": "text", "content": { "en": "1" }, "position": at, "size": { "width": 52, "height": 52 },
                        "flow": { "width": { "fixed": 52 }, "height": { "fixed": 52 } } });
    let course: Course = serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "Row" } },
        "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "One", "type": "content", "blocks": [
            { "id": id(10), "type": "container", "layout": "column", "position": at, "size": { "width": 1280, "height": 720 },
              "children": [{ "id": id(11), "type": "container", "layout": "row", "gap": 48, "position": at,
                             "size": { "width": 1200, "height": 300 }, "children": [text(12), text(13), picture, badge] }] },
            { "id": id(20), "type": "shape", "shape": "circle", "position": { "x": 900, "y": 400 }, "size": { "width": 200, "height": 200 } }
        ] }] }]
    }))
    .unwrap();
    let slide = course.slides().next().unwrap().clone();
    assert!(scormcraft_render::flow::reflows(&slide));

    let html = render_phone(course);
    let row = open_tag(&html, 11);
    for part in ["flex-direction:column;", "align-items:stretch;", "gap:24px;"] {
        assert!(row.contains(part), "{part} missing from {row}");
    }
    // A fixed width is kept but never wider than the phone; text grows to fit.
    for n in [12, 13] {
        let side = open_tag(&html, n);
        assert!(side.contains("max-width:100%;") && side.contains("width:500px;") && side.contains("height:auto;"), "{side}");
    }
    // A badge whose height is fixed keeps it, so it stays round.
    assert!(open_tag(&html, 15).contains("width:52px;") && open_tag(&html, 15).contains("height:52px;"), "{}", open_tag(&html, 15));
    // A picture keeps its height; a freely placed block keeps its stage geometry.
    assert!(open_tag(&html, 14).contains("height:120px;"), "{}", open_tag(&html, 14));
    assert!(open_tag(&html, 20).contains("position:absolute;left:900px;top:400px;"), "{}", open_tag(&html, 20));
}

#[test]
fn only_a_slide_with_a_flow_root_reflows() {
    let free: Course = serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "Free" } },
        "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "One", "type": "content", "blocks": [
            { "id": id(10), "type": "container", "layout": "column", "position": { "x": 40, "y": 40 }, "size": { "width": 400, "height": 300 } },
            { "id": id(11), "type": "text", "content": { "en": "Hi" }, "position": { "x": 0, "y": 0 }, "size": { "width": 400, "height": 30 } }
        ] }] }]
    }))
    .unwrap();
    assert!(!scormcraft_render::flow::reflows(free.slides().next().unwrap()));
    assert!(scormcraft_render::flow::reflows(flow_course().slides().next().unwrap()));
}

#[test]
fn reduced_motion_fades_instead_of_moving() {
    use scormcraft_core::schema::{Block, Timeline};
    use scormcraft_render::motion::{frame, frame_with};
    let block: Block = serde_json::from_value(serde_json::json!({
        "id": "00000001-0000-4000-8000-000000000000", "type": "shape", "shape": "rectangle",
        "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 }
    }))
    .unwrap();
    let timeline: Timeline = serde_json::from_value(serde_json::json!({ "entries": [
        { "objectId": "00000001-0000-4000-8000-000000000000", "startTime": 0, "duration": 1000, "animation": "slideLeft", "easing": "linear" },
        { "objectId": "00000001-0000-4000-8000-000000000000", "startTime": 1000, "duration": 1000, "animation": "shake" }
    ]}))
    .unwrap();
    let moving = frame(&block, Some(&timeline), 500.0);
    assert!(!moving.transform.is_empty(), "it slides in normally");
    let still = frame_with(&block, Some(&timeline), 500.0, true);
    assert!(still.transform.is_empty(), "no movement: {:?}", still.transform);
    assert_eq!(still.opacity, Some(0.5), "but it still comes in, as a fade");
    assert!(frame_with(&block, Some(&timeline), 1500.0, true).transform.is_empty(), "no shake");
}

// A course that holds components in a loop, or that fans out, is drawn
// without the parts it can't afford, and quickly.
fn component_course(widths: &[u32], instances: u32, cyclic: bool) -> Course {
    let at = json!({ "x": 0, "y": 0 });
    let size = json!({ "width": 10, "height": 10 });
    let mut next = 100_000u32;
    let mut inst = |of: u32| {
        next += 1;
        json!({ "id": id(next), "type": "component-instance", "componentId": id(of), "position": at, "size": size })
    };
    let mut comps = vec![json!({ "id": id(3000), "name": "L0", "blocks": [
        { "id": id(90), "type": "text", "position": at, "size": size, "content": { "en": "leaf" } }] })];
    for (n, w) in widths.iter().enumerate() {
        let blocks: Vec<_> = (0..*w).map(|_| inst(3000 + n as u32)).collect();
        comps.push(json!({ "id": id(3001 + n as u32), "name": format!("L{}", n + 1), "blocks": blocks }));
    }
    if cyclic {
        comps[0]["blocks"] = json!([inst(3000)]);
    }
    let top = 3000 + widths.len() as u32;
    let blocks: Vec<_> = (0..instances).map(|_| inst(top)).collect();
    Course::decode(json!({
        "id": id(1), "metadata": { "title": { "en": "C" } }, "components": comps,
        "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "One", "type": "content", "blocks": blocks }] }]
    }))
    .unwrap()
}

fn render(course: Course) -> (String, std::time::Duration) {
    let start = std::time::Instant::now();
    let mut dom =
        VirtualDom::new_with_props(Harness, HarnessProps { course: Arc::new(course), slide: Id::try_from(id(3)).unwrap() });
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    (html, start.elapsed())
}

#[test]
fn a_component_in_a_loop_is_not_drawn() {
    let (html, took) = render(component_course(&[], 1, true));
    assert!(took.as_secs() < 5, "{took:?}");
    assert!(!html.contains("leaf"));
    let (html, took) = render(component_course(&[1, 1], 3, true));
    assert!(took.as_secs() < 5, "{took:?}");
    assert!(!html.contains("leaf"));
}

#[test]
fn a_fan_out_past_the_budget_is_not_expanded() {
    // 50 x 50 x 50 leaves under 50 instances: 125,000 texts if it were drawn.
    let (html, took) = render(component_course(&[50, 50, 50], 50, false));
    assert!(took.as_secs() < 5, "{took:?}");
    assert!(html.matches("leaf").count() == 0, "nothing past the budget is drawn");
    // Each component alone is fine but the slide's 50 of them are not: the
    // slide is drawn without instances.
    let (html, took) = render(component_course(&[40, 40], 50, false));
    assert!(took.as_secs() < 5, "{took:?}");
    assert!(html.matches("leaf").count() == 0);
}

#[test]
fn ordinary_components_are_drawn() {
    let (html, _) = render(component_course(&[3], 4, false));
    assert_eq!(html.matches("leaf").count(), 12);
}

#[component]
fn Arabic(course: Arc<Course>, slide: Id, locale: String) -> Element {
    let view = use_signal(View::default);
    let course = use_signal(|| course.clone());
    use_context_provider(|| Env {
        course,
        assets: BaseUrl("https://cdn.example.com/c1".into()),
        locale,
        view,
        emit: Callback::new(|_| {}),
        editing: false,
    });
    rsx! { Stage { slide_id: slide } }
}

#[test]
fn text_in_a_right_to_left_language_reads_from_the_right() {
    let draw = |locale: &str| {
        let mut dom = VirtualDom::new_with_props(Arabic, ArabicProps { course: Arc::new(course()), slide: Id::try_from(id(3)).unwrap(), locale: locale.into() });
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    };
    assert!(draw("ar").contains(r#"dir="rtl""#));
    assert!(draw("he-IL").contains(r#"dir="rtl""#));
    assert!(!draw("en").contains("dir="), "a left-to-right course is drawn as before");
}

#[test]
fn a_360_picture_is_there_flat_with_its_text_until_the_view_is_painted() {
    let mut c = serde_json::to_value(course()).unwrap();
    let blocks = &mut c["scenes"][0]["slides"][0]["blocks"];
    blocks[1]["panorama"] = json!({ "yaw": 90, "pins": [{ "blockId": id(13), "yaw": 0, "pitch": 0 }] });
    let c: Course = serde_json::from_value(c).unwrap();
    let mut dom = VirtualDom::new_with_props(Harness, HarnessProps { course: Arc::new(c), slide: Id::try_from(id(3)).unwrap() });
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains(r#"alt="A cat""#) && html.contains("media/cat.png"), "{html}");
    let canvas = html.split("<canvas").nth(1).expect("the view");
    assert!(canvas.contains("visibility:hidden"), "{canvas}");
    assert!(!html.contains("Look left"), "no buttons for what isn't there");
}
