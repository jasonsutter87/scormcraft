//! The back end's part of running courses inside your own app, in Rust. The
//! app itself uses the JavaScript package in `sdk/embed`; see its README.
//!
//! - [`Package`] unpacks a course (a SCORMCraft export, or any SCORM package)
//!   into files to serve from the site that has the courses.
//! - [`FRAME`] is the page to put beside them, which plays them.
//! - [`Saved`] reads what the app sends to be kept, and says what it comes to.
//!
//! Serve the courses from an address of their own (`courses.example.com`): a
//! package is someone's scripts, and on your app's own address they could do
//! all that your app can.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use scormcraft_scorm::{mime_for, ImportError, ScormVersion};

/// The files of the page a course plays in: name, media type and contents. They
/// go in the folder that has the courses' folders in it.
pub const FRAME: &[(&str, &str, &str)] = &[
    ("scormcraft-frame.html", "text/html; charset=utf-8", include_str!("../../../sdk/embed/frame/scormcraft-frame.html")),
    ("scormcraft-frame.css", "text/css; charset=utf-8", include_str!("../../../sdk/embed/frame/scormcraft-frame.css")),
    ("scormcraft-frame.js", "text/javascript; charset=utf-8", include_str!("../../../sdk/embed/frame/scormcraft-frame.js")),
    ("manifest.js", "text/javascript; charset=utf-8", include_str!("../../../sdk/embed/frame/manifest.js")),
    ("record.js", "text/javascript; charset=utf-8", include_str!("../../../sdk/embed/frame/record.js")),
    ("scorm.js", "text/javascript; charset=utf-8", include_str!("../../../sdk/embed/frame/scorm.js")),
];

/// The files an app opens courses with (`openCourse`): name and text.
pub const APP: &[(&str, &str)] = &[
    ("index.js", include_str!("../../../sdk/embed/index.js")),
    ("index.d.ts", include_str!("../../../sdk/embed/index.d.ts")),
    ("package.json", include_str!("../../../sdk/embed/package.json")),
    ("README.md", include_str!("../../../sdk/embed/README.md")),
];

/// The value of a `Content-Security-Policy` header for all the courses' files,
/// so that only `apps` (`https://app.example.com`) can show them in a page.
/// `None` when one of them isn't the address of a site.
pub fn frame_policy(apps: &[&str]) -> Option<String> {
    let site = |a: &&str| {
        let host = a.strip_prefix("https://").or_else(|| a.strip_prefix("http://"));
        host.is_some_and(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b)))
    };
    apps.iter().all(site).then(|| format!("frame-ancestors 'self' {}", apps.join(" ")).trim_end().to_owned())
}

/// A course's files, unpacked.
#[derive(Debug)]
pub struct Package {
    /// Its name in the manifest, if it has one.
    pub title: Option<String>,
    /// `None` for a course exported as a website.
    pub version: Option<ScormVersion>,
    /// By path in the course's folder: relative, with `/`, and never out of it.
    /// Serve each as [`mime_for`] says.
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Package {
    /// Unpack a zip that expands to at most `max_bytes`. One with unsafe paths,
    /// one that expands beyond reason, or one with nothing to open is refused.
    pub fn open(zip: &[u8], max_bytes: u64) -> Result<Self, ImportError> {
        let p = scormcraft_scorm::unpack(zip, max_bytes)?;
        Ok(Self { title: p.title, version: p.version, files: p.files })
    }
}

/// The most characters of JSON a learner's record in one course needs.
pub const MAX_SAVED: usize = 8 * 1024 * 1024;
const FORMAT: u64 = 1;
const MAX_PARTS: usize = 500;

/// How one attempt went, in short.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attempt {
    pub attempt: u64,
    pub completed: bool,
    pub passed: Option<bool>,
    pub score: Option<f64>,
}

impl Attempt {
    fn read(v: &Value) -> Option<Self> {
        v.as_object()?;
        Some(Self {
            attempt: v.get("attempt").and_then(Value::as_u64).filter(|n| *n > 0).unwrap_or(1),
            completed: v.get("completed") == Some(&Value::Bool(true)),
            passed: v.get("passed").and_then(Value::as_bool),
            score: v.get("score").and_then(Value::as_f64).map(|s| s.clamp(0.0, 100.0)),
        })
    }

    /// Passed, else completed, else by score.
    fn rank(&self) -> (bool, bool, f64) {
        (self.passed == Some(true), self.completed, self.score.unwrap_or(-1.0))
    }
}

/// What a learner's record comes to: `CourseResult` in the JavaScript package.
///
/// It is the learner's browser that says so, in SCORM as here. Don't let
/// anything of real worth hang on it alone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseResult {
    pub completed: bool,
    /// `None` when the course has nothing to pass, or not yet.
    pub passed: Option<bool>,
    /// 0 to 100, if anything was scored.
    pub score: Option<f64>,
    /// Time spent in the course, all visits of this attempt together.
    pub seconds: u64,
    /// 1 the first time, one more for each retake.
    pub attempt: u64,
    pub retake: bool,
    /// Every question answered right at once, in the first attempt. `None`
    /// when the course doesn't tell: only SCORMCraft's do.
    pub first_try: Option<bool>,
    /// The best of all attempts, this one too: a retake doesn't take away that
    /// a learner had passed.
    pub best: Attempt,
}

/// What the app's `save` was given for one learner in one course. Keep its
/// text, and give it back in `load`.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved(Value);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SavedError {
    TooLarge,
    /// Not JSON, or not a record.
    NotARecord,
}

impl std::fmt::Display for SavedError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            SavedError::TooLarge => "the learner's record is too large",
            SavedError::NotARecord => "this is not a learner's record",
        })
    }
}

