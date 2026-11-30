//! Putting a verified update in place. Mac: stage the new `.app` beside the old
//! one, then swap by renaming, keeping the old bundle until the new one has
//! started. Linux AppImage: replace the file by renaming over it. Windows: run
//! the `.msi`. Nothing here runs unless the file already verified.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Why an update couldn't be put in place.
#[derive(Debug)]
pub enum InstallError {
    /// The folder holding the app can't be written (a mounted disk image, or
    /// an install the user can't change): people are pointed at the download instead.
    NotWritable(PathBuf),
    Failed(String),
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InstallError::NotWritable(p) => write!(f, "{} can't be changed", p.display()),
            InstallError::Failed(m) => f.write_str(m),
        }
    }
}

fn fail<T>(m: impl Into<String>) -> Result<T, InstallError> {
    Err(InstallError::Failed(m.into()))
}

/// Folders that start with these, beside the app, are leftovers of an update.
const STAGING_PREFIX: &str = ".SCORMCraft-update-";
const OLD_PREFIX: &str = ".SCORMCraft-old-";

/// `/x/SCORMCraft.app` for `/x/SCORMCraft.app/Contents/MacOS/SCORMCraft`.
pub fn bundle_from_exe(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    (macos.file_name()? == "MacOS" && contents.file_name()? == "Contents" && app.extension()? == "app").then(|| app.to_path_buf())
}

/// True if a file can be made in `dir` (a read-only disk image says no).
pub fn dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".scormcraft-write-test-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(probe);
    ok
}

/// Remove what an earlier update left beside the app. Run once the app is up,
/// which is what proves the new version started.
pub fn cleanup_leftovers(app_or_file: &Path) {
    let Some(dir) = app_or_file.parent() else { return };
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(STAGING_PREFIX) || name.starts_with(OLD_PREFIX) || (name.starts_with('.') && name.contains(".update-")) {
            let p = e.path();
            let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
        }
    }
}

// ---- macOS ------------------------------------------------------------------

