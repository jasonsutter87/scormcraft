//! SCORM importer (work in progress).

mod archive;
mod assets;
mod error;
mod manifest;
mod model;
mod xml;

pub use error::ImportError;

/// Upper bound on the zip's own size; larger uploads are refused unread.
pub const MAX_INPUT_BYTES: usize = 100 * 1024 * 1024;
