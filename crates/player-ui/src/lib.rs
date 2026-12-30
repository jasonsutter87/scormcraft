//! The learner-facing player UI: the chrome a course's layout asks for,
//! panels, quiz panel, results, and the engine wiring. Shared by `player-web` and the studio's preview.

#[macro_use]
mod i18n;
mod app;
mod board;
mod captions;
mod chrome;
mod dialog;
mod focus;
mod guard;
mod hosted;
mod icons;
mod live;
mod lms;
mod look;
mod narration;
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(target_arch = "wasm32")]
mod offline;
mod panels;
mod prefs;
mod quiz;
mod script;
mod shell;
mod skin;
mod still;
mod transition;
mod xapi;

pub use app::{Player, PHONE_WIDTH, STYLES};
pub use hosted::{hosted_start, HostedStart};
pub use live::LiveStart;
pub use i18n::lang_for;
pub use look::question_look;
pub use script::ScriptFrame;
pub use still::{Still, StillView};
/// An audio element in the Mac app's window, driven from Rust.
#[cfg(not(target_arch = "wasm32"))]
pub use native::Audio as NativeAudio;
pub use xapi::{xapi_start, XapiStart};
