//! The course runtime: a deterministic engine that plays a SCORMCraft course.
//!
//! The engine has no I/O. Callers feed it [`Input`]s (navigation, clicks,
//! answers, elapsed time) and carry out the [`Effect`]s it returns (show a
//! layer, play media, report completion). The browser player, the studio's
//! preview and LMS tracking all drive the same engine.

pub mod engine;
pub mod grade;
mod interact;
pub mod lms;
pub mod xapi;
pub mod route;
pub mod vars;

pub use engine::{Effect, Input, Player, PlayerState, Refusal};
pub use grade::{Answer, Grade};
