//! Story View: the whole course as a map. Every scene is a rounded card
//! holding its slides as live thumbnails; arrows show where learners go
//! next, and where triggers send them. Pan by dragging the background or
//! scrolling, zoom with the buttons or ⌘-scroll. Double-click a slide to
//! open it in the editor; drag slides to reorder them or move them to
//! another scene; right-click for commands.
//!
//! What the arrows mean and which slides get a warning is worked out in
//! [`graph`]; where things sit is [`layout`]; the edits it makes are in
//! [`ops`]. This file only draws and handles the pointer.

mod graph;
mod layout;
mod ops;

use std::collections::HashMap;
use std::sync::Arc;

use dioxus::prelude::*;
use scormcraft_core::schema::expand::Expansion;
use scormcraft_core::schema::{Course, Scene, Slide, SlideKind};
use scormcraft_core::Id;
use scormcraft_edit::Op;
use scormcraft_render::components::{Env, Stage, View};
use scormcraft_render::css::BaseUrl;

use self::graph::{analyze, Edge, EdgeKind};
use self::layout::{connect, fit, zoom_at, Layout, Metrics, Rect};
use super::a11y;
use super::actions::{self, Layout as NewSlideLayout};
use super::icons::Icon;
use super::thumbnails::{add_scene, is_heavy, RenameField, DRAWN_AT_FIRST};
use super::ui::Ui;
use super::Doc;
use crate::i18n::tr;
use crate::trf;

/// Height of the header over the map, in screen pixels.
const HEADER_H: f64 = 52.0;
/// Space kept around the map when fitting it to the window.
const FIT_MARGIN: f64 = 40.0;
/// One zoom button press.
/// Slides narrower than this on screen are not drawn, only framed.
const MIN_DRAW_WIDTH: f64 = 130.0;

/// Whether the map is zoomed in far enough for slides to be drawn.
#[derive(Clone, Copy)]
struct Legible(Memo<bool>);

const ZOOM_STEP: f64 = 1.25;
/// Scroll distance to zoom by a factor of e, with ⌘ held.
const ZOOM_PER_SCROLL: f64 = 400.0;

/// What a context menu or an inline rename is about.
#[derive(Debug, Clone, PartialEq)]
enum Target {
    Slide(Id),
    Scene(Id),
}

/// The open context menu: what it is for and where it is on screen.
type MenuState = Option<(Target, f64, f64)>;

/// Where the pointer was and what the pan was when a background drag began.
type PanStart = ((f64, f64), (f64, f64));

fn map_layout(course: &Course) -> Layout {
    let stage = course.stage_size;
    let metrics = Metrics::for_aspect(stage.width as f64 / stage.height.max(1) as f64);
    layout::layout(&course.scenes.iter().map(|s| s.slides.len()).collect::<Vec<_>>(), &metrics)
}

fn metrics_of(course: &Course) -> Metrics {
    let stage = course.stage_size;
    Metrics::for_aspect(stage.width as f64 / stage.height.max(1) as f64)
}

