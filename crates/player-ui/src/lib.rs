//! The learner-facing player UI: chrome, quiz panel, results, and the
//! engine wiring. Shared by `player-web` and the studio's preview.

mod app;
mod chrome;
mod lms;
mod narration;
mod quiz;

pub use app::{Player, STYLES};
