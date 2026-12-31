//! Reading a `.scormcrafttheme` zip: bounded, with every path checked, and the
//! files it refers to present and plausible.
//!
//! The zip holds `theme.json`, `fonts/*` and `media/*`. Directory entries,
//! macOS clutter and any other files are ignored.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use scormcraft_core::{is_safe_asset_path, Issue, Validate};

use crate::pack::{PackFormatError, ThemePack};

/// Most entries a pack file may hold.
pub const MAX_ENTRIES: usize = 600;
/// Once this much has expanded, the pack must not be more than
/// `MAX_EXPANSION_RATIO` times larger than the zip itself.
pub const RATIO_CHECK_BYTES: u64 = 16 * 1024 * 1024;
/// Highest expanded-to-compressed ratio accepted past `RATIO_CHECK_BYTES`.
pub const MAX_EXPANSION_RATIO: u64 = 100;
/// Most bytes all entries may expand to.
pub const MAX_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
/// Most bytes one entry may expand to.
pub const MAX_ENTRY_BYTES: u64 = 20 * 1024 * 1024;

/// Most bytes of `theme.json`. The shipped packs' are under 400 KB.
pub const MAX_MANIFEST_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum PackError {
    #[error("not a zip file: {0}")]
    NotAZip(String),
    #[error("the file is too large to read ({0})")]
    Limit(&'static str),
    #[error("unsafe path in the zip: {0}")]
    UnsafePath(String),
    #[error("the zip has no {0} at its top level")]
    NoManifest(&'static str),
    #[error("{0}: {1}")]
    BadManifest(&'static str, PackFormatError),
    #[error("the pack has {} problem(s); first: {}", .0.len(), .0.first().map(ToString::to_string).unwrap_or_default())]
    Invalid(Vec<Issue>),
}

impl PackError {
    /// The issues behind the error, as an API reports them.
    pub fn issues(&self) -> Vec<Issue> {
        match self {
            PackError::Invalid(issues) => issues.clone(),
            PackError::BadManifest(_, e) => vec![Issue { path: pointer(&e.path), message: e.message.clone() }],
            other => vec![Issue { path: String::new(), message: other.to_string() }],
        }
    }
}

/// `templates[0].category` as the JSON pointer `/templates/0/category`.
fn pointer(path: &str) -> String {
    let mut out = String::new();
    for c in path.chars() {
        match c {
            '.' | '[' => out.push('/'),
            ']' => {}
            c => out.push(c),
        }
    }
    if out.is_empty() || out == "/" { String::new() } else if out.starts_with('/') { out } else { format!("/{out}") }
}

const THEME: &str = "theme.json";

/// The text of the manifest called `name`, taken out of `files`.
pub(crate) fn manifest(files: &mut BTreeMap<String, Vec<u8>>, name: &'static str) -> Result<String, PackError> {
    let bytes = files.remove(name).ok_or(PackError::NoManifest(name))?;
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(PackError::Limit("the size of its description"));
    }
    let text = String::from_utf8(bytes).map_err(|_| PackError::BadManifest(name, PackFormatError { path: String::new(), message: "not UTF-8 text".into() }))?;
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

/// The files of a zip, within the limits above: the one called `manifest`,
/// and what is in `fonts/` and `media/`.
pub(crate) fn read_zip(bytes: &[u8], manifest: &str) -> Result<BTreeMap<String, Vec<u8>>, PackError> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| PackError::NotAZip(e.to_string()))?;
    if zip.len() > MAX_ENTRIES {
        return Err(PackError::Limit("entry count"));
    }
    let mut files = BTreeMap::new();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| PackError::NotAZip(e.to_string()))?;
        let raw = String::from_utf8_lossy(entry.name_raw()).into_owned();
        let is_dir = entry.is_dir();
        let path = normalize(&raw)?;
        if is_dir || path.is_empty() || !is_wanted(&path, manifest) {
            continue;
        }
        if entry.size() > MAX_ENTRY_BYTES {
            return Err(PackError::Limit("entry size"));
        }
        let budget = MAX_ENTRY_BYTES.min(MAX_TOTAL_BYTES.saturating_sub(total));
        let mut data = Vec::new();
        entry.take(budget + 1).read_to_end(&mut data).map_err(|e| PackError::NotAZip(e.to_string()))?;
        if data.len() as u64 > budget {
            return Err(PackError::Limit(if budget == MAX_ENTRY_BYTES { "entry size" } else { "total expanded size" }));
        }
        total += data.len() as u64;
        if total > RATIO_CHECK_BYTES && total / (bytes.len() as u64).max(1) > MAX_EXPANSION_RATIO {
            return Err(PackError::Limit("expansion ratio"));
        }
        files.insert(path, data);
    }
    Ok(files)
}

