//! The "When" part of the trigger editor: which event starts the trigger
//! and the fields that event needs (the object clicked, a key to capture, a
//! cue point or a time, a variable to watch, …).

use dioxus::prelude::*;
use scormcraft_core::schema::{SwipeDirection, Trigger, TriggerEvent};
use scormcraft_core::Id;

use super::kinds::{cue_points, EventKind, EVENT_GROUPS};
use super::lookup::{number, Lookup};
use super::action_fields::state_options;
use super::pick::{block_options, id_value, layer_options, media_options, parse_id, path_options, variable_options, Opt, Select};
use super::sentence::{key_label, time_hint};
use crate::editor::Doc;
use crate::i18n::tr;
use crate::trf;

/// The event of the trigger being edited.
#[component]
pub fn EventFields(trigger: Signal<Trigger>, slide: Id, selected: Option<Id>) -> Element {
    let doc = use_context::<Doc>();
    let set = use_callback(move |e: TriggerEvent| trigger.write().event = e);
    let course = doc.course.read().clone();
    let Some(current) = course.find_slide(&slide) else { return rsx! {} };
    let l = Lookup::new(&course, current);
    let event = trigger.read().event.clone();
    let kind = EventKind::of(&event);
    let kinds: Vec<Opt> = EVENT_GROUPS
        .iter()
        .flat_map(|(g, ks)| ks.iter().map(move |k| Opt::new(k.info().0, tr(k.info().1)).in_group(tr(g))))
        .collect();
    let starting = {
        let (course, slide_id) = (course.clone(), slide.clone());
        move |k: EventKind| {
            let l = Lookup::new(&course, course.find_slide(&slide_id).expect("slide exists while editing"));
            k.starting(&l, selected.as_ref())
        }
    };
    rsx! {
        Select {
            label: tr("When"),
            value: kind.info().0,
            options: kinds,
            wide: true,
            on_change: move |key: String| {
                if let Some(k) = EventKind::from_key(&key) {
                    if k != kind {
                        set.call(starting(k));
                    }
                }
            },
        }
        {kind_fields(&event, &l, set)}
    }
}

fn kind_fields(event: &TriggerEvent, l: &Lookup, set: Callback<TriggerEvent>) -> Element {
    match event {
        TriggerEvent::Click { target_id } => object_select(l, tr("Object"), target_id, move |id| set.call(TriggerEvent::Click { target_id: id })),
        TriggerEvent::Hover { target_id } => object_select(l, tr("Object"), target_id, move |id| set.call(TriggerEvent::Hover { target_id: id })),
        TriggerEvent::MediaComplete { object_id } => {
            let options = media_options(l);
            rsx! {
                if options.is_empty() {
                    p { class: "studio-muted", {tr("There is no video or audio on this slide.")} }
                }
                Select { label: tr("Media"), wide: true, value: id_value(object_id), options,
                    on_change: move |v: String| if let Some(id) = parse_id(&v) { set.call(TriggerEvent::MediaComplete { object_id: id }) } }
            }
        }
        TriggerEvent::MotionComplete { path_id } => {
            let options = path_options(l);
            rsx! {
                if options.is_empty() {
                    p { class: "studio-muted", {tr("No object on this slide has a motion path yet. Add one in the Animations pane.")} }
                }
                Select { label: tr("Motion path"), wide: true, value: id_value(path_id), options,
                    on_change: move |v: String| if let Some(id) = parse_id(&v) { set.call(TriggerEvent::MotionComplete { path_id: id }) } }
            }
        }
        TriggerEvent::DragDrop { source_id, target_id } => {
            let (src, tgt) = (source_id.clone(), target_id.clone());
            rsx! {
                {object_select(l, tr("Dragged object"), source_id, move |id| set.call(TriggerEvent::DragDrop { source_id: id, target_id: tgt.clone() }))}
                {object_select(l, tr("Dropped on"), target_id, move |id| set.call(TriggerEvent::DragDrop { source_id: src.clone(), target_id: id }))}
            }
        }
        TriggerEvent::VariableChange { variable_id } => rsx! {
            Select { label: tr("Variable"), wide: true, value: id_value(variable_id), options: variable_options(l),
                on_change: move |v: String| if let Some(id) = parse_id(&v) { set.call(TriggerEvent::VariableChange { variable_id: id }) } }
        },
        TriggerEvent::StateChange { target_id, state } => state_change_fields(l, target_id, state.as_deref(), set),
        TriggerEvent::LayerStart { layer_id } => {
            let options = layer_options(l);
            rsx! {
                if options.is_empty() {
                    p { class: "studio-muted", {tr("This slide has no layers yet. Add one in the Layers pane.")} }
                }
                Select { label: tr("Layer"), wide: true, value: id_value(layer_id), options,
                    on_change: move |v: String| if let Some(id) = parse_id(&v) { set.call(TriggerEvent::LayerStart { layer_id: id }) } }
            }
        }
        TriggerEvent::NextButton => rsx! {
            p { class: "studio-muted", {tr("Runs when the user presses Next. If it jumps to a slide, the learner goes there instead of to the next slide.")} }
        },
        TriggerEvent::PrevButton => rsx! {
            p { class: "studio-muted", {tr("Runs when the user presses Previous. If it jumps to a slide, the learner goes there instead of back.")} }
        },
        TriggerEvent::TimelineReach { cue_point_id, time, layer_id } => reach_fields(cue_point_id.clone(), *time, layer_id.clone(), l, set),
        TriggerEvent::KeyPress { key } => key_fields(key, set),
        TriggerEvent::Swipe { direction } => swipe_fields(*direction, set),
        TriggerEvent::QuizPass { question_id } => question_select(l, question_id.as_ref(), move |q| set.call(TriggerEvent::QuizPass { question_id: q })),
        TriggerEvent::QuizFail { question_id } => question_select(l, question_id.as_ref(), move |q| set.call(TriggerEvent::QuizFail { question_id: q })),
        TriggerEvent::SlideStart | TriggerEvent::SlideEnd | TriggerEvent::TimelineEnd => rsx! {},
    }
}

