//! For the desktop app: build the web player (the one exported courses ship)
//! into the program, so a Windows or Linux package needs no files beside it.
//! It's taken from `SCORMCRAFT_EMBED_PLAYER`, else the player's release build in
//! target/dx; with neither, nothing is embedded and the app looks for the
//! player beside it, as the Mac app (which carries it in Resources) does.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=SCORMCRAFT_EMBED_PLAYER");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("embedded_player.rs");
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let dir = std::env::var_os("SCORMCRAFT_EMBED_PLAYER")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("../../target/dx/scormcraft-player-web/release/web/public"));
    let desktop = std::env::var_os("CARGO_FEATURE_DESKTOP").is_some();
    let mut files = Vec::new();
    if desktop && dir.is_dir() {
        println!("cargo:rerun-if-changed={}", dir.display());
        walk(&dir, &dir, &mut files);
    }
    if desktop && files.is_empty() {
        // Only a warning: plain `cargo test` must keep working. Release scripts check for the player themselves.
        println!(
            "cargo:warning=no web player is embedded ({} has none), so this desktop build cannot export unless it finds a player at run time. Build it first: cd apps/player-web && dx build --platform web --profile player",
            dir.display()
        );
    }
    let mut code = String::from("/// The web player's files: path within the player, contents.\npub static FILES: &[(&str, &[u8])] = &[\n");
    for (rel, abs) in &files {
        let _ = writeln!(code, "    ({rel:?}, include_bytes!({:?})),", abs.display().to_string());
    }
    code.push_str("];\n");
    std::fs::write(out, code).unwrap();
}

fn walk(root: &Path, dir: &Path, files: &mut Vec<(String, PathBuf)>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().collect();
    entries.sort_by_key(|e| e.path());
    for e in entries {
        let path = e.path();
        if path.is_dir() {
            walk(root, &path, files);
        } else {
            let rel = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            println!("cargo:rerun-if-changed={}", path.display());
            files.push((rel, path.canonicalize().unwrap()));
        }
    }
}
