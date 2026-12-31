//! JavaScript an author put in a course.
//!
//! The engine never runs it. The host does, on its own in a sandbox (see
//! `scormcraft-player-ui`'s `script`), and tells it what the course looks like
//! now, a [`World`]. The script answers with [`Call`]s, which name things as
//! the author does. Each becomes a trigger action, so a script can do what
//! the author's triggers can and nothing else: it can't answer a question, set
//! the score, open a page or see the LMS.

use std::collections::BTreeMap;

use scormcraft_core::limits::MAX_TEXT;
use scormcraft_core::schema::{Block, Course, NavDirection, ScalarValue, Slide, TriggerAction};
use serde::{Deserialize, Serialize};

/// Most calls taken from a script at once.
pub const MAX_CALLS: usize = 200;

/// How many scripts other scripts may set off in a second, by the triggers
/// that wait for what they change.
pub const MAX_SET_OFF: u32 = 50;

/// What a script may ask for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Call {
    Set { name: String, value: ScalarValue },
    State { object: String, state: String },
    ShowLayer { layer: String },
    HideLayer { layer: String },
    GoTo { slide: String },
    Next,
    Previous,
    Lock,
    Unlock,
}

/// The course as a script sees it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct World {
    /// The slide's name.
    pub slide: String,
    pub variables: BTreeMap<String, ScalarValue>,
    /// The state of each object that has a name.
    pub objects: BTreeMap<String, String>,
}

/// Whether anything in the course is JavaScript.
pub fn has_scripts(course: &Course) -> bool {
    course.script.is_some()
        || course.slides().any(|s| s.base.script.is_some() || s.base.triggers.iter().any(|t| t.actions.iter().any(|a| matches!(a, TriggerAction::RunJavaScript { .. }))))
}

fn named<'a>(slide: &'a Slide, name: &str) -> Option<&'a Block> {
    slide.all_blocks().into_iter().find(|b| b.base.name.as_deref() == Some(name))
}

/// The action a call stands for, or what is wrong with it.
pub(crate) fn action(call: &Call, course: &Course, slide: &Slide) -> Result<TriggerAction, String> {
    let layer = |name: &str| slide.base.layers.iter().find(|l| l.name == name).map(|l| l.id.clone()).ok_or_else(|| format!("there is no layer \"{name}\" on this slide"));
    Ok(match call {
        Call::Set { name, value } => {
            let v = course.variables.iter().find(|v| &v.name == name).ok_or_else(|| format!("there is no variable \"{name}\""))?;
            if v.is_managed() {
                return Err(format!("\"{name}\" is set by the player"));
            }
            if std::mem::discriminant(&v.default_value) != std::mem::discriminant(value) {
                return Err(format!("\"{name}\" holds another kind of value"));
            }
            if matches!(value, ScalarValue::Number(n) if !n.is_finite()) {
                return Err(format!("\"{name}\" can't be set to that number"));
            }
            if matches!(value, ScalarValue::String(s) if s.chars().count() > MAX_TEXT) {
                return Err(format!("\"{name}\" can't hold more than {MAX_TEXT} characters"));
            }
            TriggerAction::SetVariable { variable_id: v.id.clone(), value: value.clone(), operator: Default::default() }
        }
        Call::State { object, state } => {
            let b = named(slide, object).ok_or_else(|| format!("there is no object \"{object}\" on this slide"))?;
            let known = scormcraft_core::schema::BUILTIN_STATES.contains(&state.as_str()) || b.base.states.iter().any(|s| &s.name == state);
            if !known {
                return Err(format!("\"{object}\" has no state \"{state}\""));
            }
            TriggerAction::SetState { target_id: b.id().clone(), state: state.clone() }
        }
        Call::ShowLayer { layer: name } => TriggerAction::ShowLayer { layer_id: layer(name)? },
        Call::HideLayer { layer: name } => TriggerAction::HideLayer { layer_id: layer(name)? },
        Call::GoTo { slide: name } => {
            let to = course.slides().find(|s| &s.base.name == name).ok_or_else(|| format!("there is no slide \"{name}\""))?;
            TriggerAction::GoToSlide { slide_id: to.id().clone() }
        }
        Call::Next => TriggerAction::NextSlide,
        Call::Previous => TriggerAction::PrevSlide,
        Call::Lock => TriggerAction::LockNavigation { direction: NavDirection::Next },
        Call::Unlock => TriggerAction::UnlockNavigation { direction: NavDirection::Next },
    })
}