impl std::error::Error for SavedError {}

impl Saved {
    pub fn from_json(text: &str) -> Result<Self, SavedError> {
        if text.len() > MAX_SAVED {
            return Err(SavedError::TooLarge);
        }
        let v: Value = serde_json::from_str(text).map_err(|_| SavedError::NotARecord)?;
        let parts = v.get("parts").and_then(Value::as_object);
        if v.get("format").and_then(Value::as_u64) != Some(FORMAT) || parts.is_none_or(|p| p.len() > MAX_PARTS) {
            return Err(SavedError::NotARecord);
        }
        Ok(Self(v))
    }

    pub fn to_json(&self) -> String {
        self.0.to_string()
    }

    /// As `resultOf` in the JavaScript package.
    pub fn result(&self) -> CourseResult {
        let whole = |key: &str| self.0.get(key).and_then(Value::as_u64).filter(|n| *n > 0).unwrap_or(1);
        let (attempt, all) = (whole("attempt"), whole("all").min(MAX_PARTS as u64));
        let parts: Vec<&Value> = self.0.get("parts").and_then(Value::as_object).map(|p| p.values().collect()).unwrap_or_default();
        let bools = |key: &str| -> Vec<bool> { parts.iter().filter_map(|p| p.get(key)?.as_bool()).collect() };
        let completed = parts.len() as u64 >= all && parts.iter().all(|p| p.get("completed") == Some(&Value::Bool(true)));
        let (judged, tries) = (bools("passed"), bools("firstTry"));
        let scores: Vec<f64> = parts.iter().filter_map(|p| Some(p.get("score")?.as_f64()?.clamp(0.0, 100.0))).collect();
        let seconds: f64 = parts.iter().filter_map(|p| p.get("seconds")?.as_f64()).filter(|s| *s > 0.0).sum();
        let passed = if judged.contains(&false) { Some(false) } else { (!judged.is_empty() && (completed || all == 1)).then_some(true) };
        let score = (!scores.is_empty()).then(|| (scores.iter().sum::<f64>() / scores.len() as f64 * 100.0).round() / 100.0);
        let this = Attempt { attempt, completed, passed, score };
        // The earlier one if they are alike.
        let best = self.0.get("best").and_then(Attempt::read).filter(|b| b.rank() >= this.rank()).unwrap_or(this);
        CourseResult {
            completed,
            passed,
            score,
            seconds: seconds.round() as u64,
            attempt,
            retake: attempt > 1,
            first_try: (!tries.is_empty()).then(|| attempt == 1 && !tries.contains(&false)),
            best,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn results_are_those_of_the_javascript_package() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("../../../sdk/embed/test/results.json")).unwrap();
        assert!(cases.len() > 5);
        for c in cases {
            let want: CourseResult = serde_json::from_value(c["result"].clone()).unwrap();
            match Saved::from_json(&c["saved"].to_string()) {
                Ok(s) => assert_eq!(s.result(), want, "{}", c["why"]),
                // A record it doesn't take is one JavaScript starts over from.
                Err(e) => assert!(e == SavedError::NotARecord && !want.completed && want.attempt == 1, "{}", c["why"]),
            }
        }
        assert_eq!(Saved::from_json(&" ".repeat(MAX_SAVED + 1)), Err(SavedError::TooLarge));
    }

    fn zip(files: &[(&str, &str)]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, text) in files {
            w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(text.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn a_package_is_unpacked_when_it_can_be_played() {
        let manifest = r#"<manifest identifier="m"><metadata><schemaversion>1.2</schemaversion></metadata>
            <organizations default="o"><organization identifier="o"><title>Fire safety</title><item identifier="i" identifierref="r"><title>One</title></item></organization></organizations>
            <resources><resource identifier="r" type="webcontent" href="a/start.html"/></resources></manifest>"#;
        let p = Package::open(&zip(&[("imsmanifest.xml", manifest), ("a/start.html", "<p>")]), 1 << 20).unwrap();
        assert_eq!((p.title.as_deref(), p.version), (Some("Fire safety"), Some(ScormVersion::V12)));
        assert_eq!(p.files.keys().collect::<Vec<_>>(), ["a/start.html", "imsmanifest.xml"]);
        assert_eq!(Package::open(&zip(&[("index.html", "<p>")]), 1 << 20).unwrap().version, None);
        assert!(Package::open(&zip(&[("readme.txt", "hello")]), 1 << 20).is_err());
        assert!(Package::open(&zip(&[("index.html", "<p>"), ("../out.html", "<p>")]), 1 << 20).is_err());
        assert!(Package::open(&zip(&[("index.html", &"x".repeat(5000))]), 4000).is_err());
    }

    #[test]
    fn only_sites_go_in_the_policy() {
        assert_eq!(frame_policy(&["https://app.example.com", "http://localhost:3000"]).as_deref(), Some("frame-ancestors 'self' https://app.example.com http://localhost:3000"));
        for bad in ["*", "app.example.com", "https://a.example; script-src *", "https://a.example/x", "https://"] {
            assert_eq!(frame_policy(&[bad]), None, "{bad}");
        }
    }

    #[test]
    fn the_frame_has_all_it_loads() {
        let names: Vec<&str> = FRAME.iter().map(|f| f.0).collect();
        for (_, _, text) in FRAME {
            for part in text.split("from '").skip(1).chain(text.split("src=\"").skip(1)).chain(text.split("rel=\"stylesheet\" href=\"").skip(1)) {
                let name = part.split(['\'', '"']).next().unwrap();
                let name = name.strip_prefix("./").unwrap_or(name);
                assert!(names.contains(&name), "{name}");
            }
        }
    }
}
