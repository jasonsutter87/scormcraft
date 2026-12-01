//! The data folder is for its owner only: folders `0700`, files `0600` (Unix).
//! Made that way when the app creates them, and tightened on every start for
//! installs made before. Windows keeps the per-user ACLs of `%APPDATA%`.

use std::path::Path;

/// What [`tighten`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Folders and files below (and the folder itself) were set to owner-only.
    Tightened,
    /// The folder isn't owned by this user, so it was left alone.
    NotOurs,
    /// Nothing to do on this system.
    Skipped,
}

/// Create `dir` (and any missing parents) readable by its owner only.
pub fn create_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(dir)
    }
}

/// Create an empty file readable by its owner only, if it doesn't exist yet
/// (for the database, whose `-wal` and `-shm` files SQLite then makes with the same mode).
pub fn create_file(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let _ = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path);
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Make `data` and everything in it owner-only, unless it belongs to someone
/// else (a folder chosen with `SCORMCRAFT_DATA_DIR` may): then nothing is changed
/// and a line says so. Symbolic links are never followed or changed.
pub fn tighten(data: &Path) -> Outcome {
    tighten_as(data, scormcraft_updater::install::current_uid())
}

#[cfg(unix)]
fn tighten_as(data: &Path, uid: Option<u32>) -> Outcome {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    fn walk(dir: &Path, uid: u32) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let p = e.path();
            // symlink_metadata: a link is neither followed nor changed.
            let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
            if m.file_type().is_symlink() || m.uid() != uid {
                continue;
            }
            if m.is_dir() {
                set(&p, 0o700, &m);
                walk(&p, uid);
            } else if m.is_file() {
                set(&p, 0o600, &m);
            }
        }
    }
    fn set(p: &Path, mode: u32, m: &std::fs::Metadata) {
        if m.permissions().mode() & 0o777 != mode {
            if let Err(e) = std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)) {
                eprintln!("scormcraft: couldn't make {} private: {e}", p.display());
            }
        }
    }
    let Ok(top) = std::fs::metadata(data) else { return Outcome::Skipped };
    if !top.is_dir() {
        return Outcome::Skipped;
    }
    match uid {
        Some(u) if top.uid() == u => {
            set(data, 0o700, &top);
            walk(data, u);
            Outcome::Tightened
        }
        _ => {
            eprintln!("scormcraft: {} isn't owned by this user, so its permissions are left as they are", data.display());
            Outcome::NotOurs
        }
    }
}

#[cfg(not(unix))]
fn tighten_as(_data: &Path, _uid: Option<u32>) -> Outcome {
    Outcome::Skipped
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("scormcraft-private-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn mode(p: &Path) -> u32 {
        std::fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    fn open_up(p: &Path, m: u32) {
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
    }

    #[test]
    fn new_folders_and_files_are_private() {
        let root = scratch("create");
        let dir = root.join("data/media");
        create_dir(&dir).unwrap();
        assert_eq!(mode(&root.join("data")), 0o700);
        assert_eq!(mode(&dir), 0o700);
        let db = root.join("data/scormcraft.db");
        create_file(&db);
        assert_eq!(mode(&db), 0o600);
        // an existing file isn't touched, nor emptied
        std::fs::write(&db, b"rows").unwrap();
        create_file(&db);
        assert_eq!(std::fs::read(&db).unwrap(), b"rows");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_existing_install_is_tightened_on_start() {
        let root = scratch("tighten");
        let data = root.join("data");
        std::fs::create_dir_all(data.join("media/a")).unwrap();
        std::fs::create_dir_all(data.join("webview/x")).unwrap();
        let files = ["scormcraft.db", "scormcraft.db-wal", "scormcraft.db-shm", "session", "media/a/clip.mp3", "webview/x/data"];
        for f in files {
            std::fs::write(data.join(f), b"x").unwrap();
            open_up(&data.join(f), 0o644);
        }
        for d in ["", "media", "media/a", "webview", "webview/x"] {
            open_up(&data.join(d), 0o755);
        }
        // A link out of the folder must not be followed.
        let outside = root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("shared.txt"), b"s").unwrap();
        open_up(&outside.join("shared.txt"), 0o644);
        open_up(&outside, 0o755);
        symlink(&outside, data.join("link")).unwrap();
        symlink(outside.join("shared.txt"), data.join("filelink")).unwrap();

        assert_eq!(tighten(&data), Outcome::Tightened);

        for d in ["", "media", "media/a", "webview", "webview/x"] {
            assert_eq!(mode(&data.join(d)), 0o700, "folder {d:?}");
        }
        for f in files {
            assert_eq!(mode(&data.join(f)), 0o600, "{f}");
        }
        assert_eq!(mode(&outside), 0o755, "a symlinked folder was changed");
        assert_eq!(mode(&outside.join("shared.txt")), 0o644, "a symlinked file was changed");
        // Running again changes nothing and loses nothing.
        assert_eq!(tighten(&data), Outcome::Tightened);
        assert_eq!(std::fs::read(data.join("scormcraft.db")).unwrap(), b"x");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_folder_that_isnt_ours_is_left_alone() {
        let root = scratch("notours");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("f"), b"x").unwrap();
        open_up(&data, 0o755);
        open_up(&data.join("f"), 0o644);
        let ours = scormcraft_updater::install::current_uid().expect("uid");
        assert_eq!(tighten_as(&data, Some(ours.wrapping_add(1))), Outcome::NotOurs);
        assert_eq!(tighten_as(&data, None), Outcome::NotOurs);
        assert_eq!((mode(&data), mode(&data.join("f"))), (0o755, 0o644));
        // and a path that doesn't exist (or isn't a folder) is skipped quietly
        assert_eq!(tighten(&root.join("nothing")), Outcome::Skipped);
        assert_eq!(tighten(&data.join("f")), Outcome::Skipped);
        let _ = std::fs::remove_dir_all(root);
    }
}
