//! A trigger as a sentence a course designer can read: "Jump to slide
//! Results — when the user clicks Button 1 — if score ≥ 80". Each part is a
//! list of segments so the pane can emphasise names and flag references
//! that no longer resolve.

use scormcraft_core::schema::{
    ComparisonOperator, Condition, FeedbackStyle, LinkTarget, LogicOperator, NavDirection, SetOperator, SwipeDirection,
    Trigger, TriggerAction, TriggerEvent, BUILTIN_STATES,
};
use scormcraft_core::Id;

use super::lookup::{number, seconds, value_text, Lookup};

/// One piece of a sentence.
#[derive(Debug, Clone, PartialEq)]
pub enum Seg {
    /// Plain wording.
    Text(String),
    /// The name of something the trigger points at.
    Name(String),
    /// A reference that resolves to nothing; holds what kind of thing it was.
    Missing(&'static str),
}

/// Segments of one phrase.
pub type Phrase = Vec<Seg>;

fn t(s: &str) -> Seg {
    Seg::Text(s.to_owned())
}

fn name(s: impl Into<String>) -> Seg {
    Seg::Name(s.into())
}

/// A name looked up, or a `Missing` marker for what it should have been.
fn found(name_of: Option<String>, what: &'static str) -> Seg {
    name_of.map_or(Seg::Missing(what), Seg::Name)
}

/// The phrase as plain text; missing references read "(missing layer)".
pub fn plain(phrase: &[Seg]) -> String {
    phrase
        .iter()
        .map(|s| match s {
            Seg::Text(x) | Seg::Name(x) => x.clone(),
            Seg::Missing(what) => format!("(missing {what})"),
        })
        .collect()
}

/// The kinds of dangling reference in `phrases`, once each, in order.
fn missing_kinds(phrases: &[&[Seg]]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for s in phrases.iter().flat_map(|p| p.iter()) {
        if let Seg::Missing(w) = s {
            if !out.contains(w) {
                out.push(w);
            }
        }
    }
    out
}

/// The whole trigger, part by part.
#[derive(Debug, Clone, PartialEq)]
pub struct Sentence {
    pub actions: Vec<Phrase>,
    pub when: Phrase,
    /// Empty when the trigger has no conditions.
    pub conditions: Phrase,
}

impl Sentence {
    pub fn of(trigger: &Trigger, lookup: &Lookup) -> Self {
        Self {
            actions: trigger.actions.iter().map(|a| action_phrase(a, lookup)).collect(),
            when: event_phrase(&trigger.event, lookup),
            conditions: all_conditions_phrase(trigger, lookup),
        }
    }

    /// Kinds of dangling reference anywhere in the sentence.
    pub fn missing(&self) -> Vec<&'static str> {
        let mut all: Vec<&[Seg]> = self.actions.iter().map(Vec::as_slice).collect();
        all.push(&self.when);
        all.push(&self.conditions);
        missing_kinds(&all)
    }

    /// "Do this, then that — when … — if …" as one string.
    pub fn to_plain(&self) -> String {
        let mut s = self.actions.iter().map(|a| plain(a)).collect::<Vec<_>>().join(", then ");
        s.push_str(" — ");
        s.push_str(&plain(&self.when));
        if !self.conditions.is_empty() {
            s.push_str(" — ");
            s.push_str(&plain(&self.conditions));
        }
        s
    }
}

fn object(l: &Lookup, id: &Id) -> Seg {
    found(l.block_label(id), "object")
}

