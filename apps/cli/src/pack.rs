//! `scormcraft theme check` and `scormcraft theme pack`: check a theme pack, or zip a
//! pack folder, with the same rules SCORMCraft applies on **Import theme**, so a
//! pack made by hand or by any tool can be tried before it is imported.
//!
//! A pack folder holds `theme.json` with `fonts/` and `media/` beside it;
//! anything else in it is left out, as the importer ignores it.

use crate::terminal::{one_line, say};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use scormcraft_theme_packs::layout::layout_category;
use scormcraft_theme_packs::{Package, PackError, TemplateCategory};

/// The categories applying a pack lays out; a pack with layouts should have
/// one for each.
const LAID_OUT: [TemplateCategory; 7] = [
    TemplateCategory::Cover,
    TemplateCategory::Divider,
    TemplateCategory::Concept,
    TemplateCategory::Steps,
    TemplateCategory::Checklist,
    TemplateCategory::Quiz,
    TemplateCategory::Summary,
];

/// Check each `.scormcrafttheme` file or pack folder; print what each holds or
/// what is wrong with it.
pub fn check(paths: &[String]) -> ExitCode {
    let mut failed = false;
    for path in paths {
        // A folder is checked as the zip `pack` would make of it.
        let bytes = if Path::new(path).is_dir() {
            folder_files(Path::new(path)).map(|files| zip_files(&files))
        } else {
            std::fs::read(path).map_err(|e| e.to_string())
        };
        match bytes.map(|b| Package::from_zip(&b)) {
            Ok(Ok(package)) => print_ok(path, &package),
            Ok(Err(e)) => {
                failed = true;
                print_fail(path, &e);
            }
            Err(e) => {
                failed = true;
                say(&format!("FAIL  {path}\n      {e}"));
            }
        }
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

/// Zip the pack folder `dir` into `out` (by default `<id>-<version>.scormcrafttheme`
/// in the current folder), after checking it. Nothing is written for a pack
/// that wouldn't import.
pub fn pack(dir: &str, out: Option<&str>) -> Result<(), String> {
    let files = folder_files(Path::new(dir))?;
    let zip = zip_files(&files);
    let package = match Package::from_zip(&zip) {
        Ok(p) => p,
        Err(e) => {
            print_fail(dir, &e);
            return Err("not written: fix the problems above and pack again".into());
        }
    };
    let out = out.map(str::to_owned).unwrap_or_else(|| format!("{}-{}.scormcrafttheme", package.pack.id, package.pack.version));
    std::fs::write(&out, zip).map_err(|e| format!("{out}: {e}"))?;
    print_ok(&out, &package);
    Ok(())
}

/// `theme.json`, `fonts/**` and `media/**` under `dir`, keyed by their path in
/// the pack. Hidden files are left out.
fn folder_files(dir: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    if !dir.join("theme.json").is_file() {
        return Err(format!("{} has no theme.json", dir.display()));
    }
    let mut files = BTreeMap::new();
    files.insert("theme.json".to_owned(), std::fs::read(dir.join("theme.json")).map_err(|e| format!("theme.json: {e}"))?);
    for sub in ["fonts", "media"] {
        walk(&dir.join(sub), sub, &mut files)?;
    }
    Ok(files)
}

fn walk(dir: &Path, prefix: &str, out: &mut BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let Ok(read) = std::fs::read_dir(dir) else { return Ok(()) };
    for entry in read.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let rel = format!("{prefix}/{name}");
        if path.is_dir() {
            walk(&path, &rel, out)?;
        } else {
            out.insert(rel.clone(), std::fs::read(&path).map_err(|e| format!("{rel}: {e}"))?);
        }
    }
    Ok(())
}

/// A zip of `files` as they are, `theme.json` first.
fn zip_files(files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let manifest = files.get_key_value("theme.json");
    for (path, bytes) in manifest.into_iter().chain(files.iter().filter(|(p, _)| *p != "theme.json")) {
        w.start_file(path.as_str(), opts).expect("zip entry");
        w.write_all(bytes).expect("zip write");
    }
    w.finish().expect("zip finish").into_inner()
}

fn print_ok(path: &str, package: &Package) {
    let p = &package.pack;
    let layouts: Vec<TemplateCategory> = p.templates.iter().filter_map(|t| layout_category(&t.slide)).collect();
    say(&format!(
        "ok    {path} ({} {}: {} colourway(s), {} font(s), {} template(s), {} layout(s))",
        one_line(&p.name),
        one_line(&p.version.to_string()),
        p.colorways.len(),
        p.fonts.len(),
        p.templates.len(),
        layouts.len()
    ));
    if !layouts.is_empty() {
        let missing: Vec<&str> = LAID_OUT.iter().filter(|c| !layouts.contains(c)).map(|c| c.key()).collect();
        if !missing.is_empty() {
            say(&format!("note  no layout for {}: those slides keep the layout they have", missing.join(", ")));
        }
    }
    // Fonts and pictures nothing refers to; licence and other files are
    // expected to ride along unused.
    let used = p.referenced_files();
    for file in package.files.keys().filter(|f| !used.contains(*f) && Package::mime_of(f).is_some()) {
        say(&format!("note  {} is in the pack but nothing uses it; SCORMCraft leaves it out", one_line(file)));
    }
}

fn print_fail(path: &str, e: &PackError) {
    say(&format!("FAIL  {path}"));
    for issue in e.issues() {
        say(&format!("      {}", one_line(&issue.to_string())));
    }
}