#[component]
pub fn StoryView() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let tenant = doc.tenant.read().clone();
    // Thumbnails show slides at rest, whatever the canvas is doing.
    let view = use_signal(View::default);
    use_context_provider(|| Env {
        course: doc.course,
        assets: BaseUrl(crate::api::media_base(&tenant)),
        locale: doc.course.peek().metadata.language.to_string(),
        view,
        emit: Callback::new(|_| {}),
        editing: true,
    });
    // What each component expands to, worked out once for every slide drawn.
    let course_signal = doc.course;
    let sizes = use_memo(move || Arc::new(Expansion::of(&course_signal.read())));
    use_context_provider(move || sizes);
    let mut pan = use_signal(|| (FIT_MARGIN, FIT_MARGIN));
    let mut zoom = use_signal(|| 1.0f64);
    // Zoomed out so far that a slide is a few pixels wide, nothing is drawn in
    // it. Only this flag, not the zoom itself, reaches the slides.
    let legible = use_memo(move || zoom() * metrics_of(&course_signal.read()).thumb_w >= MIN_DRAW_WIDTH);
    use_context_provider(move || Legible(legible));
    let mut size = use_signal(|| (0.0f64, 0.0f64));
    let mut fitted = use_signal(|| false);
    let mut panning = use_signal(|| None::<PanStart>);
    let dragging = use_signal(|| None::<Id>);
    let mut menu = use_signal(|| None::<(Target, f64, f64)>);
    let renaming = use_signal(|| None::<Target>);
    let mut show_flow = use_signal(|| true);
    let dom_id = use_hook(|| a11y::next_id("story"));
    a11y::use_return_focus();

    let course = doc.course.read().clone();
    let map = map_layout(&course);
    let (slides, scenes) = (course.slides().count(), course.scenes.len());
    let content = (map.width, map.height);
    let percent = (zoom() * 100.0).round() as u32;

    let mut fit_now = move |content: (f64, f64)| {
        let (z, p) = fit(content, size(), FIT_MARGIN);
        zoom.set(z);
        pan.set(p);
    };
    let mut zoom_by = move |factor: f64, anchor: (f64, f64)| {
        let (z, p) = zoom_at(zoom(), pan(), factor, anchor);
        zoom.set(z);
        pan.set(p);
    };

    rsx! {
        div {
            id: "{dom_id}",
            class: "story",
            role: "region",
            "aria-label": tr("Story View"),
            // Focus lives inside, so Escape reaches the editor's shortcuts
            // wherever on the map the learner last clicked. Tab stays on the
            // map: the editor underneath is not reachable until it closes.
            tabindex: "-1",
            onmounted: {
                let dom_id = dom_id.clone();
                move |e| {
                    a11y::trap_focus(&dom_id);
                    spawn(async move { let _ = e.set_focus(true).await; });
                }
            },
            header { class: "story-head", style: "height:{HEADER_H}px;",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| ui.story.set(false),
                    Icon { name: "arrow-left" }
                    span { {tr("Back to slide")} }
                }
                strong { class: "story-title", {tr("Story View")} }
                span { class: "story-count", {trf!("{scenes} scenes · {slides} slides", scenes = scenes, slides = slides)} }
                span { class: "studio-spacer" }
                Legend {}
                label { class: "story-flow-toggle", title: tr("Arrows between each slide and the next"),
                    input { r#type: "checkbox", checked: show_flow(), onchange: move |e| show_flow.set(e.checked()) }
                    span { {tr("Slide order")} }
                }
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| add_scene(doc),
                    Icon { name: "add" }
                    span { {tr("Scene")} }
                }
                span { class: "story-zoom",
                    button { r#type: "button", "aria-label": tr("Zoom out"), onclick: move |_| { let (w, h) = size(); zoom_by(1.0 / ZOOM_STEP, (w / 2.0, h / 2.0)) }, "−" }
                    span { class: "story-percent", "{percent}%" }
                    button { r#type: "button", "aria-label": tr("Zoom in"), onclick: move |_| { let (w, h) = size(); zoom_by(ZOOM_STEP, (w / 2.0, h / 2.0)) }, "+" }
                    button { r#type: "button", class: "tool", title: tr("Fit everything"), "aria-label": tr("Fit everything"), onclick: move |_| fit_now(content),
                        Icon { name: "fit", size: 18 }
                    }
                }
            }
            div {
                class: if panning().is_some() { "story-view panning" } else { "story-view" },
                style: "top:{HEADER_H}px;",
                onresize: move |e| {
                    if let Ok(s) = e.get_content_box_size() {
                        size.set((s.width, s.height));
                        if !fitted() {
                            fitted.set(true);
                            let (z, p) = fit(content, (s.width, s.height), FIT_MARGIN);
                            zoom.set(z);
                            pan.set(p);
                        }
                    }
                },
                onpointerdown: move |e: PointerEvent| {
                    menu.set(None);
                    let p = e.client_coordinates();
                    panning.set(Some(((p.x, p.y), pan())));
                },
                onpointermove: move |e: PointerEvent| {
                    if let Some((start, from)) = panning() {
                        let p = e.client_coordinates();
                        pan.set((from.0 + p.x - start.0, from.1 + p.y - start.1));
                    }
                },
                onpointerup: move |_| panning.set(None),
                onpointerleave: move |_| panning.set(None),
                onwheel: move |e: WheelEvent| {
                    e.prevent_default();
                    let d = e.delta().strip_units();
                    if e.modifiers().meta() || e.modifiers().ctrl() {
                        let p = e.client_coordinates();
                        zoom_by((-d.y / ZOOM_PER_SCROLL).exp(), (p.x, p.y - HEADER_H));
                    } else {
                        let (x, y) = pan();
                        pan.set((x - d.x, y - d.y));
                    }
                },
                div {
                    class: "story-world",
                    style: "width:{map.width}px;height:{map.height}px;transform:translate({pan().0}px,{pan().1}px) scale({zoom()});",
                    StoryMap { show_flow: show_flow(), dragging, menu, renaming }
                }
            }
            if let Some((target, x, y)) = menu() {
                StoryMenu { target, x, y, menu, renaming }
            }
        }
    }
}

