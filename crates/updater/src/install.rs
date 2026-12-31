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
    // Never through a link someone else put there: the folder may be shared.
    let _ = std::fs::remove_file(&probe);
    let ok = new_file(&probe, b"").is_ok();
    let _ = std::fs::remove_file(probe);
    ok
}

/// Write a file that isn't there yet.
fn new_file(path: &Path, bytes: &[u8]) -> std::io::Result<std::fs::File> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    Ok(file)
}

/// Make a folder that isn't there yet, for this user alone.
fn new_private_dir(path: &Path) -> std::io::Result<()> {
    #[allow(unused_mut)]
    let mut dir = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
    dir.create(path)
}

/// The effective user id of this process, learned without `unsafe` or extra
/// crates from the owner of a file we create in the temp folder. `None` when
/// that can't be done (and on non-Unix systems).
#[cfg(unix)]
pub fn current_uid() -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    use std::sync::atomic::{AtomicU32, Ordering};
    // A name of its own for each call: two threads sharing one would each see
    // the other's file, and the one that lost would learn nothing.
    static CALLS: AtomicU32 = AtomicU32::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let probe = std::env::temp_dir().join(format!(".scormcraft-uid-{}-{call}", std::process::id()));
    let _ = std::fs::remove_file(&probe);
    let meta = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).and_then(|f| f.metadata());
    let _ = std::fs::remove_file(&probe);
    meta.ok().map(|m| m.uid())
}

#[cfg(not(unix))]
pub fn current_uid() -> Option<u32> {
    None
}

