//! SCORM importer: turns a SCORM 1.2 / 2004 package into a SCORMCraft course.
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
mod notes;
mod preserve;
mod published;
mod qti;
mod rise;
mod xml;

pub use assets::{mime_for, resolve, ImportAsset, PLACEHOLDER_PREFIX};
pub use error::ImportError;
pub use manifest::ScormVersion;

use scormcraft_core::schema::Course;

/// Upper bound on the zip's own size; larger uploads are refused unread.
pub const MAX_INPUT_BYTES: usize = 1024 * 1024 * 1024;

/// How the course was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportKind {
    /// Converted from the package's own content.
    Converted,
    /// Restored exactly from the course SCORMCraft embedded in its own export.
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

/// A package's files as they are, to play it rather than convert it.
#[derive(Debug)]
pub struct Unpacked {
    /// Its name in the manifest, if it has one.
    pub title: Option<String>,
    /// `None` for a course exported as a website, which has no manifest.
    pub version: Option<ScormVersion>,
    /// By path: relative, with `/`, and never out of the package.
    pub files: std::collections::BTreeMap<String, Vec<u8>>,
}

/// Unpack a package with the checks [`import_limited`] makes. It must have an
/// `imsmanifest.xml` that can be read, or an `index.html`.
pub fn unpack(bytes: &[u8], max_expanded: u64) -> Result<Unpacked, ImportError> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(ImportError::TooLarge);
    }
    let pkg = archive::Package::read_limited(bytes, max_expanded)?;
    let (title, version) = match manifest::read(&pkg) {
        Ok(m) if m.resources.values().any(|r| r.href.is_some()) => (m.title, Some(m.version)),
        Ok(_) => return Err(ImportError::Empty),
        Err(ImportError::NoManifest) if pkg.get("index.html").is_some() => (None, None),
        Err(e) => return Err(e),
    };
    Ok(Unpacked { title, version, files: pkg.into_files() })
}

/// Import a SCORM package given as zip bytes.
pub fn import(bytes: &[u8]) -> Result<Imported, ImportError> {
    import_limited(bytes, u64::MAX)
}

/// Like [`import`], with the most bytes the file's entries may expand to set
/// by the caller. A server passes a small multiple of its upload limit; the
/// desktop app keeps the large default.
pub fn import_limited(bytes: &[u8], max_expanded: u64) -> Result<Imported, ImportError> {
    import_with_language(bytes, max_expanded, None, None)
}

