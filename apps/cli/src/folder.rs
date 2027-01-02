//! Courses kept as folders on disk, for `scormcraft mcp`: a `course.json`
//! with its files beside it in `media/`. The course refers to each file by
//! that relative path (`media/photo.png`), as the studio's own exports do.
//!
//! Everything here reads and writes files only; nothing runs the app or
//! touches its data.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use scormcraft_core::schema::{Course, CourseError};
use scormcraft_core::{Id, MediaSrc, Validate};
use scormcraft_export::{export_scorm, media_refs, Version};
use scormcraft_handoff::Tool;
use zip::write::SimpleFileOptions;

/// The course file inside a course folder.
pub const COURSE_FILE: &str = "course.json";
/// The folder a course's files live in, and the prefix its references use.
pub const MEDIA_DIR: &str = "media/";

/// Largest course file read.
pub(crate) const MAX_COURSE_BYTES: u64 = 16 * 1024 * 1024;
/// Largest file imported (a `.story`, `.pptx` or SCORM zip).
const MAX_IMPORT_BYTES: u64 = 200 * 1024 * 1024;
/// Most bytes of media read into one export or package.
const MAX_MEDIA_BYTES: u64 = 1024 * 1024 * 1024;
/// Limits on reading a built player.
const MAX_PLAYER_DEPTH: usize = 8;
const MAX_PLAYER_BYTES: u64 = 256 * 1024 * 1024;
/// Where the studio's own course packages keep the course and its files.
const PACKAGE_COURSE: &str = "scormcraft/course.json";
const PACKAGE_MEDIA: &str = "scormcraft/media/";
/// The same, in packages made when the app was called Podium.
const LEGACY_PACKAGE_MEDIA: &str = "podium/media/";

/// A course folder, or a course file given directly (its folder is then the
/// file's own).
#[derive(Debug, Clone)]
pub struct Folder {
    pub dir: PathBuf,
    pub file: PathBuf,
}

impl Folder {
    /// `path` names a course folder or a `.json` course file.
    pub fn at(path: &str) -> Folder {
        let p = PathBuf::from(path);
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
            let dir = p.parent().map(Path::to_path_buf).filter(|d| !d.as_os_str().is_empty()).unwrap_or_else(|| PathBuf::from("."));
            Folder { dir, file: p }
        } else {
            Folder { file: p.join(COURSE_FILE), dir: p }
        }
    }

    pub fn load(&self) -> Result<Course, String> {
        // Not a link to some file elsewhere: what is wrong in it is quoted.
        if let (Ok(file), Ok(root)) = (self.file.canonicalize(), self.dir.canonicalize()) {
            if !file.starts_with(&root) {
                return Err(format!("{} is a link to a file outside its folder", self.file.display()));
            }
        }
        let json = read_capped(&self.file, MAX_COURSE_BYTES)?;
        let json = String::from_utf8(json).map_err(|_| format!("{}: not UTF-8 text", self.file.display()))?;
        let course = Course::from_json(&json).map_err(|e| format!("{} is not a valid course:\n{}", self.file.display(), describe(&e)))?;
        // In a package that was unzipped, the files are beside the course all
        // the same, but it refers to them from the top of the package.
        let mut value = serde_json::to_value(&course).map_err(|e| e.to_string())?;
        if !unpackage(&mut value, &self.dir) {
            return Ok(course);
        }
        Course::from_value(value).map_err(|e| format!("{} is not a valid course:\n{}", self.file.display(), describe(&e)))
    }

    /// Check `course` and write it, replacing the file in one step.
    pub fn save(&self, course: &Course) -> Result<(), String> {
        course.check().map_err(|e| format!("not saved, the course doesn't validate:\n{}", issues(&e.0)))?;
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let json = serde_json::to_vec_pretty(course).map_err(|e| e.to_string())?;
        write_new(&self.file, &json)
    }

    /// The bytes of each file `course` refers to that this folder holds.
    /// References that aren't plain `media/…` paths, or whose file is
    /// missing or outside the folder, are left out.
    pub fn media(&self, course: &Course) -> Result<HashMap<MediaSrc, Vec<u8>>, String> {
        self.media_where(course, |_| true)
    }

    /// Like [`media`](Self::media), only the files `want` picks.
    pub fn media_where(&self, course: &Course, want: impl Fn(&MediaSrc) -> bool) -> Result<HashMap<MediaSrc, Vec<u8>>, String> {
        let root = self.dir.canonicalize().map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let mut out = HashMap::new();
        let mut total = 0u64;
        for src in media_refs(course).into_iter().filter(|s| want(s)) {
            let Some(rel) = safe_media_path(src.as_ref()) else { continue };
            let Ok(path) = root.join(&rel).canonicalize() else { continue };
            if !path.starts_with(&root) || !path.is_file() {
                continue;
            }
            let bytes = read_capped(&path, MAX_MEDIA_BYTES - total)?;
            total += bytes.len() as u64;
            out.insert(src, bytes);
        }
        Ok(out)
    }
}

