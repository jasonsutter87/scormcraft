//! The updater as the app runs it: check on launch and daily, download and verify
//! in the background, stage the update, and install it when the person says Restart.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::install::{self, InstallError};
use crate::keys::Keys;
use crate::manifest::{Asset, Manifest, MAX_MANIFEST_BYTES, MAX_UPDATE_BYTES};
use crate::platform::{Install, Platform};
use crate::version::Version;
use crate::{net, settings, verify};

/// What the updater is doing, for the interface to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Idle,
    Checking,
    UpToDate,
    Downloading { version: String },
    /// Downloaded, verified and staged: Restart installs it.
    Ready { version: String, notes: String },
    /// A newer version exists but this install can't update itself (a .deb or
    /// .rpm, the Windows .zip, a read-only place): point at the download page.
    Available { version: String, notes: String, url: String },
    Failed(String),
    /// Updating is off in this build (no signing key yet).
    Disabled(String),
}

/// What to do on Restart.
#[derive(Debug)]
enum Pending {
    Mac { staged: PathBuf, bundle: PathBuf },
    AppImage { staged: PathBuf, target: PathBuf },
    Msi(PathBuf),
    Setup(PathBuf),
}

/// The outcome of reading a manifest, before anything is downloaded.
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    UpToDate,
    /// This system can't update itself; tell people where to download.
    Notify(Manifest),
    Update(Manifest, Asset),
}

/// Judge a downloaded manifest: verify its signature, compare versions and pick the file.
pub fn evaluate(keys: &Keys, current: &str, platform: &Platform, manifest: &[u8], manifest_sig: &str) -> Result<Decision, String> {
    if !keys.usable() {
        return Err("updates are switched off in this build (no signing key)".into());
    }
    let m = Manifest::parse(manifest)?;
    verify::verify_signature(keys, &m.key_id, manifest, manifest_sig).map_err(|e| format!("the update manifest was refused: {e}"))?;
    let current = Version::parse(current).ok_or("this app's own version isn't a version")?;
    if !m.version().is_newer_than(&current) {
        return Ok(Decision::UpToDate);
    }
    match (&platform.install, platform.key) {
        (Install::Other, _) => Ok(Decision::UpToDate),
        (Install::Package | Install::Portable, _) => Ok(Decision::Notify(m)),
        (_, Some(key)) => match m.platforms.get(key).cloned() {
            Some(asset) => Ok(Decision::Update(m, asset)),
            None => Err(format!("SCORMCraft {} has no download for this system yet", m.version)),
        },
        (_, None) => Ok(Decision::UpToDate),
    }
}

pub struct Updater {
    /// The app's data folder (holds the one setting).
    dir: PathBuf,
    current: String,
    keys: Keys,
    platform: Platform,
    state: Mutex<State>,
    pending: Mutex<Option<Pending>>,
    working: Mutex<bool>,
    /// Start the new version after installing (off only in tests).
    relaunch: AtomicBool,
}

impl Updater {
    pub fn new(data_dir: PathBuf, current_version: &str) -> Arc<Updater> {
        Updater::with(data_dir, current_version, Keys::embedded(), Platform::current())
    }

    pub fn with(dir: PathBuf, current: &str, keys: Keys, platform: Platform) -> Arc<Updater> {
        let state = if !keys.usable() {
            State::Disabled("Automatic updates aren't set up in this build.".into())
        } else if matches!(platform.install, Install::Other) {
            State::Disabled("This copy of SCORMCraft can't update itself.".into())
        } else {
            State::Idle
        };
        Arc::new(Updater { dir, current: current.to_owned(), keys, platform, state: Mutex::new(state), pending: Mutex::new(None), working: Mutex::new(false), relaunch: AtomicBool::new(true) })
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn set(&self, s: State) {
        *self.state.lock().unwrap_or_else(|p| p.into_inner()) = s;
    }

    pub fn auto_update(&self) -> bool {
        settings::auto_update(&self.dir)
    }

    pub fn set_auto_update(&self, on: bool) {
        if let Err(e) = settings::set_auto_update(&self.dir, on) {
            eprintln!("scormcraft-update: couldn't save the setting: {e}");
        }
    }

    /// Check now, in the background (the menu's "Check for updates…").
    pub fn check_in_background(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || me.check());
    }

