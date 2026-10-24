//! SCORM importer: turns a SCORM 1.2 / 2004 package into a Podium course.
//!
//! [`import`] reads the zip, converts what it can into native slides, and
//! hands back the course together with the package files it refers to. The
//! caller uploads those files as assets and then calls [`resolve`] with
//! their real locations.

mod archive;
mod assets;
mod build;
mod error;
mod manifest;
mod model;
mod xml;

pub use assets::{mime_for, resolve, ImportAsset, PLACEHOLDER_PREFIX};
pub use error::ImportError;
pub use manifest::ScormVersion;

use podium_core::schema::Course;

/// Upper bound on the zip's own size; larger uploads are refused unread.
pub const MAX_INPUT_BYTES: usize = 100 * 1024 * 1024;

/// How the course was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportKind {
    /// Converted from the package's own content.
    Converted,
}

/// A finished import.
#[derive(Debug)]
pub struct Imported {
    pub course: Course,
    /// Package files the course refers to, awaiting upload (see [`resolve`]).
    pub assets: Vec<ImportAsset>,
    /// Things the importer changed, dropped or could not carry over.
    pub notes: Vec<String>,
    pub kind: ImportKind,
    /// `None` when the version is not known.
    pub scorm_version: Option<ScormVersion>,
}

/// Import a SCORM package given as zip bytes.
pub fn import(bytes: &[u8]) -> Result<Imported, ImportError> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(ImportError::TooLarge);
    }
    let pkg = archive::Package::read(bytes)?;
    let manifest = manifest::read(&pkg)?;
    let built = build::build(&pkg, &manifest)?;
    let mut notes = built.notes;
    match Course::from_value(built.course) {
        Ok(course) => Ok(Imported { course, assets: built.assets, notes, kind: ImportKind::Converted, scorm_version: Some(manifest.version) }),
        Err(error) => {
            notes.push("The converted course failed validation.".into());
            Err(ImportError::Invalid { error, notes })
        }
    }
}
