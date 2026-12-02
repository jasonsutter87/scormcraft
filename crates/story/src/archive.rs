//! Safe, bounded reading of the `.story` zip into memory.
//!
//! The same guards as the SCORM importer's: entry count and expanded size
//! are capped (and enforced on the bytes actually read, not the sizes the
//! archive claims), and an entry whose name could escape the package root
//! is refused outright.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use crate::error::ImportError;

/// Most entries a file may hold.
pub const MAX_ENTRIES: usize = 10_000;
/// Most bytes all entries may expand to.
pub const MAX_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Once this much has expanded, the file must not be more than
/// `MAX_EXPANSION_RATIO` times larger than the zip itself.
pub const RATIO_CHECK_BYTES: u64 = 32 * 1024 * 1024;
/// Highest expanded-to-compressed ratio accepted past `RATIO_CHECK_BYTES`.
pub const MAX_EXPANSION_RATIO: u64 = 100;
/// Most bytes one entry may expand to.
pub const MAX_ENTRY_BYTES: u64 = 1024 * 1024 * 1024;

/// Where the story itself lives; every `.story` file has it.
pub const STORY_PATH: &str = "story/story.xml";

/// The files of a package, keyed by normalised path (forward slashes, no
/// leading `./`).
#[derive(Debug, Default)]
pub struct Package {
    files: BTreeMap<String, Vec<u8>>,
}

impl Package {
    pub fn read(bytes: &[u8]) -> Result<Self, ImportError> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| ImportError::NotAZip(e.to_string()))?;
        if zip.len() > MAX_ENTRIES {
            return Err(ImportError::Limit("entry count"));
        }
        let mut pkg = Package::default();
        let mut total: u64 = 0;
        for i in 0..zip.len() {
            let entry = zip.by_index(i).map_err(|e| ImportError::NotAZip(e.to_string()))?;
            let raw = String::from_utf8_lossy(entry.name_raw()).into_owned();
            let is_dir = entry.is_dir();
            let path = normalize_entry(&raw)?;
            if is_dir || path.is_empty() || is_clutter(&path) {
                continue;
            }
            if entry.size() > MAX_ENTRY_BYTES {
                return Err(ImportError::Limit("entry size"));
            }
            let data = read_bounded(entry, total)?;
            total += data.len() as u64;
            if total > RATIO_CHECK_BYTES && total / (bytes.len() as u64).max(1) > MAX_EXPANSION_RATIO {
                return Err(ImportError::Limit("expansion ratio"));
            }
            pkg.files.insert(path, data);
        }
        Ok(pkg)
    }

    pub fn get(&self, path: &str) -> Option<&[u8]> {
        self.files.get(path).map(Vec::as_slice)
    }

    /// Every path that starts with `prefix`, in order.
    pub fn paths_under<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = &'a str> {
        self.files.keys().map(String::as_str).filter(move |p| p.starts_with(prefix))
    }

    pub fn len_of(&self, path: &str) -> Option<usize> {
        self.files.get(path).map(Vec::len)
    }
}

/// True when `bytes` is a zip with a `story/story.xml`, the mark of a
/// Storyline file. Reads only the zip's directory.
pub fn looks_like_story(bytes: &[u8]) -> bool {
    zip::ZipArchive::new(Cursor::new(bytes)).is_ok_and(|mut z| z.by_name(STORY_PATH).is_ok())
}

/// Resolve a relationship target found in the file at `from`. A leading `/`
/// means the package root. `None` if it is external or leaves the package.
pub fn resolve_target(from: &str, target: &str) -> Option<String> {
    let target = target.trim().replace('\\', "/");
    if target.is_empty() || target.starts_with('#') || has_scheme(&target) {
        return None;
    }
    let mut parts: Vec<&str> = if target.starts_with('/') {
        Vec::new()
    } else {
        let mut p: Vec<&str> = from.split('/').collect();
        p.pop();
        p
    };
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    let joined = parts.join("/");
    (!joined.is_empty()).then_some(joined)
}

fn has_scheme(s: &str) -> bool {
    s.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
    })
}

