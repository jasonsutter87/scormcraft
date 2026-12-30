//! The course runtime: a deterministic engine that plays a SCORMCraft course.
//!
//! The engine has no I/O. Callers feed it [`Input`]s (navigation, clicks,
//! answers, elapsed time) and carry out the [`Effect`]s it returns (show a
//! layer, play media, report completion). The browser player, the studio's
//! preview and LMS tracking all drive the same engine.

pub mod cmi5;
pub mod completion;
pub mod engine;
pub mod grade;
pub mod guard;
mod interact;
pub mod learner;
pub mod lms;
pub mod xapi;
pub mod route;
pub mod script;
pub mod vars;

pub use engine::{Effect, Input, Player, PlayerState, Refusal};
pub use grade::{Answer, Grade};
pub use learner::Learner;

use std::sync::Arc;

use scormcraft_core::schema::Course;
use scormcraft_core::Id;

/// The slides whose triggers run away: entering the slide raises
/// [`Effect::TriggerLimit`]. For the studio's course checks, so authors hear
/// about a loop before a learner meets it. Each slide is entered on a fresh
/// player, so the cost is bounded by [`engine::MAX_CHAIN_ACTIONS`] per slide.
pub fn runaway_slides(course: &Arc<Course>) -> Vec<Id> {
    let count = course.slides().count();
    let mut out = Vec::new();
    for position in 0..count {
        let mut player = Player::resume(course.clone(), PlayerState { position, ..Default::default() });
        let fx = player.handle(Input::Start);
        if fx.iter().any(|e| matches!(e, Effect::TriggerLimit { .. })) {
            out.push(player.current_slide().id().clone());
        }
    }
    out
}
