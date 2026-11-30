//! Review without accounts: a review copy of a course, and the comments file
//! a reviewer sends back.
//!
//! [`review_copy`] is the website export (the built player and the course's
//! files) plus a small review layer: a "Leave a comment" button that lets a
//! reviewer type their name once, comment on a slide (or a spot on it) and
//! export their comments as a JSON file. The copy has no network calls and
//! works opened from a folder (`file://`): browsers won't run module scripts
//! or fetch files from `file://`, so the copy loads the player as a classic
//! script and carries the two files it fetches (the course and the player's
//! WebAssembly) inside `scormcraft-review/data.js`.
//!
//! The comments file is [`ReviewFile`], and [`parse_review_file`] reads it
//! strictly: it came from outside, so it is size-capped, checked field by
//! field and stripped of control characters. Text is kept as plain text; it
//! is never markup, and the studio only ever shows it as text.

use scormcraft_core::schema::{Course, NavigationMode};
use scormcraft_core::{limits, Id, MediaSrc, Timestamp};
use serde::Deserialize;

use crate::{relative_links, rewrite_media, ExportError, Files, COURSE_PATH};

/// What a review copy's comments file says it is.
pub const FILE_FORMAT: &str = "scormcraft-review";
/// The version of the comments file this reads.
pub const FILE_VERSION: u32 = 1;
/// The biggest comments file that is read.
pub const MAX_FILE_BYTES: usize = 1024 * 1024;
/// The most comments one file may hold.
pub const MAX_COMMENTS: usize = 500;
/// Where the review layer lives in a review copy.
pub const LAYER_DIR: &str = "scormcraft-review/";

const LAYER_JS: &str = include_str!("review_layer.js");

/// A short note placed at the top of a review copy.
const README: &str = "How to review this course\r\n\
=========================\r\n\r\n\
1. Open index.html in a web browser (double-click it). No internet or account is needed.\r\n\
2. Click \"Leave a comment\", type your name once, then play the course.\r\n\
   Pick a slide, optionally pin a spot on it, and write your comment.\r\n\
3. When you are done, click \"Export comments\". Your browser saves a small file\r\n\
   named scormcraft-review-<your name>.json. Send that file back to whoever asked for the review.\r\n\r\n\
Your comments stay in this browser until you export them. Nothing is sent over the internet.\r\n";

/// A review copy: the files to put in a folder or a zip.
#[derive(Debug, Clone)]
pub struct ReviewCopy {
    pub files: Vec<(String, Vec<u8>)>,
}

/// Make the review copy of `course` as saved at `revision`. `media` and
/// `player_files` are as for [`crate::export_scorm`].
pub fn review_copy(
    course: &Course,
    revision: u64,
    media: impl Fn(&MediaSrc) -> Option<Vec<u8>>,
    player_files: &[(String, Vec<u8>)],
) -> Result<ReviewCopy, ExportError> {
    let page = player_files.iter().find(|(p, _)| p == "index.html").ok_or(ExportError::NoPlayerPage)?;
    let (html, scripts) = review_page(&page.1)?;
    // Opened up for reviewing, as a review link is: any slide, in any order,
    // so a reviewer can reach the exam without passing it. The course in the
    // studio is not changed.
    let mut course = course.clone();
    course.navigation.mode = NavigationMode::Free;
    for scene in &mut course.scenes {
        scene.locked = false;
    }
    let course = &course;

    let mut files = Files(Vec::new());
    for (path, bytes) in player_files.iter().filter(|(p, _)| p != "index.html") {
        let is_entry = scripts.iter().any(|s| s == path);
        let bytes = if is_entry {
            classic_script(bytes)?
        } else if path.ends_with(".js") {
            relative_links(bytes)
        } else {
            bytes.clone()
        };
        files.add(path.clone(), bytes);
    }
    files.add("index.html", html);

    let mut value = serde_json::to_value(course)?;
    let mut media_files = Vec::new();
    rewrite_media(&mut value, &media, &mut media_files);
    let course_json = serde_json::to_vec_pretty(&value)?;
    files.add(COURSE_PATH, course_json.clone());
    for (path, bytes) in media_files {
        files.add(path, bytes);
    }

    // What the player fetches, carried in a script so it loads from a folder.
    let mut embedded: Vec<(&str, &[u8])> = vec![(COURSE_PATH, &course_json)];
    for (path, bytes) in files.0.iter().filter(|(p, _)| p.ends_with(".wasm")) {
        embedded.push((path, bytes));
    }
    let title = course.metadata.title.resolve(course.metadata.language.as_str(), "en").unwrap_or("Untitled").to_owned();
    let slides: Vec<serde_json::Value> =
        course.slides().map(|s| serde_json::json!({ "id": s.id().as_str(), "name": s.base.name })).collect();
    let config = serde_json::json!({ "courseId": course.id.as_str(), "revision": revision, "title": title, "slides": slides });
    let data = data_js(&config, &embedded);
    files.add(format!("{LAYER_DIR}data.js"), data.into_bytes());
    files.add(format!("{LAYER_DIR}review.js"), LAYER_JS.as_bytes().to_vec());
    files.add("README-review.txt", README.as_bytes().to_vec());
    Ok(ReviewCopy { files: files.0 })
}

