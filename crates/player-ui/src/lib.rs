//! The learner-facing player UI: the chrome a course's layout asks for,
//! panels, quiz panel, results, and the engine wiring. Shared by `player-web` and the studio's preview.

mod app;
mod chrome;
mod dialog;
mod focus;
mod icons;
mod lms;
mod look;
mod narration;
mod panels;
mod quiz;
mod shell;
mod transition;
mod xapi;

pub use app::{Player, STYLES};
pub use xapi::{xapi_start, XapiStart};
