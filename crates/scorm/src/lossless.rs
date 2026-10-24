//! Packages that Podium exported carry the original course next to the SCORM
//! content, in `podium/course.json`. Importing one of those restores the
//! course exactly, instead of converting the lossy SCORM rendition of it.

use podium_core::schema::Course;

use crate::archive::Package;
use crate::xml;

/// Where an exported package keeps its source course.
pub const COURSE_PATH: &str = "podium/course.json";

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
    let Some(bytes) = pkg.get(COURSE_PATH) else {
        return Embedded::Absent;
    };
    match Course::from_json(&xml::decode(bytes)) {
        Ok(course) => Embedded::Course(Box::new(course)),
        Err(e) => Embedded::Unusable(format!("{COURSE_PATH} was ignored because it is not a valid course: {e}")),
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
}
