//! A course that works offline: the package carries a service worker
//! (`offline.js`) which keeps the package's files in the learner's browser.
//! The player registers it when the page's `scormcraft-offline` tag names it.

use std::hash::{Hash, Hasher};

use scormcraft_core::schema::Course;

/// Where the worker sits. At the package's root: a worker looks after the
/// folder it is in.
pub(crate) const PATH: &str = "scormcraft-offline.js";

const WORKER: &str = include_str!("offline.js");

/// The worker for a package of `files`.
pub(crate) fn worker(course: &Course, files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, serde_json::Error> {
    // Names this version of the package. Nothing relies on it being the same
    // from one build of SCORMCraft to the next: it only costs a fresh copy.
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    files.hash(&mut hash);
    let sizes: std::collections::BTreeMap<&str, usize> = files.iter().map(|(p, b)| (p.as_str(), b.len())).collect();
    let js = WORKER
        .replacen("/*COURSE*/ \"\"", &serde_json::to_string(course.id.as_str())?, 1)
        .replacen("/*VERSION*/ \"\"", &format!("\"{:016x}\"", hash.finish()), 1)
        .replacen("/*FILES*/ {}", &serde_json::to_string(&sizes)?, 1);
    Ok(js.into_bytes())
}
