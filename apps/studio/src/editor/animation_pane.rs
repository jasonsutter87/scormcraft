//! The Animation pane: add effects to the selection, see every effect on
//! the slide (or the layer being edited) in the order it plays, and tune each one (timing, easing,
//! repeats, origin, motion path shape).

use dioxus::prelude::*;
use scormcraft_core::schema::{AnimationType, Block, Easing, MotionPath, MotionPathType, Origin, Position, TimelineEntry, MAX_REPEAT};
use scormcraft_core::Id;
use scormcraft_render::motion::plays_by_paragraph;

use super::effects::{self, Category, Item, EASINGS, EFFECTS, PATHS};
use super::icons::Icon;
use super::layers;
use super::playback;
use super::ribbon::NumberBox;
use super::ui::Ui;
use super::Doc;
use crate::i18n::tr;
use crate::trf;

/// What the picker at the top adds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    Effects(Category),
    Paths,
}

#[component]
pub fn AnimationPane() -> Element {
    let doc = use_context::<Doc>();
    let ui = use_context::<Ui>();
    let pick = use_signal(|| Pick::Effects(Category::Entrance));
    let chosen = use_signal(|| None::<String>);
    let Some(slide) = doc.current_slide() else { return rsx! {} };
    let layer = doc.active_layer();
    let items = effects::items(&slide, layer.as_ref());
    let blocks = layers::edit_blocks(&slide, layer.as_ref()).to_vec();
    let selection = doc.selection.read().clone();
    // One row is open: the one last clicked while its object is still
    // selected, else the selected object's first effect.
    let mine = |i: &Item| selection.contains(i.object());
    let open = chosen()
        .filter(|k| items.iter().any(|i| &i.key() == k && mine(i)))
        .or_else(|| items.iter().find(|i| mine(i)).map(Item::key));
    let playing = (ui.playing)();

    rsx! {
        aside { class: "studio-inspector animation-pane", "aria-label": tr("Animations"),
            super::dock::PaneTitle { panel: super::dock::PanelId::Animation, tools: rsx! {
                    button { r#type: "button", class: "tool", title: if playing { tr("Stop") } else { tr("Play the slide") }, "aria-label": if playing { tr("Stop") } else { tr("Play the slide") },
                        onclick: move |_| if playing { ui.stop_scrubbing() } else { playback::play(ui, 0.0, None) },
                        Icon { name: if playing { "pause" } else { "play" } }
                    }
            } }
            Picker { pick, chosen, selected: !selection.is_empty() }
            super::timing::Together {}
            div { class: "anim-list-head",
                span { if layer.is_some() { {tr("On this layer")} } else { {tr("On this slide")} } }
                span { class: "studio-muted", "{items.len()}" }
            }
            if items.is_empty() {
                p { class: "anim-empty", {tr("No animations yet. Select something on the slide and pick an effect above.")} }
            }
            ul { class: "anim-list",
                for item in items {
                    Row { key: "{item.key()}", open: open.as_deref() == Some(item.key().as_str()), blocks: blocks.clone(), chosen, item }
                }
            }
        }
    }
}

