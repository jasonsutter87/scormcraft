//! `scormcraft theme check` and `scormcraft theme pack`, run as a pack author would.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use scormcraft_theme_packs::Package;

fn scormcraft(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_scormcraft")).args(args).output().expect("scormcraft runs")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn repo(path: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path).to_string_lossy().into_owned()
}

/// A fresh empty folder for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("scormcraft-cli-theme-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let p = e.unwrap().path();
        let dest = to.join(p.file_name().unwrap());
        if p.is_dir() {
            copy_dir(&p, &dest);
        } else {
            std::fs::copy(&p, &dest).unwrap();
        }
    }
}

#[test]
fn check_accepts_the_starter_and_built_in_packs() {
    let out = scormcraft(&["theme", "check", &repo("docs/themes/starter"), &repo("crates/theme-packs/packs/field-manual")]);
    assert!(out.status.success(), "{}", stdout(&out));
    let text = stdout(&out);
    assert!(text.contains("ok    ") && text.contains("Starter 1.0.1") && text.contains("7 layout(s)"), "{text}");
    assert!(!text.contains("OFL-"), "licence files aren't flagged: {text}");
}

#[test]
fn pack_writes_a_file_scormcraft_imports() {
    let dir = scratch("pack");
    let file = dir.join("starter.scormcrafttheme");
    let out = scormcraft(&["theme", "pack", &repo("docs/themes/starter"), "-o", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stdout(&out));
    let package = Package::from_zip(&std::fs::read(&file).unwrap()).expect("the packed file imports");
    assert_eq!(package.pack.id, "starter");
    let again = scormcraft(&["theme", "check", file.to_str().unwrap()]);
    assert!(again.status.success(), "{}", stdout(&again));
}

#[test]
fn a_broken_pack_is_explained_and_not_written() {
    let dir = scratch("broken");
    let pack = dir.join("pack");
    copy_dir(Path::new(&repo("crates/theme-packs/testdata/sample")), &pack);
    let manifest = pack.join("theme.json");
    let json = std::fs::read_to_string(&manifest).unwrap().replacen("\"sample-pack\"", "\"Sample Pack!\"", 1);
    std::fs::write(&manifest, json).unwrap();
    std::fs::remove_file(pack.join("media/dot.png")).unwrap();

    let file = dir.join("out.scormcrafttheme");
    let out = scormcraft(&["theme", "pack", pack.to_str().unwrap(), "-o", file.to_str().unwrap()]);
    assert!(!out.status.success());
    let text = stdout(&out);
    assert!(text.contains("FAIL") && text.contains("/id: must be 1-64 lowercase"), "{text}");
    assert!(text.contains("media/dot.png is used but isn't in the zip"), "{text}");
    assert!(!file.exists(), "nothing is written for a pack that wouldn't import");
}

#[test]
fn check_fails_a_file_that_isnt_a_pack() {
    let dir = scratch("notazip");
    let file = dir.join("x.scormcrafttheme");
    std::fs::write(&file, b"not a zip").unwrap();
    let out = scormcraft(&["theme", "check", file.to_str().unwrap()]);
    assert!(!out.status.success());
    assert!(stdout(&out).contains("not a zip file"), "{}", stdout(&out));
}
