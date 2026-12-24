//! Storyline importer: turns an Articulate Storyline 360 `.story` file into a
//! SCORMCraft course.
//!
//! A `.story` file is a zip of OOXML-style XML: `story/story.xml` (scenes,
//! variables, the media library), one `story/slides/slide*.xml` per slide
//! (objects with positions, timing, states and triggers) and the media under
//! `story/media/`. [`import`] converts what has a SCORMCraft equivalent, hands
//! back the media files the course refers to, and lists in `notes` what it
//! changed or could not carry over.
//!
//! The files are returned with placeholder paths in the course, the same
//! contract as the SCORM importer's: the caller uploads each file as an asset
//! and then calls [`resolve`] with their real locations.

mod archive;
mod build;
mod color;
mod ctx;
mod error;
mod fonts;
mod masters;
mod media;
mod path;
mod preset;
mod question;
mod shapes;
mod slide;
mod story;
#[cfg(test)]
mod testing;
mod text;
mod trigger;
mod vtt;
pub use vtt::parse as caption_cues;
mod xml;

pub use archive::looks_like_story;
pub use error::ImportError;
pub use media::PLACEHOLDER_PREFIX;
pub use scormcraft_scorm::{resolve, ImportAsset};

use scormcraft_core::schema::Course;

/// Upper bound on the file's own size; larger uploads are refused unread.
pub const MAX_INPUT_BYTES: usize = 1024 * 1024 * 1024;

/// A finished import.
#[derive(Debug)]
pub struct Imported {
    pub course: Course,
    /// Files the course refers to, awaiting upload (see [`resolve`]).
    pub assets: Vec<ImportAsset>,
    /// Things the importer changed, dropped or could not carry over.
    pub notes: Vec<String>,
}

/// Import a Storyline file given as zip bytes.
pub fn import(bytes: &[u8]) -> Result<Imported, ImportError> {
    import_limited(bytes, u64::MAX)
}

/// Like [`import`], with the most bytes the file's entries may expand to set
/// by the caller. A server passes a small multiple of its upload limit; the
/// desktop app keeps the large default.
pub fn import_limited(bytes: &[u8], max_expanded: u64) -> Result<Imported, ImportError> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(ImportError::TooLarge);
    }
    build::build(archive::Package::read_limited(bytes, max_expanded)?)
}

#[cfg(test)]
mod import_tests;