/// The files as a zip.
pub fn zip_files(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, ExportError> {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (path, bytes) in files {
        zip.start_file(path, options)?;
        zip.write_all(bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}

/// The player's page for a review copy: relative links, the review scripts,
/// and each module script turned into a classic one (which `file://` runs).
/// Returns the page and the paths of the scripts it loads.
fn review_page(built: &[u8]) -> Result<(Vec<u8>, Vec<String>), ExportError> {
    let html = String::from_utf8_lossy(&crate::launch_page(built)).into_owned();
    let mut out = String::new();
    let mut rest = html.as_str();
    let mut scripts = Vec::new();
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find('>').map_or(rest.len(), |e| e + 1);
        let tag = &rest[..end];
        let lower = tag.to_ascii_lowercase();
        if lower.starts_with("<link") && lower.contains("rel=\"preload\"") && lower.contains("as=\"script\"") {
            rest = &rest[end..];
            continue;
        }
        if lower.starts_with("<script") && lower.contains("type=\"module\"") {
            let src = attr(tag, "src").ok_or(ExportError::PlayerNotRecognised)?;
            let close = rest[end..].find("</script>").ok_or(ExportError::PlayerNotRecognised)? + end + "</script>".len();
            if scripts.is_empty() {
                out.push_str(&format!("<script src=\"./{LAYER_DIR}data.js\"></script>"));
            }
            out.push_str(&format!("<script src=\"{src}\"></script>"));
            scripts.push(src.trim_start_matches("./").to_owned());
            rest = &rest[close..];
            continue;
        }
        out.push_str(tag);
        rest = &rest[end..];
    }
    out.push_str(rest);
    if scripts.is_empty() {
        return Err(ExportError::PlayerNotRecognised);
    }
    let layer = format!("<script src=\"./{LAYER_DIR}review.js\"></script>");
    match out.rfind("</body>") {
        Some(at) => out.insert_str(at, &layer),
        None => out.push_str(&layer),
    }
    Ok((out.into_bytes(), scripts))
}

/// The value of attribute `name` in an HTML start tag.
fn attr(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let start = tag.find(&needle)? + needle.len();
    let len = tag[start..].find('"')?;
    Some(tag[start..start + len].to_owned())
}

/// The built player's module script as a classic script: its `export` list
/// removed, `import.meta.url` replaced, wrapped so nothing leaks into the
/// page. `file://` pages can't load module scripts, but can load these.
fn classic_script(js: &[u8]) -> Result<Vec<u8>, ExportError> {
    let text = String::from_utf8_lossy(&relative_links(js)).into_owned();
    let mut body = text.replace("import.meta.url", "document.baseURI");
    if let Some(at) = body.rfind("export{") {
        let after = &body[at..];
        let close = after.find('}').ok_or(ExportError::PlayerNotRecognised)?;
        if after[close + 1..].trim().trim_start_matches(';').trim().is_empty() {
            body.truncate(at);
        }
    }
    let statically_imports = body.starts_with("import ") || body.contains("\nimport ") || body.contains(";import ") || body.contains("export ");
    if statically_imports || body.contains("import.meta") {
        return Err(ExportError::PlayerNotRecognised);
    }
    Ok(format!("(function(){{\n{body}\n}})();\n").into_bytes())
}

/// `data.js`: the review's settings, the files the player fetches, and the
/// `fetch` that answers for them.
fn data_js(config: &serde_json::Value, embedded: &[(&str, &[u8])]) -> String {
    let mut files = serde_json::Map::new();
    for (path, bytes) in embedded {
        files.insert((*path).to_owned(), serde_json::Value::String(base64(bytes)));
    }
    // `</script>` can't appear: this file is loaded as a script, not inlined.
    format!(
        "window.__scormcraftReview={};\nwindow.__scormcraftFiles={};\n{}",
        config,
        serde_json::Value::Object(files),
        FETCH_SHIM
    )
}

const FETCH_SHIM: &str = r##"(function(){
  var files = window.__scormcraftFiles, real = window.fetch;
  function key(input) {
    try {
      var url = new URL(typeof input === "string" ? input : (input.url || String(input)), document.baseURI).href;
      var base = new URL("./", document.baseURI).href;
      if (url.indexOf(base) !== 0) return null;
      return decodeURIComponent(url.slice(base.length).split("#")[0].split("?")[0]);
    } catch (e) { return null; }
  }
  window.fetch = function (input) {
    var k = key(input);
    if (k !== null && Object.prototype.hasOwnProperty.call(files, k)) {
      var bin = atob(files[k]), bytes = new Uint8Array(bin.length);
      for (var i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      var type = /\.wasm$/.test(k) ? "application/wasm" : /\.json$/.test(k) ? "application/json" : "application/octet-stream";
      return Promise.resolve(new Response(bytes, { status: 200, headers: { "Content-Type": type } }));
    }
    return real.apply(this, arguments);
  };
})();
"##;

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

// ---------------------------------------------------------------------------
// The comments file
// ---------------------------------------------------------------------------

/// A reviewer's comments, read and checked.
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewFile {
    pub course_id: Id,
    /// The revision of the course the review copy was made from.
    pub revision: u64,
    pub reviewer: String,
    pub exported_at: Timestamp,
    pub comments: Vec<ReviewComment>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReviewComment {
    pub slide_id: Option<Id>,
    /// Where on the slide, as fractions of its width and height.
    pub pin: Option<(f64, f64)>,
    pub text: String,
    pub created_at: Timestamp,
}

/// Why a comments file was refused. The messages are for the person importing.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ReviewFileError {
    #[error("That file is {0} KiB; a review comments file is never over {max} KiB, so it isn't one.", max = MAX_FILE_BYTES / 1024)]
    TooLarge(usize),
    #[error("That isn't a review comments file: it isn't JSON ({0}).")]
    NotJson(String),
    #[error("That isn't a SCORMCraft review comments file.")]
    WrongFormat,
    #[error("That review file is version {0}; this SCORMCraft reads version {FILE_VERSION}. Update SCORMCraft, or ask for a new review copy.")]
    UnsupportedVersion(u64),
    #[error("The review file is not valid: {0}")]
    Invalid(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawFile {
    #[allow(dead_code)]
    format: String,
    #[allow(dead_code)]
    version: u64,
    course: RawCourse,
    reviewer: RawReviewer,
    exported_at: String,
    comments: Vec<RawComment>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCourse {
    id: String,
    revision: u64,
    #[allow(dead_code)]
    title: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawReviewer {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawComment {
    id: String,
    slide_id: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
    text: String,
    created_at: String,
}

/// Plain text only: control characters (except newline and tab) and
/// characters that reorder or hide text are removed, line ends are `\n`, and
/// the ends are trimmed. Markup is not touched: it stays text.
pub fn clean_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\n' | '\t' => out.push(c),
            c if c.is_control() => {}
            '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}' => {}
            c => out.push(c),
        }
    }
    out.trim().to_owned()
}

fn bad(msg: impl Into<String>) -> ReviewFileError {
    ReviewFileError::Invalid(msg.into())
}

fn time(field: &str, s: &str) -> Result<Timestamp, ReviewFileError> {
    chrono_parse(s).ok_or_else(|| bad(format!("{field} is not a date and time")))
}

fn chrono_parse(s: &str) -> Option<Timestamp> {
    s.parse::<Timestamp>().ok()
}

/// Read and check a review comments file. Nothing in it is trusted.
pub fn parse_review_file(bytes: &[u8]) -> Result<ReviewFile, ReviewFileError> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(ReviewFileError::TooLarge(bytes.len().div_ceil(1024)));
    }
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| ReviewFileError::NotJson(e.to_string()))?;
    if value.get("format").and_then(|f| f.as_str()) != Some(FILE_FORMAT) {
        return Err(ReviewFileError::WrongFormat);
    }
    match value.get("version").and_then(|v| v.as_u64()) {
        Some(v) if v == u64::from(FILE_VERSION) => {}
        Some(v) => return Err(ReviewFileError::UnsupportedVersion(v)),
        None => return Err(bad("version is missing")),
    }
    let raw: RawFile = serde_json::from_value(value).map_err(|e| bad(e.to_string()))?;
    if raw.comments.len() > MAX_COMMENTS {
        return Err(bad(format!("it has {} comments; the most one file may hold is {MAX_COMMENTS}", raw.comments.len())));
    }
    let course_id = Id::try_from(raw.course.id).map_err(|_| bad("course.id is not a course id"))?;
    let reviewer = clean_text(&raw.reviewer.name);
    if reviewer.is_empty() || reviewer.chars().count() > limits::MAX_NAME {
        return Err(bad(format!("the reviewer's name must be 1 to {} characters", limits::MAX_NAME)));
    }
    let exported_at = time("exportedAt", &raw.exported_at)?;
    let mut comments = Vec::with_capacity(raw.comments.len());
    for (i, c) in raw.comments.into_iter().enumerate() {
        let n = i + 1;
        if c.id.is_empty() || c.id.len() > 64 || !c.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(bad(format!("comment {n}: id must be 1 to 64 letters, digits, - or _")));
        }
        let slide_id = c.slide_id.map(|s| Id::try_from(s).map_err(|_| bad(format!("comment {n}: slideId is not a slide id")))).transpose()?;
        let pin = match (c.x, c.y) {
            (None, None) => None,
            (Some(x), Some(y)) if (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y) => Some((x, y)),
            (Some(_), Some(_)) => return Err(bad(format!("comment {n}: x and y must be between 0 and 1"))),
            _ => return Err(bad(format!("comment {n}: a pin needs both x and y"))),
        };
        if pin.is_some() && slide_id.is_none() {
            return Err(bad(format!("comment {n}: a pin needs the slide it is on")));
        }
        let text = clean_text(&c.text);
        if text.is_empty() || text.chars().count() > limits::MAX_TEXT {
            return Err(bad(format!("comment {n}: the text must be 1 to {} characters", limits::MAX_TEXT)));
        }
        comments.push(ReviewComment { slide_id, pin, text, created_at: time(&format!("comment {n}: createdAt"), &c.created_at)? });
    }
    Ok(ReviewFile { course_id, revision: raw.course.revision, reviewer, exported_at, comments })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::{json, Value};

    use super::*;

    const PAGE: &str = r#"<!DOCTYPE html>