    /// Check at launch (after a short delay) and then daily, while the setting is on.
    pub fn start(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || {
            // The new version has started if we get here: drop what the last update left.
            match &me.platform.install {
                Install::MacApp(p) | Install::AppImage(p) => install::cleanup_leftovers(p),
                _ => {}
            }
            std::thread::sleep(Duration::from_secs(10));
            loop {
                if me.auto_update() {
                    me.check();
                }
                std::thread::sleep(Duration::from_secs(24 * 60 * 60));
            }
        });
    }

    /// One check, and the download if there is something new. Blocks.
    pub fn check(&self) {
        {
            let mut w = self.working.lock().unwrap_or_else(|p| p.into_inner());
            if *w || matches!(self.state(), State::Disabled(_) | State::Ready { .. }) {
                return;
            }
            *w = true;
        }
        self.set(State::Checking);
        let result = self.run();
        *self.working.lock().unwrap_or_else(|p| p.into_inner()) = false;
        match result {
            Ok(s) => self.set(s),
            Err(e) => {
                eprintln!("scormcraft-update: {e}");
                self.set(State::Failed(e));
            }
        }
    }

    fn run(&self) -> Result<State, String> {
        let manifest = net::get(crate::MANIFEST_URL, MAX_MANIFEST_BYTES, Duration::from_secs(30))?;
        let sig = net::get(crate::MANIFEST_SIG_URL, 4096, Duration::from_secs(30))?;
        let sig = String::from_utf8(sig).map_err(|_| "the manifest signature isn't text")?;
        match evaluate(&self.keys, &self.current, &self.platform, &manifest, sig.trim())? {
            Decision::UpToDate => Ok(State::UpToDate),
            Decision::Notify(m) => Ok(State::Available { version: m.version.clone(), notes: m.notes.clone(), url: crate::DOWNLOAD_PAGE.into() }),
            Decision::Update(m, asset) => {
                self.set(State::Downloading { version: m.version.clone() });
                let bytes = net::get(&asset.url, asset.size.min(MAX_UPDATE_BYTES) as usize, Duration::from_secs(30 * 60))?;
                self.accept_download(&m, &asset, &bytes)
            }
        }
    }

    /// Verify a downloaded file against the manifest (size, SHA-256, signature) and stage it.
    /// Anything that fails is refused and nothing is staged.
    pub fn accept_download(&self, m: &Manifest, asset: &Asset, bytes: &[u8]) -> Result<State, String> {
        if !self.keys.usable() {
            return Err("updates are switched off in this build (no signing key)".into());
        }
        verify::verify_file(&self.keys, &m.key_id, bytes, asset.size, &asset.sha256, &asset.signature).map_err(|e| format!("the download was refused: {e}"))?;
        let s = self.stage(m, bytes)?;
        self.set(s.clone());
        Ok(s)
    }

    /// For tests: install without starting the new version.
    #[doc(hidden)]
    pub fn skip_relaunch(&self) {
        self.relaunch.store(false, Ordering::SeqCst);
    }

    /// Put a verified file where Restart can install it.
    fn stage(&self, m: &Manifest, bytes: &[u8]) -> Result<State, String> {
        let notes = m.notes.clone();
        let version = m.version.clone();
        let staged = match &self.platform.install {
            Install::MacApp(bundle) => install::stage_macos(bytes, bundle, &version).map(|staged| Pending::Mac { staged, bundle: bundle.clone() }),
            Install::AppImage(target) => install::stage_appimage(bytes, target).map(|staged| Pending::AppImage { staged, target: target.clone() }),
            Install::Windows => install::save_msi(bytes, &version).map(Pending::Msi),
            Install::WindowsSetup => install::save_setup(bytes, &version).map(Pending::Setup),
            Install::Package | Install::Portable | Install::Other => return Err("this install can't update itself".into()),
        };
        match staged {
            Ok(p) => {
                *self.pending.lock().unwrap_or_else(|p| p.into_inner()) = Some(p);
                Ok(State::Ready { version, notes })
            }
            // A disk image or a folder we can't write to: point at the download instead.
            Err(InstallError::NotWritable(dir)) => {
                eprintln!("scormcraft-update: {} isn't writable; offering the download instead", dir.display());
                Ok(State::Available { version, notes, url: crate::DOWNLOAD_PAGE.into() })
            }
            Err(InstallError::Failed(e)) => Err(e),
        }
    }

    /// Install the staged update and start the new version. The caller quits the app when this is `Ok`.
    pub fn restart_to_update(&self) -> Result<(), String> {
        let pending = self.pending.lock().unwrap_or_else(|p| p.into_inner()).take().ok_or("there is no update ready")?;
        let r = match &pending {
            Pending::Mac { staged, bundle } => install::swap_bundle(bundle, staged).and_then(|_| if self.relaunch.load(Ordering::SeqCst) { install::relaunch_mac(bundle) } else { Ok(()) }),
            Pending::AppImage { staged, target } => install::commit_appimage(staged, target).and_then(|_| if self.relaunch.load(Ordering::SeqCst) { install::relaunch_program(target) } else { Ok(()) }),
            Pending::Msi(path) => install::run_msi_after_exit(path),
            Pending::Setup(path) => install::run_setup_after_exit(path),
        };
        r.map_err(|e| {
            eprintln!("scormcraft-update: {e}");
            e.to_string()
        })
    }

    pub fn open_download_page(&self) {
        let _ = install::open_in_browser(crate::DOWNLOAD_PAGE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify::testkey::TestKey;
    use std::path::Path;

    fn keys(k: &TestKey) -> Keys {
        Keys::from_parts("v1", vec![("v1".into(), k.public())])
    }

    fn mac() -> Platform {
        Platform::detect("macos", "aarch64", None, Some(Path::new("/Applications/SCORMCraft.app/Contents/MacOS/SCORMCraft")))
    }

    fn manifest(version: &str, key_id: &str) -> Vec<u8> {
        let sha = "ab".repeat(32);
        let sig = verify::testkey::base64_encode(&[7u8; 64]);
        format!(r#"{{"version":"{version}","notes":"n","pub_date":"d","key_id":"{key_id}","platforms":{{"darwin-aarch64":{{"url":"https://github.com/jasonsutter87/scormcraft/releases/download/v{version}/SCORMCraft.app.tar.gz","signature":"{sig}","size":10,"sha256":"{sha}"}}}}}}"#).into_bytes()
    }

    #[test]
    fn a_newer_signed_manifest_offers_this_systems_file() {
        let k = TestKey::new();
        let m = manifest("0.2.0", "v1");
        let d = evaluate(&keys(&k), "0.1.0", &mac(), &m, &k.sign(&m)).unwrap();
        assert!(matches!(d, Decision::Update(ref man, ref a) if man.version == "0.2.0" && a.url.ends_with("SCORMCraft.app.tar.gz")));
        // Same or older version: nothing to do.
        assert_eq!(evaluate(&keys(&k), "0.2.0", &mac(), &m, &k.sign(&m)).unwrap(), Decision::UpToDate);
        assert_eq!(evaluate(&keys(&k), "0.3.0", &mac(), &m, &k.sign(&m)).unwrap(), Decision::UpToDate);
    }

    #[test]
    fn an_unsigned_tampered_or_wrongly_signed_manifest_is_refused() {
        let (k, other) = (TestKey::new(), TestKey::new());
        let m = manifest("0.2.0", "v1");
        assert!(evaluate(&keys(&k), "0.1.0", &mac(), &m, &other.sign(&m)).is_err());
        assert!(evaluate(&keys(&k), "0.1.0", &mac(), &m, "").is_err());
        let sig = k.sign(&m);
        let tampered = manifest("9.9.9", "v1");
        assert!(evaluate(&keys(&k), "0.1.0", &mac(), &tampered, &sig).is_err());
        // Names a key this build doesn't carry.
        let m2 = manifest("0.2.0", "v7");
        assert!(evaluate(&keys(&k), "0.1.0", &mac(), &m2, &k.sign(&m2)).is_err());
    }

    #[test]
    fn the_placeholder_key_refuses_everything() {
        let k = TestKey::new();
        let placeholder = Keys::from_parts("placeholder", vec![("placeholder".into(), k.public())]);
        let m = manifest("0.2.0", "placeholder");
        let e = evaluate(&placeholder, "0.1.0", &mac(), &m, &k.sign(&m)).unwrap_err();
        assert!(e.contains("switched off"), "{e}");
        let u = Updater::with(std::env::temp_dir(), "0.1.0", placeholder, mac());
        assert!(matches!(u.state(), State::Disabled(_)));
        // Checking does nothing (and makes no request) while disabled.
        u.check();
        assert!(matches!(u.state(), State::Disabled(_)));
        assert!(u.restart_to_update().is_err());
    }

    #[test]
    fn a_deb_is_told_about_the_download_not_updated() {
        let k = TestKey::new();
        let deb = Platform::detect("linux", "x86_64", None, Some(Path::new("/usr/bin/scormcraft-studio")));
        let m = manifest("0.2.0", "v1");
        assert!(matches!(evaluate(&keys(&k), "0.1.0", &deb, &m, &k.sign(&m)).unwrap(), Decision::Notify(_)));
    }

    #[test]
    fn a_portable_copy_is_told_about_the_download_not_updated() {
        let k = TestKey::new();
        let portable = Platform { key: None, install: Install::Portable };
        let m = manifest("0.2.0", "v1");
        assert!(matches!(evaluate(&keys(&k), "0.1.0", &portable, &m, &k.sign(&m)).unwrap(), Decision::Notify(_)));
    }

    #[test]
    fn a_release_without_this_systems_file_is_an_error_not_an_install() {
        let k = TestKey::new();
        let m = manifest("0.2.0", "v1");
        let win = Platform::detect("windows", "x86_64", None, None);
        assert!(evaluate(&keys(&k), "0.1.0", &win, &m, &k.sign(&m)).unwrap_err().contains("no download for this system"));
    }
}