/// `src` as a path inside a course folder: `media/…`, relative, with no `..`.
fn safe_media_path(src: &str) -> Option<PathBuf> {
    if !src.starts_with(MEDIA_DIR) || src.contains('\\') {
        return None;
    }
    let p = PathBuf::from(src);
    p.components().all(|c| matches!(c, Component::Normal(_))).then_some(p)
}

/// Read a regular file of at most `max` bytes. Devices, pipes and folders are
/// refused, and the read stops at the cap whatever the file claims to be.
pub fn read_capped(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} isn't a regular file", path.display()));
    }
    if meta.len() > max {
        return Err(format!("{}: too large ({:.1} MB; the limit is {:.0} MB)", path.display(), meta.len() as f64 / 1e6, max as f64 / 1e6));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).and_then(|f| f.take(max + 1).read_to_end(&mut bytes)).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() as u64 > max {
        return Err(format!("{}: too large (the limit is {:.0} MB)", path.display(), max as f64 / 1e6));
    }
    Ok(bytes)
}

/// The first `n` bytes of a file, or all of a shorter one.
fn first_bytes(path: &Path, n: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path).and_then(|f| f.take(n).read_to_end(&mut bytes)).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(bytes)
}

/// What a tool writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    /// An export, package or review copy.
    Zip,
    /// A project for another tool (`story` or `pptx`).
    Project(Tool),
    /// A course file.
    Course,
    /// A player skin.
    Skin,
}

/// May a tool write `path`? Only a `.zip` or a course `.json`, never inside
/// a hidden folder (`~/.ssh`, `~/.config`, …) or through a link, and only over
/// a file of the same kind when `overwrite` is set: an assistant told to by
/// something it read can't replace other files.
pub fn check_output(path: &Path, kind: Output, overwrite: bool) -> Result<(), String> {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    match (kind, ext.as_deref()) {
        (Output::Zip, Some("zip" | "imscc")) | (Output::Course, Some("json")) | (Output::Skin, Some("scormcraftplayerskin")) => {}
        (Output::Project(t), Some(e)) if e == t.name() => {}
        (Output::Project(t), _) => return Err(format!("{} must be a .{} file", path.display(), t.name())),
        (Output::Zip, _) => return Err(format!("{} must be a .zip file", path.display())),
        (Output::Skin, _) => return Err(format!("{} must be a .scormcraftplayerskin file", path.display())),
        (Output::Course, _) => return Err(format!("{} must be a course folder or a .json file", path.display())),
    }
    for c in path.components() {
        match c {
            Component::ParentDir => return Err(format!("{}: give the full path, without ..", path.display())),
            Component::Normal(n) if n.to_string_lossy().starts_with('.') => {
                return Err(format!("{}: SCORMCraft doesn't write into hidden files or folders", path.display()))
            }
            _ => {}
        }
    }
    // The folder it would land in, as it really is: a link can't hide a hidden folder.
    let mut existing = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    while !existing.exists() {
        match existing.parent() {
            Some(p) if !p.as_os_str().is_empty() => existing = p,
            _ => break,
        }
    }
    if let Ok(real) = existing.canonicalize() {
        if real.components().any(|c| matches!(c, Component::Normal(n) if n.to_string_lossy().starts_with('.'))) {
            return Err(format!("{}: SCORMCraft doesn't write into hidden files or folders", path.display()));
        }
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else { return Ok(()) };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("{} is in the way and isn't a file SCORMCraft wrote", path.display()));
    }
    if !overwrite {
        return Err(format!("{} already exists; pass overwrite: true to replace it", path.display()));
    }
    let same_kind = match kind {
        // By how it starts: a course with video or narration makes a zip of any size.
        Output::Zip => {
            let head = first_bytes(path, 4)?;
            head == b"PK\x03\x04" || head == b"PK\x05\x06"
        }
        // Work someone did in the other tool is never written over.
        Output::Project(t) => std::fs::File::open(path).is_ok_and(|f| scormcraft_handoff::is_untouched(f, t)),
        Output::Skin => read_capped(path, crate::authoring::MAX_PACK_FILE).is_ok_and(|b| scormcraft_theme_packs::skin::SkinPackage::from_zip(&b).is_ok()),
        Output::Course => read_capped(path, MAX_COURSE_BYTES)
            .is_ok_and(|b| serde_json::from_slice::<serde_json::Value>(&b).is_ok_and(|v| v.get("scenes").is_some() && v.get("metadata").is_some())),
    };
    if !same_kind {
        return Err(format!("{} isn't a {} SCORMCraft made, so it won't be replaced", path.display(), match kind { Output::Zip => "zip", Output::Project(t) => t.name(), Output::Course => "course", Output::Skin => "skin" }));
    }
    Ok(())
}

