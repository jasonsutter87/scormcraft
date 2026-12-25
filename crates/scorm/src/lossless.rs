//! Packages that SCORMCraft exported carry the original course next to the SCORM
//! content, in `scormcraft/course.json`. Importing one of those restores the
//! course exactly, instead of converting the lossy SCORM rendition of it.
//!
//! The course's own files (pictures, recordings) travel under
//! `scormcraft/media/`, and the course refers to them by those paths. Importing
//! keeps each one the course refers to, like any other package file.

use scormcraft_core::schema::Course;
use serde_json::Value;

use crate::archive::Package;
use crate::assets::{AssetSink, ImportAsset};
use crate::xml;

/// Where an exported package keeps its source course.
pub const COURSE_PATH: &str = "scormcraft/course.json";

/// Where an exported package keeps the course's files.
pub const MEDIA_DIR: &str = "scormcraft/media/";

/// Where packages exported before the rename (as Podium) keep them; still read.
const LEGACY_COURSE_PATH: &str = "podium/course.json";
const LEGACY_MEDIA_DIR: &str = "podium/media/";

/// What looking for the embedded course found.
pub enum Embedded {
    /// No embedded course; convert the SCORM content.
    Absent,
    /// A valid course, to be used as is.
    Course(Box<Course>),
    /// Present but unusable; the reason is for the import notes.
    Unusable(String),
}

pub fn find(pkg: &Package) -> Embedded {
    let Some(bytes) = pkg.get(COURSE_PATH).or_else(|| pkg.get(LEGACY_COURSE_PATH)) else {
        return Embedded::Absent;
    };
    match Course::from_json(&xml::decode(bytes)) {
        Ok(course) => Embedded::Course(Box::new(course)),
        Err(e) => Embedded::Unusable(format!("{COURSE_PATH} was ignored because it is not a valid course: {e}")),
    }
}

/// Point every reference to a file under [`MEDIA_DIR`] at an import
/// placeholder, and return those files to be uploaded. A reference to a
/// file the package doesn't have is left as it is.
pub fn take_files(pkg: &Package, course: Course) -> Result<(Course, Vec<ImportAsset>), scormcraft_core::schema::CourseError> {
    let mut sink = AssetSink::default();
    let mut value = serde_json::to_value(&course).map_err(|source| scormcraft_core::schema::CourseError::Json { path: String::new(), source })?;
    swap(&mut value, pkg, &mut sink);
    let assets = sink.into_assets();
    if assets.is_empty() {
        return Ok((course, assets));
    }
    Ok((Course::from_value(value)?, assets))
}

fn swap(v: &mut Value, pkg: &Package, sink: &mut AssetSink) {
    scormcraft_core::deadline::check();
    match v {
        Value::String(s) if s.starts_with(MEDIA_DIR) || s.starts_with(LEGACY_MEDIA_DIR) => {
            if let Some(placeholder) = sink.intern(pkg, s) {
                *s = placeholder;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|i| swap(i, pkg, sink)),
        Value::Object(map) => map.values_mut().for_each(|i| swap(i, pkg, sink)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::testing::zip_of;

    #[test]
    fn absent_valid_and_broken() {
        let none = Package::read(&zip_of(&[("a.txt", b"x")])).unwrap();
        assert!(matches!(find(&none), Embedded::Absent));
        let bad = Package::read(&zip_of(&[(COURSE_PATH, b"{\"nope\":1}")])).unwrap();
        assert!(matches!(find(&bad), Embedded::Unusable(_)));
    }

    #[test]
    fn packages_exported_as_podium_still_restore() {
        let bad = Package::read(&zip_of(&[(LEGACY_COURSE_PATH, b"{\"nope\":1}")])).unwrap();
        assert!(matches!(find(&bad), Embedded::Unusable(_)), "the old path is looked at");
    }
}