/// Unpack the `.app.tar.gz` beside `bundle` and check it is this version of
/// the app. Returns the new bundle's path (not yet in place).
pub fn stage_macos(archive: &[u8], bundle: &Path, version: &str) -> Result<PathBuf, InstallError> {
    let parent = bundle.parent().ok_or_else(|| InstallError::Failed("the app has no folder".into()))?;
    if !dir_writable(parent) {
        return Err(InstallError::NotWritable(parent.to_path_buf()));
    }
    let stage = parent.join(format!("{STAGING_PREFIX}{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&stage);
    let result = (|| {
        std::fs::create_dir_all(&stage).map_err(|e| InstallError::Failed(format!("{}: {e}", stage.display())))?;
        let tgz = stage.join("update.tar.gz");
        std::fs::write(&tgz, archive).map_err(|e| InstallError::Failed(e.to_string()))?;
        let list = Command::new("tar").arg("-tzf").arg(&tgz).output().map_err(|e| InstallError::Failed(format!("tar: {e}")))?;
        if !list.status.success() {
            return fail("the update archive can't be read");
        }
        for entry in String::from_utf8_lossy(&list.stdout).lines() {
            let p = Path::new(entry);
            let inside = p.starts_with("SCORMCraft.app") && p.components().all(|c| matches!(c, std::path::Component::Normal(_)));
            if !inside || entry.chars().any(char::is_control) {
                return fail(format!("the update archive holds something unexpected ({entry:?})"));
            }
        }
        let out = stage.join("x");
        std::fs::create_dir(&out).map_err(|e| InstallError::Failed(e.to_string()))?;
        let untar = Command::new("tar").arg("-xzf").arg(&tgz).arg("-C").arg(&out).output().map_err(|e| InstallError::Failed(format!("tar: {e}")))?;
        if !untar.status.success() {
            return fail("the update archive can't be unpacked");
        }
        let app = out.join("SCORMCraft.app");
        let plist = std::fs::read_to_string(app.join("Contents/Info.plist")).map_err(|_| InstallError::Failed("the update has no Info.plist".into()))?;
        if !plist.contains(&format!("<string>{version}</string>")) {
            return fail(format!("the update isn't SCORMCraft {version}"));
        }
        if !app.join("Contents/MacOS").is_dir() {
            return fail("the update has no program in it");
        }
        let _ = std::fs::remove_file(&tgz);
        Ok(app)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&stage);
    }
    result
}

/// Replace `bundle` with `staged` by renaming, keeping the old one beside it
/// (until [`cleanup_leftovers`] removes it after the new one has started). If
/// the second rename fails the old app is put back. Returns where the old one went.
pub fn swap_bundle(bundle: &Path, staged: &Path) -> Result<PathBuf, InstallError> {
    let parent = bundle.parent().ok_or_else(|| InstallError::Failed("the app has no folder".into()))?;
    let old = parent.join(format!("{OLD_PREFIX}{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&old);
    std::fs::rename(bundle, &old).map_err(|e| InstallError::Failed(format!("couldn't move the old app aside: {e}")))?;
    if let Err(e) = std::fs::rename(staged, bundle) {
        let back = std::fs::rename(&old, bundle);
        return fail(format!("couldn't put the new app in place ({e}); the old app {}", if back.is_ok() { "was kept" } else { "is at a temporary name beside it" }));
    }
    // The staging folder (now empty of the app) isn't needed.
    if let Some(stage) = staged.parent().and_then(Path::parent) {
        if stage.file_name().is_some_and(|n| n.to_string_lossy().starts_with(STAGING_PREFIX)) {
            let _ = std::fs::remove_dir_all(stage);
        }
    }
    Ok(old)
}

/// Start the app at `bundle` again in a moment, once this process has quit.
pub fn relaunch_mac(bundle: &Path) -> Result<(), InstallError> {
    Command::new("/bin/sh").args(["-c", "sleep 1; exec /usr/bin/open -n \"$1\"", "sh"]).arg(bundle).spawn().map(|_| ()).map_err(|e| InstallError::Failed(format!("couldn't restart: {e}")))
}

// ---- Linux AppImage ---------------------------------------------------------

/// Write the new AppImage beside `target` (the file `$APPIMAGE` names).
pub fn stage_appimage(bytes: &[u8], target: &Path) -> Result<PathBuf, InstallError> {
    let parent = target.parent().ok_or_else(|| InstallError::Failed("the AppImage has no folder".into()))?;
    if !dir_writable(parent) {
        return Err(InstallError::NotWritable(parent.to_path_buf()));
    }
    if !bytes.starts_with(b"\x7fELF") {
        return fail("the update isn't a program");
    }
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let staged = parent.join(format!(".{name}.update-{}", std::process::id()));
    std::fs::write(&staged, bytes).map_err(|e| InstallError::Failed(format!("{}: {e}", staged.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755));
    }
    Ok(staged)
}

/// Replace the AppImage with the staged one in a single rename.
pub fn commit_appimage(staged: &Path, target: &Path) -> Result<(), InstallError> {
    std::fs::rename(staged, target).map_err(|e| InstallError::Failed(format!("couldn't replace {}: {e}", target.display())))
}

/// Run `path` again in a moment, once this process has quit.
pub fn relaunch_program(path: &Path) -> Result<(), InstallError> {
    Command::new("/bin/sh").args(["-c", "sleep 1; exec \"$1\"", "sh"]).arg(path).spawn().map(|_| ()).map_err(|e| InstallError::Failed(format!("couldn't restart: {e}")))
}

// ---- Windows ----------------------------------------------------------------

/// Save the `.msi` where it can be run from.
pub fn save_msi(bytes: &[u8], version: &str) -> Result<PathBuf, InstallError> {
    if !bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return fail("the update isn't an installer");
    }
    let dir = std::env::temp_dir().join(format!("scormcraft-update-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| InstallError::Failed(e.to_string()))?;
    let path = dir.join(format!("SCORMCraft-{version}.msi"));
    std::fs::write(&path, bytes).map_err(|e| InstallError::Failed(e.to_string()))?;
    Ok(path)
}

/// Run the installer once this process has quit (it can't replace a running program).
pub fn run_msi_after_exit(msi: &Path) -> Result<(), InstallError> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = format!("ping -n 3 127.0.0.1 >nul & msiexec /i \"{}\" /passive /norestart", msi.display());
        Command::new("cmd").args(["/C", &script]).creation_flags(CREATE_NO_WINDOW).spawn().map(|_| ()).map_err(|e| InstallError::Failed(format!("couldn't start the installer: {e}")))
    }
    #[cfg(not(windows))]
    {
        let _ = msi;
        fail("installers run on Windows only")
    }
}

// ---- opening the download page ---------------------------------------------

/// Open `url` in the person's browser (only ever our own download pages).
pub fn open_in_browser(url: &str) -> Result<(), InstallError> {
    if !(url.starts_with("https://tryscormcraft.com/") || crate::host::is_release_url(url)) {
        return fail("refusing to open an unexpected address");
    }
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("/usr/bin/open");
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let mut cmd = Command::new("xdg-open");
    cmd.arg(url).spawn().map(|_| ()).map_err(|e| InstallError::Failed(format!("couldn't open the browser: {e}")))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("scormcraft-install-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A dummy `SCORMCraft.app` (never the real one) with a marker file.
    pub(crate) fn dummy_app(dir: &Path, version: &str, marker: &str) -> PathBuf {
        let app = dir.join("SCORMCraft.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::write(app.join("Contents/Info.plist"), format!("<plist><dict><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>")).unwrap();
        std::fs::write(app.join("Contents/MacOS/SCORMCraft"), marker).unwrap();
        app
    }

    pub(crate) fn tar_gz(dir: &Path, app_parent: &Path) -> Vec<u8> {
        let out = dir.join("a.tar.gz");
        assert!(Command::new("tar").arg("-czf").arg(&out).arg("-C").arg(app_parent).arg("SCORMCraft.app").status().unwrap().success());
        std::fs::read(out).unwrap()
    }

    #[test]
    fn finds_the_bundle_from_the_program() {
        assert_eq!(bundle_from_exe(Path::new("/Applications/SCORMCraft.app/Contents/MacOS/SCORMCraft")), Some("/Applications/SCORMCraft.app".into()));
        assert_eq!(bundle_from_exe(Path::new("/src/target/debug/scormcraft-studio")), None);
        assert_eq!(bundle_from_exe(Path::new("/x/Contents/MacOS/p")), None);
    }

    #[test]
    fn stages_swaps_and_cleans_up() {
        let root = scratch("swap");
        let installed = root.join("apps");
        let new = root.join("new");
        std::fs::create_dir_all(&installed).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        let bundle = dummy_app(&installed, "0.1.0", "old program");
        dummy_app(&new, "0.1.1", "new program");
        let archive = tar_gz(&root, &new);

        let staged = stage_macos(&archive, &bundle, "0.1.1").unwrap();
        // Staged beside, the real app untouched so far.
        assert_eq!(std::fs::read_to_string(bundle.join("Contents/MacOS/SCORMCraft")).unwrap(), "old program");
        assert_eq!(staged.parent().unwrap().parent().unwrap().parent().unwrap(), installed);

        let old = swap_bundle(&bundle, &staged).unwrap();
        assert_eq!(std::fs::read_to_string(bundle.join("Contents/MacOS/SCORMCraft")).unwrap(), "new program");
        assert_eq!(std::fs::read_to_string(old.join("Contents/MacOS/SCORMCraft")).unwrap(), "old program", "the old app is kept until the new one starts");

        cleanup_leftovers(&bundle);
        assert!(!old.exists());
        let left: Vec<_> = std::fs::read_dir(&installed).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, vec![std::ffi::OsString::from("SCORMCraft.app")]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_update_of_the_wrong_version_is_not_staged() {
        let root = scratch("wrongver");
        let (installed, new) = (root.join("apps"), root.join("new"));
        std::fs::create_dir_all(&installed).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        let bundle = dummy_app(&installed, "0.1.0", "old");
        dummy_app(&new, "0.1.0", "same version as installed");
        let archive = tar_gz(&root, &new);
        assert!(matches!(stage_macos(&archive, &bundle, "0.1.1"), Err(InstallError::Failed(_))));
        // Nothing is left beside the app.
        assert_eq!(std::fs::read_dir(&installed).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_archive_with_other_paths_is_refused() {
        let root = scratch("badarchive");
        let installed = root.join("apps");
        std::fs::create_dir_all(&installed).unwrap();
        let bundle = dummy_app(&installed, "0.1.0", "old");
        std::fs::create_dir_all(root.join("evil")).unwrap();
        std::fs::write(root.join("evil/payload"), "x").unwrap();
        let out = root.join("evil.tar.gz");
        assert!(Command::new("tar").arg("-czf").arg(&out).arg("-C").arg(root.join("evil")).arg("payload").status().unwrap().success());
        assert!(matches!(stage_macos(&std::fs::read(&out).unwrap(), &bundle, "0.1.1"), Err(InstallError::Failed(m)) if m.contains("unexpected")));
        assert!(matches!(stage_macos(b"not an archive", &bundle, "0.1.1"), Err(InstallError::Failed(_))));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_read_only_place_is_reported_not_attempted() {
        use std::os::unix::fs::PermissionsExt;
        let root = scratch("readonly");
        let installed = root.join("apps");
        std::fs::create_dir_all(&installed).unwrap();
        let bundle = dummy_app(&installed, "0.1.0", "old");
        std::fs::set_permissions(&installed, std::fs::Permissions::from_mode(0o555)).unwrap();
        // (Running as root can write anywhere; then there is nothing to check.)
        let writable = dir_writable(&installed);
        let r = stage_macos(b"x", &bundle, "0.1.1");
        std::fs::set_permissions(&installed, std::fs::Permissions::from_mode(0o755)).unwrap();
        if !writable {
            assert!(matches!(r, Err(InstallError::NotWritable(_))));
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_failed_swap_keeps_the_old_app() {
        let root = scratch("rollback");
        let installed = root.join("apps");
        std::fs::create_dir_all(&installed).unwrap();
        let bundle = dummy_app(&installed, "0.1.0", "old program");
        let missing = root.join("nothing/SCORMCraft.app");
        assert!(swap_bundle(&bundle, &missing).is_err());
        assert_eq!(std::fs::read_to_string(bundle.join("Contents/MacOS/SCORMCraft")).unwrap(), "old program");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_appimage_is_replaced_in_one_rename() {
        let root = scratch("appimage");
        let target = root.join("SCORMCraft.AppImage");
        std::fs::write(&target, b"\x7fELF old").unwrap();
        assert!(stage_appimage(b"#!/bin/sh", &target).is_err());
        let staged = stage_appimage(b"\x7fELF new", &target).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"\x7fELF old");
        commit_appimage(&staged, &target).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"\x7fELF new");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&target).unwrap().permissions().mode() & 0o111, 0o111);
        cleanup_leftovers(&target);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn msi_must_look_like_an_installer_and_the_browser_only_opens_our_pages() {
        assert!(save_msi(b"MZ not an installer", "1.0.0").is_err());
        assert!(open_in_browser("https://evil.example/").is_err());
        assert!(open_in_browser("file:///etc/passwd").is_err());
    }
}
