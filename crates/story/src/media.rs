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

/// The width and height of a PNG, JPEG or GIF, read from its header.
pub fn image_size(b: &[u8]) -> Option<(f64, f64)> {
    let be32 = |i: usize| Some(f64::from(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?)));
    let be16 = |i: usize| Some(f64::from(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?)));
    let size = if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        (be32(16)?, be32(20)?)
    } else if b.starts_with(b"GIF8") {
        let le = |i: usize| Some(f64::from(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?)));
        (le(6)?, le(8)?)
    } else if b.starts_with(&[0xff, 0xd8]) {
        // Segments up to the first start-of-frame, which holds the size.
        let mut i = 2;
        loop {
            while *b.get(i)? != 0xff {
                i += 1;
            }
            let marker = *b.get(i + 1)?;
            if marker == 0xff {
                i += 1;
                continue;
            }
            if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
                break (be16(i + 7)?, be16(i + 5)?);
            }
            if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
                i += 2;
            } else {
                i += 2 + be16(i + 2)? as usize;
            }
        }
    } else {
        return None;
    };
    (size.0 > 0.0 && size.1 > 0.0).then_some(size)
}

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

/// Candidate files in path order, with a cursor that skips the ones already
/// handed out, so a run of lookups costs about one pass in total.
#[derive(Default)]
struct Lane {
    files: Vec<usize>,
    cursor: usize,
}

impl Lane {
    fn first_free(&mut self, used: &[bool]) -> Option<usize> {
        while self.files.get(self.cursor).is_some_and(|&i| used[i]) {
            self.cursor += 1;
        }
        self.files.get(self.cursor).copied()
    }
}

/// The lanes a set of files is indexed by: extension and size, size, extension, or none.
#[derive(Default)]
struct Lanes {
    by_ext_len: HashMap<(String, u64), Lane>,
    by_len: HashMap<u64, Lane>,
    by_ext: HashMap<String, Lane>,
    any: Lane,
}

impl Lanes {
    fn push(&mut self, i: usize, ext: &str, len: u64) {
        self.by_ext_len.entry((ext.to_owned(), len)).or_default().files.push(i);
        self.by_len.entry(len).or_default().files.push(i);
        self.by_ext.entry(ext.to_owned()).or_default().files.push(i);
        self.any.files.push(i);
    }

    /// The first unused file of one of `exts` (any, when empty) and of size `bytes` (any, when none).
    fn pick(&mut self, bytes: Option<u64>, exts: &[&str], used: &[bool]) -> Option<usize> {
        let mut best: Option<usize> = None;
        let mut offer = |lane: Option<&mut Lane>| {
            if let Some(i) = lane.and_then(|l| l.first_free(used)) {
                best = Some(best.map_or(i, |b| b.min(i)));
            }
        };
        match (bytes, exts.is_empty()) {
            (Some(b), true) => offer(self.by_len.get_mut(&b)),
            (Some(b), false) => exts.iter().for_each(|e| offer(self.by_ext_len.get_mut(&((*e).to_owned(), b)))),
            (None, true) => offer(Some(&mut self.any)),
            (None, false) => exts.iter().for_each(|e| offer(self.by_ext.get_mut(*e))),
        }
        best
    }
}

