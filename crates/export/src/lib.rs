//! Export: packages a course as a zip any SCORM 1.2 or SCORM 2004 (4th
//! edition) LMS can launch and track, as an xAPI package ([`Version::Xapi`],
//! with `tincan.xml`), as a cmi5 package ([`Version::Cmi5`], with `cmi5.xml`),
//! as a Common Cartridge ([`Version::CommonCartridge`]: pages and quizzes, no player),
//! or as a website for any web host ([`Version::Web`]:
//! the same files, no manifest). `scormcraft-scorm` imports
//! either again without loss.
//!
//! The package is the built player (the files the caller passes in), the
//! course as `scormcraft/course.json` and its files under `scormcraft/media/`
//! (the layout `scormcraft_scorm` reads back), an `index.html` that launches the
//! player on that course, and the `imsmanifest.xml` describing one SCO: the
//! whole course. The player reports to the LMS itself (see
//! `scormcraft_player::lms`).

mod cartridge;
mod manifest;
mod offline;
mod review;
mod review_doc;
mod widget;

use std::collections::HashSet;

use scormcraft_core::schema::Course;
use scormcraft_core::MediaSrc;
use serde_json::Value;

pub use manifest::Version;
pub use review_doc::{
    build as review_document, clean as xml_safe_text, escape_html, is_xml_char, rich_text, to_html as review_document_html, Block as DocBlock, Labels, Parts, PictureData,
    PictureKey, ReviewDocument, Run,
};
pub use review::{
    clean_text, parse_review_file, review_copy, zip_files, ReviewComment, ReviewCopy, ReviewFile, ReviewFileError, FILE_FORMAT, FILE_VERSION,
    MAX_COMMENTS, MAX_FILE_BYTES,
};

/// The course inside the package.
pub const COURSE_PATH: &str = "scormcraft/course.json";

/// The course's files inside the package.
pub const MEDIA_DIR: &str = "scormcraft/media/";

