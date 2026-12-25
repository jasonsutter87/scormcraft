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
/// Longest entry name, in bytes. No real package comes near it.
pub const MAX_NAME_BYTES: usize = 1_024;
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
    #[allow(dead_code)] // the importers call `read_limited`; tests use this
    pub fn read(bytes: &[u8]) -> Result<Self, ImportError> {
        Self::read_limited(bytes, MAX_TOTAL_BYTES)
    }

    /// Like [`Package::read`], with the most bytes all entries may expand to
    /// set by the caller (a server keeps it far below the desktop's).
    pub fn read_limited(bytes: &[u8], max_total: u64) -> Result<Self, ImportError> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| ImportError::NotAZip(e.to_string()))?;
        if zip.len() > MAX_ENTRIES {
            return Err(ImportError::Limit("entry count"));
        }
        let mut pkg = Package::default();
        let mut total: u64 = 0;
        for i in 0..zip.len() {
            scormcraft_core::deadline::check();
            let entry = zip.by_index(i).map_err(|e| ImportError::NotAZip(e.to_string()))?;
            if entry.name_raw().len() > MAX_NAME_BYTES {
                return Err(ImportError::Limit("entry name length"));
            }
            let raw = String::from_utf8_lossy(entry.name_raw()).into_owned();
            let is_dir = entry.is_dir();
            let path = normalize_entry(&raw)?;
            if is_dir || path.is_empty() || is_clutter(&path) {
                continue;
            }
            if entry.size() > MAX_ENTRY_BYTES {
                return Err(ImportError::Limit("entry size"));
            }
            let data = read_bounded(
                entry,
                total,
                max_total.min(MAX_TOTAL_BYTES),
                bytes.len() as u64,
            )?;
            total += data.len() as u64;
            pkg.files.insert(path, data);
        }
        Ok(pkg)
    }

    /// A package made from files already in memory, names unchecked.
    #[cfg(test)]
    pub(crate) fn from_files(files: Vec<(String, Vec<u8>)>) -> Self {
        Package { files: files.into_iter().collect() }
    }

    pub fn get(&self, path: &str) -> Option<&[u8]> {
        scormcraft_core::deadline::check();
        self.files.get(path).map(Vec::as_slice)
    }

    /// Every path that starts with `prefix`, in order.
    pub fn paths_under<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = &'a str> {
        self.files.keys().map(String::as_str).filter(move |p| p.starts_with(prefix))
    }

    /// Move a file out of the package.
    pub fn take(&mut self, path: &str) -> Option<Vec<u8>> {
        self.files.remove(path)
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

/// Read an entry, refusing to exceed the per-entry, remaining total or
/// expansion-ratio budget no matter what size the archive declared. The
/// ratio is enforced while reading, so a zip bomb is stopped after about
/// `zip_len * MAX_EXPANSION_RATIO` bytes (at least `RATIO_CHECK_BYTES`), not
/// after the whole entry is in memory.
fn read_bounded(
    entry: impl Read,
    total: u64,
    max_total: u64,
    zip_len: u64,
) -> Result<Vec<u8>, ImportError> {
    let ratio_cap = RATIO_CHECK_BYTES.max(zip_len.saturating_mul(MAX_EXPANSION_RATIO));
    let entry_cap = MAX_ENTRY_BYTES.min(max_total);
    let total_left = max_total.saturating_sub(total);
    let ratio_left = ratio_cap.saturating_sub(total);
    let budget = entry_cap.min(total_left).min(ratio_left);
    let mut data = Vec::new();
    entry.take(budget + 1).read_to_end(&mut data).map_err(|e| ImportError::NotAZip(e.to_string()))?;
    // Reading grows the buffer in steps; give back what it did not fill.
    data.shrink_to_fit();
    if data.len() as u64 > budget {
        return Err(ImportError::Limit(
            if budget == ratio_left && ratio_left < entry_cap.min(total_left) {
                "expansion ratio"
            } else if budget == entry_cap {
                "entry size"
            } else {
                "total expanded size"
            },
        ));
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
    fn rejects_very_long_entry_names() {
        let ok = format!("{}.txt", "a".repeat(MAX_NAME_BYTES - 4));
        assert!(Package::read(&zip_of(&[(ok.as_str(), b"x")])).is_ok());
        let long = format!("{}.txt", "a".repeat(MAX_NAME_BYTES));
        assert!(matches!(Package::read(&zip_of(&[(long.as_str(), b"x")])), Err(ImportError::Limit("entry name length"))));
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

    /// A reader of endless zeros that counts what was taken from it.
    struct Zeros(std::rc::Rc<std::cell::Cell<u64>>);
    impl Read for Zeros {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            buf.fill(0);
            self.0.set(self.0.get() + buf.len() as u64);
            Ok(buf.len())
        }
    }

    #[test]
    fn the_ratio_is_enforced_while_reading_not_after_the_entry_is_in_memory() {
        let taken = std::rc::Rc::new(std::cell::Cell::new(0));
        // A 1 KB zip claiming an endless entry: stopped near the 32 MB floor, not at the 1 GB entry cap.
        let r = read_bounded(Zeros(taken.clone()), 0, MAX_TOTAL_BYTES, 1024);
        assert!(
            matches!(r, Err(ImportError::Limit("expansion ratio"))),
            "{r:?}"
        );
        assert!(
            taken.get() <= RATIO_CHECK_BYTES + 1,
            "read {} bytes",
            taken.get()
        );
    }

    #[test]
    fn a_caller_can_set_a_smaller_expanded_size() {
        let big = vec![0u8; 3 * 1024 * 1024];
        let z = zip_of(&[("zeros.bin", &big)]);
        assert!(Package::read(&z).is_ok());
        assert!(matches!(
            Package::read_limited(&z, 1024 * 1024),
            Err(ImportError::Limit(_))
        ));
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
