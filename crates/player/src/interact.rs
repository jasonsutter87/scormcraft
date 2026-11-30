//! What a learner's pointer does to a block besides firing its triggers:
//! the built-in action of a button or hotspot, the hover and down states,
//! and the selected and visited states a click sets.
//!
//! Both are pure functions of the block, so the engine only has to decide
//! when to call them.

use scormcraft_core::schema::{
    is_safe_action_target, Block, BlockKind, ButtonActionType, HotspotActionType, Localized, LinkTarget, TriggerAction,
};
use scormcraft_core::Id;

use crate::engine::Refusal;

/// The trigger action equivalent to a button's or hotspot's own action, so
/// clicking it behaves exactly like a click trigger with that action.
///
/// `None` means the block has nothing to run. A target that can't be
/// followed (not an id, or an unsafe URL) is an `UnknownTarget` refusal
/// rather than an error: the course may have been authored by hand, and a
/// bad target must never take the player down. An id that names nothing is
/// refused later, when the action runs.
pub(crate) fn builtin_action(block: &Block) -> Option<Result<TriggerAction, Refusal>> {
    match &block.kind {
        BlockKind::Button { action: Some(a), .. } => Some(match a.kind {
            ButtonActionType::NextSlide => Ok(TriggerAction::NextSlide),
            ButtonActionType::PrevSlide => Ok(TriggerAction::PrevSlide),
            ButtonActionType::Submit => Ok(TriggerAction::SubmitResults),
            ButtonActionType::GoToSlide => {
                id_target(a.target.as_deref()).map(|slide_id| TriggerAction::GoToSlide { slide_id })
            }
            ButtonActionType::OpenUrl => open_url(a.target.as_deref()),
        }),
        BlockKind::Hotspot { action: Some(a), feedback, .. } => match a.kind {
            HotspotActionType::GoToSlide => {
                Some(id_target(a.target.as_deref()).map(|slide_id| TriggerAction::GoToSlide { slide_id }))
            }
            HotspotActionType::ShowLayer => {
                Some(id_target(a.target.as_deref()).map(|layer_id| TriggerAction::ShowLayer { layer_id }))
            }
            // Feedback is the hotspot's own text; without any there is nothing to show.
            HotspotActionType::ShowFeedback => feedback.as_ref().map(|f| {
                Ok(TriggerAction::ShowFeedback { message: Localized(f.0.clone()), style: Default::default() })
            }),
        },
        _ => None,
    }
}

fn id_target(target: Option<&str>) -> Result<Id, Refusal> {
    target.and_then(|t| Id::try_from(t).ok()).ok_or(Refusal::UnknownTarget)
}

fn open_url(target: Option<&str>) -> Result<TriggerAction, Refusal> {
    match target {
        Some(url) if is_safe_action_target(true, url) => {
            Ok(TriggerAction::OpenUrl { url: url.to_owned(), target: LinkTarget::Blank })
        }
        _ => Err(Refusal::UnknownTarget),
    }
}

/// The state a click leaves a block in, from its `base` state, or `None`
/// to leave it. A block with a `selected` state toggles it; one with a
/// `visited` state takes it on its first click and keeps it. Only a block
/// resting in its initial state changes (or, for `selected`, one showing it):
/// a state a trigger set wins.
pub(crate) fn clicked_state(block: &Block, base: &str) -> Option<String> {
    let has = |name: &str| block.base.states.iter().any(|s| s.name == name);
    let resting = base == block.base.initial_state || base == "normal";
    if has("selected") {
        if base == "selected" {
            return Some(block.base.initial_state.clone());
        }
        return resting.then(|| "selected".to_owned());
    }
    (has("visited") && resting && base != "visited").then(|| "visited".to_owned())
}

/// Where the pointer is on a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pointer {
    Over,
    Down,
}

/// The state a block shows given its `base` state (from triggers or its
/// initial state) and the pointer. Hover and down only apply to a block
/// that is resting: a block a trigger has put in another state, or
/// disabled or hidden, keeps it. Pressing falls back to the hover state
/// when the block has no down state.
pub(crate) fn shown_state<'a>(block: &'a Block, base: &'a str, pointer: Option<Pointer>) -> &'a str {
    let resting = (base == block.base.initial_state || base == "normal") && !matches!(base, "disabled" | "hidden");
    if !resting {
        return base;
    }
    let named = |name: &str| block.base.states.iter().find(|s| s.name == name).map(|s| s.name.as_str());
    match pointer {
        Some(Pointer::Down) => named("down").or_else(|| named("hover")),
        Some(Pointer::Over) => named("hover"),
        None => None,
    }
    .unwrap_or(base)
}
