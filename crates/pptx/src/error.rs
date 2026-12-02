//! What can go wrong importing a deck.

use scormcraft_core::schema::CourseError;

use crate::MAX_INPUT_BYTES;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("the deck is over {} GB, the most SCORMCraft can import", MAX_INPUT_BYTES >> 30)]
    TooLarge,
    #[error("not a readable zip file: {0}")]
    NotAZip(String),
    /// The archive trips a zip-bomb guard (entry count or expanded size).
    #[error("deck exceeds the {0} limit")]
    Limit(&'static str),
    /// An entry would be extracted outside the package (zip-slip).
    #[error("deck contains an unsafe path: {0:?}")]
    UnsafePath(String),
    #[error("not a PowerPoint deck: {0}")]
    NotPptx(String),
    /// The deck parsed but holds no slides.
    #[error("deck has no slides")]
    Empty,
    /// Converted, but the result still fails SCORMCraft validation.
    #[error("{error}")]
    Invalid { error: CourseError, notes: Vec<String> },
}
