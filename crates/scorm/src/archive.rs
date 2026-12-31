//! Safe, bounded reading of a package zip into memory.
//!
//! Every guard here exists because package bytes are untrusted: entry
//! count and expanded size are capped (and enforced on the bytes actually
//! read, not the sizes the archive claims), and any entry whose name could
//! escape the package root is refused outright rather than skipped.

use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read};

use crate::error::ImportError;

/// Most entries a package may hold.
pub const MAX_ENTRIES: usize = 10_000;
/// Longest entry name, in bytes. No real package comes near it.
pub const MAX_NAME_BYTES: usize = 1_024;
/// Most bytes all entries may expand to.
pub const MAX_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Once this much has expanded, the package must not be more than
/// `MAX_EXPANSION_RATIO` times larger than the zip itself.
pub const RATIO_CHECK_BYTES: u64 = 32 * 1024 * 1024;
/// Highest expanded-to-compressed ratio accepted past `RATIO_CHECK_BYTES`.
pub const MAX_EXPANSION_RATIO: u64 = 100;
/// Most bytes one entry may expand to.
pub const MAX_ENTRY_BYTES: u64 = 1024 * 1024 * 1024;

/// The files of a package, keyed by normalised package-relative path
/// (forward slashes, no leading `./`).
#[derive(Debug, Default)]
pub struct Package {
    files: BTreeMap<String, Vec<u8>>,
    /// Lower-cased name to stored key, built once so a case-insensitive
    /// lookup is a map hit rather than a scan of every entry.
    lower: HashMap<String, String>,
    /// Entries skipped as OS clutter (`__MACOSX/`, `.DS_Store`, ...).
    pub skipped: usize,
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
            if is_dir || path.is_empty() {
                continue;
            }
            if is_clutter(&path) {
                pkg.skipped += 1;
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
        pkg.enter_embed();
        for k in pkg.files.keys() {
            pkg.lower.entry(k.to_ascii_lowercase()).or_insert_with(|| k.clone());
        }
        Ok(pkg)
    }

    /// An export for another web app has the course's own folder under
    /// `courses/`. With one course in it, the package is that folder.
    fn enter_embed(&mut self) {
        let course = |k: &str| k.strip_prefix("courses/").and_then(|k| k.split_once('/')).filter(|(_, rest)| *rest == crate::lossless::COURSE_PATH).map(|(name, _)| format!("courses/{name}/"));
        let mut found = self.files.keys().filter_map(|k| course(k));
        let (Some(root), None) = (found.next(), found.next()) else { return };
        drop(found);
        if self.files.contains_key("imsmanifest.xml") || self.files.contains_key(crate::lossless::COURSE_PATH) {
            return;
        }
        self.files = std::mem::take(&mut self.files).into_iter().filter_map(|(k, v)| Some((k.strip_prefix(&root)?.to_owned(), v))).collect();
    }

    pub fn into_files(self) -> BTreeMap<String, Vec<u8>> {
        self.files
    }

    /// Exact lookup, falling back to a case-insensitive match (authoring
    /// tools on case-insensitive systems write hrefs with the wrong case).
    pub fn get(&self, path: &str) -> Option<&[u8]> {
        scormcraft_core::deadline::check();
        self.resolve_key(path).and_then(|k| self.files.get(k)).map(Vec::as_slice)
    }

    /// The stored key `path` refers to, if any.
    pub fn resolve_key(&self, path: &str) -> Option<&str> {
        if let Some((k, _)) = self.files.get_key_value(path) {
            return Some(k);
        }
        self.lower.get(&path.to_ascii_lowercase()).map(String::as_str)
    }

    /// Stored paths, in order.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Resolve a reference found in the file at `from` (a package path) to
    /// a package path: percent-decoded, query and fragment removed, `.` and
    /// `..` folded. `None` if it is external, absolute, or leaves the root.
    pub fn resolve_ref(from: &str, href: &str) -> Option<String> {
        let href = href.trim();
        if href.is_empty() || href.starts_with(['/', '#', '\\']) || has_scheme(href) {
            return None;
        }
        let href = href.split(['#', '?']).next().unwrap_or("");
        let decoded = percent_decode(href);
        let mut parts: Vec<&str> = from.split('/').collect();
        parts.pop();
        for seg in decoded.split('/') {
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
}

fn has_scheme(s: &str) -> bool {
    s.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
    })
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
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
    entry
        .take(budget + 1)
        .read_to_end(&mut data)
        .map_err(|e| ImportError::NotAZip(e.to_string()))?;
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
        assert_eq!(p.get("C/D.TXT"), Some(&b"yo"[..]));
        assert_eq!(p.skipped, 2);
        assert_eq!(p.len(), 2);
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
    fn resolves_references() {
        let r = Package::resolve_ref;
        assert_eq!(r("a/b/index.html", "img/x%20y.png?v=1#f").as_deref(), Some("a/b/img/x y.png"));
        assert_eq!(r("a/b/index.html", "../c.css").as_deref(), Some("a/c.css"));
        assert_eq!(r("index.html", "../c.css"), None);
        assert_eq!(r("index.html", "https://x.com/a.png"), None);
        assert_eq!(r("index.html", "data:image/png;base64,AA"), None);
        assert_eq!(r("index.html", "/abs.png"), None);
        assert_eq!(r("index.html", "#top"), None);
    }
}