/// Tabs for the kind of effect, and a tile per effect.
#[component]
fn Picker(pick: Signal<Pick>, chosen: Signal<Option<String>>, selected: bool) -> Element {
    let doc = use_context::<Doc>();
    let (mut pick, mut chosen) = (pick, chosen);
    let current = pick();
    rsx! {
        div { class: "anim-tabs", role: "tablist",
            for c in Category::ALL {
                button { key: "{c.label()}", r#type: "button", role: "tab", "aria-selected": if current == Pick::Effects(c) { "true" } else { "false" }, class: if current == Pick::Effects(c) { format!("active {}", c.class()) } else { c.class().to_owned() },
                    onclick: move |_| pick.set(Pick::Effects(c)), {tr(c.label())} }
            }
            button { r#type: "button", role: "tab", "aria-selected": if current == Pick::Paths { "true" } else { "false" }, class: if current == Pick::Paths { "active path" } else { "path" },
                onclick: move |_| pick.set(Pick::Paths), {tr("Path")} }
        }
        if !selected {
            p { class: "anim-hint", {tr("Select something on the slide to add an effect to it.")} }
        }
        div { class: "anim-tiles",
            match current {
                Pick::Effects(c) => rsx! {
                    for (kind, _, label) in EFFECTS.iter().copied().filter(|e| e.1 == c) {
                        button { key: "{label}", r#type: "button", class: "anim-tile {c.class()}", disabled: !selected,
                            title: trf!("Add {label}", label = tr(label)), onclick: move |_| chosen.set(effects::add_effect(doc, kind)),
                            Icon { name: effect_icon(c), size: 20 }
                            span { {tr(label)} }
                        }
                    }
                },
                Pick::Paths => rsx! {
                    for (kind, label, icon) in PATHS {
                        button { key: "{label}", r#type: "button", class: "anim-tile path", disabled: !selected,
                            title: trf!("Add a {label} motion path", label = tr(label)), onclick: move |_| effects::add_path(doc, kind),
                            Icon { name: icon, size: 20 }
                            span { {tr(label)} }
                        }
                    }
                },
            }
        }
    }
}

fn effect_icon(c: Category) -> &'static str {
    match c {
        Category::Entrance => "animation",
        Category::Emphasis => "emphasis",
        Category::Exit => "exit",
    }
}

/// One effect or path: a summary line, and its options while its block is
/// selected.
#[component]
fn Row(item: Item, blocks: Vec<Block>, open: bool, chosen: Signal<Option<String>>) -> Element {
    let doc = use_context::<Doc>();
    let ui = use_context::<Ui>();
    let object = item.object().clone();
    let name = effects::object_name(&blocks, &object);
    let start = item.start(&blocks);
    let end = start + item.length();
    let (class, what) = match &item {
        Item::Effect { entry, .. } => (effects::category_of(entry.animation).class(), effects::effect_name(entry.animation).to_owned()),
        Item::Path { path, .. } => ("path", trf!("{kind} path", kind = effects::path_name(path.kind))),
    };
    let paragraphs = effects::paragraphs(&blocks, &object);
    let remove = item.clone();
    let key = item.key();
    let mut chosen = chosen;
    rsx! {
        li { class: if open { "anim-row open" } else { "anim-row" },
            div { class: "anim-row-head",
                button { r#type: "button", class: "anim-row-main", "aria-expanded": if open { "true" } else { "false" },
                    onclick: move |_| { chosen.set(Some(key.clone())); doc.select(vec![object.clone()]); },
                    span { class: "anim-dot {class}" }
                    span { class: "anim-row-text",
                        strong { "{name}" }
                        span { "{what}" }
                    }
                    span { class: "anim-time", "{start / 1000.0:.1}s" }
                }
                button { r#type: "button", class: "tool", title: tr("Preview"), "aria-label": tr("Preview this effect"),
                    onclick: move |_| playback::play(ui, start, Some(end + 150.0)), Icon { name: "play" } }
                button { r#type: "button", class: "tool", title: tr("Remove"), "aria-label": tr("Remove this effect"),
                    onclick: move |_| match &remove {
                        Item::Effect { index, .. } => effects::remove_effect(doc, *index),
                        Item::Path { block, path } => effects::remove_path(doc, block, &path.id),
                    },
                    Icon { name: "close" }
                }
            }
            if open {
                match item {
                    Item::Effect { index, entry } => rsx! { EffectOptions { index, entry, paragraphs } },
                    Item::Path { block, path } => rsx! { PathOptions { block, path } },
                }
            }
        }
    }
}