/// A pack and the files it ships with, keyed by their path in the zip.
#[derive(Debug, Clone)]
pub struct Package {
    pub pack: ThemePack,
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Package {
    /// Read and check a zip.
    pub fn from_zip(bytes: &[u8]) -> Result<Self, PackError> {
        Self::from_files(read_zip(bytes, THEME)?)
    }

    /// Check a pack read from `files` (`theme.json` plus its fonts and media).
    pub fn from_files(mut files: BTreeMap<String, Vec<u8>>) -> Result<Self, PackError> {
        let pack = ThemePack::from_json(&manifest(&mut files, THEME)?).map_err(|e| PackError::BadManifest(THEME, e))?;
        let package = Package { pack, files };
        package.check().map_err(PackError::Invalid)?;
        Ok(package)
    }

    /// Everything a pack must satisfy: its own rules, and that the files it
    /// refers to are in the package and are what their names say.
    pub fn check(&self) -> Result<(), Vec<Issue>> {
        let mut issues = match self.pack.check() {
            Ok(()) => Vec::new(),
            Err(e) => e.0,
        };
        let mut problem = |message: String| issues.push(Issue { path: String::new(), message });
        for path in self.pack.referenced_files() {
            match self.files.get(&path) {
                None => problem(format!("{path} is used but isn't in the zip")),
                Some(bytes) => {
                    if let Some(why) = file_problem(&path, bytes) {
                        problem(format!("{path}: {why}"));
                    }
                }
            }
        }
        if issues.is_empty() { Ok(()) } else { Err(issues) }
    }

    /// The media type to store `path` under, if it is one the pack may carry.
    pub fn mime_of(path: &str) -> Option<&'static str> {
        mime_of(path)
    }
}

/// The media type for a pack file by its extension.
pub fn mime_of(path: &str) -> Option<&'static str> {
    Some(match path.rsplit('.').next()?.to_ascii_lowercase().as_str() {
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

/// Why a file isn't what its name says, if so.
pub(crate) fn file_problem(path: &str, bytes: &[u8]) -> Option<&'static str> {
    if bytes.is_empty() {
        return Some("is empty");
    }
    let Some(mime) = mime_of(path) else {
        return Some("is not a font or image type SCORMCraft keeps (woff2, woff, ttf, otf, png, jpg, gif, webp, avif, svg)");
    };
    if path.starts_with("fonts/") && !mime.starts_with("font/") {
        return Some("is in fonts/ but is not a font");
    }
    if path.starts_with("media/") && !mime.starts_with("image/") {
        return Some("is in media/ but is not an image");
    }
    if scormcraft_core::media::too_heavy(mime, bytes) {
        return Some("is too much to draw: it repeats its parts too many times, or can't be read");
    }
    let magic: &[&[u8]] = match mime {
        "font/woff2" => &[b"wOF2"],
        "font/woff" => &[b"wOFF"],
        "font/ttf" => &[&[0, 1, 0, 0], b"true"],
        "font/otf" => &[b"OTTO"],
        "image/png" => &[b"\x89PNG"],
        "image/jpeg" => &[&[0xff, 0xd8, 0xff]],
        "image/gif" => &[b"GIF8"],
        "image/webp" => &[b"RIFF"],
        _ => &[],
    };
    if !magic.is_empty() && !magic.iter().any(|m| bytes.starts_with(m)) {
        return Some("doesn't look like its file type");
    }
    None
}

/// Only these are kept; the rest of a zip is ignored.
fn is_wanted(path: &str, manifest: &str) -> bool {
    path == manifest || path.starts_with("fonts/") || path.starts_with("media/")
}

fn normalize(raw: &str) -> Result<String, PackError> {
    let unsafe_path = || PackError::UnsafePath(raw.chars().take(200).collect());
    let name = raw.replace('\\', "/");
    if name.starts_with('/') || name.contains('\0') {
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
    let joined = parts.join("/");
    // Clutter a Finder or Explorer zip adds; never part of a pack.
    if joined.starts_with("__MACOSX/") || parts.last().is_some_and(|f| matches!(*f, ".DS_Store" | "Thumbs.db")) {
        return Ok(String::new());
    }
    if !joined.is_empty() && !is_safe_asset_path(&joined) {
        return Err(unsafe_path());
    }
    Ok(joined)
}

/// Build a zip from a package, with `theme.json` first. For tests, and for
/// tools that write packs.
pub fn to_zip(package: &Package) -> Vec<u8> {
    write_zip(THEME, &package.pack.to_json(), &package.files)
}

pub(crate) fn write_zip(manifest: &str, json: &str, files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    use std::io::Write;
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    w.start_file(manifest, opts).expect("zip entry");
    w.write_all(json.as_bytes()).expect("zip write");
    for (path, bytes) in files {
        w.start_file(path.as_str(), opts).expect("zip entry");
        w.write_all(bytes).expect("zip write");
    }
    w.finish().expect("zip finish").into_inner()
}