pub fn event_phrase(event: &TriggerEvent, l: &Lookup) -> Phrase {
    match event {
        TriggerEvent::Click { target_id } => vec![t("when the user clicks "), object(l, target_id)],
        TriggerEvent::Hover { target_id } => vec![t("when the user hovers over "), object(l, target_id)],
        TriggerEvent::SlideStart => vec![t("when the slide starts")],
        TriggerEvent::SlideEnd => vec![t("when the slide ends")],
        TriggerEvent::TimelineEnd => vec![t("when the timeline ends")],
        TriggerEvent::TimelineReach { cue_point_id: Some(id), .. } => {
            vec![t("when the timeline reaches "), found(l.cue_label(id), "cue point")]
        }
        TriggerEvent::TimelineReach { time: Some(ms), layer_id: Some(layer), .. } => {
            vec![t("when the timeline of layer "), found(l.layer_name(layer).map(str::to_owned), "layer"), t(" reaches "), name(seconds(*ms))]
        }
        TriggerEvent::TimelineReach { time: Some(ms), .. } => vec![t("when the timeline reaches "), name(seconds(*ms))],
        TriggerEvent::TimelineReach { .. } => vec![t("when the timeline reaches "), Seg::Missing("time")],
        TriggerEvent::VariableChange { variable_id } => {
            vec![t("when "), found(l.variable(variable_id).map(|v| v.name.clone()), "variable"), t(" changes")]
        }
        TriggerEvent::MediaComplete { object_id } => vec![t("when "), object(l, object_id), t(" finishes playing")],
        TriggerEvent::MotionComplete { path_id } => vec![t("when "), found(l.path_label(path_id), "motion path"), t(" finishes")],
        TriggerEvent::StateChange { target_id, state: Some(state) } => {
            vec![t("when "), object(l, target_id), t(" changes to state "), name(state.clone())]
        }
        TriggerEvent::StateChange { target_id, state: None } => vec![t("when "), object(l, target_id), t(" changes state")],
        TriggerEvent::LayerStart { layer_id } => vec![t("when layer "), found(l.layer_name(layer_id).map(str::to_owned), "layer"), t(" is shown")],
        TriggerEvent::NextButton => vec![t("when the user presses Next")],
        TriggerEvent::PrevButton => vec![t("when the user presses Previous")],
        TriggerEvent::DragDrop { source_id, target_id } => {
            vec![t("when "), object(l, source_id), t(" is dropped on "), object(l, target_id)]
        }
        TriggerEvent::KeyPress { key } => vec![t("when the user presses "), name(key_label(key))],
        TriggerEvent::Swipe { direction } => vec![t("when the user swipes "), name(swipe_label(*direction))],
        TriggerEvent::QuizPass { .. } => vec![t("when the learner answers correctly")],
        TriggerEvent::QuizFail { .. } => vec![t("when the learner answers incorrectly")],
    }
}

/// A key as it reads: a space is "Space", letters are upper-cased.
pub fn key_label(key: &str) -> String {
    match key {
        " " => "Space".to_owned(),
        k if k.chars().count() == 1 => k.to_uppercase(),
        k => k.to_owned(),
    }
}

pub fn swipe_label(d: SwipeDirection) -> &'static str {
    match d {
        SwipeDirection::Left => "left",
        SwipeDirection::Right => "right",
        SwipeDirection::Up => "up",
        SwipeDirection::Down => "down",
    }
}

/// Whether `state` is one the block can be switched to.
pub fn state_exists(l: &Lookup, block: &Id, state: &str) -> Option<bool> {
    l.block(block).map(|b| BUILTIN_STATES.contains(&state) || b.base.states.iter().any(|s| s.name == state))
}

pub fn action_phrase(action: &TriggerAction, l: &Lookup) -> Phrase {
    let layer = |id: &Id| found(l.layer_name(id).map(str::to_owned), "layer");
    let var = |id: &Id| found(l.variable(id).map(|v| v.name.clone()), "variable");
    match action {
        TriggerAction::GoToSlide { slide_id } => {
            vec![t("Jump to slide "), found(l.slide_name(slide_id).map(str::to_owned), "slide")]
        }
        TriggerAction::GoToScene { scene_id } => {
            vec![t("Jump to scene "), found(l.scene_name(scene_id).map(str::to_owned), "scene")]
        }
        TriggerAction::NextSlide => vec![t("Go to the next slide")],
        TriggerAction::PrevSlide => vec![t("Go back to the previous slide")],
        TriggerAction::ShowLayer { layer_id } => vec![t("Show layer "), layer(layer_id)],
        TriggerAction::HideLayer { layer_id } => vec![t("Hide layer "), layer(layer_id)],
        TriggerAction::ToggleLayer { layer_id } => vec![t("Toggle layer "), layer(layer_id)],
        TriggerAction::SetVariable { variable_id, value, operator } => {
            let (v, x) = (var(variable_id), name(value_text(value)));
            match operator {
                SetOperator::Set => vec![t("Set "), v, t(" to "), x],
                SetOperator::Add => vec![t("Add "), x, t(" to "), v],
                SetOperator::Subtract => vec![t("Subtract "), x, t(" from "), v],
                SetOperator::Multiply => vec![t("Multiply "), v, t(" by "), x],
                SetOperator::Toggle => vec![t("Toggle "), v],
            }
        }
        TriggerAction::SubmitResults => vec![t("Submit results")],
        TriggerAction::ExitCourse => vec![t("Exit the course")],
        TriggerAction::PlayMedia { object_id } => vec![t("Play "), object(l, object_id)],
        TriggerAction::PauseMedia { object_id } => vec![t("Pause "), object(l, object_id)],
        TriggerAction::PauseTimeline => vec![t("Pause the timeline")],
        TriggerAction::ResumeTimeline => vec![t("Resume the timeline")],
        TriggerAction::RestartTimeline => vec![t("Restart the timeline")],
        TriggerAction::OpenUrl { url, target } => {
            let mut p = vec![t("Open "), name(url.clone())];
            if *target == LinkTarget::Current {
                p.push(t(" in this tab"));
            }
            p
        }
        TriggerAction::PlayAudio { src } => vec![t("Play audio "), name(src.as_str())],
        TriggerAction::ShowFeedback { message, style } => {
            let text = message.0.values().next().cloned().unwrap_or_default();
            vec![t(&format!("Show {} message ", feedback_label(*style))), name(format!("“{text}”"))]
        }
        TriggerAction::AddClass { target_id, class_name } => {
            vec![t("Add class "), name(class_name.clone()), t(" to "), object(l, target_id)]
        }
        TriggerAction::SetState { target_id, state } => {
            let state_seg = if state_exists(l, target_id, state) == Some(false) { Seg::Missing("state") } else { name(state.clone()) };
            vec![t("Change "), object(l, target_id), t(" to state "), state_seg]
        }
        TriggerAction::MoveAlongPath { path_id } => vec![t("Move along "), found(l.path_label(path_id), "motion path")],
        TriggerAction::OpenLightbox { slide_id } => {
            vec![t("Show slide "), found(l.slide_name(slide_id).map(str::to_owned), "slide"), t(" in a lightbox")]
        }
        TriggerAction::RestartCourse => vec![t("Restart the course")],
        TriggerAction::LockNavigation { direction } => vec![t(&format!("Lock {} navigation", direction_label(*direction)))],
        TriggerAction::UnlockNavigation { direction } => {
            vec![t(&format!("Unlock {} navigation", direction_label(*direction)))]
        }
    }
}

