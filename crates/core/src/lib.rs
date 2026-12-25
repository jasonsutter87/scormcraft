//! SCORMCraft's domain model: course data types, their format rules and their
//! structural validation. Shared by the server, studio, player and CLI.

pub mod access;
pub mod compat;
pub mod deadline;
pub mod language;
pub mod limits;
pub mod media;
pub mod review;
pub mod schema;
pub mod text;
pub use text::html_nests_too_deeply;
pub mod types;
pub mod validate;
pub mod xml_guard;

pub use types::*;
pub use validate::{Issue, Validate, ValidationErrors, Validator};