/// Is a process with this id running? (`kill -0`; if that can't be asked, no.)
fn process_running(pid: u32) -> bool {
    #[cfg(unix)]
    {
        Command::new("kill").arg("-0").arg(pid.to_string()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

/// What kind of entry a name is, if it is exactly one this updater makes: a
/// staging or old-app folder (`.SCORMCraft-update-<pid>`, `.SCORMCraft-old-<pid>`)
/// or a staged AppImage (`.<the AppImage's own file name>.update-<pid>`), with
/// the process id that made it. Nothing else matches, whatever it contains.
fn leftover_kind(name: &str, own_file_name: &str) -> Option<(u32, bool)> {
    fn pid(s: &str) -> Option<u32> {
        (!s.is_empty() && s.len() <= 10 && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().ok()).flatten()
    }
    if let Some(rest) = name.strip_prefix(STAGING_PREFIX).or_else(|| name.strip_prefix(OLD_PREFIX)) {
        return pid(rest).map(|p| (p, true));
    }
    let rest = name.strip_prefix('.')?.strip_prefix(own_file_name)?.strip_prefix(".update-")?;
    pid(rest).map(|p| (p, false))
}

/// Remove what an earlier update left beside the app. Run once the app is up,
/// which is what proves the new version started. Only the exact names this
/// updater makes are touched, and only when the entry really is a folder (or a
/// plain file, for a staged AppImage), is not a symbolic link, belongs to this
/// user, and was made by a process that is no longer running.
pub fn cleanup_leftovers(app_or_file: &Path) {
    let Some(dir) = app_or_file.parent() else { return };
    let own = app_or_file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let uid = current_uid();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some((pid, is_dir)) = leftover_kind(&name, &own) else { continue };
        let p = e.path();
        // symlink_metadata: a link is never followed (or removed: it isn't ours).
        let Ok(meta) = std::fs::symlink_metadata(&p) else { continue };
        let right_type = if is_dir { meta.is_dir() } else { meta.is_file() };
        if !right_type || meta.file_type().is_symlink() || !owned_by(&meta, uid) {
            continue;
        }
        if pid != std::process::id() && process_running(pid) {
            continue;
        }
        let _ = if is_dir { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
    }
}

#[cfg(unix)]
fn owned_by(meta: &std::fs::Metadata, uid: Option<u32>) -> bool {
    use std::os::unix::fs::MetadataExt;
    uid.is_some_and(|u| meta.uid() == u)
}

#[cfg(not(unix))]
fn owned_by(_meta: &std::fs::Metadata, _uid: Option<u32>) -> bool {
    true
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
        new_private_dir(&stage).map_err(|e| InstallError::Failed(format!("{}: {e}", stage.display())))?;
        let tgz = stage.join("update.tar.gz");
        new_file(&tgz, archive).map_err(|e| InstallError::Failed(e.to_string()))?;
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
    let _ = std::fs::remove_file(&staged);
    let _file = new_file(&staged, bytes).map_err(|e| InstallError::Failed(format!("{}: {e}", staged.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = _file.set_permissions(std::fs::Permissions::from_mode(0o755));
    }
    Ok(staged)
}

/// Replace the AppImage with the staged one in a single rename.
pub fn commit_appimage(staged: &Path, target: &Path) -> Result<(), InstallError> {
    std::fs::rename(staged, target).map_err(|e| InstallError::Failed(format!("couldn't replace {}: {e}", target.display())))
}

/// Run `path` again in a moment, once this process has quit.
pub fn relaunch_program(path: &Path) -> Result<(), InstallError> {
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", "sleep 1; exec \"$1\"", "sh"]).arg(path);
    outside_appimage(&mut cmd).spawn().map(|_| ()).map_err(|e| InstallError::Failed(format!("couldn't restart: {e}")))
}

/// Start `cmd` without what `AppRun` (scripts/appimage-parts.sh) set for the
/// studio alone: its folder inside the AppImage, and where its plug-ins are.
fn outside_appimage(cmd: &mut Command) -> &mut Command {
    if cfg!(target_os = "linux") && std::env::var_os("APPIMAGE").is_some() {
        cmd.current_dir("/");
        for name in ["GST_PLUGIN_PATH_1_0", "GST_PLUGIN_SCANNER_1_0", "GST_REGISTRY_1_0", "GIO_EXTRA_MODULES"] {
            cmd.env_remove(name);
        }
    }
    cmd
}

// ---- Windows ----------------------------------------------------------------

/// Save the `.msi` where it can be run from.
pub fn save_msi(bytes: &[u8], version: &str) -> Result<PathBuf, InstallError> {
    save_installer(bytes, version, &[0xD0, 0xCF, 0x11, 0xE0], "msi")
}

/// Save the setup `.exe` where it can be run from.
pub fn save_setup(bytes: &[u8], version: &str) -> Result<PathBuf, InstallError> {
    save_installer(bytes, version, b"MZ", "exe")
}

/// The version only has to be one that is safe to put in a file name; the file
/// itself gets a fixed name. `magic` is how a file of its kind starts.
fn save_installer(bytes: &[u8], version: &str, magic: &[u8], extension: &str) -> Result<PathBuf, InstallError> {
    if !crate::version::is_plain_version(version) {
        return fail("the update's version isn't a plain version number");
    }
    if !bytes.starts_with(magic) {
        return fail("the update isn't an installer");
    }
    let dir = std::env::temp_dir().join(format!("scormcraft-update-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| InstallError::Failed(e.to_string()))?;
    let path = dir.join(format!("SCORMCraft-{version}.{extension}"));
    std::fs::write(&path, bytes).map_err(|e| InstallError::Failed(e.to_string()))?;
    Ok(path)
}

/// The arguments `msiexec` is started with: one argument each, never joined
/// into a command line by us (Windows quotes the path when it needs to).
pub fn msiexec_args(msi: &Path) -> Vec<std::ffi::OsString> {
    vec!["/i".into(), msi.as_os_str().to_owned(), "/passive".into(), "/norestart".into()]
}

/// Run the installer (it carries on once this process has quit; Windows
/// Installer closes or waits for the running program itself). No shell is
/// involved: `msiexec` is started directly, by its full path.
pub fn run_msi_after_exit(msi: &Path) -> Result<(), InstallError> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        Command::new(root.join(r"System32\msiexec.exe")).args(msiexec_args(msi)).creation_flags(CREATE_NO_WINDOW).spawn().map(|_| ()).map_err(|e| InstallError::Failed(format!("couldn't start the installer: {e}")))
    }
    #[cfg(not(windows))]
    {
        let _ = msi;
        fail("installers run on Windows only")
    }
}

/// Run the setup `.exe` with no questions. It waits for this process to quit,
/// replaces the program and starts it again (apps/studio/windows/setup.nsi).
pub fn run_setup_after_exit(setup: &Path) -> Result<(), InstallError> {
    #[cfg(windows)]
    {
        Command::new(setup).args(["/S", "/UPDATE"]).spawn().map(|_| ()).map_err(|e| InstallError::Failed(format!("couldn't start the installer: {e}")))
    }
    #[cfg(not(windows))]
    {
        let _ = setup;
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
    outside_appimage(cmd.arg(url)).spawn().map(|_| ()).map_err(|e| InstallError::Failed(format!("couldn't open the browser: {e}")))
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

    #[cfg(unix)]
    #[test]
    fn every_thread_learns_the_user_id() {
        let ask = || (0..200).all(|_| current_uid().is_some());
        let threads: Vec<_> = (0..8).map(|_| std::thread::spawn(ask)).collect();
        assert!(threads.into_iter().all(|t| t.join().unwrap()));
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
    fn nothing_is_written_through_a_planted_link() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let root = scratch("planted");
        let (apps, theirs) = (root.join("apps"), root.join("mine"));
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(&theirs, "keep").unwrap();
        let pid = std::process::id();
        let target = apps.join("SCORMCraft.AppImage");
        std::fs::write(&target, b"\x7fELF old").unwrap();
        for name in [format!(".scormcraft-write-test-{pid}"), format!(".SCORMCraft.AppImage.update-{pid}")] {
            symlink(&theirs, apps.join(name)).unwrap();
        }
        let staged = stage_appimage(b"\x7fELF new", &target).unwrap();
        assert!(!std::fs::symlink_metadata(&staged).unwrap().is_symlink());
        assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "keep");
        // The Mac app is unpacked where only this user can reach it.
        let dir = apps.join("stage");
        new_private_dir(&dir).unwrap();
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        assert!(new_private_dir(&dir).is_err(), "never one that was there");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn cleanup_removes_only_what_this_updater_made() {
        use std::os::unix::fs::symlink;
        let root = scratch("decoys");
        let app = root.join("SCORMCraft.AppImage");
        std::fs::write(&app, b"\x7fELF").unwrap();
        // Decoys: other programs' hidden files and folders, and look-alikes of our names.
        let decoy_files = [".zsh_history.update-bak", ".myapp.update-123", ".Other-Updater.update-stage", ".SCORMCraft.AppImage.update-", ".SCORMCraft.AppImage.update-12x", ".SCORMCraft.AppImage.update-12.bak", ".SCORMCraft-update-", ".SCORMCraft-update-1x", ".SCORMCraft-old-abc", "SCORMCraft-update-1", ".gitconfig", "keep.txt"];
        for f in decoy_files {
            std::fs::write(root.join(f), b"keep").unwrap();
        }
        let decoy_dir = root.join(".Other-Updater.update-stage-dir");
        std::fs::create_dir_all(decoy_dir.join("work")).unwrap();
        // A folder with our file-name pattern (wrong type) and a file with our folder pattern.
        std::fs::create_dir(root.join(".SCORMCraft.AppImage.update-999999")).unwrap();
        std::fs::write(root.join(".SCORMCraft-old-999998"), b"a file, not a folder").unwrap();
        // A symlink with our exact name must not be followed (or removed).
        let outside = root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("precious"), b"x").unwrap();
        symlink(&outside, root.join(".SCORMCraft-update-999997")).unwrap();
        symlink(outside.join("precious"), root.join(".SCORMCraft.AppImage.update-999996")).unwrap();
        // What we do make (a pid nothing is running as, and our own).
        let ours = [".SCORMCraft-update-999995", ".SCORMCraft-old-999994"];
        for d in ours {
            std::fs::create_dir_all(root.join(d).join("x")).unwrap();
            std::fs::write(root.join(d).join("x/file"), b"y").unwrap();
        }
        std::fs::write(root.join(".SCORMCraft.AppImage.update-999993"), b"\x7fELF").unwrap();
        let mine = format!(".SCORMCraft.AppImage.update-{}", std::process::id());
        std::fs::write(root.join(&mine), b"\x7fELF").unwrap();

        cleanup_leftovers(&app);

        for f in decoy_files {
            assert!(root.join(f).exists(), "{f} was deleted");
        }
        assert!(decoy_dir.join("work").exists());
        assert!(root.join(".SCORMCraft.AppImage.update-999999").is_dir());
        assert!(root.join(".SCORMCraft-old-999998").is_file());
        assert!(outside.join("precious").exists(), "a symlink was followed");
        assert!(std::fs::symlink_metadata(root.join(".SCORMCraft-update-999997")).is_ok());
        assert!(std::fs::symlink_metadata(root.join(".SCORMCraft.AppImage.update-999996")).is_ok());
        for d in ours {
            assert!(!root.join(d).exists(), "{d} should have been removed");
        }
        assert!(!root.join(".SCORMCraft.AppImage.update-999993").exists());
        assert!(!root.join(&mine).exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_leftover_of_a_running_process_is_kept() {
        let root = scratch("running");
        let app = root.join("SCORMCraft.AppImage");
        std::fs::write(&app, b"\x7fELF").unwrap();
        // A real, running process other than us: a sleeping child.
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        let staged = root.join(format!(".SCORMCraft.AppImage.update-{}", child.id()));
        std::fs::write(&staged, b"\x7fELF").unwrap();
        cleanup_leftovers(&app);
        assert!(staged.exists(), "another running updater's file was removed");
        child.kill().unwrap();
        child.wait().unwrap();
        cleanup_leftovers(&app);
        assert!(!staged.exists(), "its leftover should go once it has ended");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn leftover_names_are_matched_exactly() {
        assert_eq!(leftover_kind(".SCORMCraft-update-42", "x"), Some((42, true)));
        assert_eq!(leftover_kind(".SCORMCraft-old-42", "x"), Some((42, true)));
        assert_eq!(leftover_kind(".App.AppImage.update-7", "App.AppImage"), Some((7, false)));
        for bad in [".SCORMCraft-update-", ".SCORMCraft-update-4 2", ".SCORMCraft-update-4/", ".SCORMCraft-update-99999999999", ".Other.AppImage.update-7", "..App.AppImage.update-7", ".x.update-7"] {
            assert_eq!(leftover_kind(bad, "App.AppImage"), None, "{bad}");
        }
    }

    #[test]
    fn the_msi_is_run_without_a_shell_and_the_version_must_be_plain() {
        let msi = Path::new(r"C:\Users\Some One\AppData\Local\Temp\scormcraft-update-1\SCORMCraft-0.2.0.msi");
        let args = msiexec_args(msi);
        // One argument each: the path is a single argument (quoted by the OS when it has spaces), never pasted into a command line.
        assert_eq!(args.len(), 4);
        assert_eq!(args[0], "/i");
        assert_eq!(args[1], msi.as_os_str());
        assert!(!args.iter().any(|a| a == "/C" || a.to_string_lossy().contains('&')));
        for bad in ["0.2.0+build", "0.2.0+..\\..\\x", "0.2.0\" & calc", "0.2.0 /x", "../0.2.0"] {
            assert!(matches!(save_msi(&[0xD0, 0xCF, 0x11, 0xE0], bad), Err(InstallError::Failed(m)) if m.contains("plain version")), "{bad}");
        }
    }

    #[test]
    fn msi_must_look_like_an_installer_and_the_browser_only_opens_our_pages() {
        assert!(save_msi(b"MZ not an installer", "1.0.0").is_err());
        assert!(save_setup(&[0xD0, 0xCF, 0x11, 0xE0], "1.0.0").is_err());
        assert!(save_setup(b"MZ", "../1.0.0").is_err());
        assert!(open_in_browser("https://evil.example/").is_err());
        assert!(open_in_browser("file:///etc/passwd").is_err());
    }
}