fn feedback_label(s: FeedbackStyle) -> &'static str {
    match s {
        FeedbackStyle::Success => "a success",
        FeedbackStyle::Error => "an error",
        FeedbackStyle::Info => "an info",
    }
}

fn direction_label(d: NavDirection) -> &'static str {
    match d {
        NavDirection::Next => "forward",
        NavDirection::Prev => "backward",
        NavDirection::Both => "all",
    }
}

/// The symbol for a comparison.
pub fn operator_symbol(op: ComparisonOperator) -> &'static str {
    match op {
        ComparisonOperator::Eq => "=",
        ComparisonOperator::Ne => "≠",
        ComparisonOperator::Gt => ">",
        ComparisonOperator::Lt => "<",
        ComparisonOperator::Ge => "≥",
        ComparisonOperator::Le => "≤",
    }
}

/// "if score ≥ 80 and done = true". Empty without conditions.
pub fn conditions_phrase(conditions: &[Condition], l: &Lookup) -> Phrase {
    let mut out = Phrase::new();
    for (i, c) in conditions.iter().enumerate() {
        if i == 0 {
            out.push(t("if "));
        } else {
            out.push(t(match c.logic_operator.unwrap_or(LogicOperator::And) {
                LogicOperator::And => " and ",
                LogicOperator::Or => " or ",
            }));
        }
        out.push(found(l.variable(&c.variable_id).map(|v| v.name.clone()), "variable"));
        out.push(t(&format!(" {} ", operator_symbol(c.operator))));
        match &c.compare_variable_id {
            Some(other) => out.push(found(l.variable(other).map(|v| v.name.clone()), "variable")),
            None => out.push(name(value_text(&c.value))),
        }
    }
    out
}

/// "if score ≥ 80 and Button 1 is in state Active": the variable conditions,
/// then the object states. Empty without either.
pub fn all_conditions_phrase(trigger: &Trigger, l: &Lookup) -> Phrase {
    let mut out = conditions_phrase(&trigger.conditions, l);
    for (i, c) in trigger.state_conditions.iter().enumerate() {
        out.push(t(if out.is_empty() && i == 0 { "if " } else { " and " }));
        out.push(object(l, &c.target_id));
        out.push(t(if c.negate { " is not in state " } else { " is in state " }));
        out.push(if state_exists(l, &c.target_id, &c.state) == Some(false) { Seg::Missing("state") } else { name(c.state.clone()) });
    }
    out
}