/// An object, and the state it changes to (any, or one of its own).
fn state_change_fields(l: &Lookup, target: &Id, state: Option<&str>, set: Callback<TriggerEvent>) -> Element {
    let mut options = vec![Opt::new("", tr("Any state"))];
    options.extend(state_options(l, target));
    let (state_now, target_now) = (state.map(str::to_owned), target.clone());
    rsx! {
        {object_select(l, tr("Object"), target, move |id| set.call(TriggerEvent::StateChange { target_id: id, state: state_now.clone() }))}
        Select { label: tr("Changes to"), wide: true, value: state.unwrap_or_default().to_owned(), options,
            on_change: move |v: String| set.call(TriggerEvent::StateChange { target_id: target_now.clone(), state: (!v.is_empty()).then_some(v) }) }
    }
}

fn object_select(l: &Lookup, label: &'static str, current: &Id, on_pick: impl Fn(Id) + 'static) -> Element {
    let options = block_options(l);
    rsx! {
        if options.is_empty() {
            p { class: "studio-muted", {tr("There are no objects on this slide yet.")} }
        }
        Select { label, wide: true, value: id_value(current), options,
            on_change: move |v: String| if let Some(id) = parse_id(&v) { on_pick(id) } }
    }
}

/// A cue point, or a time in seconds, on the slide's timeline or a layer's.
fn reach_fields(cue: Option<Id>, time: Option<f64>, layer: Option<Id>, l: &Lookup, set: Callback<TriggerEvent>) -> Element {
    let by_cue = cue.is_some();
    let mut timelines = vec![Opt::new("", tr("The slide"))];
    timelines.extend(layer_options(l).into_iter().map(|o| Opt::new(o.value, trf!("Layer {name}", name = o.label))));
    let (layer_value, on_layer, for_time) = (layer.as_ref().map(id_value).unwrap_or_default(), layer.clone(), layer.clone());
    let cues = cue_points(l);
    let first_cue = cues.first().map(|(id, _)| id.clone());
    let seconds = time.map(|ms| ms / 1000.0).unwrap_or(0.0);
    let hint = time.map(time_hint).unwrap_or_default();
    let options: Vec<Opt> = cues.iter().map(|(id, label)| Opt::new(id, label.clone())).collect();
    let cue_value = cue.as_ref().map(id_value).unwrap_or_default();
    rsx! {
        Select {
            label: tr("Reached by"),
            wide: true,
            value: if by_cue { "cue" } else { "time" },
            options: vec![Opt::new("time", tr("A time")), Opt::new("cue", tr("A cue point"))],
            on_change: move |v: String| set.call(if v == "cue" {
                TriggerEvent::TimelineReach { cue_point_id: first_cue.clone(), time: None, layer_id: None }
            } else {
                TriggerEvent::TimelineReach { cue_point_id: None, time: Some(1000.0), layer_id: on_layer.clone() }
            }),
        }
        if by_cue {
            if options.is_empty() {
                p { class: "studio-muted", {tr("This slide has no cue points. Add one on the timeline.")} }
            }
            Select { label: tr("Cue point"), wide: true, value: cue_value, options,
                on_change: move |v: String| if let Some(id) = parse_id(&v) {
                    set.call(TriggerEvent::TimelineReach { cue_point_id: Some(id), time: None, layer_id: None })
                } }
        } else {
            if !timelines.is_empty() && timelines.len() > 1 {
                Select { label: tr("On the timeline of"), wide: true, value: layer_value, options: timelines,
                    on_change: move |v: String| set.call(TriggerEvent::TimelineReach { cue_point_id: None, time, layer_id: parse_id(&v) }) }
            }
            label { class: "studio-field",
                span { {tr("Seconds from slide start")} }
                input {
                    r#type: "number",
                    min: "0",
                    step: "0.1",
                    value: "{number(seconds)}",
                    oninput: move |e| if let Ok(s) = e.value().parse::<f64>() {
                        if s.is_finite() && s >= 0.0 {
                            set.call(TriggerEvent::TimelineReach { cue_point_id: None, time: Some((s * 1000.0).round()), layer_id: for_time.clone() })
                        }
                    },
                    onkeydown: crate::editor::dialog::keep_key,
                }
            }
            if !hint.is_empty() {
                span { class: "studio-muted", "{hint}" }
            }
        }
    }
}

