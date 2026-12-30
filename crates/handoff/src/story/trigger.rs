//! Triggers, turned round: Storyline hangs one on the object it listens to,
//! and gives it one thing to do.

use std::collections::HashMap;
use std::rc::Rc;

use scormcraft_core::schema::{
    ComparisonOperator, LogicOperator, NavDirection, ScalarValue, SetOperator, Trigger, TriggerAction, TriggerEvent, VariableType,
};
use scormcraft_core::Id;

use crate::guid::NONE;
use super::slide::{seconds, state_name, Named};
use super::Project;
use crate::flat::FlatSlide;
use crate::xml::{esc, n};

/// Triggers by the GUID of the object or layer they are on, and the slide's own.
#[derive(Default)]
pub struct Written {
    pub on: HashMap<String, String>,
    pub slide: String,
    /// Bytes of all of them.
    size: usize,
}

/// The most triggers one course trigger may turn into (one for each part of a group, for each action).
const MAX_COPIES: usize = 400;

enum On {
    Slide,
    One(String),
}

/// The parts of a trigger that change; the rest is always the same.
#[derive(Default, Clone)]
struct Data {
    event: &'static str,
    action: &'static str,
    sub: &'static str,
    intent: &'static str,
    /// Attributes of `slide`, `shape`, `sldLayer` and `other`.
    slide: String,
    shape: Shape,
    layer: String,
    other: Other,
    window: bool,
}

#[derive(Default, Clone)]
struct Shape {
    set: String,
    to: String,
    /// The state watched for, and the objects watched.
    state: String,
    watched: Rc<str>,
}

#[derive(Default, Clone)]
struct Other {
    open: String,
    var: String,
    changed: String,
    op: &'static str,
    text: String,
    number: f64,
    truth: bool,
    time: f64,
    timed: bool,
}

pub fn write(p: &mut Project, s: &FlatSlide, objects: &[Named]) -> Written {
    let mut out = Written::default();
    for t in s.triggers.iter() {
        one(p, t, objects, &mut out);
    }
    // Storyline's own buttons do nothing without a trigger: ours always go on.
    let own = |next: bool| s.triggers.iter().any(|t| t.enabled && matches!((&t.event, next), (TriggerEvent::NextButton, true) | (TriggerEvent::PrevButton, false)));
    for next in [true, false] {
        if !own(next) {
            let d = Data { action: "jumpToSlide", sub: if next { "next" } else { "prev" }, ..button(next) };
            out.slide.push_str(&trig(p, "", true, &d, ""));
        }
    }
    out
}

/// A press of the player's Next or Previous button.
fn button(next: bool) -> Data {
    Data { event: "OnClick", intent: if next { "Next" } else { "Previous" }, ..Data::default() }
}