/// Read an entry, refusing to exceed the per-entry or remaining total
/// budget no matter what size the archive declared.
fn read_bounded(entry: impl Read, total: u64) -> Result<Vec<u8>, ImportError> {
    let budget = MAX_ENTRY_BYTES.min(MAX_TOTAL_BYTES.saturating_sub(total));
    let mut data = Vec::new();
    entry.take(budget + 1).read_to_end(&mut data).map_err(|e| ImportError::NotAZip(e.to_string()))?;
    if data.len() as u64 > budget {
        return Err(ImportError::Limit(if budget == MAX_ENTRY_BYTES { "entry size" } else { "total expanded size" }));
    }
    Ok(data)
}

/// Validate an entry name and fold it to the canonical key form.
fn normalize_entry(raw: &str) -> Result<String, ImportError> {
    let unsafe_path = || ImportError::UnsafePath(raw.chars().take(200).collect());
    let name = raw.replace('\\', "/");
    let b = name.as_bytes();
    let drive = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    if name.starts_with('/') || drive || name.contains('\0') {
        return Err(unsafe_path());
    }
    let mut parts = Vec::new();
    for seg in name.split('/') {
        match seg {
            "" | "." => {}
            ".." => return Err(unsafe_path()),
            s => parts.push(s),
        }
    }
    Ok(parts.join("/"))
}

fn is_clutter(path: &str) -> bool {
    path.starts_with("__MACOSX/") || path.rsplit('/').next().is_some_and(|f| f == ".DS_Store" || f == "Thumbs.db")
}

#[cfg(test)]
pub(crate) mod testing {
    use std::io::{Cursor, Write};

    /// Build a zip in memory from `(path, bytes)` pairs.
    pub fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in files {
            w.start_file(*name, opts).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap().into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::zip_of;
    use super::*;

    #[test]
    fn reads_and_normalises() {
        let z = zip_of(&[("./a/b.txt", b"hi"), ("c\\d.txt", b"yo"), ("__MACOSX/x", b"j"), ("a/.DS_Store", b"j")]);
        let p = Package::read(&z).unwrap();
        assert_eq!(p.get("a/b.txt"), Some(&b"hi"[..]));
        assert_eq!(p.get("c/d.txt"), Some(&b"yo"[..]));
        assert_eq!(p.paths_under("").count(), 2);
    }

    #[test]
    fn rejects_zip_slip() {
        for bad in ["../evil.txt", "a/../../evil.txt", "/etc/passwd", "C:/x.txt", "a/..\\..\\x"] {
            let z = zip_of(&[(bad, b"x")]);
            assert!(matches!(Package::read(&z), Err(ImportError::UnsafePath(_))), "{bad}");
        }
    }

    #[test]
    fn rejects_expansion_bombs() {
        // Far smaller than MAX_ENTRY_BYTES: the ratio guard stops it first.
        let big = vec![0u8; 100 * 1024 * 1024];
        let z = zip_of(&[("zeros.bin", &big)]);
        assert!(z.len() < 1_000_000, "zeros compress well");
        assert!(matches!(Package::read(&z), Err(ImportError::Limit(_))));
    }

    #[test]
    fn rejects_too_many_entries() {
        let names: Vec<String> = (0..=MAX_ENTRIES).map(|i| format!("f{i}")).collect();
        let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b""[..])).collect();
        assert!(matches!(Package::read(&zip_of(&files)), Err(ImportError::Limit("entry count"))));
    }

    #[test]
    fn rejects_garbage() {
        assert!(matches!(Package::read(b"not a zip"), Err(ImportError::NotAZip(_))));
    }

    #[test]
    fn spots_a_story_file_by_its_directory() {
        assert!(looks_like_story(&zip_of(&[(STORY_PATH, b"<story/>")])));
        assert!(!looks_like_story(&zip_of(&[("imsmanifest.xml", b"<manifest/>")])));
        assert!(!looks_like_story(b"PK\x03\x04 broken"));
    }

    #[test]
    fn relationship_targets_stay_inside_the_package() {
        let r = resolve_target;
        assert_eq!(r("story/story.xml", "/story/slides/slide2.xml").as_deref(), Some("story/slides/slide2.xml"));
        assert_eq!(r("story/slides/slide.xml", "../media/a.png").as_deref(), Some("story/media/a.png"));
        assert_eq!(r("story/story.xml", "media/a.png").as_deref(), Some("story/media/a.png"));
        assert_eq!(r("story.xml", "../../etc/passwd"), None);
        assert_eq!(r("story.xml", "/../x"), None);
        assert_eq!(r("story.xml", "https://x.com/a"), None);
    }
}
