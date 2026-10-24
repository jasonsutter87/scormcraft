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
mod html;
mod lossless;
mod manifest;
mod model;
mod preserve;
mod qti;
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
    /// Restored exactly from the course Podium embedded in its own export.
    Lossless,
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
    let mut notes = Vec::new();
    match lossless::find(&pkg) {
        lossless::Embedded::Course(course) => {
            let scorm_version = manifest::read(&pkg).ok().map(|m| m.version);
            return Ok(Imported { course: *course, assets: Vec::new(), notes, kind: ImportKind::Lossless, scorm_version });
        }
        lossless::Embedded::Unusable(why) => notes.push(why),
        lossless::Embedded::Absent => {}
    }
    let manifest = manifest::read(&pkg)?;
    let built = build::build(&pkg, &manifest)?;
    notes.extend(built.notes);
    match Course::from_value(built.course) {
        Ok(course) => Ok(Imported { course, assets: built.assets, notes, kind: ImportKind::Converted, scorm_version: Some(manifest.version) }),
        Err(error) => {
            notes.push("The converted course failed validation.".into());
            Err(ImportError::Invalid { error, notes })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::testing::zip_of;
    use crate::build::tests::{package, MANIFEST};

    #[test]
    fn embedded_course_is_restored_exactly() {
        let original = import(&package(&[("a.html", b"<p>a</p>"), ("b.html", b"<p>b</p>")])).unwrap().course;
        let json = serde_json::to_vec(&original).unwrap();
        let z = zip_of(&[("imsmanifest.xml", MANIFEST.as_bytes()), (lossless::COURSE_PATH, &json)]);
        let got = import(&z).unwrap();
        assert_eq!(got.kind, ImportKind::Lossless);
        assert_eq!(got.scorm_version, Some(ScormVersion::V12));
        assert_eq!(serde_json::to_value(&got.course).unwrap(), serde_json::to_value(&original).unwrap());
        assert!(got.assets.is_empty());
    }

    #[test]
    fn broken_embedded_course_falls_back_to_conversion() {
        let z = zip_of(&[("imsmanifest.xml", MANIFEST.as_bytes()), (lossless::COURSE_PATH, b"{}"), ("a.html", b"<p>a</p>")]);
        let got = import(&z).unwrap();
        assert_eq!(got.kind, ImportKind::Converted);
        assert!(got.notes.iter().any(|n| n.contains(lossless::COURSE_PATH)));
    }

    #[test]
    fn oversize_input_is_refused() {
        // Only the length is checked first, so no real archive is needed.
        assert!(matches!(import(&vec![0u8; MAX_INPUT_BYTES + 1]), Err(ImportError::TooLarge)));
    }
}