<html><head><title>SCORMCraft</title>
<link rel="preload" as="script" href="/./assets/player-dx1.js" crossorigin></head>
<body><div id="main"></div>
<script type="module" async src="/./assets/player-dx1.js"></script>
</body></html>
"#;

    const JS: &str = r#"function a(){return import.meta.url}init({module_or_path:"/./assets/player_bg-dx2.wasm"});export{a as JSOwner,init as default};"#;

    fn player() -> Vec<(String, Vec<u8>)> {
        vec![
            ("index.html".into(), PAGE.as_bytes().to_vec()),
            ("assets/player-dx1.js".into(), JS.as_bytes().to_vec()),
            ("assets/player_bg-dx2.wasm".into(), b"\0asm\x01\0\0\0".to_vec()),
        ]
    }

    fn course() -> Course {
        let path = format!("{}/../../examples/courses/workplace-safety.json", env!("CARGO_MANIFEST_DIR"));
        Course::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn copy() -> BTreeMap<String, String> {
        review_copy(&course(), 7, |_| None, &player())
            .unwrap()
            .files
            .into_iter()
            .map(|(p, b)| (p, String::from_utf8_lossy(&b).into_owned()))
            .collect()
    }

    #[test]
    fn the_copy_is_the_player_plus_a_review_layer() {
        let files = copy();
        let page = &files["index.html"];
        // Classic scripts, in order: the data and fetch shim, the player, the layer.
        let data = page.find("scormcraft-review/data.js").unwrap();
        let player = page.find("./assets/player-dx1.js").unwrap();
        let layer = page.find("scormcraft-review/review.js").unwrap();
        assert!(data < player && player < layer);
        assert!(!page.contains("type=\"module\"") && !page.contains("preload"));
        assert!(page.contains("scormcraft-course"));
        assert!(files["scormcraft-review/review.js"].contains("Leave a comment"));
        assert!(files["scormcraft-review/review.js"].contains("Export comments"));
        assert!(files.contains_key("README-review.txt"));
        assert!(files.contains_key("scormcraft/course.json"));
        // Every slide can be reached, whatever the course's own navigation says.
        let shipped = Course::from_json(&files["scormcraft/course.json"]).unwrap();
        assert_eq!(shipped.navigation.mode, NavigationMode::Free);
        assert!(shipped.scenes.iter().all(|s| !s.locked));
        // The player is a classic script now.
        let js = &files["assets/player-dx1.js"];
        assert!(!js.contains("export{") && !js.contains("import.meta"));
        assert!(js.starts_with("(function(){") && js.contains("\"./assets/player_bg-dx2.wasm\""));
        // The course, its id and revision, and the files fetched are carried in data.js.
        let d = &files["scormcraft-review/data.js"];
        assert!(d.contains(&format!("\"courseId\":\"{}\"", course().id.as_str())) && d.contains("\"revision\":7"));
        assert!(d.contains("\"assets/player_bg-dx2.wasm\":\"AGFzbQEAAAA=\""));
        assert!(d.contains("\"scormcraft/course.json\""));
    }

    #[test]
    fn the_copy_holds_only_the_course_and_the_player() {
        let allowed = |p: &str| {
            p == "index.html"
                || p == "README-review.txt"
                || p.starts_with("assets/")
                || p.starts_with("scormcraft/")
                || p.starts_with("scormcraft-review/")
        };
        for path in copy().keys() {
            assert!(allowed(path), "unexpected file {path}");
            assert!(!path.ends_with(".db") && !path.contains("session") && !path.contains(".."), "{path}");
        }
    }

    #[test]
    fn a_player_that_cannot_be_made_classic_is_refused() {
        let mut p = player();
        p[1].1 = b"import x from './y.js'; x();".to_vec();
        assert!(matches!(review_copy(&course(), 1, |_| None, &p), Err(ExportError::PlayerNotRecognised)));
        let mut p = player();
        p[0].1 = b"<html><body>no scripts</body></html>".to_vec();
        assert!(matches!(review_copy(&course(), 1, |_| None, &p), Err(ExportError::PlayerNotRecognised)));
    }

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    fn id(n: u32) -> String {
        format!("{n:08x}-0000-4000-8000-000000000000")
    }

    fn file() -> Value {
        json!({
            "format": "scormcraft-review", "version": 1,
            "course": { "id": id(1), "revision": 3, "title": "Safety" },
            "reviewer": { "name": "  Priya " },
            "exportedAt": "2026-01-02T03:04:05.000Z",
            "comments": [
                { "id": "ab12", "slideId": id(2), "x": 0.25, "y": 0.5, "text": "Typo here", "createdAt": "2026-01-02T03:00:00.000Z" },
                { "id": "cd34", "slideId": null, "x": null, "y": null, "text": "Great course", "createdAt": "2026-01-02T03:01:00.000Z" }
            ]
        })
    }

    fn parse(v: &Value) -> Result<ReviewFile, ReviewFileError> {
        parse_review_file(v.to_string().as_bytes())
    }

    #[test]
    fn a_good_file_is_read() {
        let f = parse(&file()).unwrap();
        assert_eq!(f.reviewer, "Priya");
        assert_eq!(f.revision, 3);
        assert_eq!(f.comments.len(), 2);
        assert_eq!(f.comments[0].pin, Some((0.25, 0.5)));
        assert_eq!(f.comments[1].slide_id, None);
    }

    #[test]
    fn bad_files_are_refused_with_a_clear_reason() {
        let err = |v: Value| parse(&v).unwrap_err().to_string();
        assert!(parse_review_file(b"not json").unwrap_err().to_string().contains("isn't JSON"));
        assert!(matches!(parse_review_file(&vec![b' '; MAX_FILE_BYTES + 1]), Err(ReviewFileError::TooLarge(_))));
        assert!(err(json!({ "hello": 1 })).contains("isn't a SCORMCraft review"));
        let mut v = file();
        v["version"] = json!(2);
        assert!(err(v).contains("version 2"));
        let mut v = file();
        v["extra"] = json!(1);
        assert!(err(v).contains("extra"));
        let mut v = file();
        v["course"]["id"] = json!("nope");
        assert!(err(v).contains("course.id"));
        let mut v = file();
        v["reviewer"]["name"] = json!("   ");
        assert!(err(v).contains("name"));
        let mut v = file();
        v["comments"][0]["x"] = json!(1.5);
        assert!(err(v).contains("between 0 and 1"));
        let mut v = file();
        v["comments"][0]["y"] = Value::Null;
        assert!(err(v).contains("both x and y"));
        let mut v = file();
        v["comments"][1]["x"] = json!(0.5);
        v["comments"][1]["y"] = json!(0.5);
        assert!(err(v).contains("needs the slide"));
        let mut v = file();
        v["comments"][0]["text"] = json!("x".repeat(5001));
        assert!(err(v).contains("1 to 5000"));
        let mut v = file();
        v["comments"][0]["createdAt"] = json!("yesterday");
        assert!(err(v).contains("createdAt"));
        let mut v = file();
        v["comments"][0]["id"] = json!("a b");
        assert!(err(v).contains("id"));
        let mut v = file();
        v["comments"] = json!((0..=MAX_COMMENTS).map(|i| json!({ "id": format!("c{i}"), "slideId": null, "x": null, "y": null, "text": "t", "createdAt": "2026-01-02T03:00:00Z" })).collect::<Vec<_>>());
        assert!(err(v).contains("most one file"));
    }

    #[test]
    fn text_is_plain_text() {
        assert_eq!(clean_text("  a\u{0}b\u{202E}c\r\nd\u{7}  "), "abc\nd");
        // Markup is kept as text; the studio only ever shows it as text.
        let mut v = file();
        v["comments"][0]["text"] = json!("<script>alert(1)</script><img src=x onerror=y>");
        assert_eq!(parse(&v).unwrap().comments[0].text, "<script>alert(1)</script><img src=x onerror=y>");
    }

    #[test]
    fn the_zip_holds_the_files() {
        let files = review_copy(&course(), 1, |_| None, &player()).unwrap().files;
        let zip = zip_files(&files).unwrap();
        let archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
        assert_eq!(archive.len(), files.len());
    }
}
