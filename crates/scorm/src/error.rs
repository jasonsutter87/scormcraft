//! What can go wrong importing a package.

use scormcraft_core::schema::CourseError;

use crate::MAX_INPUT_BYTES;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("the package is over {} GB, the most SCORMCraft can import", MAX_INPUT_BYTES >> 30)]
    TooLarge,
    #[error("not a readable zip file: {0}")]
    NotAZip(String),
    /// The archive trips a zip-bomb guard (entry count or expanded size).
    #[error("package exceeds the {0} limit")]
    Limit(&'static str),
    /// An entry would be extracted outside the package (zip-slip).
    #[error("package contains an unsafe path: {0:?}")]
    UnsafePath(String),
    #[error("package has no imsmanifest.xml")]
    NoManifest,
    #[error("imsmanifest.xml is not usable: {0}")]
    BadManifest(String),
    /// The package parsed but holds nothing that can become a slide.
    #[error("package has no importable content")]
    Empty,
    /// Converted, but the result still fails SCORMCraft validation.
    #[error("{error}")]
    Invalid { error: CourseError, notes: Vec<String> },
}