#[component]
fn EffectOptions(index: usize, entry: TimelineEntry, paragraphs: usize) -> Element {
    let doc = use_context::<Doc>();
    let category = effects::category_of(entry.animation);
    let set = move |field: &'static str, f: fn(&mut TimelineEntry, f64)| {
        move |v: f64| effects::update_effect(doc, index, field, move |e| f(e, v))
    };
    rsx! {
        div { class: "anim-options",
            label { class: "studio-field",
                span { {tr("Effect")} }
                select {
                    onchange: move |e: FormEvent| {
                        let chosen = EFFECTS.iter().find(|x| x.2 == e.value()).map(|x| x.0);
                        if let Some(a) = chosen {
                            effects::update_effect(doc, index, "animation", move |x| effects::set_animation(x, a));
                            doc.seal();
                        }
                    },
                    for (kind, _, label) in EFFECTS.iter().copied().filter(|x| x.1 == category) {
                        option { key: "{label}", value: label, selected: kind == entry.animation, {tr(label)} }
                    }
                }
            }
            div { class: "anim-grid",
                NumberBox { label: tr("Starts at"), unit: "s", step: 0.1, value: entry.start_time / 1000.0,
                    on_change: set("startTime", |e, v| e.start_time = (v * 1000.0).max(0.0)) }
                NumberBox { label: tr("Duration"), unit: "s", step: 0.1, value: entry.duration / 1000.0,
                    on_change: set("duration", |e, v| e.duration = (v * 1000.0).clamp(0.0, 60_000.0)) }
                NumberBox { label: tr("Repeat"), unit: "×", step: 1.0, value: f64::from(entry.repeat),
                    on_change: set("repeat", |e, v| e.repeat = (v.round() as u32).clamp(1, MAX_REPEAT)) }
            }
            if entry.animation == AnimationType::None {
                Properties { index, entry: entry.clone() }
            }
            if entry.by_paragraph || (paragraphs > 1 && plays_by_paragraph(entry.animation)) {
                label { class: "studio-check",
                    input { r#type: "checkbox", checked: entry.by_paragraph,
                        onchange: move |e: FormEvent| { let on = e.checked(); effects::update_effect(doc, index, "byParagraph", move |x| effects::set_by_paragraph(x, on, paragraphs)); doc.seal(); } }
                    {tr("One paragraph or bullet at a time")}
                }
            }
            EasingSelect { value: entry.easing, on_pick: move |x: Easing| { effects::update_effect(doc, index, "easing", move |e| e.easing = x); doc.seal(); } }
            if entry.repeat > 1 {
                label { class: "studio-check",
                    input { r#type: "checkbox", checked: entry.alternate,
                        onchange: move |e: FormEvent| { let on = e.checked(); effects::update_effect(doc, index, "alternate", move |x| x.alternate = on); doc.seal(); } }
                    {tr("Play every other repeat backwards")}
                }
            }
            if effects::uses_origin(entry.animation) {
                OriginPicker { value: entry.origin.unwrap_or_default(),
                    on_pick: move |o: Origin| { effects::update_effect(doc, index, "origin", move |x| x.origin = (o != Origin::Center).then_some(o)); doc.seal(); } }
            }
        }
    }
}