impl MediaFiles {
    /// Match each library entry, in order, to the first media file of its
    /// kind and size that no earlier entry took (preferring the file named
    /// after the entry). Files are indexed once by extension and size, so the
    /// work is linear in entries plus files, not their product.
    pub fn build(story: &Story, pkg: &Package) -> Self {
        let files: Vec<&str> = pkg.paths_under(MEDIA_DIR).collect();
        let mut used = vec![false; files.len()];
        // Only the hints some entry names need a lane of their own.
        let hints: HashSet<&str> = story.media.iter().filter_map(|m| m.file_hint.as_deref()).collect();
        let longest_hint = hints.iter().map(|h| h.len()).max().unwrap_or(0);
        let mut all = Lanes::default();
        let mut hinted: HashMap<&str, Lanes> = HashMap::new();
        for (i, path) in files.iter().enumerate() {
            let Some(ext) = ext_of(path) else { continue };
            let len = pkg.len_of(path).unwrap_or(0) as u64;
            all.push(i, &ext, len);
            // `story/media/R<hint>.`: the file belongs to the hint before each dot.
            if !hints.is_empty() {
                let name = path.strip_prefix(MEDIA_DIR).and_then(|n| n.strip_prefix('R')).unwrap_or("");
                // A hint is at most `longest_hint` long, so later dots cannot match.
                for (dot, _) in name.match_indices('.').take_while(|(dot, _)| *dot <= longest_hint) {
                    if let Some(h) = hints.get(&name[..dot]) {
                        hinted.entry(h).or_default().push(i, &ext, len);
                    }
                }
            }
        }
        let mut by_guid = HashMap::new();
        for item in &story.media {
            let exts = extensions(item);
            let from_name = item.file_hint.as_deref().and_then(|h| hinted.get_mut(h)).and_then(|l| l.pick(item.bytes, &exts, &used));
            let pick = from_name.or_else(|| all.pick(item.bytes, &exts, &used));
            if let Some(i) = pick {
                used[i] = true;
                by_guid.insert(item.guid.clone(), files[i].to_owned());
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
    /// Assets whose bytes are still in the package; moved out of it at the end.
    in_package: Vec<usize>,
}

impl AssetSink {
    /// Register the zip file at `path`; its placeholder, or `None` if the
    /// package has no such file. `label` names the asset when it is a
    /// usable file name (library entries often carry a long script instead).
    pub fn intern(&mut self, pkg: &Package, path: &str, label: &str) -> Option<String> {
        if let Some(&i) = self.by_path.get(path) {
            return Some(self.assets[i].placeholder.clone());
        }
        pkg.get(path)?;
        let file = path.rsplit('/').next().unwrap_or(path);
        let ext = ext_of(file).unwrap_or_default();
        let name = if ext_of(label).is_some_and(|e| e == ext) && label.chars().count() <= 120 { label } else { file };
        let short: String = name.chars().take(MAX_NAME_CHARS).collect();
        let n = self.assets.len() + 1;
        let placeholder = format!("{PLACEHOLDER_PREFIX}{n}/{}", sanitize(&short));
        self.by_path.insert(path.to_owned(), self.assets.len());
        self.in_package.push(self.assets.len());
        self.assets.push(ImportAsset {
            mime_type: mime_for(file).to_owned(),
            source_path: path.to_owned(),
            placeholder: placeholder.clone(),
            name: name.to_owned(),
            bytes: Vec::new(),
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

    #[cfg(test)]
    pub fn into_assets(self) -> Vec<ImportAsset> {
        self.assets
    }

    /// The assets, with the bytes of the ones that came from `pkg` moved out
    /// of it (not copied), so the files are held once.
    pub fn into_assets_from(mut self, pkg: &mut Package) -> Vec<ImportAsset> {
        for i in std::mem::take(&mut self.in_package) {
            self.assets[i].bytes = pkg.take(&self.assets[i].source_path).unwrap_or_default();
        }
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
    fn a_hint_shared_by_many_files_and_items_is_matched_in_linear_time() {
        let names: Vec<String> = (0..6000).map(|i| format!("story/media/Rq.{i:06}.png")).collect();
        let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        let pkg = Package::read(&zip_of(&files)).unwrap();
        // Items of a size no file has, all naming the same hint.
        let media = (0..20_000).map(|i| item(&format!("m{i}"), "Png", 2, Some("q"))).collect();
        let started = std::time::Instant::now();
        let files = MediaFiles::build(&Story { media, ..Story::default() }, &pkg);
        assert!(started.elapsed().as_secs_f64() < 1.0, "took {:?}", started.elapsed());
        assert_eq!(files.path("m0"), None);
    }

    #[test]
    fn long_dotted_names_cost_nothing_extra() {
        let mut files: Vec<(String, Vec<u8>)> = (0..100).map(|i| (format!("story/media/Rz{}{i}.png", ".".repeat(60_000)), b"x".to_vec())).collect();
        files.push(("story/media/Rq.a.png".into(), b"x".to_vec()));
        let pkg = Package::from_files(files);
        let started = std::time::Instant::now();
        let files = MediaFiles::build(&Story { media: vec![item("m0", "Png", 1, Some("q"))], ..Story::default() }, &pkg);
        assert!(started.elapsed().as_secs_f64() < 1.0, "took {:?}", started.elapsed());
        assert_eq!(files.path("m0"), Some("story/media/Rq.a.png"), "the file named after the hint still wins");
    }

    #[test]
    fn a_hint_may_hold_dots_and_the_first_free_file_of_the_right_size_wins() {
        let pkg = Package::read(&zip_of(&[
            ("story/media/Ra.b.png", b"12"),
            ("story/media/Ra.c.png", b"123"),
            ("story/media/Ra.d.png", b"123"),
            ("story/media/Rz.png", b"123"),
        ]))
        .unwrap();
        let story = Story {
            media: vec![
                item("one", "Png", 3, Some("a")),
                item("two", "Png", 3, Some("a")),
                item("three", "Png", 3, Some("a")),
                item("dotted", "Png", 2, Some("a.b")),
            ],
            ..Story::default()
        };
        let files = MediaFiles::build(&story, &pkg);
        assert_eq!(files.path("one"), Some("story/media/Ra.c.png"));
        assert_eq!(files.path("two"), Some("story/media/Ra.d.png"));
        assert_eq!(files.path("three"), Some("story/media/Rz.png"), "falls back to any file of the size");
        assert_eq!(files.path("dotted"), Some("story/media/Ra.b.png"));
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
        let mut pkg = pkg;
        let a = sink.into_assets_from(&mut pkg);
        assert_eq!(pkg.len_of("story/media/Ra.png"), None, "the bytes moved out of the package");
        assert_eq!(a.len(), 2);
        assert_eq!((a[0].mime_type.as_str(), a[0].bytes.as_slice()), ("image/png", &b"x"[..]));
        assert_eq!(a[1].mime_type, "audio/mpeg");
    }

    #[test]
    fn picture_sizes_are_read_from_the_header() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend(2048u32.to_be_bytes());
        png.extend(1366u32.to_be_bytes());
        assert_eq!(image_size(&png), Some((2048.0, 1366.0)));
        assert_eq!(image_size(b"GIF89a\x40\x01\xf0\x00rest"), Some((320.0, 240.0)));
        // A JPEG: a 4-byte comment segment, then a baseline frame of 300 by 168.
        let jpeg = [0xff, 0xd8, 0xff, 0xfe, 0x00, 0x04, b'h', b'i', 0xff, 0xc0, 0x00, 0x11, 0x08, 0x00, 0xa8, 0x01, 0x2c, 0x03];
        assert_eq!(image_size(&jpeg), Some((300.0, 168.0)));
        assert_eq!(image_size(b"\x89PNG-pic"), None, "a header that is cut short");
        assert_eq!(image_size(b"<svg/>"), None);
        assert_eq!(image_size(&[0xff, 0xd8, 0xff]), None, "no frame to read");
    }
}
