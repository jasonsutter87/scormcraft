//! For the desktop app: build the web player (the one exported courses ship)
//! into the program, so a Windows or Linux package needs no files beside it.
//! It's taken from `SCORMCRAFT_EMBED_PLAYER`, else the player's release build in
//! target/dx; with neither, nothing is embedded and the app looks for the
//! player beside it, as the Mac app (which carries it in Resources) does.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

// The "Thank you" list in Help > About is read from git history at build time
// (see `contributors()`); the parsing is shared with the studio so it is tested.
#[path = "src/contributors_parse.rs"]
mod contributors_parse;

#[path = "../../crates/theme-packs/pack_json.rs"]
mod pack_json;

/// The sample courses built into the studio, from examples/courses.
const SAMPLES: &[&str] = &["workplace-safety", "phishing-awareness", "customer-service", "hiking-safety"];

/// Run git in the repository root; `None` when git is missing or the command fails.
fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").arg("-C").arg(root).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Everyone who has authored a commit, oldest first, as Rust source. Never fails
/// the build: no git, no .git folder or a shallow clone (whose short history
/// would list only the latest authors) give an empty list. `.mailmap` is
/// honoured through git's `%aN` / `%aE`.
fn contributors(manifest: &Path) -> String {
    let root = manifest.join("../..");
    let people = (|| {
        if !root.join(".git").exists() {
            return None;
        }
        // HEAD is per worktree; branches and tags live in the shared git dir.
        for (flag, files) in [("--absolute-git-dir", &["HEAD", "shallow"][..]), ("--git-common-dir", &["packed-refs", "refs"][..])] {
            if let Some(d) = git(&root, &["rev-parse", flag]) {
                let d = PathBuf::from(d.trim());
                let d = if d.is_absolute() { d } else { root.join(d) };
                for f in files {
                    // A missing path would make cargo rebuild every time.
                    if d.join(f).exists() {
                        println!("cargo:rerun-if-changed={}", d.join(f).display());
                    }
                }
            }
        }
        if root.join(".mailmap").exists() {
            println!("cargo:rerun-if-changed={}", root.join(".mailmap").display());
        }
        if git(&root, &["rev-parse", "--is-shallow-repository"])?.trim() != "false" {
            return None;
        }
        Some(contributors_parse::contributors_from_log(&git(&root, &["log", "--reverse", "--format=%aN%x09%aE"])?))
    })()
    .unwrap_or_default();
    contributors_parse::to_source(&people)
}

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    std::fs::write(PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("contributors.rs"), contributors(&manifest_dir)).unwrap();
    for name in SAMPLES {
        let from = manifest_dir.join(format!("../../examples/courses/{name}.json"));
        println!("cargo:rerun-if-changed={}", from.display());
        let json = std::fs::read_to_string(&from).unwrap_or_else(|e| panic!("{}: {e}", from.display()));
        std::fs::write(PathBuf::from(std::env::var("OUT_DIR").unwrap()).join(format!("{name}.json")), pack_json::pack(&json)).unwrap();
    }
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