fn one(p: &mut Project, t: &Trigger, objects: &[Named], out: &mut Written) {
    let find = |id: &Id| objects.iter().filter(|o| o.object.is(id)).map(|o| o.guid.clone()).collect::<Vec<_>>();
    let on_each = |id: &Id| find(id).into_iter().map(On::One).collect::<Vec<_>>();
    let mut data = Data { intent: "Unspecified", ..Data::default() };
    let places = match &t.event {
        TriggerEvent::Click { target_id } => {
            data.event = "OnClick";
            on_each(target_id)
        }
        TriggerEvent::Hover { target_id } => {
            data.event = "OnMouseHover";
            on_each(target_id)
        }
        TriggerEvent::SlideStart => {
            data.event = "OnStart";
            vec![On::Slide]
        }
        TriggerEvent::TimelineEnd => {
            data.event = "OnEnd";
            vec![On::Slide]
        }
        TriggerEvent::TimelineReach { time: Some(ms), layer_id, .. } => {
            data.event = "OnTimelineEvent";
            (data.other.time, data.other.timed) = (*ms, true);
            match layer_id {
                Some(l) => p.layers.get(l).map(|g| On::One(g.clone())).into_iter().collect(),
                None => vec![On::Slide],
            }
        }
        TriggerEvent::LayerStart { layer_id } => {
            data.event = "OnStart";
            p.layers.get(layer_id).map(|g| On::One(g.clone())).into_iter().collect()
        }
        TriggerEvent::StateChange { target_id, state } => {
            data.event = "OnStateChange";
            data.shape.state = state.as_deref().map(state_name).unwrap_or_default();
            // Written once: each thing the trigger does has the whole list.
            data.shape.watched = find(target_id).iter().map(|g| format!("<g>{g}</g>")).collect::<String>().into();
            if data.shape.watched.is_empty() { Vec::new() } else { vec![On::Slide] }
        }
        TriggerEvent::VariableChange { variable_id } => {
            data.event = "OnVariableValueChange";
            match p.vars.get(variable_id) {
                Some((g, _)) => {
                    data.other.changed = g.clone();
                    vec![On::Slide]
                }
                None => Vec::new(),
            }
        }
        TriggerEvent::NextButton | TriggerEvent::PrevButton => {
            data = button(t.event == TriggerEvent::NextButton);
            vec![On::Slide]
        }
        TriggerEvent::SlideEnd
        | TriggerEvent::TimelineReach { .. }
        | TriggerEvent::MediaComplete { .. }
        | TriggerEvent::MotionComplete { .. }
        | TriggerEvent::DragDrop { .. }
        | TriggerEvent::KeyPress { .. }
        | TriggerEvent::Swipe { .. }
        | TriggerEvent::QuizPass { .. }
        | TriggerEvent::QuizFail { .. } => {
            return p.notes.add("Triggers on keys, swipes, drag and drop, quiz results, or the end of media, a motion path or a slide were left out");
        }
    };
    if places.is_empty() {
        return p.notes.add("Triggers on an object that could not be written were left out");
    }
    let Some(conditions) = conditions(p, t, &find) else {
        return p.notes.add("Triggers whose conditions could not be written were left out");
    };
    if t.once {
        p.notes.add("Triggers set to run once run every time");
    }
    let name = t.name.clone().unwrap_or_default();
    let mut left = MAX_COPIES;
    for a in &t.actions {
        for d in act(p, a, &data, &places, &find) {
            for place in &places {
                if left == 0 {
                    return p.notes.add("Triggers on groups of very many objects reach only some of them");
                }
                left -= 1;
                let x = trig(p, &name, t.enabled, &d, &conditions);
                out.size += x.len();
                if p.is_over(out.size) {
                    return;
                }
                match place {
                    On::Slide => out.slide.push_str(&x),
                    On::One(g) => out.on.entry(g.clone()).or_default().push_str(&x),
                }
            }
        }
    }
}

