//! Files taken from the package that the course refers to.
//!
//! Assets are server records in SCORMCraft, so the importer cannot give a block
//! its final `src`. It writes a *placeholder* path instead (always a valid,
//! relative `MediaSrc`), returns the file bytes alongside, and the caller
//! uploads each file and then calls [`resolve`] with the real locations.
//! Embedded HTML (preservation fallback) uses the same placeholders inside
//! its markup, so one substitution pass fixes both.

use std::collections::{BTreeMap, HashMap};

use scormcraft_core::schema::{Course, CourseError};
use serde_json::Value;

use crate::archive::Package;

/// Every placeholder starts with this, so they are easy to find in markup.
pub const PLACEHOLDER_PREFIX: &str = "scorm-import/";

/// Longest file name kept in a placeholder; the full name is in `name`.
const MAX_NAME_CHARS: usize = 80;

/// One file from the package, to be uploaded as an asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportAsset {
    /// Where the file lived in the package.
    pub source_path: String,
    /// What the imported course currently uses to refer to it.
    pub placeholder: String,
    /// File name, for the asset record.
    pub name: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

/// Collects the files a conversion refers to, each once.
#[derive(Debug, Default)]
pub(crate) struct AssetSink {
    assets: Vec<ImportAsset>,
    by_path: HashMap<String, usize>,
}

impl AssetSink {
    /// Register the package file at `path`; its placeholder, or `None` if
    /// the package has no such file.
    pub fn intern(&mut self, pkg: &Package, path: &str) -> Option<String> {
        let key = pkg.resolve_key(path)?.to_owned();
        if let Some(&i) = self.by_path.get(&key) {
            return Some(self.assets[i].placeholder.clone());
        }
        let bytes = pkg.get(&key)?.to_vec();
        let name = key.rsplit('/').next().unwrap_or(&key).to_owned();
        let short: String = name.chars().take(MAX_NAME_CHARS).collect();
        let n = self.assets.len() + 1;
        let placeholder = format!("{PLACEHOLDER_PREFIX}{n}/{}", sanitize(&short));
        let asset = ImportAsset {
            mime_type: mime_for(&name).to_owned(),
            source_path: key.clone(),
            placeholder: placeholder.clone(),
            name,
            bytes,
        };
        self.by_path.insert(key, self.assets.len());
        self.assets.push(asset);
        Some(placeholder)
    }

    /// Register a file the importer makes itself; its placeholder.
    pub fn add(&mut self, name: &str, bytes: Vec<u8>) -> String {
        let placeholder = format!("{PLACEHOLDER_PREFIX}{}/{}", self.assets.len() + 1, sanitize(name));
        self.assets.push(ImportAsset { mime_type: mime_for(name).to_owned(), source_path: name.to_owned(), placeholder: placeholder.clone(), name: name.to_owned(), bytes });
        placeholder
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.assets.len()
    }

    pub fn into_assets(self) -> Vec<ImportAsset> {
        self.assets
    }
}

/// Keep a file name safe inside a path: no separators, `..`, `%` or control
/// characters.
fn sanitize(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_control() || matches!(c, '/' | '\\' | '%' | ':') { '_' } else { c }).collect();
    cleaned.replace("..", "_")
}

/// Media type from a file extension; `application/octet-stream` if unknown.
pub fn mime_for(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "ogv" => "video/ogg",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "oga" => "audio/ogg",
        "m4a" | "aac" => "audio/mp4",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" => "application/json",
        "html" | "htm" => "text/html",
        "xml" => "application/xml",
        "txt" => "text/plain",
        "vtt" => "text/vtt",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// Swap placeholders for their real locations, after the files are uploaded.
///
/// - `media` maps a placeholder to the value a `MediaSrc` takes (the
///   uploaded asset's `path`). A string that *is* a placeholder is replaced
///   with it.
/// - `urls` maps a placeholder to an absolute `https://` URL. Placeholders
///   found *inside* longer strings, i.e. embedded HTML, are replaced with
///   it, falling back to the `media` value when `urls` has none.
///
/// The course is re-validated afterwards.
pub fn resolve(course: &mut Course, media: &BTreeMap<String, String>, urls: &BTreeMap<String, String>) -> Result<(), CourseError> {
    let mut value = serde_json::to_value(&*course).map_err(|source| CourseError::Json { path: String::new(), source })?;
    let mut inner: Vec<(&String, &String)> = urls.iter().chain(media.iter().filter(|(k, _)| !urls.contains_key(*k))).collect();
    inner.sort_by_key(|(k, _)| std::cmp::Reverse(k.len()));
    substitute(&mut value, media, &inner);
    *course = Course::from_value(value)?;
    Ok(())
}

fn substitute(v: &mut Value, media: &BTreeMap<String, String>, inner: &[(&String, &String)]) {
    match v {
        Value::String(s) => {
            if let Some(real) = media.get(s.as_str()) {
                *s = real.clone();
            } else if s.contains(PLACEHOLDER_PREFIX) {
                for (from, to) in inner {
                    if s.contains(from.as_str()) {
                        *s = s.replace(from.as_str(), to);
                    }
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| substitute(x, media, inner)),
        Value::Object(o) => o.values_mut().for_each(|x| substitute(x, media, inner)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::testing::zip_of;

    #[test]
    fn interns_once_with_safe_placeholders() {
        let pkg = Package::read(&zip_of(&[("img/a b%2f.png", b"x"), ("c.js", b"y")])).unwrap();
        let mut sink = AssetSink::default();
        let p1 = sink.intern(&pkg, "img/a b%2f.png").unwrap();
        assert_eq!(sink.intern(&pkg, "IMG/A B%2F.PNG").as_deref(), Some(p1.as_str()));
        assert!(sink.intern(&pkg, "missing.png").is_none());
        assert!(scormcraft_core::MediaSrc::try_from(p1.as_str()).is_ok(), "{p1}");
        let a = sink.into_assets();
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].mime_type, "image/png");
        assert_eq!(a[0].bytes, b"x");
    }

    #[test]
    fn mime_types() {
        assert_eq!(mime_for("a.MP4"), "video/mp4");
        assert_eq!(mime_for("noext"), "application/octet-stream");
    }
}