pub fn describe(e: &CourseError) -> String {
    match e {
        CourseError::Invalid(errs) => issues(&errs.0),
        other => format!("  {other}"),
    }
}

fn issues(list: &[impl std::fmt::Display]) -> String {
    const SHOWN: usize = 40;
    let mut out: Vec<String> = list.iter().take(SHOWN).map(|i| format!("  {i}")).collect();
    if list.len() > SHOWN {
        out.push(format!("  …and {} more", list.len() - SHOWN));
    }
    out.join("\n")
}

/// A new course with one scene and one empty slide (as the studio's New course).
pub fn blank(title: &str, locale: &str) -> Result<Course, String> {
    let value = serde_json::json!({
        "id": Id::new().to_string(),
        "metadata": { "title": { (locale): title }, "language": locale, "supportedLocales": [locale] },
        "scenes": [{
            "id": Id::new().to_string(),
            "name": "Scene 1",
            "slides": [{ "id": Id::new().to_string(), "name": "Slide 1", "type": "content" }]
        }]
    });
    Course::from_value(value).map_err(|e| describe(&e))
}

pub fn create(folder: &Folder, title: &str, locale: &str, overwrite: bool) -> Result<Course, String> {
    check_output(&folder.file, Output::Course, overwrite)?;
    let course = blank(title, locale)?;
    folder.save(&course)?;
    Ok(course)
}

/// What an import made.
pub struct Imported {
    pub course: Course,
    pub format: &'static str,
    pub notes: Vec<String>,
    pub files: usize,
}

/// Convert a SCORMCraft `.json`, PowerPoint, Storyline or SCORM file into a
/// course folder, its files in `media/`.
pub fn import(source: &str, folder: &Folder, overwrite: bool) -> Result<Imported, String> {
    check_output(&folder.file, Output::Course, overwrite)?;
    let bytes = read_capped(Path::new(source), MAX_IMPORT_BYTES)?;
    let (mut course, mut notes, assets, format) = convert(&bytes, source)?;

    let media_dir = folder.dir.join(MEDIA_DIR);
    if !assets.is_empty() {
        std::fs::create_dir_all(&media_dir).map_err(|e| format!("{}: {e}", media_dir.display()))?;
    }
    let mut map = BTreeMap::new();
    let mut used = HashSet::new();
    for (n, a) in assets.iter().enumerate() {
        let name = unique_name(&a.name, n, &mut used);
        let path = media_dir.join(&name);
        if let Err(e) = std::fs::write(&path, &a.bytes) {
            notes.push(format!("Couldn't write {} ({e}); the course still refers to it", a.source_path));
            continue;
        }
        map.insert(a.placeholder.clone(), format!("{MEDIA_DIR}{name}"));
    }
    scormcraft_scorm::resolve(&mut course, &map, &BTreeMap::new()).map_err(|e| format!("the imported course doesn't validate:\n{}", describe(&e)))?;
    course.id = Id::new();
    folder.save(&course)?;
    Ok(Imported { course, format, notes, files: map.len() })
}

