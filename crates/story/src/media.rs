//! Finding each media-library entry's file in the zip, and handing the
//! files the course uses to the caller as assets.
//!
//! The library records a file's kind, size and sometimes the name it was
//! written under, but not where it sits in the zip (`story/media/R<random>.ext`).
//! Entries are matched to files by extension and exact size, preferring the
//! recorded name; a file is given to one entry only.

use std::collections::{HashMap, HashSet};

use scormcraft_scorm::{mime_for, ImportAsset};

use crate::archive::Package;
use crate::story::{MediaItem, Story};

/// Every placeholder starts with this.
pub const PLACEHOLDER_PREFIX: &str = "story-import/";

/// Longest file name kept in a placeholder.
const MAX_NAME_CHARS: usize = 80;

const MEDIA_DIR: &str = "story/media/";

/// Library entries that found a file.
#[derive(Debug, Default)]
pub struct MediaFiles {
    by_guid: HashMap<String, String>,
    claimed: HashSet<String>,
}

impl MediaFiles {
    pub fn build(story: &Story, pkg: &Package) -> Self {
        let files: Vec<&str> = pkg.paths_under(MEDIA_DIR).collect();
        let mut used: HashSet<&str> = HashSet::new();
        let mut by_guid = HashMap::new();
        for item in &story.media {
            let exts = extensions(item);
            let fits = |path: &str| {
                !used.contains(path)
                    && item.bytes.is_none_or(|b| pkg.len_of(path).is_some_and(|l| l as u64 == b))
                    && ext_of(path).is_some_and(|e| exts.is_empty() || exts.contains(&e.as_str()))
            };
            let named = item.file_hint.as_ref().map(|h| format!("{MEDIA_DIR}R{h}."));
            let pick = files
                .iter()
                .find(|p| fits(p) && named.as_ref().is_some_and(|n| p.starts_with(n.as_str())))
                .or_else(|| files.iter().find(|p| fits(p)));
            if let Some(path) = pick {
                used.insert(path);
                by_guid.insert(item.guid.clone(), (*path).to_owned());
            }
        }
        let claimed = by_guid.values().cloned().collect();
        MediaFiles { by_guid, claimed }
    }

    /// True for a media file in the zip that no library entry matched.
    pub fn is_unclaimed(&self, path: &str) -> bool {
        path.starts_with(MEDIA_DIR) && !self.claimed.contains(path)
    }

    /// The zip path of a library entry.
    pub fn path(&self, guid: &str) -> Option<&str> {
        self.by_guid.get(guid).map(String::as_str)
    }
}

fn ext_of(path: &str) -> Option<String> {
    path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())
}

/// File extensions an entry of this type may have; empty when unknown.
pub fn extensions(item: &MediaItem) -> Vec<&'static str> {
    match item.type_name.to_ascii_lowercase().as_str() {
        "png" => vec!["png"],
        "jpeg" | "jpg" => vec!["jpg", "jpeg"],
        "gif" => vec!["gif"],
        "bmp" => vec!["bmp"],
        "svg" => vec!["svg"],
        "webp" => vec!["webp"],
        "mp3" => vec!["mp3"],
        "wav" => vec!["wav"],
        "vtt" => vec!["vtt"],
        "mp4" => vec!["mp4", "m4v"],
        "ogg" => vec!["ogg", "oga"],
        _ => Vec::new(),
    }
}

/// Collects the files the course refers to, each once.
#[derive(Debug, Default)]
pub struct AssetSink {
    assets: Vec<ImportAsset>,
    by_path: HashMap<String, usize>,
}

impl AssetSink {
    /// Register the zip file at `path`; its placeholder, or `None` if the
    /// package has no such file. `label` names the asset when it is a
    /// usable file name (library entries often carry a long script instead).
    pub fn intern(&mut self, pkg: &Package, path: &str, label: &str) -> Option<String> {
        if let Some(&i) = self.by_path.get(path) {
            return Some(self.assets[i].placeholder.clone());
        }
        let bytes = pkg.get(path)?.to_vec();
        let file = path.rsplit('/').next().unwrap_or(path);
        let ext = ext_of(file).unwrap_or_default();
        let name = if ext_of(label).is_some_and(|e| e == ext) && label.chars().count() <= 120 { label } else { file };
        let short: String = name.chars().take(MAX_NAME_CHARS).collect();
        let n = self.assets.len() + 1;
        let placeholder = format!("{PLACEHOLDER_PREFIX}{n}/{}", sanitize(&short));
        self.by_path.insert(path.to_owned(), self.assets.len());
        self.assets.push(ImportAsset {
            mime_type: mime_for(file).to_owned(),
            source_path: path.to_owned(),
            placeholder: placeholder.clone(),
            name: name.to_owned(),
            bytes,
        });
        Some(placeholder)
    }