/// A time for display next to a time field: "2.5 s", "1 min 30 s".
pub fn time_hint(ms: f64) -> String {
    if ms >= 60_000.0 {
        format!("{} min {} s", (ms / 60_000.0).floor(), number(((ms % 60_000.0) / 1000.0).round()))
    } else {
        seconds(ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::triggers::lookup::fixture::{course, id};
    use scormcraft_core::schema::ScalarValue;

    fn trigger(event: TriggerEvent, actions: Vec<TriggerAction>) -> Trigger {
        Trigger { id: id(100), name: None, event, conditions: vec![], state_conditions: vec![], actions, once: false, enabled: true }
    }

    fn sentence(t: &Trigger) -> Sentence {
        let c = course();
        let slide = c.find_slide(&id(3)).unwrap();
        Sentence::of(t, &Lookup::new(&c, slide))
    }

    #[test]
    fn jump_on_click_with_condition() {
        let mut tr = trigger(TriggerEvent::Click { target_id: id(4) }, vec![TriggerAction::GoToSlide { slide_id: id(7) }]);
        tr.conditions.push(Condition {
            variable_id: id(50),
            operator: ComparisonOperator::Ge,
            value: ScalarValue::Number(80.0),
            logic_operator: None,
            compare_variable_id: None,
        });
        assert_eq!(sentence(&tr).to_plain(), "Jump to slide Done — when the user clicks Start — if score ≥ 80");
    }

    #[test]
    fn storyline_style_triggers_read_naturally() {
        let tr = trigger(TriggerEvent::NextButton, vec![TriggerAction::OpenLightbox { slide_id: id(7) }]);
        assert_eq!(sentence(&tr).to_plain(), "Show slide Done in a lightbox — when the user presses Next");
        let mut tr = trigger(TriggerEvent::StateChange { target_id: id(4), state: Some("Down".into()) }, vec![TriggerAction::RestartCourse]);
        tr.state_conditions.push(scormcraft_core::schema::StateCondition { target_id: id(9), state: "hover".into(), negate: true });
        assert_eq!(
            sentence(&tr).to_plain(),
            "Restart the course — when Start changes to state Down — if Button 2 is not in state hover"
        );
    }

    #[test]
    fn several_actions_read_in_order() {
        let tr = trigger(
            TriggerEvent::SlideStart,
            vec![
                TriggerAction::SetVariable { variable_id: id(50), value: ScalarValue::Number(5.0), operator: SetOperator::Add },
                TriggerAction::ShowLayer { layer_id: id(5) },
            ],
        );
        assert_eq!(sentence(&tr).to_plain(), "Add 5 to score, then Show layer Popup — when the slide starts");
    }

    #[test]
    fn conditions_join_with_their_logic_operator() {
        let c = course();
        let slide = c.find_slide(&id(3)).unwrap();
        let conds = vec![
            Condition { variable_id: id(50), operator: ComparisonOperator::Lt, value: ScalarValue::Number(3.0), logic_operator: None, compare_variable_id: None },
            Condition {
                variable_id: id(51),
                operator: ComparisonOperator::Eq,
                value: ScalarValue::Bool(true),
                logic_operator: Some(LogicOperator::Or),
                compare_variable_id: None,
            },
        ];
        assert_eq!(plain(&conditions_phrase(&conds, &Lookup::new(&c, slide))), "if score < 3 or done = true");
    }

    #[test]
    fn deleted_targets_are_flagged_not_hidden() {
        let tr = trigger(TriggerEvent::Click { target_id: id(99) }, vec![TriggerAction::ShowLayer { layer_id: id(98) }]);
        let s = sentence(&tr);
        assert_eq!(s.to_plain(), "Show layer (missing layer) — when the user clicks (missing object)");
        assert_eq!(s.missing(), vec!["layer", "object"]);
    }

    #[test]
    fn unknown_state_is_flagged_and_builtin_is_not() {
        let known = trigger(TriggerEvent::SlideStart, vec![TriggerAction::SetState { target_id: id(4), state: "hover".into() }]);
        assert!(sentence(&known).missing().is_empty());
        let unknown = trigger(TriggerEvent::SlideStart, vec![TriggerAction::SetState { target_id: id(4), state: "glowing".into() }]);
        assert_eq!(sentence(&unknown).missing(), vec!["state"]);
    }

    #[test]
    fn keys_and_times_read_naturally() {
        assert_eq!(key_label(" "), "Space");
        assert_eq!(key_label("a"), "A");
        assert_eq!(key_label("Enter"), "Enter");
        let tr = trigger(TriggerEvent::TimelineReach { cue_point_id: None, time: Some(2500.0), layer_id: None }, vec![TriggerAction::NextSlide]);
        assert_eq!(sentence(&tr).to_plain(), "Go to the next slide — when the timeline reaches 2.5 s");
        assert_eq!(time_hint(90_000.0), "1 min 30 s");
    }
}