/// The properties a Custom effect changes, each from one value to another.
#[component]
fn Properties(index: usize, entry: TimelineEntry) -> Element {
    let doc = use_context::<Doc>();
    let props = entry.properties.unwrap_or_default();
    rsx! {
        div { class: "anim-props", role: "group", "aria-label": tr("What changes"),
            div { class: "anim-prop anim-prop-head", "aria-hidden": "true",
                span { {tr("What changes")} }
                span { {tr("From")} }
                span { {tr("To")} }
            }
            for (name, label, unit, per, step) in effects::PROPERTIES {
                {
                    let tween = props.get(name).cloned();
                    let on = tween.is_some();
                    let (from, to) = effects::tween_values(tween.as_ref(), name);
                    let set = move |from: f64, to: f64, field: &'static str| {
                        effects::update_effect(doc, index, &format!("{name}.{field}"), move |e| effects::set_property(e, name, Some((from, to))));
                    };
                    rsx! {
                        div { key: "{name}", class: "anim-prop",
                            label { class: "studio-check",
                                input { r#type: "checkbox", checked: on,
                                    onchange: move |e: FormEvent| {
                                        let on = e.checked();
                                        effects::update_effect(doc, index, name, move |e| effects::set_property(e, name, on.then_some((from, to))));
                                        doc.seal();
                                    } }
                                {tr(label)}
                                small { class: "studio-muted", "{unit}" }
                            }
                            PropertyBox { label: trf!("{property}, from", property = tr(label)), value: from * per, step, disabled: !on, on_change: move |v: f64| set(v / per, to, "from") }
                            PropertyBox { label: trf!("{property}, to", property = tr(label)), value: to * per, step, disabled: !on, on_change: move |v: f64| set(from, v / per, "to") }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn PropertyBox(label: String, value: f64, step: f64, disabled: bool, on_change: EventHandler<f64>) -> Element {
    let doc = use_context::<Doc>();
    rsx! {
        input { r#type: "number", step: "{step}", disabled, "aria-label": "{label}", value: "{(value * 100.0).round() / 100.0}",
            oninput: move |e| if let Ok(v) = e.value().parse::<f64>() { if v.is_finite() { on_change.call(v) } },
            onblur: move |_| doc.seal(),
            onkeydown: move |e| e.stop_propagation(),
        }
    }
}

#[component]
fn PathOptions(block: Id, path: MotionPath) -> Element {
    let doc = use_context::<Doc>();
    let id = path.id.clone();
    let end = path.end_position.unwrap_or(Position { x: 100.0, y: 0.0 });
    let auto_start = path.start_time.is_none();
    let bends = path.points.as_ref().map_or(0, Vec::len);
    // The row is keyed by the path's id, so these never change while it
    // is mounted; holding them in a CopyValue lets every handler share one
    // copyable updater.
    let ids = use_hook(|| CopyValue::new((block.clone(), id.clone())));
    let edit = move |field: &'static str, f: Box<dyn FnOnce(&mut MotionPath)>| {
        let (block, id) = ids.cloned();
        effects::update_path(doc, &block, &id, field, f)
    };
    rsx! {
        div { class: "anim-options",
            label { class: "studio-field",
                span { {tr("Shape")} }
                select {
                    onchange: move |e: FormEvent| {
                        if let Some(k) = PATHS.iter().find(|p| p.1 == e.value()).map(|p| p.0) {
                            edit("type", Box::new(move |p| {
                                p.kind = k;
                                if k == MotionPathType::Custom && p.points.is_none() {
                                    p.points = Some(vec![Position { x: 100.0, y: -80.0 }]);
                                }
                            }));
                            doc.seal();
                        }
                    },
                    for (kind, label, _) in PATHS {
                        option { key: "{label}", value: label, selected: kind == path.kind, {tr(label)} }
                    }
                }
            }
            label { class: "studio-check",
                input { r#type: "checkbox", checked: path.on_trigger,
                    onchange: move |e: FormEvent| { let on = e.checked(); edit("onTrigger", Box::new(move |p| p.on_trigger = on)); doc.seal(); } }
                {tr("Wait for a trigger (\"Move object along path\")")}
            }
            label { class: "studio-check",
                input { r#type: "checkbox", checked: auto_start,
                    onchange: move |e: FormEvent| {
                        let on = e.checked();
                        edit("startTime", Box::new(move |p| p.start_time = if on { None } else { Some(0.0) }));
                        doc.seal();
                    } }
                {tr("Start when the object appears")}
            }
            div { class: "anim-grid",
                if !auto_start && !path.on_trigger {
                    NumberBox { label: tr("Starts at"), unit: "s", step: 0.1, value: path.start_time.unwrap_or(0.0) / 1000.0,
                        on_change: move |v: f64| edit("startTime", Box::new(move |p| p.start_time = Some((v * 1000.0).max(0.0)))) }
                }
                NumberBox { label: tr("Duration"), unit: "s", step: 0.1, value: path.duration / 1000.0,
                    on_change: move |v: f64| edit("duration", Box::new(move |p| p.duration = (v * 1000.0).clamp(0.0, 60_000.0))) }
                NumberBox { label: tr("Moves right"), unit: "px", step: 10.0, value: end.x,
                    on_change: move |v: f64| edit("end", Box::new(move |p| p.end_position.get_or_insert(Position { x: 100.0, y: 0.0 }).x = v)) }
                NumberBox { label: tr("Moves down"), unit: "px", step: 10.0, value: end.y,
                    on_change: move |v: f64| edit("end", Box::new(move |p| p.end_position.get_or_insert(Position { x: 100.0, y: 0.0 }).y = v)) }
            }
            EasingSelect { value: path.easing, on_pick: move |x: Easing| { edit("easing", Box::new(move |p| p.easing = x)); doc.seal(); } }
            label { class: "studio-check",
                input { r#type: "checkbox", checked: path.reverse,
                    onchange: move |e: FormEvent| { let on = e.checked(); edit("reverse", Box::new(move |p| p.reverse = on)); doc.seal(); } }
                {tr("Run backwards")}
            }
            label { class: "studio-check",
                input { r#type: "checkbox", checked: path.auto_reverse,
                    onchange: move |e: FormEvent| { let on = e.checked(); edit("autoReverse", Box::new(move |p| p.auto_reverse = on)); doc.seal(); } }
                {tr("Then go back to the start")}
            }
            label { class: "studio-check",
                input { r#type: "checkbox", checked: path.orient_to_path,
                    onchange: move |e: FormEvent| { let on = e.checked(); edit("orient", Box::new(move |p| p.orient_to_path = on)); doc.seal(); } }
                {tr("Turn to follow the path")}
            }
            if path.kind == MotionPathType::Custom {
                label { class: "studio-check",
                    input { r#type: "checkbox", checked: path.smooth,
                        onchange: move |e: FormEvent| { let on = e.checked(); edit("smooth", Box::new(move |p| p.smooth = on)); doc.seal(); } }
                    {tr("Curve smoothly through the bends")}
                }
                div { class: "anim-bends",
                    span { class: "studio-muted", {trf!("{bends} bend point(s) · drag them on the slide", bends = bends)} }
                    button { r#type: "button", class: "studio-button ghost small",
                        onclick: move |_| { edit("points", Box::new(add_bend)); doc.seal(); }, {tr("Add bend")} }
                }
            }
        }
    }
}

/// Add a bend point halfway along the last leg of a custom path.
fn add_bend(p: &mut MotionPath) {
    let start = p.start_position.unwrap_or(Position { x: 0.0, y: 0.0 });
    let end = p.end_position.unwrap_or(Position { x: 100.0, y: 0.0 });
    let points = p.points.get_or_insert_with(Vec::new);
    let last = points.last().copied().unwrap_or(start);
    points.push(Position { x: (last.x + end.x) / 2.0, y: (last.y + end.y) / 2.0 });
}

#[component]
fn EasingSelect(value: Easing, on_pick: EventHandler<Easing>) -> Element {
    rsx! {
        label { class: "studio-field",
            span { {tr("Easing")} }
            select {
                onchange: move |e: FormEvent| if let Some(x) = EASINGS.iter().find(|x| x.1 == e.value()).map(|x| x.0) { on_pick.call(x) },
                for (easing, label) in EASINGS {
                    option { key: "{label}", value: label, selected: easing == value, {tr(label)} }
                }
            }
        }
    }
}

/// A 3×3 grid for the point an effect scales and turns around.
#[component]
fn OriginPicker(value: Origin, on_pick: EventHandler<Origin>) -> Element {
    rsx! {
        div { class: "studio-field",
            span { {tr("Grows and turns around")} }
            div { class: "origin-grid", role: "radiogroup", "aria-label": tr("Origin"),
                for o in Origin::ALL {
                    button {
                        key: "{o.css()}",
                        r#type: "button",
                        role: "radio",
                        class: if o == value { "origin-dot active" } else { "origin-dot" },
                        "aria-checked": if o == value { "true" } else { "false" },
                        "aria-label": "{o.css()}",
                        title: "{o.css()}",
                        onclick: move |_| on_pick.call(o),
                    }
                }
            }
        }
    }
}