    /// Register a file that isn't in the package, under `key`; its placeholder.
    pub fn intern_bytes(&mut self, key: &str, name: &str, bytes: &[u8]) -> String {
        if let Some(&i) = self.by_path.get(key) {
            return self.assets[i].placeholder.clone();
        }
        let placeholder = format!("{PLACEHOLDER_PREFIX}{}/{}", self.assets.len() + 1, sanitize(name));
        self.by_path.insert(key.to_owned(), self.assets.len());
        self.assets.push(ImportAsset {
            mime_type: mime_for(name).to_owned(),
            source_path: key.to_owned(),
            placeholder: placeholder.clone(),
            name: name.to_owned(),
            bytes: bytes.to_vec(),
        });
        placeholder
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::testing::zip_of;
    use crate::story::MediaKind;

    fn item(guid: &str, type_name: &str, bytes: u64, hint: Option<&str>) -> MediaItem {
        MediaItem {
            guid: guid.into(),
            kind: MediaKind::Other,
            type_name: type_name.into(),
            display_name: String::new(),
            bytes: Some(bytes),
            file_hint: hint.map(str::to_owned),
            tts: None,
        }
    }

    #[test]
    fn matches_by_type_and_size_preferring_the_recorded_name() {
        let pkg = Package::read(&zip_of(&[
            ("story/media/RaaaaaaaaaaaA.png", b"12345"),
            ("story/media/RbbbbbbbbbbbB.png", b"12345"),
            ("story/media/RcccccccccccC.mp3", b"123"),
            ("story/media/RdddddddddddD.vtt", b"1234"),
        ]))
        .unwrap();
        let story = Story {
            media: vec![
                item("a", "Png", 5, Some("bbbbbbbbbbbB")),
                item("b", "Png", 5, None),
                item("c", "Mp3", 3, None),
                item("d", "Vtt", 99, None),
                item("e", "Png", 5, None),
            ],
            ..Story::default()
        };
        let files = MediaFiles::build(&story, &pkg);
        assert_eq!(files.path("a"), Some("story/media/RbbbbbbbbbbbB.png"));
        assert_eq!(files.path("b"), Some("story/media/RaaaaaaaaaaaA.png"));
        assert_eq!(files.path("c"), Some("story/media/RcccccccccccC.mp3"));
        assert_eq!(files.path("d"), None, "no file of that size");
        assert_eq!(files.path("e"), None, "both pngs were taken");
    }

    #[test]
    fn interns_once_with_safe_placeholders() {
        let pkg = Package::read(&zip_of(&[("story/media/Ra.png", b"x"), ("story/media/Rb.mp3", b"y")])).unwrap();
        let mut sink = AssetSink::default();
        let p1 = sink.intern(&pkg, "story/media/Ra.png", "a b%2f.png").unwrap();
        assert_eq!(sink.intern(&pkg, "story/media/Ra.png", "other.png").as_deref(), Some(p1.as_str()));
        assert!(sink.intern(&pkg, "story/media/missing.png", "x").is_none());
        let p2 = sink.intern(&pkg, "story/media/Rb.mp3", "A very long script that is not a file name").unwrap();
        assert!(scormcraft_core::MediaSrc::try_from(p1.as_str()).is_ok(), "{p1}");
        assert!(p1.starts_with(PLACEHOLDER_PREFIX) && p2.ends_with("Rb.mp3"), "{p1} {p2}");
        let a = sink.into_assets();
        assert_eq!(a.len(), 2);
        assert_eq!((a[0].mime_type.as_str(), a[0].bytes.as_slice()), ("image/png", &b"x"[..]));
        assert_eq!(a[1].mime_type, "audio/mpeg");
    }
}