/// `data` with what `a` does; more than one when it does it to a group.
fn act(p: &mut Project, a: &TriggerAction, data: &Data, places: &[On], find: &dyn Fn(&Id) -> Vec<String>) -> Vec<Data> {
    let d = data.clone();
    let slide = |p: &Project, id: &Id| p.slides.get(id).cloned();
    let made = match a {
        TriggerAction::GoToSlide { slide_id } => slide(p, slide_id).map(|g| jump(d, &g)),
        TriggerAction::GoToScene { scene_id } => p.first_of_scene.get(scene_id).and_then(|s| slide(p, s)).map(|g| jump(d, &g)),
        TriggerAction::NextSlide => Some(Data { action: "jumpToSlide", sub: "next", ..d }),
        TriggerAction::PrevSlide => Some(Data { action: "jumpToSlide", sub: "prev", ..d }),
        TriggerAction::OpenLightbox { slide_id } => slide(p, slide_id).map(|g| Data { action: "LightboxSlide", sub: "spec", slide: format!(" lightBoxG=\"{g}\""), ..d }),
        TriggerAction::ShowLayer { layer_id } | TriggerAction::ToggleLayer { layer_id } => {
            if matches!(a, TriggerAction::ToggleLayer { .. }) {
                p.notes.add("Triggers that show or hide a layer in turn only show it");
            }
            p.layers.get(layer_id).map(|g| Data { action: "showSubSlide", sub: "spec", layer: format!(" showG=\"{g}\""), ..d })
        }
        TriggerAction::HideLayer { layer_id } => p.layers.get(layer_id).map(|g| Data { action: "hideSubSlide", sub: "spec", layer: format!(" hideG=\"{g}\""), ..d }),
        TriggerAction::SetVariable { variable_id, value, operator } => p.vars.get(variable_id).cloned().map(|(var, kind)| {
            let op = match operator {
                SetOperator::Set => "ass",
                SetOperator::Add => "add",
                SetOperator::Subtract => "minus",
                SetOperator::Multiply => "mul",
                SetOperator::Toggle => "toggle",
            };
            let (text, number, truth) = scalar(value, kind);
            Data { action: "adjustVar", sub: "next", other: Other { var, op, text, number, truth, ..d.other.clone() }, ..d }
        }),
        // A page beside the course isn't beside the project.
        TriggerAction::OpenUrl { url, .. } if url.starts_with("https://") => Some(Data { action: "jumpToFileUrl", sub: "spec", window: true, other: Other { open: url.clone(), ..d.other.clone() }, ..d }),
        TriggerAction::SetState { target_id, state } => {
            // One more than are written, so that leaving some out is noticed.
            let all: Vec<Data> = find(target_id)
                .into_iter()
                .take(MAX_COPIES + 1)
                .map(|set| Data { action: "changeShapeState", sub: "spec", shape: Shape { set, to: state_name(state), ..d.shape.clone() }, ..d.clone() })
                .collect();
            if !all.is_empty() {
                return all;
            }
            None
        }
        // Storyline names the player's own buttons only from the slide.
        TriggerAction::LockNavigation { direction } | TriggerAction::UnlockNavigation { direction } if matches!(places, [On::Slide]) => {
            let to = if matches!(a, TriggerAction::LockNavigation { .. }) { "Disabled" } else { "Normal" };
            let subs: &[&'static str] = match direction {
                NavDirection::Next => &["next"],
                NavDirection::Prev => &["prev"],
                NavDirection::Both => &["next", "prev"],
            };
            return subs.iter().map(|sub| Data { action: "changeShapeState", sub, shape: Shape { to: to.into(), ..d.shape.clone() }, ..d.clone() }).collect();
        }
        TriggerAction::ExitCourse => Some(Data { action: "exitProject", sub: "next", ..d }),
        TriggerAction::RestartCourse => Some(Data { action: "restartProject", sub: "next", ..d }),
        _ => None,
    };
    if made.is_none() {
        p.notes.add("Actions with no match in Storyline (playing media, feedback messages, moving along a path, the timeline, submitting results) were left out");
    }
    made.into_iter().collect()
}

fn jump(d: Data, slide: &str) -> Data {
    Data { action: "jumpToSlide", sub: "spec", slide: format!(" jumpG=\"{slide}\""), ..d }
}

/// A value as text, a number and yes or no; the variable's kind says which counts.
fn scalar(v: &ScalarValue, kind: VariableType) -> (String, f64, bool) {
    match (kind, v) {
        (VariableType::Number, ScalarValue::Number(x)) => (String::new(), *x, false),
        (VariableType::Boolean, ScalarValue::Bool(b)) => (String::new(), 0.0, *b),
        (VariableType::String, ScalarValue::String(s)) => (s.clone(), 0.0, false),
        (VariableType::String, ScalarValue::Number(x)) => (x.to_string(), 0.0, false),
        (VariableType::String, ScalarValue::Bool(b)) => (b.to_string(), 0.0, false),
        (_, ScalarValue::Number(x)) => (String::new(), *x, *x != 0.0),
        (_, ScalarValue::Bool(b)) => (String::new(), f64::from(u8::from(*b)), *b),
        (_, ScalarValue::String(s)) => (s.clone(), s.trim().parse().unwrap_or(0.0), s == "true"),
    }
}

fn truth(b: bool) -> &'static str {
    if b { "True" } else { "False" }
}

