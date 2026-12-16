//! Embeds the packs under `packs/<id>/` (a `theme.json` plus its `fonts/` and
//! `media/`) as byte slices, so the server ships them without reading disk.
//! With no packs the list is empty.

use std::fmt::Write;
use std::path::{Path, PathBuf};

mod pack_json;

fn files_under(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = read.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            files_under(&path, base, out);
        } else {
            let rel = path.strip_prefix(base).expect("under base").to_string_lossy().replace('\\', "/");
            out.push((rel, path));
        }
    }
}

/// A copy of the JSON file at `path` without its spaces, in the build folder.
fn packed(path: &Path, name: &str) -> PathBuf {
    let to = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets it")).join(name);
    let json = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    std::fs::write(&to, pack_json::pack(&json)).expect("write packed JSON");
    to
}

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets it")).join("packs");
    println!("cargo:rerun-if-changed=packs");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=pack_json.rs");
    let mut src = String::from("pub type FileList = &'static [(&'static str, &'static [u8])];\npub static PACKS: &[(&str, FileList)] = &[\n");
    let mut dirs: Vec<_> = std::fs::read_dir(&root).into_iter().flatten().filter_map(Result::ok).collect();
    dirs.sort_by_key(|e| e.file_name());
    for d in dirs {
        let dir = d.path();
        let id = d.file_name().to_string_lossy().into_owned();
        if !dir.is_dir() || id.starts_with('.') || !dir.join("theme.json").is_file() {
            continue;
        }
        let mut files = Vec::new();
        files_under(&dir, &dir, &mut files);
        writeln!(src, "    ({id:?}, &[").unwrap();
        for (rel, path) in files {
            println!("cargo:rerun-if-changed={}", path.display());
            let path = if rel.ends_with(".json") { packed(&path, &format!("{id}-{}", rel.replace('/', "-"))) } else { path };
            writeln!(src, "        ({rel:?}, include_bytes!({:?})),", path.display().to_string()).unwrap();
        }
        src.push_str("    ]),\n");
    }
    src.push_str("];\n");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets it")).join("builtin.rs");
    std::fs::write(out, src).expect("write builtin.rs");
}