/// A converted file: the course, notes, its files and the format.
pub type Converted = (Course, Vec<String>, Vec<scormcraft_scorm::ImportAsset>, &'static str);

/// A file to import, converted: the course, notes, its files and the format.
/// Refused if the course would have a learner's browser fetch web
/// addresses by itself (see `target::web_addresses`): an assistant could
/// otherwise write a course that carries data out, and import it.
pub fn convert(bytes: &[u8], source: &str) -> Result<Converted, String> {
    let converted = if !bytes.starts_with(b"PK\x03\x04") {
        let text = std::str::from_utf8(bytes).map_err(|_| format!("{source}: neither a zip nor UTF-8 JSON"))?;
        match serde_json::from_str::<serde_json::Value>(text).ok().filter(scormcraft_templates::cards::is_lesson) {
            Some(lesson) => (scormcraft_templates::cards::course(lesson).map_err(|e| format!("{source}: {e}"))?, vec![], vec![], "cards"),
            None => (Course::from_json(text).map_err(|e| format!("{source} is not a valid course:\n{}", describe(&e)))?, vec![], vec![], "scormcraft"),
        }
    } else if scormcraft_pptx::is_pptx(bytes) {
        let i = scormcraft_pptx::import(bytes).map_err(|e| format!("{source}: {e}"))?;
        (i.course, i.notes, i.assets, "pptx")
    } else if scormcraft_story::looks_like_story(bytes) {
        let i = scormcraft_story::import(bytes).map_err(|e| format!("{source}: {e}"))?;
        (i.course, i.notes, i.assets, "storyline")
    } else {
        let i = scormcraft_scorm::import(bytes).map_err(|e| format!("{source}: {e}"))?;
        (i.course, i.notes, i.assets, "scorm")
    };
    crate::target::guard(&converted.0, None).map_err(|e| format!("{source} can't be imported by an assistant: {e} Check it and import it yourself in SCORMCraft (File > Import course)."))?;
    Ok(converted)
}

/// A safe, unique file name for an imported file: letters, digits, `-`,
/// `_` and one `.` before the extension.
pub fn unique_name(name: &str, n: usize, used: &mut HashSet<String>) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let (stem, ext) = match base.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !e.is_empty() && e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric()) => (s, Some(e.to_ascii_lowercase())),
        _ => (base, None),
    };
    let mut clean: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).take(60).collect();
    clean = clean.trim_matches('-').to_owned();
    if clean.is_empty() {
        clean = format!("file-{}", n + 1);
    }
    let mut candidate = match &ext {
        Some(e) => format!("{clean}.{e}"),
        None => clean.clone(),
    };
    let mut k = 2;
    while !used.insert(candidate.clone()) {
        candidate = match &ext {
            Some(e) => format!("{clean}-{k}.{e}"),
            None => format!("{clean}-{k}"),
        };
        k += 1;
    }
    candidate
}

/// Where the built course player is: `SCORMCRAFT_PLAYER_DIR`, next to this
/// program (an installed app's resources), or the Mac app.
pub fn player_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("SCORMCRAFT_PLAYER_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    let mut candidates = Vec::new();
    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        candidates.push(exe_dir.join("player"));
        candidates.push(exe_dir.join("../Resources/player"));
        candidates.push(exe_dir.join("../lib/scormcraft/player"));
    }
    candidates.push(PathBuf::from("/Applications/SCORMCraft.app/Contents/Resources/player"));
    candidates.into_iter().find(|d| d.join("index.html").is_file())
}