/// What the arrows and badges mean.
#[component]
fn Legend() -> Element {
    rsx! {
        span { class: "story-legend", "aria-label": tr("Legend"),
            span { class: "story-key trigger", {tr("Jump")} }
            span { class: "story-key block", {tr("Button")} }
            span { class: "story-key remediation", {tr("Wrong answer")} }
            span { class: "story-key path", {tr("Branch")} }
        }
    }
}

/// The scene cards, slide thumbnails and arrows. Knows nothing of the
/// view's pan and zoom, so it isn't redrawn while the map moves.
#[component]
fn StoryMap(show_flow: bool, dragging: Signal<Option<Id>>, menu: Signal<MenuState>, renaming: Signal<Option<Target>>) -> Element {
    let doc = use_context::<Doc>();
    let course = doc.course.read().clone();
    let current = doc.slide.read().clone();
    let metrics = metrics_of(&course);
    let map = map_layout(&course);
    let analysis = analyze(&course);
    let scale = metrics.thumb_w / course.stage_size.width.max(1) as f64;

    let mut rects: HashMap<Id, Rect> = HashMap::new();
    let mut numbers: HashMap<Id, usize> = HashMap::new();
    for (scene, boxed) in course.scenes.iter().zip(&map.scenes) {
        for (slide, rect) in scene.slides.iter().zip(&boxed.slides) {
            rects.insert(slide.id().clone(), *rect);
            numbers.insert(slide.id().clone(), numbers.len() + 1);
        }
    }

    rsx! {
        for (scene, boxed) in course.scenes.iter().zip(map.scenes.iter()) {
            SceneCard { key: "{scene.id}", scene: scene.clone(), rect: boxed.rect, dragging, menu, renaming }
        }
        Arrows { edges: analysis.edges.clone(), rects: rects.clone(), width: map.width, height: map.height, show_flow }
        for (scene, boxed) in course.scenes.iter().zip(map.scenes.iter()) {
            for (index, (slide, rect)) in scene.slides.iter().zip(boxed.slides.iter()).enumerate() {
                SlideNode {
                    key: "{slide.id()}",
                    slide: slide.clone(),
                    number: numbers.get(slide.id()).copied().unwrap_or(0),
                    scene: scene.id.clone(),
                    index,
                    rect: *rect,
                    scale,
                    current: slide.id() == &current,
                    start: analysis.start.as_ref() == Some(slide.id()),
                    warnings: analysis.warnings(slide.id()),
                    dragging,
                    menu,
                    renaming,
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Arrows
// ---------------------------------------------------------------------------

fn kind_class(kind: EdgeKind) -> &'static str {
    match kind {
        EdgeKind::Flow => "flow",
        EdgeKind::Path => "path",
        EdgeKind::Trigger => "trigger",
        EdgeKind::Block => "block",
        EdgeKind::Remediation => "remediation",
    }
}

/// Arrowheads, one per kind of edge so each takes its edge's colour.
const ARROW_DEFS: &str = r#"
<marker id="story-arrow-flow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0 0L10 5L0 10z" class="story-arrowhead flow"/></marker>
<marker id="story-arrow-path" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0 0L10 5L0 10z" class="story-arrowhead path"/></marker>
<marker id="story-arrow-trigger" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="8" markerHeight="8" orient="auto"><path d="M0 0L10 5L0 10z" class="story-arrowhead trigger"/></marker>
<marker id="story-arrow-block" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="8" markerHeight="8" orient="auto"><path d="M0 0L10 5L0 10z" class="story-arrowhead block"/></marker>
<marker id="story-arrow-remediation" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="8" markerHeight="8" orient="auto"><path d="M0 0L10 5L0 10z" class="story-arrowhead remediation"/></marker>
"#;

/// Rough width of a label in the map's 11px type, plus its padding.
fn label_width(text: &str) -> f64 {
    text.chars().count() as f64 * 6.2 + 14.0
}

#[component]
fn Arrows(edges: Vec<Edge>, rects: HashMap<Id, Rect>, width: f64, height: f64, show_flow: bool) -> Element {
    // Edges between the same pair of slides fan out side by side.
    let mut lanes: HashMap<(&Id, &Id), usize> = HashMap::new();
    let drawn: Vec<(&Edge, layout::Curve)> = edges
        .iter()
        .filter(|e| e.from != e.to && (show_flow || !matches!(e.kind, EdgeKind::Flow | EdgeKind::Path)))
        .filter_map(|e| {
            let (a, b) = (rects.get(&e.from)?, rects.get(&e.to)?);
            let lane = lanes.entry((&e.from, &e.to)).or_insert(0);
            let curve = connect(*a, *b, *lane);
            *lane += 1;
            Some((e, curve))
        })
        .collect();
    rsx! {
        svg {
            class: "story-edges",
            width: "{width}",
            height: "{height}",
            "aria-hidden": "true",
            defs { dangerous_inner_html: ARROW_DEFS }
            for (i, (edge, curve)) in drawn.iter().enumerate() {
                path {
                    key: "e{i}",
                    class: "story-edge {kind_class(edge.kind)}",
                    d: "{curve.d}",
                    style: "marker-end:url(#story-arrow-{kind_class(edge.kind)});",
                }
            }
            for (i, (edge, curve)) in drawn.iter().enumerate().filter(|(_, (e, _))| !e.label.is_empty() && e.kind != EdgeKind::Path) {
                g { key: "l{i}", class: "story-label {kind_class(edge.kind)}",
                    rect {
                        x: "{curve.mid.0 - label_width(&edge.label) / 2.0}",
                        y: "{curve.mid.1 - 9.0}",
                        width: "{label_width(&edge.label)}",
                        height: "18",
                        rx: "9",
                    }
                    text { x: "{curve.mid.0}", y: "{curve.mid.1 + 4.0}", "{edge.label}" }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Scenes and slides
// ---------------------------------------------------------------------------

#[component]
fn SceneCard(scene: Scene, rect: Rect, dragging: Signal<Option<Id>>, menu: Signal<MenuState>, renaming: Signal<Option<Target>>) -> Element {
    let doc = use_context::<Doc>();
    let mut over = use_signal(|| false);
    let id = scene.id.clone();
    let (drop_id, menu_id, rename_id) = (id.clone(), id.clone(), id.clone());
    let name_id = format!("story-scene-{id}");
    let (anchor_id, key_menu) = (name_id.clone(), id.clone());
    let rename = Target::Scene(id.clone());
    let is_renaming = renaming() == Some(rename.clone());
    let last = scene.slides.last().map(|s| s.id().clone());
    rsx! {
        div {
            class: if over() { "story-scene drop" } else { "story-scene" },
            style: "left:{rect.x}px;top:{rect.y}px;width:{rect.w}px;height:{rect.h}px;",
            onpointerdown: move |e| e.stop_propagation(),
            ondragover: move |e| { if dragging.peek().is_some() { e.prevent_default(); over.set(true) } },
            ondragleave: move |_| over.set(false),
            ondrop: move |e| {
                e.prevent_default();
                over.set(false);
                if let Some(moving) = dragging.take() {
                    ops::move_slide(doc, &moving, &drop_id, usize::MAX);
                }
            },
            oncontextmenu: move |e: MouseEvent| {
                e.prevent_default();
                let p = e.client_coordinates();
                menu.set(Some((Target::Scene(menu_id.clone()), p.x, p.y)));
            },
            div { class: "story-scene-head",
                if is_renaming {
                    RenameField {
                        value: scene.name.clone(),
                        on_done: move |name: Option<String>| {
                            if let Some(name) = name { doc.edit(Op::RenameScene { id: rename_id.clone(), name }, None); }
                            renaming.set(None);
                        },
                    }
                } else {
                    button {
                        r#type: "button",
                        id: "{name_id}",
                        class: "story-scene-name",
                        title: tr("Double-click, or press Enter, to rename"),
                        ondoubleclick: {
                            let rename = rename.clone();
                            move |_| renaming.set(Some(rename.clone()))
                        },
                        onkeydown: move |e: KeyboardEvent| {
                            let menu_key = e.key() == Key::ContextMenu || (e.key() == Key::F10 && e.modifiers().shift());
                            if a11y::activates(&e) || e.key() == Key::F2 {
                                e.prevent_default();
                                renaming.set(Some(rename.clone()));
                            } else if menu_key {
                                e.prevent_default();
                                let (id, anchor) = (key_menu.clone(), anchor_id.clone());
                                spawn(async move {
                                    let (x, y) = a11y::anchor_of(&anchor).await;
                                    menu.set(Some((Target::Scene(id), x, y)));
                                });
                            }
                        },
                        "{scene.name}"
                    }
                    span { class: "story-scene-count", "{scene.slides.len()}" }
                }
                span { class: "studio-spacer" }
                button { r#type: "button", class: "tool", title: tr("Add a slide to this scene"), "aria-label": trf!("Add a slide to {name}", name = scene.name),
                    onclick: move |_| add_slide_after(doc, last.clone()),
                    Icon { name: "add", size: 16 }
                }
            }
        }
    }
}

/// A new slide after `last`, the last slide of its scene, opened.
fn add_slide_after(mut doc: Doc, last: Option<Id>) {
    if let Some(last) = last {
        doc.slide.set(last);
        actions::new_slide(doc, NewSlideLayout::TitleAndContent);
    }
}

fn kind_label(kind: &SlideKind) -> &'static str {
    match kind {
        SlideKind::Content => "",
        SlideKind::Quiz { .. } => tr("Quiz"),
        SlideKind::QuizPool { .. } => tr("Pool"),
        SlideKind::Results { .. } => tr("Results"),
    }
}

/// Open `id` in the editor and leave Story View.
fn open_slide(mut doc: Doc, mut ui: Ui, id: &Id) {
    doc.slide.set(id.clone());
    doc.select(Vec::new());
    ui.story.set(false);
}

#[component]
fn SlideNode(
    slide: Slide,
    number: usize,
    scene: Id,
    index: usize,
    rect: Rect,
    scale: f64,
    current: bool,
    start: bool,
    warnings: Vec<String>,
    dragging: Signal<Option<Id>>,
    menu: Signal<MenuState>,
    renaming: Signal<Option<Target>>,
) -> Element {
    let mut doc = use_context::<Doc>();
    let ui = use_context::<Ui>();
    let mut over = use_signal(|| false);
    // Slides are drawn once scrolled into view, as in the slide list.
    let mut in_view = use_signal(|| number <= DRAWN_AT_FIRST);
    let sizes = use_context::<Memo<Arc<Expansion>>>();
    let legible = use_context::<Legible>().0;
    let heavy = use_memo(use_reactive!(|slide| is_heavy(sizes, doc.course, &slide)));
    let stage = doc.course.read().stage_size;
    let id = slide.id().clone();
    let (open_id, select_id, drag_id, menu_id, rename_id) = (id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
    let (key_open, key_menu, key_rename) = (id.clone(), id.clone(), id.clone());
    let frame_id = format!("story-frame-{id}");
    let anchor_id = frame_id.clone();
    let target = Target::Slide(id.clone());
    let is_renaming = renaming() == Some(target.clone());
    let kind = kind_label(&slide.kind);
    let renamed = slide.clone();
    let layers = slide.base.layers.len();
    let mut class = String::from("story-node");
    if current {
        class.push_str(" selected");
    }
    if over() {
        class.push_str(" drop");
    }
    if !warnings.is_empty() {
        class.push_str(" warn");
    }
    rsx! {
        div {
            class: "{class}",
            style: "left:{rect.x}px;top:{rect.y}px;width:{rect.w}px;",
            draggable: "true",
            onpointerdown: move |e| e.stop_propagation(),
            ondragstart: move |_| dragging.set(Some(drag_id.clone())),
            ondragend: move |_| dragging.set(None),
            ondragover: move |e| { if dragging.peek().is_some() { e.prevent_default(); e.stop_propagation(); over.set(true) } },
            ondragleave: move |_| over.set(false),
            ondrop: {
                let scene = scene.clone();
                let own = id.clone();
                move |e: DragEvent| {
                    e.prevent_default();
                    e.stop_propagation();
                    over.set(false);
                    if let Some(moving) = dragging.take() {
                        if moving != own {
                            ops::move_slide(doc, &moving, &scene, index);
                        }
                    }
                }
            },
            oncontextmenu: move |e: MouseEvent| {
                e.prevent_default();
                e.stop_propagation();
                doc.slide.set(menu_id.clone());
                let p = e.client_coordinates();
                menu.set(Some((Target::Slide(menu_id.clone()), p.x, p.y)));
            },
            button {
                r#type: "button",
                id: "{frame_id}",
                class: "story-frame",
                "aria-label": trf!("Slide {number}: {name}. Press Enter or double-click to open.", number = number, name = slide.base.name),
                "aria-current": if current { "true" } else { "false" },
                "aria-keyshortcuts": "Enter F2 Shift+F10",
                style: "width:{rect.w}px;height:{rect.h}px;",
                onclick: move |_| doc.slide.set(select_id.clone()),
                onvisible: move |e| {
                    if let Ok(now) = e.is_intersecting() {
                        if now != in_view() {
                            in_view.set(now);
                        }
                    }
                },
                ondoubleclick: move |_| open_slide(doc, ui, &open_id),
                onkeydown: move |e: KeyboardEvent| {
                    let menu_key = e.key() == Key::ContextMenu || (e.key() == Key::F10 && e.modifiers().shift());
                    if e.key() == Key::Enter {
                        e.prevent_default();
                        open_slide(doc, ui, &key_open);
                    } else if e.key() == Key::F2 {
                        e.prevent_default();
                        renaming.set(Some(Target::Slide(key_rename.clone())));
                    } else if menu_key {
                        e.prevent_default();
                        let (id, anchor) = (key_menu.clone(), anchor_id.clone());
                        spawn(async move {
                            let (x, y) = a11y::anchor_of(&anchor).await;
                            doc.slide.set(id.clone());
                            menu.set(Some((Target::Slide(id), x, y)));
                        });
                    }
                },
                div { class: "thumb-stage", style: "transform:scale({scale});width:{stage.width}px;height:{stage.height}px;",
                    if heavy() && !current {
                        div { class: "thumb-heavy", title: tr("Too large to preview here"), span { "{slide.base.name}" } }
                    } else if (legible() && in_view()) || current {
                        Stage { slide_id: id.clone() }
                    }
                }
            }
            div { class: "story-badges",
                if start { span { class: "story-badge start", title: tr("The course opens here"), Icon { name: "flag", size: 12 } {tr("Start")} } }
                if !kind.is_empty() { span { class: "story-badge kind", "{kind}" } }
                if layers > 0 { span { class: "story-badge", title: trf!("{count} layer(s)", count = layers), Icon { name: "layers", size: 12 } "{layers}" } }
                if !warnings.is_empty() {
                    span { class: "story-badge bad", title: "{warnings.join(\"\\n\")}", Icon { name: "warning", size: 12 } "{warnings.len()}" }
                }
            }
            div { class: "story-label-line", style: "height:{30}px;",
                if is_renaming {
                    RenameField {
                        value: slide.base.name.clone(),
                        on_done: move |name: Option<String>| {
                            if let Some(name) = name {
                                let mut s = renamed.clone();
                                s.base.name = name;
                                doc.edit(Op::ReplaceSlide { slide: s }, None);
                            }
                            renaming.set(None);
                        },
                    }
                } else {
                    span { class: "story-num", "{number}" }
                    span { class: "story-name", title: tr("Double-click to rename"), ondoubleclick: move |_| renaming.set(Some(Target::Slide(rename_id.clone()))), "{slide.base.name}" }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Context menu
// ---------------------------------------------------------------------------

#[component]
fn StoryMenu(target: Target, x: f64, y: f64, menu: Signal<MenuState>, renaming: Signal<Option<Target>>) -> Element {
    let mut doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let scenes = doc.course.read().scenes.len();
    let only_slide = |c: &Course, id: &Id| find_scene_of(c, id).map(|s| s.slides.len() == 1).unwrap_or(true);
    let mut close = move || menu.set(None);
    let dom_id = use_hook(|| a11y::next_id("story-menu"));
    let opener = a11y::use_return_focus();
    rsx! {
        div {
            id: "{dom_id}",
            class: "context-menu",
            role: "menu",
            "aria-label": tr("Story commands"),
            style: "left:{x}px;top:{y}px;",
            onmounted: {
                let dom_id = dom_id.clone();
                move |_| a11y::menu_keys(&dom_id, &opener)
            },
            onpointerdown: move |e| e.stop_propagation(),
            onclick: move |e| e.stop_propagation(),
            onkeydown: move |e| {
                // The arrows move between items; they are not for the page behind.
                e.stop_propagation();
                if e.key() == Key::Escape {
                    close();
                }
            },
            match target {
                Target::Slide(id) => {
                    let (a, b, c, d) = (id.clone(), id.clone(), id.clone(), id.clone());
                    let alone = only_slide(&doc.course.read(), &id);
                    rsx! {
                        button { r#type: "button", role: "menuitem", onclick: move |_| { close(); open_slide(doc, ui, &a) }, {tr("Open slide")} }
                        button { r#type: "button", role: "menuitem", onclick: move |_| { close(); ui.slide_props.set(Some(b.clone())) }, {tr("Slide Properties…")} }
                        button { r#type: "button", role: "menuitem", onclick: move |_| { close(); renaming.set(Some(Target::Slide(c.clone()))) }, {tr("Rename")} }
                        hr {}
                        button { r#type: "button", role: "menuitem", onclick: move |_| { close(); actions::new_slide(doc, NewSlideLayout::TitleAndContent) }, {tr("New slide after")} }
                        button { r#type: "button", role: "menuitem", onclick: move |_| { close(); actions::duplicate_slide(doc) }, {tr("Duplicate")} }
                        button { r#type: "button", role: "menuitem", disabled: alone, onclick: move |_| { close(); doc.slide.set(d.clone()); actions::delete_slide(doc) }, {tr("Delete")} }
                        hr {}
                        button { r#type: "button", role: "menuitem", onclick: move |_| { close(); add_scene(doc) }, {tr("New scene")} }
                    }
                }
                Target::Scene(id) => {
                    let (a, c, d) = (id.clone(), id.clone(), id.clone());
                    let last = doc.course.read().scenes.iter().find(|s| s.id == id).and_then(|s| s.slides.last().map(|x| x.id().clone()));
                    rsx! {
                        button { r#type: "button", role: "menuitem", onclick: move |_| { close(); renaming.set(Some(Target::Scene(a.clone()))) }, {tr("Rename scene")} }
                        button { r#type: "button", role: "menuitem", onclick: move |_| { close(); add_slide_after(doc, last.clone()) }, {tr("New slide in scene")} }
                        button { r#type: "button", role: "menuitem", onclick: move |_| { close(); ops::duplicate_scene(doc, &c) }, {tr("Duplicate scene")} }
                        button { r#type: "button", role: "menuitem", disabled: scenes < 2, onclick: move |_| { close(); ops::delete_scene(doc, &d) }, {tr("Delete scene")} }
                        hr {}
                        button { r#type: "button", role: "menuitem", onclick: move |_| { close(); add_scene(doc) }, {tr("New scene")} }
                    }
                }
            }
        }
    }
}

fn find_scene_of<'a>(course: &'a Course, slide: &Id) -> Option<&'a Scene> {
    course.scenes.iter().find(|s| s.slides.iter().any(|x| x.id() == slide))
}
