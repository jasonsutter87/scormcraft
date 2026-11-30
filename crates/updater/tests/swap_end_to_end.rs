//! The whole update path on this machine, with a dummy app (never the real one) and a
//! throwaway key made by `openssl` exactly as CI signs: sign the archive and the
//! manifest, judge the manifest, verify the download, stage it, swap the bundle.
//! Skipped (with a message) where `openssl` or `tar` can't do Ed25519 / archives.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;

use scormcraft_updater::keys::Keys;
use scormcraft_updater::manifest::Manifest;
use scormcraft_updater::platform::{Install, Platform};
use scormcraft_updater::runtime::{evaluate, Decision, State, Updater};
use scormcraft_updater::verify::sha256_hex;

const PASS: &str = "throwaway-test-passphrase";

fn run(cmd: &mut Command) -> Option<Vec<u8>> {
    let out = cmd.output().ok()?;
    out.status.success().then_some(out.stdout)
}

struct Key {
    pem: PathBuf,
    public: [u8; 32],
}

/// `openssl genpkey -algorithm ed25519 -aes-256-cbc`, as scripts/new-update-key.sh does.
fn make_key(dir: &Path) -> Option<Key> {
    let pem = dir.join("test-key.pem");
    run(Command::new("openssl").args(["genpkey", "-algorithm", "ed25519", "-aes-256-cbc", "-pass"]).arg(format!("pass:{PASS}")).arg("-out").arg(&pem))?;
    let der = run(Command::new("openssl").args(["pkey", "-passin"]).arg(format!("pass:{PASS}")).arg("-in").arg(&pem).args(["-pubout", "-outform", "DER"]))?;
    Some(Key { pem, public: der[der.len() - 32..].try_into().ok()? })
}

/// `openssl pkeyutl -sign -rawin`, then base64: what CI writes to `<file>.sig`.
fn sign(key: &Key, file: &Path) -> Option<String> {
    let sig = file.with_extension("sigbin");
    run(Command::new("openssl").args(["pkeyutl", "-sign", "-rawin", "-passin"]).arg(format!("pass:{PASS}")).arg("-inkey").arg(&key.pem).arg("-in").arg(file).arg("-out").arg(&sig))?;
    let b64 = run(Command::new("openssl").args(["base64", "-A", "-in"]).arg(&sig))?;
    Some(String::from_utf8(b64).ok()?.trim().to_owned())
}

fn dummy_app(dir: &Path, version: &str, marker: &str) {
    let app = dir.join("SCORMCraft.app");
    std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    std::fs::write(app.join("Contents/Info.plist"), format!("<plist><dict><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>")).unwrap();
    std::fs::write(app.join("Contents/MacOS/SCORMCraft"), marker).unwrap();
}

fn marker(bundle: &Path) -> String {
    std::fs::read_to_string(bundle.join("Contents/MacOS/SCORMCraft")).unwrap()
}

#[test]
fn a_signed_update_is_installed_and_a_tampered_one_is_not() {
    let root = std::env::temp_dir().join(format!("scormcraft-e2e-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (installed, built, data) = (root.join("Applications"), root.join("built"), root.join("data"));
    for d in [&installed, &built, &data] {
        std::fs::create_dir_all(d).unwrap();
    }
    let Some(key) = make_key(&root) else {
        eprintln!("skipped: this openssl can't make an Ed25519 key");
        return;
    };
    // The "installed" 0.1.0 and the "released" 0.1.1, both dummies.
    dummy_app(&installed, "0.1.0", "version 0.1.0");
    dummy_app(&built, "0.1.1", "version 0.1.1");
    let archive = root.join("SCORMCraft.app.tar.gz");
    assert!(Command::new("tar").arg("-czf").arg(&archive).arg("-C").arg(&built).arg("SCORMCraft.app").status().unwrap().success());
    let Some(file_sig) = sign(&key, &archive) else {
        eprintln!("skipped: this openssl can't sign with -rawin");
        return;
    };
    let bytes = std::fs::read(&archive).unwrap();
    let manifest = format!(
        r#"{{"version":"0.1.1","notes":"What is new","pub_date":"2026-12-01T00:00:00Z","key_id":"v1","platforms":{{"darwin-aarch64":{{"url":"https://github.com/jasonsutter87/scormcraft/releases/download/v0.1.1/SCORMCraft.app.tar.gz","signature":"{file_sig}","size":{},"sha256":"{}"}}}}}}"#,
        bytes.len(),
        sha256_hex(&bytes)
    );
    let manifest_path = root.join("latest.json");
    std::fs::write(&manifest_path, &manifest).unwrap();
    let manifest_sig = sign(&key, &manifest_path).unwrap();

    let bundle = installed.join("SCORMCraft.app");
    let platform = Platform { key: Some("darwin-aarch64"), install: Install::MacApp(bundle.clone()) };
    let keys = Keys::from_parts("v1", vec![("v1".into(), key.public)]);

    // The manifest, as CI signs it, is accepted; a changed manifest is not.
    let Decision::Update(m, asset) = evaluate(&keys, "0.1.0", &platform, manifest.as_bytes(), &manifest_sig).unwrap() else { panic!("expected an update") };
    assert!(evaluate(&keys, "0.1.0", &platform, manifest.replace("0.1.1", "0.1.2").as_bytes(), &manifest_sig).is_err());
    assert_eq!(Manifest::parse(manifest.as_bytes()).unwrap().notes, "What is new");

    // A file changed after signing is refused, and nothing is staged beside the app.
    let updater = Updater::with(data.clone(), "0.1.0", keys.clone(), platform.clone());
    updater.skip_relaunch();
    let mut tampered = bytes.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 1;
    assert!(updater.accept_download(&m, &asset, &tampered).is_err());
    assert_eq!(std::fs::read_dir(&installed).unwrap().count(), 1);
    assert_eq!(marker(&bundle), "version 0.1.0");
    assert!(updater.restart_to_update().is_err(), "nothing was accepted, so nothing can be installed");

    // Same bytes under a different key: refused.
    let other = Keys::from_parts("v1", vec![("v1".into(), [9u8; 32])]);
    let stranger = Updater::with(data.clone(), "0.1.0", other, platform.clone());
    assert!(stranger.accept_download(&m, &asset, &bytes).is_err());

    // The real thing: verified, staged, then swapped on Restart.
    assert!(matches!(updater.accept_download(&m, &asset, &bytes).unwrap(), State::Ready { ref version, .. } if version == "0.1.1"));
    assert_eq!(marker(&bundle), "version 0.1.0", "staging doesn't touch the running app");
    updater.restart_to_update().unwrap();
    assert_eq!(marker(&bundle), "version 0.1.1");
    let beside: Vec<String> = std::fs::read_dir(&installed).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(beside.iter().any(|n| n.starts_with(".SCORMCraft-old-")), "the old app is kept until the new one starts: {beside:?}");
    scormcraft_updater::install::cleanup_leftovers(&bundle);
    assert_eq!(std::fs::read_dir(&installed).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(root);
}