/// The trigger's conditions, or `None` when one of them can't be said: a
/// trigger without it would run when it shouldn't.
fn conditions(p: &mut Project, t: &Trigger, find: &dyn Fn(&Id) -> Vec<String>) -> Option<String> {
    let mut s = String::new();
    // "All of these states" can't be joined to an "or".
    if !t.state_conditions.is_empty() && t.conditions.iter().any(|c| c.logic_operator == Some(LogicOperator::Or)) {
        return None;
    }
    for c in &t.conditions {
        let (var, kind) = p.vars.get(&c.variable_id)?.clone();
        let other = match &c.compare_variable_id {
            Some(id) => Some(p.vars.get(id)?.0.clone()),
            None => None,
        };
        let op = match c.operator {
            ComparisonOperator::Eq => "eq",
            ComparisonOperator::Ne => "noteq",
            ComparisonOperator::Gt => "gt",
            ComparisonOperator::Lt => "lt",
            ComparisonOperator::Ge => "gte",
            ComparisonOperator::Le => "lte",
        };
        let (text, number, yes) = scalar(&c.value, kind);
        s.push_str(&format!(
            "<trigCond g=\"{}\" verG=\"{}\" lightBox=\"false\" op=\"{op}\" strVal1=\"{}\" strVal2=\"\" floatVal1=\"{}\" floatVal2=\"0\" boolVal=\"{}\" varG=\"{var}\" varG2=\"{}\" dataType=\"{}\" andOr=\"{}\">\
             <shapeState shapeG=\"{NONE}\" op=\"eq\" name=\"Normal\" /></trigCond>",
            p.guids.next(),
            p.guids.next(),
            esc(&text),
            number,
            truth(yes),
            other.as_deref().unwrap_or(NONE),
            if other.is_some() { "var" } else { "value" },
            if c.logic_operator == Some(LogicOperator::Or) { "or" } else { "and" },
        ));
    }
    for c in &t.state_conditions {
        // Every part of a group is in the group's state, so one of them answers for it.
        let shape = find(&c.target_id).into_iter().next()?;
        let op = if c.negate { "noteq" } else { "eq" };
        s.push_str(&format!(
            "<trigCond g=\"{}\" verG=\"{}\" lightBox=\"false\" op=\"{op}\" strVal1=\"\" strVal2=\"\" floatVal1=\"0\" floatVal2=\"0\" boolVal=\"\" varG=\"{NONE}\" varG2=\"{NONE}\" dataType=\"state\" andOr=\"and\">\
             <shapeState shapeG=\"{shape}\" op=\"{op}\" name=\"{}\" /></trigCond>",
            p.guids.next(),
            p.guids.next(),
            esc(&state_name(&c.state)),
        ));
    }
    Some(s)
}

fn trig(p: &mut Project, name: &str, enabled: bool, d: &Data, conditions: &str) -> String {
    let gesture = if matches!(d.intent, "Next" | "Previous") { "Button, Gesture" } else { "None" };
    let named = |k: &str, v: &str| if v.is_empty() { String::new() } else { format!(" {k}=\"{}\"", esc(v)) };
    let watched = &d.shape.watched;
    let o = &d.other;
    let window = if d.window { "<browserOptions action=\"new\" ctrls=\"def\" wndSz=\"def\"><custWndSz w=\"800\" h=\"600\" /></browserOptions>" } else { "" };
    format!(
        "<trig g=\"{}\" verG=\"{}\" name=\"{}\" type=\"user\" edit=\"all\" group=\"none\" copiedG=\"{NONE}\"><data enabled=\"{enabled}\" event=\"{}\" action=\"{}\" actSubType=\"{}\" NavigationIntent=\"{}\" NavigationState=\"{gesture}\">\
         <keyPress keys=\"None\" case=\"false\" /><slide{} showNav=\"false\" /><scene /><shape{} setStateName=\"{}\" setstateop=\"ass\" stateInclude=\"all\" statesNot=\"are\" stateName=\"{}\"><stateLst>{watched}</stateLst><dropLst /><intersectLst />\
         <stopIntersectLst /><hoverLst /></shape><clickLst /><sldLayer{} /><video /><audio /><other open=\"{}\" email=\"\" js=\"\"{}{} op=\"{}\" varVal1=\"{}\" useVar=\"false\" dblVal=\"{}\" boolVal=\"{}\" positiveCompletion=\"true\" \
         time=\"{}\" cuePoint=\"{}\" useRandom=\"false\" randomMin=\"0\" randomMax=\"0\">{window}</other><interaction /><frame restore=\"true\" /></data><condLst>{conditions}</condLst></trig>",
        p.guids.next(),
        p.guids.next(),
        esc(name),
        d.event,
        d.action,
        d.sub,
        d.intent,
        d.slide,
        named("setStateG", &d.shape.set),
        esc(&d.shape.to),
        esc(&d.shape.state),
        d.layer,
        esc(&o.open),
        named("varG", &o.var),
        named("varChangeG", &o.changed),
        if o.op.is_empty() { "ass" } else { o.op },
        esc(&o.text),
        n(o.number),
        truth(o.truth),
        seconds(o.time),
        if o.timed { "-2147483648" } else { "0" },
    )
}