/// Folder a course's own media paths start with, e.g. `media/vo-1.wav`.
const SOURCE_MEDIA_DIR: &str = "media/";

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    /// The built player has no `index.html` to launch.
    #[error("the player build has no index.html")]
    NoPlayerPage,
    #[error("could not write the package: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("could not write the package: {0}")]
    Io(#[from] std::io::Error),
    #[error("could not write the course: {0}")]
    Json(#[from] serde_json::Error),
    /// The built player isn't one a review copy knows how to make work from a folder.
    #[error("the player build isn't in the form a review copy needs; rebuild it with `dx build --platform web --profile player`")]
    PlayerNotRecognised,
    /// Only a Common Cartridge, which asks some questions as many.
    #[error("the questions are too much for a Common Cartridge: have fewer matching, drag-and-drop and ordering questions, or shorten their answers and feedback")]
    TooLarge,
}

/// A package's files, in the order they are written.
struct Files(Vec<(String, Vec<u8>)>, std::collections::HashMap<String, usize>);

impl Files {
    fn add(&mut self, path: impl Into<String>, bytes: Vec<u8>) {
        let path = path.into();
        // Later files win, so the course's own files can't be shadowed by
        // a player file of the same name.
        match self.1.get(&path) {
            Some(&at) => self.0[at].1 = bytes,
            None => {
                self.1.insert(path.clone(), self.0.len());
                self.0.push((path, bytes));
            }
        }
    }
}

/// `course` as a Common Cartridge, as [`export_scorm`] makes it, with a link
/// first that opens the course itself: `link` is its address for an LMS that
/// is connected by LTI.
pub fn export_linked_cartridge(course: &Course, media: impl Fn(&MediaSrc) -> Option<Vec<u8>>, link: &str) -> Result<Vec<u8>, ExportError> {
    zip_files(&cartridge::build(course, &media, Some(link))?)
}

/// Package `course` for an LMS.
///
/// `media` returns the bytes of a file the course refers to (a path like
/// `media/vo-1.wav`), or `None` if there is no such file; a reference with
/// no file is left as it was. `player_files` is the built player, as
/// (path, bytes) with paths relative to the package root; it must include
/// `index.html`.
pub fn export_scorm(
    course: &Course,
    media: impl Fn(&MediaSrc) -> Option<Vec<u8>>,
    player_files: &[(String, Vec<u8>)],
    version: Version,
) -> Result<Vec<u8>, ExportError> {
    if version == Version::CommonCartridge {
        return zip_files(&cartridge::build(course, &media, None)?);
    }
    if version == Version::Embed {
        return zip_files(&widget::around(course, package_files(course, &media, player_files, Version::Scorm2004)?));
    }
    zip_files(&package_files(course, &media, player_files, version)?)
}

/// A package's files, its manifest first, where readers expect it. A website
/// has none.
fn package_files(course: &Course, media: &impl Fn(&MediaSrc) -> Option<Vec<u8>>, player_files: &[(String, Vec<u8>)], version: Version) -> Result<Vec<(String, Vec<u8>)>, ExportError> {
    let page = player_files.iter().find(|(p, _)| p == "index.html").ok_or(ExportError::NoPlayerPage)?;

    let mut files = Files(Vec::new(), Default::default());
    for (path, bytes) in player_files.iter().filter(|(p, _)| p != "index.html" && ![manifest::PATH, manifest::XAPI_PATH, manifest::CMI5_PATH].contains(&p.as_str())) {
        files.add(path.clone(), if path.ends_with(".js") { relative_links(bytes) } else { bytes.clone() });
    }
    let kept = course.player.as_ref().is_some_and(|p| p.works_offline);
    let mut html = launch_page(&page.1);
    // Only these are launched for xAPI. In any other, what its address says
    // of an LMS isn't believed: a link could send learners, and their answers,
    // anywhere.
    if !matches!(version, Version::Xapi | Version::Cmi5) {
        html = with_tags(html, NO_LAUNCH);
    }
    if kept {
        html = with_tags(html, &format!("<meta name=\"scormcraft-offline\" content=\"{}\">", offline::PATH));
    }
    files.add("index.html", html);

    let mut value = serde_json::to_value(course)?;
    let mut media_files = Vec::new();
    rewrite_media(&mut value, media, &mut media_files);
    files.add(COURSE_PATH, serde_json::to_vec_pretty(&value)?);
    for (path, bytes) in media_files {
        files.add(path, bytes);
    }

    if kept {
        let worker = offline::worker(course, &files.0)?;
        files.add(offline::PATH, worker);
    }

    let paths: Vec<&str> = files.0.iter().map(|(p, _)| p.as_str()).collect();
    let manifest = manifest::build(course, version, &paths);

    let first = version.manifest_path().map(|path| (path.to_owned(), manifest.into_bytes()));
    Ok(first.into_iter().chain(files.0).collect())
}

/// The built player's files as a server hands them out beside a course: the
/// course at [`COURSE_PATH`] and its files where it says they are, `media/`,
/// all counted from the page. Its address is for anyone, so what it says of an
/// LMS isn't believed: a link could send learners, and their answers, anywhere.
pub fn hosted_player(player_files: Vec<(String, Vec<u8>)>) -> Vec<(String, Vec<u8>)> {
    player_files
        .into_iter()
        .map(|(path, bytes)| {
            let bytes = match path.as_str() {
                "index.html" => with_tags(launch_page(&bytes), NO_LAUNCH),
                p if p.ends_with(".js") => relative_links(&bytes),
                _ => bytes,
            };
            (path, bytes)
        })
        .collect()
}

/// The files a course refers to (`media/<file>` paths), each once, in the
/// order they appear. These are the ones `export_scorm` asks `media` for.
pub fn media_refs(course: &Course) -> Vec<MediaSrc> {
    // Iterative, and each string is checked against a set, so the scan is
    // linear in the course however many distinct references it holds.
    let mut out = Vec::new();
    let Ok(value) = serde_json::to_value(course) else { return out };
    let mut seen: HashSet<&str> = HashSet::new();
    let mut stack = vec![&value];
    while let Some(v) = stack.pop() {
        match v {
            Value::String(s) if s.starts_with(SOURCE_MEDIA_DIR) => {
                if seen.insert(s.as_str()) {
                    if let Ok(src) = MediaSrc::try_from(s.as_str()) {
                        out.push(src);
                    }
                }
            }
            Value::Array(items) => stack.extend(items.iter().rev()),
            Value::Object(map) => stack.extend(map.values().rev()),
            _ => {}
        }
    }
    out
}

/// Point every reference to a course file at `scormcraft/media/`, and collect
/// the files. A reference no file answers is left alone.
fn rewrite_media(root: &mut Value, media: &impl Fn(&MediaSrc) -> Option<Vec<u8>>, out: &mut Vec<(String, Vec<u8>)>) {
    // Packaged names already collected, and references no file answered, so
    // each distinct reference costs one lookup and the pass stays linear.
    let mut have: HashSet<String> = HashSet::new();
    let mut missing: HashSet<String> = HashSet::new();
    let mut stack = vec![root];
    while let Some(v) = stack.pop() {
        match v {
            Value::String(s) if s.starts_with(SOURCE_MEDIA_DIR) => {
                if missing.contains(s.as_str()) {
                    continue;
                }
                let Ok(src) = MediaSrc::try_from(s.as_str()) else { continue };
                let packaged = format!("{MEDIA_DIR}{}", &s[SOURCE_MEDIA_DIR.len()..]);
                if have.contains(&packaged) {
                    *s = packaged;
                } else if let Some(bytes) = media(&src) {
                    have.insert(packaged.clone());
                    out.push((packaged.clone(), bytes));
                    *s = packaged;
                } else {
                    missing.insert(s.clone());
                }
            }
            Value::Array(items) => stack.extend(items.iter_mut().rev()),
            Value::Object(map) => stack.extend(map.values_mut().rev()),
            _ => {}
        }
    }
}

/// The player's script loads its WebAssembly from a path that starts with
/// `/./`, which an LMS serving the package from a folder can't find. Made
/// relative, it resolves against the launch page next to `assets/`.
fn relative_links(js: &[u8]) -> Vec<u8> {
    String::from_utf8_lossy(js).replace("\"/./", "\"./").into_bytes()
}

/// Tells the player that its address says nothing of an LMS.
const NO_LAUNCH: &str = "<meta name=\"scormcraft-launch\" content=\"none\">";

/// The player's page, made to work from wherever the LMS serves the
/// package. The page is built to sit at a site's root, so its links start
/// with `/`; here they are relative to the page. It also tells the player
/// where the course is, and that the course's media paths count from the
/// package root.
fn launch_page(built: &[u8]) -> Vec<u8> {
    let mut html = String::from_utf8_lossy(built).replace("=\"/./", "=\"./").replace("=\"/", "=\"./");
    // The replacement above turned `//host/x` into `.//host/x`; undo it.
    html = html.replace("=\".//", "=\"//");
    let tags = format!("<meta name=\"scormcraft-course\" content=\"{COURSE_PATH}\"><meta name=\"scormcraft-base\" content=\".\">");
    with_tags(html.into_bytes(), &tags)
}

/// `html` with `tags` at the end of its head.
fn with_tags(html: Vec<u8>, tags: &str) -> Vec<u8> {
    let mut html = String::from_utf8_lossy(&html).into_owned();
    html.insert_str(html.find("</head>").unwrap_or(0), tags);
    html.into_bytes()
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use std::collections::BTreeMap;
    use std::io::Read;

    use scormcraft_core::schema::SlideAudio;
    use scormcraft_core::LocaleKey;
    use scormcraft_scorm::ImportKind;

    use super::*;

    const PLAYER_PAGE: &str = r#"<!DOCTYPE html>
<html>
    <head>
        <title>SCORMCraft</title>
    <link rel="preload" as="script" href="/./assets/player-dx1.js" crossorigin></head>
    <body>
        <div id="main"></div>
    <script type="module" async src="/./assets/player-dx1.js"></script>
            </body>
</html>
"#;

    fn player() -> Vec<(String, Vec<u8>)> {
        vec![
            ("index.html".into(), PLAYER_PAGE.as_bytes().to_vec()),
            ("assets/player-dx1.js".into(), br#"init({module_or_path:"/./assets/player_bg-dx2.wasm"})"#.to_vec()),
            ("assets/player_bg-dx2.wasm".into(), b"\0asm".to_vec()),
        ]
    }

    fn course(file: &str) -> Course {
        let path = format!("{}/../../examples/courses/{file}", env!("CARGO_MANIFEST_DIR"));
        Course::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// A course with two slides narrated by one recording, one narrated by
    /// another, a thumbnail, and a reference to a file that doesn't exist.
    fn course_with_media() -> Course {
        let mut c = course("workplace-safety.json");
        let en = LocaleKey::try_from("en").unwrap();
        let audio = |name: &str| SlideAudio::new([(en.clone(), MediaSrc::try_from(name).unwrap())].into());
        let slides: Vec<_> = c.scenes.iter_mut().flat_map(|s| s.slides.iter_mut()).collect();
        assert!(slides.len() >= 4);
        let mut slides = slides.into_iter();
        slides.next().unwrap().base.audio = Some(audio("media/vo one.wav"));
        slides.next().unwrap().base.audio = Some(audio("media/vo one.wav"));
        slides.next().unwrap().base.audio = Some(audio("media/vo-2.wav"));
        slides.next().unwrap().base.audio = Some(audio("media/gone.wav"));
        c.metadata.thumbnail = Some(MediaSrc::try_from("media/thumb.png").unwrap());
        c
    }

    fn media(src: &MediaSrc) -> Option<Vec<u8>> {
        match src.as_str() {
            "media/vo one.wav" => Some(b"RIFF-one".to_vec()),
            "media/vo-2.wav" => Some(b"RIFF-two".to_vec()),
            "media/thumb.png" => Some(b"\x89PNG".to_vec()),
            _ => None,
        }
    }

    fn unzip(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        (0..zip.len())
            .map(|i| {
                let mut f = zip.by_index(i).unwrap();
                let mut data = Vec::new();
                f.read_to_end(&mut data).unwrap();
                (f.name().unwrap().into_owned(), data)
            })
            .collect()
    }

    fn export(version: Version) -> BTreeMap<String, Vec<u8>> {
        unzip(&export_scorm(&course_with_media(), media, &player(), version).unwrap())
    }

    fn ns<'a>(node: roxmltree::Node<'a, 'a>, ns: &str, name: &str) -> Vec<roxmltree::Node<'a, 'a>> {
        node.descendants().filter(|n| n.has_tag_name((ns, name))).collect()
    }

    /// Everything the two manifests share: one organization with one item
    /// that points at the one resource, whose launch file and file list
    /// match the zip exactly.
    fn check_common(files: &BTreeMap<String, Vec<u8>>, xml: &str, ims: &str) {
        let doc = roxmltree::Document::parse(xml).unwrap();
        let root = doc.root_element();
        assert!(root.has_tag_name((ims, "manifest")));
        assert!(root.attribute("identifier").unwrap().starts_with("scormcraft-"));
        let orgs = ns(root, ims, "organizations")[0];
        let org = ns(orgs, ims, "organization");
        assert_eq!(org.len(), 1);
        assert_eq!(orgs.attribute("default"), org[0].attribute("identifier"));
        let items = ns(root, ims, "item");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].attribute("isvisible"), Some("true"));
        let resources = ns(root, ims, "resource");
        assert_eq!(resources.len(), 1);
        assert_eq!(items[0].attribute("identifierref"), resources[0].attribute("identifier"));
        assert_eq!(resources[0].attribute("href"), Some("index.html"));
        assert_eq!(resources[0].attribute("type"), Some("webcontent"));
        assert!(files.contains_key("index.html"));
        // The file list is the package, less the manifest.
        let listed: Vec<String> = ns(resources[0], ims, "file")
            .iter()
            .map(|f| f.attribute("href").unwrap().replace("%20", " "))
            .collect();
        let mut actual: Vec<String> = files.keys().filter(|k| *k != "imsmanifest.xml").cloned().collect();
        actual.sort();
        let mut listed_sorted = listed.clone();
        listed_sorted.sort();
        assert_eq!(listed_sorted, actual);
        assert_eq!(items[0].children().find(|n| n.has_tag_name((ims, "title"))).unwrap().text(), org[0].children().find(|n| n.has_tag_name((ims, "title"))).unwrap().text());
    }

    #[test]
    fn scorm_12_manifest() {
        let files = export(Version::Scorm12);
        let xml = std::str::from_utf8(&files["imsmanifest.xml"]).unwrap();
        let ims = "http://www.imsproject.org/xsd/imscp_rootv1p1p2";
        check_common(&files, xml, ims);
        let doc = roxmltree::Document::parse(xml).unwrap();
        let root = doc.root_element();
        let meta = ns(root, ims, "metadata")[0];
        let text = |name| ns(meta, ims, name)[0].text().unwrap();
        assert_eq!((text("schema"), text("schemaversion")), ("ADL SCORM", "1.2"));
        let sco = ns(root, ims, "resource")[0];
        assert_eq!(sco.attribute(("http://www.adlnet.org/xsd/adlcp_rootv1p2", "scormtype")), Some("sco"));
        assert_eq!(root.lookup_namespace_uri(Some("adlcp")), Some("http://www.adlnet.org/xsd/adlcp_rootv1p2"));
        let title = ns(root, ims, "organization")[0].children().find(|n| n.has_tag_name((ims, "title"))).unwrap().text().unwrap();
        assert_eq!(title, course_with_media().metadata.title.resolve("en", "en").unwrap());
    }

    #[test]
    fn scorm_2004_manifest() {
        let files = export(Version::Scorm2004);
        let xml = std::str::from_utf8(&files["imsmanifest.xml"]).unwrap();
        let ims = "http://www.imsglobal.org/xsd/imscp_v1p1";
        check_common(&files, xml, ims);
        let doc = roxmltree::Document::parse(xml).unwrap();
        let root = doc.root_element();
        let meta = ns(root, ims, "metadata")[0];
        let text = |name| ns(meta, ims, name)[0].text().unwrap();
        assert_eq!((text("schema"), text("schemaversion")), ("ADL SCORM", "2004 4th Edition"));
        let sco = ns(root, ims, "resource")[0];
        assert_eq!(sco.attribute(("http://www.adlnet.org/xsd/adlcp_v1p3", "scormType")), Some("sco"));
        // One SCO, the simplest sequencing: the content sets its own completion and result.
        let imsss = "http://www.imsglobal.org/xsd/imsss";
        let controls = ns(root, imsss, "deliveryControls");
        assert_eq!(controls.len(), 1);
        assert_eq!(controls[0].attribute("completionSetByContent"), Some("true"));
        assert_eq!(controls[0].attribute("objectiveSetByContent"), Some("true"));
        assert_eq!(ns(root, imsss, "sequencing").len(), 1);
        assert_eq!(ns(root, ims, "organization")[0].attribute("structure"), Some("hierarchical"));
    }

    #[test]
    fn package_layout() {
        let files = export(Version::Scorm12);
        for path in ["imsmanifest.xml", "index.html", "assets/player-dx1.js", "assets/player_bg-dx2.wasm", COURSE_PATH, "scormcraft/media/vo one.wav", "scormcraft/media/vo-2.wav", "scormcraft/media/thumb.png"] {
            assert!(files.contains_key(path), "{path}");
        }
        assert!(!files.contains_key("scormcraft/media/gone.wav"));
        assert_eq!(files["scormcraft/media/vo-2.wav"], b"RIFF-two");
        // The script finds its WebAssembly relative to the page.
        assert_eq!(files["assets/player-dx1.js"], br#"init({module_or_path:"./assets/player_bg-dx2.wasm"})"#);
        // The manifest is the first entry.
        let zip = zip::ZipArchive::new(Cursor::new(export_scorm(&course_with_media(), media, &player(), Version::Scorm12).unwrap())).unwrap();
        assert_eq!(zip.name_for_index(0).unwrap().unwrap(), "imsmanifest.xml");
    }

    #[test]
    fn launch_page_is_relative_and_names_the_course() {
        let files = export(Version::Scorm2004);
        let page = std::str::from_utf8(&files["index.html"]).unwrap();
        assert!(!page.contains("=\"/"), "{page}");
        assert!(page.contains("src=\"./assets/player-dx1.js\"") && page.contains("href=\"./assets/player-dx1.js\""));
        assert!(page.contains("<meta name=\"scormcraft-course\" content=\"scormcraft/course.json\">"));
        assert!(page.contains("<meta name=\"scormcraft-base\" content=\".\">"));
        // The link the page makes is a file in the package.
        assert!(files.contains_key("assets/player-dx1.js"));
    }

    #[test]
    fn course_json_points_at_packaged_media() {
        let files = export(Version::Scorm12);
        let json = std::str::from_utf8(&files[COURSE_PATH]).unwrap();
        let packaged = Course::from_json(json).unwrap();
        assert_eq!(packaged.metadata.thumbnail.as_ref().unwrap().as_str(), "scormcraft/media/thumb.png");
        let audio: Vec<String> = packaged.slides().filter_map(|s| s.base.audio.as_ref()).flat_map(|a| a.src.values().map(|v| v.to_string())).collect();
        assert_eq!(audio, ["scormcraft/media/vo one.wav", "scormcraft/media/vo one.wav", "scormcraft/media/vo-2.wav", "media/gone.wav"]);
    }

    /// Export then import gives the same course: same slides, same
    /// everything but the media paths, which are now the import's
    /// placeholders for the files that come back as assets.
    #[test]
    fn a_website_is_the_package_without_a_manifest() {
        let files = export(Version::Web);
        assert!(!files.contains_key("imsmanifest.xml"));
        assert!(files.contains_key("index.html") && files.contains_key(COURSE_PATH));
        assert!(files.keys().any(|p| p.starts_with(MEDIA_DIR)), "the course's files come along");
        let page = std::str::from_utf8(&files["index.html"]).unwrap();
        assert!(page.contains("scormcraft/course.json"), "the page opens the course: {page}");
        // And it comes back into SCORMCraft whole, like a SCORM package.
        let back = scormcraft_scorm::import(&export_scorm(&course_with_media(), media, &player(), Version::Web).unwrap()).unwrap();
        assert_eq!((back.kind, back.scorm_version), (ImportKind::Lossless, None));
    }

    #[test]
    fn an_xapi_package_names_its_activity_and_launch_page() {
        let files = export(Version::Xapi);
        assert!(!files.contains_key("imsmanifest.xml"));
        let doc = std::str::from_utf8(&files["tincan.xml"]).unwrap();
        let xml = roxmltree::Document::parse(doc).unwrap();
        let activity = xml.descendants().find(|n| n.has_tag_name("activity")).unwrap();
        assert_eq!(activity.attribute("id"), Some(format!("urn:scormcraft:course:{}", course_with_media().id).as_str()));
        assert_eq!(activity.attribute("type"), Some("http://adlnet.gov/expapi/activities/course"));
        let launch = activity.children().find(|n| n.has_tag_name("launch")).unwrap();
        assert_eq!(launch.text(), Some("index.html"));
        assert!(files.contains_key("index.html") && files.contains_key(COURSE_PATH));
        // It comes back into SCORMCraft whole too.
        let back = scormcraft_scorm::import(&export_scorm(&course_with_media(), media, &player(), Version::Xapi).unwrap()).unwrap();
        assert_eq!(back.kind, ImportKind::Lossless);
    }

    #[test]
    fn a_cmi5_package_says_what_the_lms_has_to_know() {
        let read = |c: &Course| {
            let files = unzip(&export_scorm(c, media, &player(), Version::Cmi5).unwrap());
            assert!(!files.contains_key("imsmanifest.xml") && !files.contains_key("tincan.xml"));
            assert!(files.contains_key("index.html") && files.contains_key(COURSE_PATH));
            String::from_utf8(files["cmi5.xml"].clone()).unwrap()
        };
        let mut c = course_with_media();
        c.scoring.passing_score = 66.67;
        c.metadata.title = serde_json::from_value(serde_json::json!({ "en": "Safety & <you>", "es": "Seguridad" })).unwrap();
        c.metadata.description = None;
        let doc = read(&c);
        let xml = roxmltree::Document::parse(&doc).unwrap();
        let find = |tag: &str| xml.descendants().find(|n| n.tag_name().name() == tag).unwrap();
        let id = format!("urn:scormcraft:course:{}", c.id);
        assert_eq!(xml.root_element().tag_name().namespace(), Some("https://w3id.org/xapi/profiles/cmi5/v1/CourseStructure.xsd"));
        assert_eq!(find("course").attribute("id"), Some(id.as_str()));
        let au = find("au");
        assert_eq!(au.attribute("id"), Some(format!("{id}/au").as_str()));
        assert_eq!((au.attribute("moveOn"), au.attribute("masteryScore")), (Some("CompletedAndPassed"), Some("0.6667")));
        assert_eq!(find("url").text(), Some("index.html"));
        // The title stands in for a missing description; a language nothing
        // on the slides is in isn't offered.
        let texts: Vec<_> = au.descendants().filter(|n| n.tag_name().name() == "langstring").map(|n| (n.attribute("lang"), n.text())).collect();
        assert_eq!(texts, [(Some("en"), Some("Safety & <you>")); 2]);

        // Nothing to pass: completing it is enough.
        c.scoring.mode = scormcraft_core::schema::ScoringMode::KnowledgeCheck;
        let doc = read(&c);
        assert!(doc.contains("moveOn=\"Completed\"") && !doc.contains("masteryScore"));

        let back = scormcraft_scorm::import(&export_scorm(&c, media, &player(), Version::Cmi5).unwrap()).unwrap();
        assert_eq!(back.kind, ImportKind::Lossless);
    }

    #[test]
    fn a_course_that_works_offline_carries_a_worker_that_knows_every_file() {
        let plain = export(Version::Web);
        assert!(!plain.contains_key(offline::PATH));
        assert!(!String::from_utf8_lossy(&plain["index.html"]).contains("scormcraft-offline"));

        let mut c = course_with_media();
        c.player.get_or_insert_default().works_offline = true;
        let pack = |c: &Course| unzip(&export_scorm(c, media, &player(), Version::Scorm12).unwrap());
        let files = pack(&c);
        assert!(String::from_utf8_lossy(&files["index.html"]).contains(r#"<meta name="scormcraft-offline" content="scormcraft-offline.js"></head>"#));
        let js = String::from_utf8_lossy(&files[offline::PATH]).into_owned();
        let line = |start: &str| js.lines().find_map(|l| l.strip_prefix(start)).unwrap().trim_end_matches(';').to_owned();
        let sizes: std::collections::BTreeMap<String, usize> = serde_json::from_str(&line("const FILES = ")).unwrap();
        assert!(sizes.iter().all(|(p, n)| files[p].len() == *n));
        let listed: Vec<String> = sizes.into_keys().collect();
        let there: Vec<&String> = files.keys().filter(|p| *p != offline::PATH && *p != manifest::PATH).collect();
        assert_eq!(listed.iter().collect::<Vec<_>>(), there);
        assert!(line("const COURSE = ").contains(c.id.as_str()));
        assert!(String::from_utf8_lossy(&files[manifest::PATH]).contains(offline::PATH));

        // The same course is the same version; an edited one isn't.
        assert_eq!(pack(&c)[offline::PATH], files[offline::PATH]);
        c.scenes[0].name.push('!');
        assert_ne!(pack(&c)[offline::PATH], files[offline::PATH]);
    }

    #[test]
    fn round_trips_through_import() {
        for version in [Version::Scorm12, Version::Scorm2004] {
            let original = course_with_media();
            let zip = export_scorm(&original, media, &player(), version).unwrap();
            let got = scormcraft_scorm::import(&zip).unwrap();
            assert_eq!(got.kind, ImportKind::Lossless);
            assert_eq!(
                got.scorm_version,
                Some(match version {
                    Version::Scorm12 => scormcraft_scorm::ScormVersion::V12,
                    Version::Scorm2004 => scormcraft_scorm::ScormVersion::V2004,
                    Version::Xapi | Version::Cmi5 | Version::CommonCartridge | Version::Web | Version::Embed => unreachable!("only SCORM here"),
                })
            );
            assert!(got.notes.is_empty(), "{:?}", got.notes);

            let ids = |c: &Course| c.slides().map(|s| s.id().to_string()).collect::<Vec<_>>();
            assert_eq!(ids(&got.course), ids(&original));
            assert_eq!(got.course.scenes.len(), original.scenes.len());

            // Three distinct files come back as assets, with their bytes.
            let mut assets: Vec<(&str, &[u8])> = got.assets.iter().map(|a| (a.source_path.as_str(), a.bytes.as_slice())).collect();
            assets.sort();
            assert_eq!(
                assets,
                [("scormcraft/media/thumb.png", &b"\x89PNG"[..]), ("scormcraft/media/vo one.wav", b"RIFF-one"), ("scormcraft/media/vo-2.wav", b"RIFF-two")]
            );
            // The course refers to those placeholders, and to the missing file as before.
            let placeholders: Vec<&str> = got.assets.iter().map(|a| a.placeholder.as_str()).collect();
            let thumb = got.course.metadata.thumbnail.as_ref().unwrap().as_str();
            assert!(placeholders.contains(&thumb));
            let audio: Vec<&str> = got.course.slides().filter_map(|s| s.base.audio.as_ref()).flat_map(|a| a.src.values().map(|v| v.as_str())).collect();
            assert_eq!(audio.len(), 4);
            assert_eq!(audio[3], "media/gone.wav");
            assert!(audio[..3].iter().all(|a| placeholders.contains(a)));
            assert_eq!(audio[0], audio[1]);
        }
    }

    #[test]
    fn other_example_courses_round_trip() {
        for file in ["phishing-awareness.json", "customer-service.json"] {
            let original = course(file);
            let zip = export_scorm(&original, |_| None, &player(), Version::Scorm2004).unwrap();
            let got = scormcraft_scorm::import(&zip).unwrap();
            assert_eq!(serde_json::to_value(&got.course).unwrap(), serde_json::to_value(&original).unwrap(), "{file}");
            assert!(got.assets.is_empty());
        }
    }

    #[test]
    fn a_player_build_needs_a_page() {
        let no_page = vec![("assets/a.js".to_owned(), b"".to_vec())];
        let err = export_scorm(&course("workplace-safety.json"), |_| None, &no_page, Version::Scorm12).unwrap_err();
        assert!(matches!(err, ExportError::NoPlayerPage));
    }

    #[test]
    fn titles_are_escaped() {
        let mut c = course("workplace-safety.json");
        let en = c.metadata.language.to_string();
        let title = serde_json::json!({ en: "Fire & <Safety> \"101\"\u{1}" });
        c.metadata.title = serde_json::from_value(title).unwrap();
        let files = unzip(&export_scorm(&c, |_| None, &player(), Version::Scorm12).unwrap());
        let doc = roxmltree::Document::parse(std::str::from_utf8(&files["imsmanifest.xml"]).unwrap()).unwrap();
        let title = doc.descendants().find(|n| n.has_tag_name("title") && n.parent().unwrap().has_tag_name("organization")).unwrap();
        assert_eq!(title.text(), Some("Fire & <Safety> \"101\""));
    }

    #[test]
    fn media_refs_lists_each_file_once() {
        let refs: Vec<String> = media_refs(&course_with_media()).iter().map(|r| r.to_string()).collect();
        assert_eq!(refs, ["media/thumb.png", "media/vo one.wav", "media/vo-2.wav", "media/gone.wav"]);
        assert!(media_refs(&course("phishing-awareness.json")).is_empty());
    }

    #[test]
    fn a_players_skin_ships_in_every_package() {
        let mut v = serde_json::to_value(course("workplace-safety.json")).unwrap();
        let rect = serde_json::json!({ "x": 0.0, "y": 0.0, "width": 90.0, "height": 90.0 });
        v["theme"]["player"] = serde_json::json!({ "skin": {
            "name": "Radio", "art": "media/art.svg", "width": 1600.0, "height": 1000.0,
            "screen": { "x": 200.0, "y": 100.0, "width": 1200.0, "height": 675.0 },
            "zones": [{ "action": "next", "rect": rect, "images": { "pressed": "media/p.png" } }], "click": "media/c.mp3"
        } });
        let c = Course::decode(v).unwrap();
        for version in [Version::Scorm12, Version::Scorm2004, Version::Xapi, Version::Cmi5, Version::Web] {
            let files = unzip(&export_scorm(&c, |src| Some(src.as_str().as_bytes().to_vec()), &player(), version).unwrap());
            for f in ["art.svg", "p.png", "c.mp3"] {
                assert_eq!(files[&format!("{MEDIA_DIR}{f}")], format!("media/{f}").into_bytes(), "{version:?}");
            }
            // The player reads it with its files where the package has them.
            let packed = Course::decode(serde_json::from_slice(&files[COURSE_PATH]).unwrap()).unwrap();
            let skin = packed.theme.player.unwrap().skin.unwrap();
            assert_eq!(skin.art.as_str(), format!("{MEDIA_DIR}art.svg"));
        }
    }

    #[test]
    fn version_names() {
        assert_eq!(Version::parse("scorm12"), Some(Version::Scorm12));
        assert_eq!(Version::parse("scorm2004"), Some(Version::Scorm2004));
        assert_eq!(Version::parse("web"), Some(Version::Web));
        assert_eq!(Version::parse("xapi"), Some(Version::Xapi));
        assert_eq!(Version::Xapi.manifest_path(), Some("tincan.xml"));
        assert_eq!(Version::parse("cmi5"), Some(Version::Cmi5));
        assert_eq!((Version::Cmi5.name(), Version::Cmi5.manifest_path()), ("cmi5", Some("cmi5.xml")));
        assert_eq!(Version::parse("scorm"), None);
        assert_eq!(Version::Scorm2004.name(), "scorm2004");
    }

    /// A course whose slide names are `n` distinct `media/...` strings, none
    /// of them real files (any string value counts as a reference).
    fn course_with_many_refs(n: usize) -> Course {
        let slides: Vec<serde_json::Value> = (0..n)
            .map(|i| serde_json::json!({ "id": format!("{i:08x}-0000-4000-8000-000000000001"), "name": format!("media/ref-{i}.png"), "type": "content" }))
            .collect();
        let scenes: Vec<serde_json::Value> = slides
            .chunks(500)
            .enumerate()
            .map(|(k, chunk)| serde_json::json!({ "id": format!("{k:08x}-0000-4000-8000-000000000002"), "name": "S", "slides": chunk }))
            .collect();
        let raw = serde_json::json!({ "id": "00000000-0000-4000-8000-0000000000ff", "metadata": { "title": { "en": "Many" } }, "scenes": scenes });
        Course::decode(raw).unwrap()
    }

    #[test]
    fn scanning_for_media_is_linear_in_the_number_of_references() {
        let course = course_with_many_refs(80_000);
        let started = std::time::Instant::now();
        let refs = media_refs(&course);
        assert_eq!(refs.len(), 80_000);
        assert!(started.elapsed().as_secs() < 8, "scan took {:?}", started.elapsed());
        // The same references, each seen twice, are still reported once, in order.
        assert_eq!(refs[0].as_str(), "media/ref-0.png");
        assert_eq!(refs[79_999].as_str(), "media/ref-79999.png");
    }

    #[test]
    fn rewriting_media_is_linear_and_asks_for_each_reference_once() {
        let course = course_with_many_refs(40_000);
        let mut value = serde_json::to_value(&course).unwrap();
        let asked = std::cell::Cell::new(0usize);
        let mut out = Vec::new();
        let started = std::time::Instant::now();
        rewrite_media(&mut value, &|_: &MediaSrc| { asked.set(asked.get() + 1); None }, &mut out);
        assert!(started.elapsed().as_secs() < 8, "rewrite took {:?}", started.elapsed());
        assert_eq!(asked.get(), 40_000);
        assert!(out.is_empty());
    }
}