/// Like [`import_limited`], building with a language chosen by the caller so
/// the labels the importer generates are in it. `language` always applies;
/// `default_language` only when the package declares none.
pub fn import_with_language(bytes: &[u8], max_expanded: u64, language: Option<&str>, default_language: Option<&str>) -> Result<Imported, ImportError> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(ImportError::TooLarge);
    }
    let pkg = archive::Package::read_limited(bytes, max_expanded)?;
    let mut notes = notes::Notes::default();
    match lossless::find(&pkg) {
        lossless::Embedded::Course(course) => {
            let scorm_version = manifest::read(&pkg).ok().map(|m| m.version);
            let (course, assets) = lossless::take_files(&pkg, *course).map_err(|error| ImportError::Invalid { error, notes: notes.clone().into_vec() })?;
            return Ok(Imported { course, assets, notes: notes.into_vec(), kind: ImportKind::Lossless, scorm_version });
        }
        lossless::Embedded::Unusable(why) => notes.push(why),
        lossless::Embedded::Absent => {}
    }
    // The manifest, in the language the import is to use.
    let read_manifest = || {
        manifest::read(&pkg).map(|mut m| {
            m.language = language.map(str::to_owned).or(m.language).or_else(|| default_language.map(str::to_owned));
            m
        })
    };
    // Rise 360 draws its pages with scripts, so its course data is read directly.
    // If that conversion yields nothing or an invalid course, the ordinary manifest path still runs.
    if let Some((path, data)) = rise::detect(&pkg, &mut notes) {
        let manifest = read_manifest().ok();
        let scorm_version = manifest.as_ref().map(|m| m.version);
        if let Ok(built) = rise::build(&pkg, &path, &data, manifest) {
            match Course::from_value(built.course) {
                Ok(course) => {
                    notes.append(built.notes);
                    return Ok(Imported { course, assets: built.assets, notes: notes.into_vec(), kind: ImportKind::Converted, scorm_version });
                }
                Err(error) => notes.push(format!("The Rise course data failed validation ({error}); the package's own pages were converted instead.")),
            }
        }
    }
    // Slides published from Storyline are in its own data files.
    if let Some(data) = published::detect(&pkg) {
        let manifest = read_manifest().ok();
        if let Some(built) = published::build(&pkg, &data, manifest.as_ref()) {
            match Course::from_value(built.course) {
                Ok(course) => {
                    notes.append(built.notes);
                    return Ok(Imported { course, assets: built.assets, notes: notes.into_vec(), kind: ImportKind::Converted, scorm_version: manifest.map(|m| m.version) });
                }
                Err(error) => notes.push(format!("The published Storyline slides failed validation ({error}).")),
            }
        }
    }
    let manifest = read_manifest()?;
    let (built, scorm_version) = (build::build(&pkg, &manifest)?, Some(manifest.version));
    notes.append(built.notes);
    match Course::from_value(built.course) {
        Ok(course) => Ok(Imported { course, assets: built.assets, notes: notes.into_vec(), kind: ImportKind::Converted, scorm_version }),
        Err(error) => {
            notes.push("The converted course failed validation.");
            Err(ImportError::Invalid { error, notes: notes.into_vec() })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::testing::zip_of;
    use crate::build::tests::{package, MANIFEST};

    #[test]
    fn the_chosen_language_wins_and_the_default_only_fills_in() {
        let lang = |l, d| import_with_language(&package(&[("a.html", b"<p>a</p>"), ("b.html", b"<p>b</p>")]), u64::MAX, l, d).unwrap().course.metadata.language.as_str().to_owned();
        assert_eq!(lang(None, None), "en");
        assert_eq!(lang(None, Some("es")), "es");
        assert_eq!(lang(Some("fr"), Some("es")), "fr");
        // A package that declares a language keeps it under a default.
        let manifest = MANIFEST.replace("<metadata>", "<metadata><lom:lom xmlns:lom=\"http://ltsc.ieee.org/xsd/LOM\"><lom:general><lom:language>de</lom:language></lom:general></lom:lom>");
        let z = zip_of(&[("imsmanifest.xml", manifest.as_bytes()), ("a.html", b"<p>a</p>"), ("b.html", b"<p>b</p>")]);
        let got = |l, d| import_with_language(&z, u64::MAX, l, d).unwrap().course.metadata.language.as_str().to_owned();
        assert_eq!(got(None, Some("es")), "de");
        assert_eq!(got(Some("es"), None), "es");
        // English that is declared is a choice like any other.
        let manifest = manifest.replace(">de<", ">en<");
        let z = zip_of(&[("imsmanifest.xml", manifest.as_bytes()), ("a.html", b"<p>a</p>"), ("b.html", b"<p>b</p>")]);
        assert_eq!(import_with_language(&z, u64::MAX, None, Some("es")).unwrap().course.metadata.language.as_str(), "en");
    }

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

    /// A course with its own files: the recording it refers to is kept, the
    /// course points at the file's placeholder, and no manifest is needed.
    #[test]
    fn embedded_course_keeps_its_media() {
        let mut course = import(&package(&[("a.html", b"<p>a</p>")])).unwrap().course;
        let en = scormcraft_core::LocaleKey::try_from("en").unwrap();
        let src = scormcraft_core::MediaSrc::try_from("scormcraft/media/vo-1.wav").unwrap();
        let missing = scormcraft_core::MediaSrc::try_from("scormcraft/media/gone.wav").unwrap();
        let mut slides = course.scenes[0].slides.iter_mut();
        slides.next().unwrap().base.audio = Some(scormcraft_core::schema::SlideAudio::new([(en.clone(), src)].into()));
        let json = serde_json::to_vec(&course).unwrap();
        let z = zip_of(&[(lossless::COURSE_PATH, &json), ("scormcraft/media/vo-1.wav", b"RIFF....WAVE")]);
        let got = import(&z).unwrap();
        assert_eq!(got.kind, ImportKind::Lossless);
        assert_eq!(got.assets.len(), 1);
        let a = &got.assets[0];
        assert_eq!((a.source_path.as_str(), a.mime_type.as_str(), a.bytes.as_slice()), ("scormcraft/media/vo-1.wav", "audio/wav", &b"RIFF....WAVE"[..]));
        let audio = got.course.scenes[0].slides[0].base.audio.as_ref().unwrap();
        assert_eq!(audio.src[&en].as_ref(), a.placeholder);

        // A reference to a file that isn't there is left alone.
        course.scenes[0].slides[0].base.audio = Some(scormcraft_core::schema::SlideAudio::new([(en.clone(), missing)].into()));
        let z = zip_of(&[(lossless::COURSE_PATH, &serde_json::to_vec(&course).unwrap())]);
        let got = import(&z).unwrap();
        assert!(got.assets.is_empty());
        assert_eq!(got.course.scenes[0].slides[0].base.audio.as_ref().unwrap().src[&en].as_ref(), "scormcraft/media/gone.wav");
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

    /// Run on a 2 MB stack (a server worker's), so recursion that followed
    /// the file's own depth would abort the whole test run.
    fn on_worker_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
        std::thread::Builder::new().stack_size(2048 * 1024).spawn(f).unwrap().join().unwrap()
    }

    fn manifest_with_items(items: &str) -> Vec<u8> {
        let m = format!(
            r#"<?xml version="1.0"?><manifest xmlns="http://www.imsproject.org/xsd/imscp_rootv1p1p2" xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_rootv1p2">
<organizations default="o"><organization identifier="o"><title>T</title>{items}</organization></organizations>
<resources><resource identifier="r1" type="webcontent" adlcp:scormtype="sco" href="a.html"><file href="a.html"/></resource></resources></manifest>"#
        );
        zip_of(&[("imsmanifest.xml", m.as_bytes()), ("a.html", b"<p>a</p>")])
    }

    #[test]
    fn very_deep_item_nesting_is_refused_without_recursion() {
        for n in [40usize, 150, 3_000, 20_000] {
            let items = format!("{}{}", r#"<item identifier="i" identifierref="r1"><title>x</title>"#.repeat(n), "</item>".repeat(n));
            let z = manifest_with_items(&items);
            let got = on_worker_stack(move || import(&z));
            assert!(matches!(got, Err(ImportError::Limit(_) | ImportError::BadManifest(_))), "{n}: {:?}", got.map(|_| ()));
        }
    }

    #[test]
    fn items_at_the_depth_limit_still_import() {
        let n = manifest::MAX_ITEM_DEPTH;
        let items = format!("{}{}", r#"<item identifier="i" identifierref="r1"><title>x</title>"#.repeat(n), "</item>".repeat(n));
        let z = manifest_with_items(&items);
        assert!(on_worker_stack(move || import(&z)).is_ok());
        let items = format!("{}{}", r#"<item identifier="i" identifierref="r1"><title>x</title>"#.repeat(n + 1), "</item>".repeat(n + 1));
        let z = manifest_with_items(&items);
        assert!(matches!(import(&z), Err(ImportError::Limit("item nesting depth"))));
    }

    #[test]
    fn too_many_manifest_items_are_refused_early() {
        let items = r#"<item identifier="i" identifierref="r1"><title>x</title></item>"#.repeat(manifest::MAX_ITEMS + 1);
        assert!(matches!(import(&manifest_with_items(&items)), Err(ImportError::Limit("manifest item count"))));
    }

    #[test]
    fn deeply_nested_html_is_cut_off_without_recursion() {
        let page = format!("<html><body>{}x{}</body></html>", "<div>".repeat(50_000), "</div>".repeat(50_000));
        let z = crate::build::tests::package(&[("a.html", page.as_bytes()), ("b.html", b"<p>b</p>")]);
        let started = std::time::Instant::now();
        let got = on_worker_stack(move || import(&z).map(|i| i.notes));
        assert!(started.elapsed().as_secs() < 20, "took {:?}", started.elapsed());
        assert!(got.is_ok(), "{got:?}");
    }

    #[test]
    fn stray_end_tags_do_not_hide_deep_nesting() {
        let page = format!("<html><body>{}</body></html>", "<div></zz>".repeat(40_000));
        let z = crate::build::tests::package(&[("a.html", page.as_bytes()), ("b.html", b"<p>b</p>")]);
        let started = std::time::Instant::now();
        let got = on_worker_stack(move || import(&z).map(|i| i.notes));
        assert!(started.elapsed().as_secs() < 20, "took {:?}", started.elapsed());
        assert!(got.is_ok(), "{got:?}");
    }

    #[test]
    fn highly_compressible_packages_are_refused_by_ratio() {
        let zeros = vec![0u8; 40 * 1024 * 1024];
        let z = zip_of(&[("imsmanifest.xml", MANIFEST_MIN.as_bytes()), ("zeros.bin", &zeros)]);
        assert!(z.len() < 1_000_000);
        assert!(matches!(import(&z), Err(ImportError::Limit("expansion ratio"))));
    }

    /// Lookups that miss are a map hit, not a scan of every entry, so a page
    /// full of dangling references stays fast.
    #[test]
    fn many_dangling_references_stay_fast() {
        let mut files: Vec<(String, Vec<u8>)> = (0..5_000).map(|i| (format!("f/{i}.txt"), vec![b'x'; 4])).collect();
        let refs: String = (0..100_000).map(|i| format!("<img src=\"missing/{i}.png\">")).collect();
        files.push(("a.html".into(), format!("<p>a</p>{refs}").into_bytes()));
        files.push(("imsmanifest.xml".into(), MANIFEST_MIN.as_bytes().to_vec()));
        let refs: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
        let z = zip_of(&refs);
        let t = std::time::Instant::now();
        let _ = import(&z);
        assert!(t.elapsed().as_secs() < 30, "took {:?}", t.elapsed());
    }

    const MANIFEST_MIN: &str = r#"<?xml version="1.0"?><manifest xmlns="http://www.imsproject.org/xsd/imscp_rootv1p1p2" xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_rootv1p2">
<organizations default="o"><organization identifier="o"><title>T</title><item identifier="i" identifierref="r1"><title>x</title></item></organization></organizations>
<resources><resource identifier="r1" type="webcontent" adlcp:scormtype="sco" href="a.html"><file href="a.html"/></resource></resources></manifest>"#;
}