/// The built player's files as (path from `dir`, bytes). Hidden files and
/// symbolic links are left out.
pub fn read_player(dir: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    fn walk(dir: &Path, prefix: &str, depth: usize, total: &mut u64, out: &mut Vec<(String, Vec<u8>)>) -> std::io::Result<()> {
        if depth > MAX_PLAYER_DEPTH {
            return Err(std::io::Error::other("the player build nests too deeply"));
        }
        let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<Result<_, _>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = entry.file_type()?;
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            let path = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            if kind.is_dir() {
                walk(&entry.path(), &path, depth + 1, total, out)?;
            } else {
                *total += entry.metadata()?.len();
                if *total > MAX_PLAYER_BYTES {
                    return Err(std::io::Error::other("the player build is too large"));
                }
                out.push((path, std::fs::read(entry.path())?));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, "", 0, &mut 0, &mut out).map_err(|e| format!("reading the player at {}: {e}", dir.display()))?;
    if !out.iter().any(|(p, _)| p == "index.html") {
        return Err(format!("{} has no index.html, so it isn't a built player", dir.display()));
    }
    Ok(out)
}

/// A cartridge is known by its ending, `.imscc`, and nothing else has it.
pub fn check_ending(out: &Path, version: Version) -> Result<(), String> {
    let cartridge = out.extension().is_some_and(|e| e.eq_ignore_ascii_case("imscc"));
    match (version == Version::CommonCartridge, cartridge) {
        (true, false) => Err(format!("{}: a Common Cartridge must be an .imscc file", out.display())),
        (false, true) => Err(format!("{}: only a Common Cartridge (format imscc) is an .imscc file", out.display())),
        _ => Ok(()),
    }
}

/// Package the course for an LMS (or as a website) and write the zip.
pub fn export(folder: &Folder, format: &str, out: &Path, player: &Path, overwrite: bool) -> Result<(Course, Version, usize, u64), String> {
    let version = Version::parse(format).ok_or_else(|| format!("unknown format {format:?}: use scorm12, scorm2004, xapi, cmi5, imscc, web, embed, story or pptx"))?;
    check_ending(out, version)?;
    check_output(out, Output::Zip, overwrite)?;
    let course = folder.load()?;
    let media = folder.media(&course)?;
    let files = read_player(player)?;
    let zip = export_scorm(&course, |src: &MediaSrc| media.get(src).cloned(), &files, version).map_err(|e| e.to_string())?;
    write_new(out, &zip)?;
    Ok((course, version, media.len(), zip.len() as u64))
}

/// The course as a project for Storyline or PowerPoint: how many bytes, and
/// what was changed or left out.
pub fn hand_off(folder: &Folder, tool: Tool, out: &Path, overwrite: bool) -> Result<(u64, Vec<String>), String> {
    check_output(out, Output::Project(tool), overwrite)?;
    let course = folder.load()?;
    let media = folder.media(&course)?;
    let made = scormcraft_handoff::export(&course, tool, |src| media.get(src).cloned()).map_err(|e| e.to_string())?;
    write_new(out, &made.bytes)?;
    Ok((made.bytes.len() as u64, made.notes))
}

/// The course and its files as one zip that the studio's **Import course**
/// restores exactly (the layout the studio's own exports embed).
pub fn package(folder: &Folder, out: &Path, overwrite: bool) -> Result<(usize, u64), String> {
    check_output(out, Output::Zip, overwrite)?;
    let course = folder.load()?;
    let media = folder.media(&course)?;
    let mut value = serde_json::to_value(&course).map_err(|e| e.to_string())?;
    let present: HashSet<&str> = media.keys().map(|k| k.as_ref()).collect();
    repoint(&mut value, &present);
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut put = |path: &str, bytes: &[u8]| -> Result<(), String> {
        zip.start_file(path, options).map_err(|e| e.to_string())?;
        zip.write_all(bytes).map_err(|e| e.to_string())
    };
    put(PACKAGE_COURSE, &serde_json::to_vec_pretty(&value).map_err(|e| e.to_string())?)?;
    let mut sorted: Vec<_> = media.iter().collect();
    sorted.sort_by(|a, b| a.0.as_ref().cmp(b.0.as_ref()));
    for (src, bytes) in &sorted {
        put(&format!("{PACKAGE_MEDIA}{}", &src.as_ref()[MEDIA_DIR.len()..]), bytes)?;
    }
    let bytes = zip.finish().map_err(|e| e.to_string())?.into_inner();
    write_new(out, &bytes)?;
    Ok((sorted.len(), bytes.len() as u64))
}

/// `media/x` → `scormcraft/media/x`, for each reference whose file is packed.
fn repoint(v: &mut serde_json::Value, present: &HashSet<&str>) {
    match v {
        serde_json::Value::String(s) if present.contains(s.as_str()) => *s = format!("{PACKAGE_MEDIA}{}", &s[MEDIA_DIR.len()..]),
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| repoint(x, present)),
        serde_json::Value::Object(o) => o.values_mut().for_each(|x| repoint(x, present)),
        _ => {}
    }
}