/// A field that records the next key pressed in it. The player passes
/// characters and Enter to key triggers; other keys are ignored there, so
/// they are ignored here.
fn key_fields(key: &str, set: Callback<TriggerEvent>) -> Element {
    let shown = key_label(key);
    rsx! {
        label { class: "studio-field wide",
            span { {tr("Key")} }
            input {
                r#type: "text",
                class: "key-capture",
                readonly: true,
                value: "{shown}",
                placeholder: tr("Click here, then press a key"),
                onkeydown: move |e| {
                    e.stop_propagation();
                    let captured = match e.key() {
                        Key::Character(c) => Some(c),
                        Key::Enter => Some("Enter".to_owned()),
                        _ => None,
                    };
                    if let Some(k) = captured {
                        e.prevent_default();
                        set.call(TriggerEvent::KeyPress { key: k });
                    }
                },
            }
        }
        p { class: "studio-muted", {tr("Letters, numbers, symbols, Space and Enter work while the course plays. Arrow keys move between slides.")} }
    }
}

fn swipe_fields(direction: SwipeDirection, set: Callback<TriggerEvent>) -> Element {
    let key = super::sentence::swipe_label(direction);
    rsx! {
        Select {
            label: tr("Direction"),
            wide: true,
            value: key,
            options: vec![Opt::new("left", tr("Left")), Opt::new("right", tr("Right")), Opt::new("up", tr("Up")), Opt::new("down", tr("Down"))],
            on_change: move |v: String| set.call(TriggerEvent::Swipe {
                direction: match v.as_str() {
                    "right" => SwipeDirection::Right,
                    "up" => SwipeDirection::Up,
                    "down" => SwipeDirection::Down,
                    _ => SwipeDirection::Left,
                },
            }),
        }
    }
}

/// Any question, or the question on a quiz slide.
fn question_select(l: &Lookup, current: Option<&Id>, on_pick: impl Fn(Option<Id>) + 'static) -> Element {
    let mut options = vec![Opt::new("", tr("Any question"))];
    if let Some(q) = l.question_id() {
        options.push(Opt::new(q, tr("The question on this slide")));
    }
    rsx! {
        Select { label: tr("Question"), wide: true, value: current.map(id_value).unwrap_or_default(), options,
            on_change: move |v: String| on_pick(parse_id(&v)) }
    }
}