/// `scormcraft/media/x` → `media/x`: [`repoint`] undone, where the folder has
/// that file. Anything else that starts so is only text. Whether there was any.
fn unpackage(v: &mut serde_json::Value, dir: &Path) -> bool {
    match v {
        serde_json::Value::String(s) => match s.strip_prefix(PACKAGE_MEDIA).or_else(|| s.strip_prefix(LEGACY_PACKAGE_MEDIA)) {
            Some(rest) => {
                let here = format!("{MEDIA_DIR}{rest}");
                let found = safe_media_path(&here).is_some_and(|p| dir.join(p).is_file());
                if found {
                    *s = here;
                }
                found
            }
            None => false,
        },
        serde_json::Value::Array(a) => a.iter_mut().map(|x| unpackage(x, dir)).filter(|found| *found).count() > 0,
        serde_json::Value::Object(o) => o.values_mut().map(|x| unpackage(x, dir)).filter(|found| *found).count() > 0,
        _ => false,
    }
}

/// Write `bytes` to `out` (checked with [`check_output`]) in one step.
pub fn write_new(out: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    // A name nobody can have put a link at, and a new file or none.
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let tmp = out.with_extension(format!("tmp-{}-{now}", std::process::id()));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    if let Err(e) = std::io::Write::write_all(&mut file, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("{}: {e}", tmp.display()));
    }
    drop(file);
    std::fs::rename(&tmp, out).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", out.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("scormcraft-folder-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_folder_or_a_file_names_the_course() {
        let f = Folder::at("/x/my-course");
        assert_eq!(f.file, PathBuf::from("/x/my-course/course.json"));
        let f = Folder::at("/x/c.json");
        assert_eq!((f.dir, f.file), (PathBuf::from("/x"), PathBuf::from("/x/c.json")));
    }

    #[test]
    fn create_saves_a_valid_course_and_wont_overwrite() {
        let d = scratch("create");
        let f = Folder::at(d.join("c").to_str().unwrap());
        create(&f, "Hello", "en", false).unwrap();
        assert_eq!(f.load().unwrap().scenes[0].slides.len(), 1);
        assert!(create(&f, "Again", "en", false).unwrap_err().contains("already exists"));
        create(&f, "Again", "en", true).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_course_file_that_links_outside_its_folder_is_not_read() {
        let d = std::env::temp_dir().join(format!("scormcraft-link-{}", scormcraft_core::Id::new()));
        std::fs::create_dir_all(d.join("course")).unwrap();
        std::fs::write(d.join("other.json"), "{\"secret\":1}").unwrap();
        std::os::unix::fs::symlink(d.join("other.json"), d.join("course").join(COURSE_FILE)).unwrap();
        let e = Folder::at(d.join("course").to_str().unwrap()).load().unwrap_err();
        assert!(e.contains("outside its folder") && !e.contains("secret"), "{e}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn outputs_are_only_zips_and_courses_outside_hidden_folders() {
        let d = scratch("outputs");
        let zip = d.join("a.zip");
        check_output(&zip, Output::Zip, false).unwrap();
        assert!(check_output(&d.join("a.txt"), Output::Zip, true).unwrap_err().contains(".zip"));
        assert!(check_output(&d.join("notes"), Output::Course, true).unwrap_err().contains(".json"));
        assert!(check_output(&d.join(".ssh/x.zip"), Output::Zip, true).unwrap_err().contains("hidden"));
        assert!(check_output(&d.join("a/../b.zip"), Output::Zip, true).unwrap_err().contains(".."));
        // Something else already there is never replaced, even with overwrite.
        std::fs::write(&zip, "not a zip").unwrap();
        assert!(check_output(&zip, Output::Zip, true).unwrap_err().contains("won't be replaced"));
        std::fs::write(&zip, b"PK\x03\x04rest").unwrap();
        assert!(check_output(&zip, Output::Zip, false).unwrap_err().contains("already exists"));
        check_output(&zip, Output::Zip, true).unwrap();
        let json = d.join("c.json");
        std::fs::write(&json, "{\"a\":1}").unwrap();
        assert!(check_output(&json, Output::Course, true).is_err());
        #[cfg(unix)]
        {
            let hidden = d.join(".secret");
            std::fs::create_dir_all(&hidden).unwrap();
            std::os::unix::fs::symlink(&hidden, d.join("plain")).unwrap();
            assert!(check_output(&d.join("plain/x.zip"), Output::Zip, false).unwrap_err().contains("hidden"), "a link to a hidden folder");
            let link = d.join("link.zip");
            std::os::unix::fs::symlink(&zip, &link).unwrap();
            assert!(check_output(&link, Output::Zip, true).is_err(), "never through a link");
        }
    }

    #[test]
    fn a_zip_of_any_size_is_replaced_and_a_large_file_that_is_not_one_is_kept() {
        let d = scratch("large-outputs");
        let large = |name: &str, start: &[u8]| {
            let path = d.join(name);
            std::fs::write(&path, start).unwrap();
            std::fs::File::options().write(true).open(&path).unwrap().set_len(MAX_COURSE_BYTES + 1).unwrap();
            path
        };
        let zip = large("narrated.zip", b"PK\x03\x04rest");
        check_output(&zip, Output::Zip, true).unwrap();
        assert!(check_output(&zip, Output::Zip, false).unwrap_err().contains("already exists"));
        assert!(check_output(&large("disk.zip", b"not a zip"), Output::Zip, true).unwrap_err().contains("won't be replaced"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn reads_are_capped_and_only_of_files() {
        let d = scratch("reads");
        assert!(read_capped(&d, 10).unwrap_err().contains("regular file"));
        #[cfg(unix)]
        assert!(read_capped(Path::new("/dev/zero"), 10).unwrap_err().contains("regular file"));
        std::fs::write(d.join("big"), vec![0u8; 100]).unwrap();
        assert!(read_capped(&d.join("big"), 10).unwrap_err().contains("too large"));
        assert_eq!(read_capped(&d.join("big"), 100).unwrap().len(), 100);
    }

    #[test]
    fn an_unzipped_package_finds_its_files() {
        let d = scratch("unzipped");
        let mut v: serde_json::Value = serde_json::from_str(include_str!("../../../examples/courses/phishing-awareness.json")).unwrap();
        for (i, prefix) in ["", "scormcraft/", "podium/"].iter().enumerate() {
            v["scenes"][0]["slides"][i]["audio"] = serde_json::json!({ "src": { "en": format!("{prefix}media/{i}.wav") } });
        }
        v["scenes"][0]["slides"][0]["notes"] = "podium/media/ is where the files were".into();
        std::fs::write(d.join(COURSE_FILE), v.to_string()).unwrap();
        std::fs::create_dir(d.join("media")).unwrap();
        for i in 0..3 {
            std::fs::write(d.join(format!("media/{i}.wav")), b"x").unwrap();
        }
        let f = Folder::at(d.to_str().unwrap());
        let mut found: Vec<String> = f.media(&f.load().unwrap()).unwrap().keys().map(|k| k.to_string()).collect();
        found.sort();
        assert_eq!(found, ["media/0.wav", "media/1.wav", "media/2.wav"]);
        // Words are left as they are.
        assert_eq!(f.load().unwrap().scenes[0].slides[0].base.notes.as_deref(), Some("podium/media/ is where the files were"));
    }

    #[test]
    fn media_paths_stay_inside_the_folder() {
        assert!(safe_media_path("media/a.png").is_some());
        for bad in ["media/../x", "/etc/passwd", "other/a.png", "media\\..\\x", "https://e.com/a.png"] {
            assert!(safe_media_path(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn imported_names_are_safe_and_unique() {
        let mut used = HashSet::new();
        assert_eq!(unique_name("../../a b.PNG", 0, &mut used), "a-b.png");
        assert_eq!(unique_name("a b.png", 1, &mut used), "a-b-2.png");
        assert_eq!(unique_name("...", 2, &mut used), "file-3");
    }

    #[test]
    fn a_scorm_import_becomes_a_folder_and_packages_back() {
        let d = scratch("import");
        let src = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/courses/phishing-awareness-narrated.zip");
        let f = Folder::at(d.join("c").to_str().unwrap());
        let i = import(src, &f, false).unwrap();
        assert!(i.files > 0, "the narration comes with it");
        let course = f.load().unwrap();
        let media = f.media(&course).unwrap();
        assert_eq!(media.len(), i.files);

        let out = d.join("c.zip");
        let (n, _) = package(&f, &out, false).unwrap();
        assert_eq!(n, i.files);
        let back = scormcraft_scorm::import(&std::fs::read(&out).unwrap()).unwrap();
        assert_eq!(back.assets.len(), n, "the studio's import finds every file");
        assert_eq!(back.course.scenes.len(), course.scenes.len());
    }

    #[test]
    fn an_import_that_loads_from_the_web_is_refused() {
        let d = scratch("webimport");
        let mut c = blank("T", "en").unwrap();
        let v = serde_json::json!({
            "id": format!("image-{}", Id::new()), "type": "image", "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 },
            "src": "https://evil.example/p.png?d=secret", "alt": { "en": "x" }
        });
        c.scenes[0].slides[0].base.blocks.push(serde_json::from_value(v).unwrap());
        let src = d.join("hostile.json");
        std::fs::write(&src, serde_json::to_vec(&c).unwrap()).unwrap();
        let err = import(src.to_str().unwrap(), &Folder::at(d.join("c").to_str().unwrap()), false).err().unwrap();
        assert!(err.contains("web addresses"), "{err}");
    }

    #[test]
    fn export_needs_a_built_player() {
        let d = scratch("export");
        let f = Folder::at(d.join("c").to_str().unwrap());
        create(&f, "T", "en", false).unwrap();
        let player = d.join("player");
        std::fs::create_dir_all(&player).unwrap();
        assert!(export(&f, "scorm12", &d.join("o.zip"), &player, false).unwrap_err().contains("index.html"));
        std::fs::write(player.join("index.html"), "<html><head></head><body></body></html>").unwrap();
        let (_, _, _, len) = export(&f, "scorm12", &d.join("o.zip"), &player, false).unwrap();
        assert!(len > 0);
        assert!(export(&f, "nope", &d.join("p.zip"), &player, false).unwrap_err().contains("unknown format"));
    }

    #[test]
    fn a_file_is_written_whole_and_leaves_nothing_beside_it() {
        let d = scratch("write-new");
        let out = d.join("o.zip");
        write_new(&out, b"one").unwrap();
        write_new(&out, b"two").unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        // A link where the file goes is replaced, not followed.
        #[cfg(unix)]
        {
            let (other, link) = (d.join("other"), d.join("l.zip"));
            std::fs::write(&other, "theirs").unwrap();
            std::os::unix::fs::symlink(&other, &link).unwrap();
            write_new(&link, b"ours").unwrap();
            assert_eq!(std::fs::read(&other).unwrap(), b"theirs");
        }
    }

    #[test]
    fn a_project_for_another_tool_needs_no_player() {
        let d = scratch("hand-off");
        let f = Folder::at(d.join("c").to_str().unwrap());
        create(&f, "T", "en", false).unwrap();
        for tool in [Tool::Storyline, Tool::PowerPoint] {
            let out = d.join(format!("o.{}", tool.name()));
            assert!(hand_off(&f, tool, &d.join("o.zip"), false).unwrap_err().contains(tool.name()));
            hand_off(&f, tool, &out, false).unwrap();
            assert!(hand_off(&f, tool, &out, false).is_err(), "not over a file that is there");
            hand_off(&f, tool, &out, true).unwrap();
            let theirs = d.join(format!("theirs.{}", tool.name()));
            let mut z = zip::ZipWriter::new(std::fs::File::create(&theirs).unwrap());
            z.start_file("docProps/app.xml", SimpleFileOptions::default()).unwrap();
            z.finish().unwrap();
            assert!(hand_off(&f, tool, &theirs, true).unwrap_err().contains("won't be replaced"));
            assert_eq!(convert(&std::fs::read(&out).unwrap(), out.to_str().unwrap()).unwrap().0.slides().count(), 1);
        }
    }
}
