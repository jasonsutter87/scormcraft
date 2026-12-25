//! Which build this is, and so which update file fits and how it is installed.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Install {
    /// A Mac `.app` bundle at this path: replaced on restart.
    MacApp(PathBuf),
    /// A Windows install: the `.msi` is run on restart.
    Windows,
    /// Installed for one person by the setup `.exe`: the new one is run on restart.
    WindowsSetup,
    /// The Windows `.zip`, unpacked anywhere: never touched; people are pointed at the download.
    Portable,
    /// A Linux AppImage at this path: replaced on restart.
    AppImage(PathBuf),
    /// A package-manager install (.deb): never touched; people are pointed at the download.
    Package,
    /// Anything else (a development build, an unsupported system): no updates.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Platform {
    /// The manifest's key for this system, e.g. `darwin-aarch64`.
    pub key: Option<&'static str>,
    pub install: Install,
}

impl Platform {
    /// This running program.
    pub fn current() -> Platform {
        let exe = std::env::current_exe().ok();
        Platform::detect(std::env::consts::OS, std::env::consts::ARCH, std::env::var("APPIMAGE").ok().as_deref(), exe.as_deref())
    }

    /// The decision, from facts (so it can be tested for every system).
    pub fn detect(os: &str, arch: &str, appimage: Option<&str>, exe: Option<&Path>) -> Platform {
        match (os, arch) {
            ("macos", "aarch64" | "x86_64") => {
                let key = if arch == "aarch64" { "darwin-aarch64" } else { "darwin-x86_64" };
                match exe.and_then(crate::install::bundle_from_exe) {
                    Some(app) => Platform { key: Some(key), install: Install::MacApp(app) },
                    None => Platform { key: Some(key), install: Install::Other },
                }
            }
            ("windows", "x86_64") => {
                // The zip has a note beside the program, and the setup `.exe` its uninstaller. The `.msi` has neither.
                let beside = |name: &str| exe.and_then(Path::parent).is_some_and(|d| d.join(name).is_file());
                if beside("PORTABLE.txt") {
                    Platform { key: None, install: Install::Portable }
                } else if beside("uninstall.exe") {
                    Platform { key: Some("windows-x86_64-setup"), install: Install::WindowsSetup }
                } else {
                    Platform { key: Some("windows-x86_64"), install: Install::Windows }
                }
            }
            ("linux", "x86_64") => match appimage.filter(|a| !a.is_empty()) {
                Some(path) => Platform { key: Some("linux-x86_64-appimage"), install: Install::AppImage(PathBuf::from(path)) },
                // Installed by a package (.deb under /usr or /opt): the package manager owns the files.
                None if exe.is_some_and(|e| e.starts_with("/usr") || e.starts_with("/opt")) => Platform { key: None, install: Install::Package },
                None => Platform { key: None, install: Install::Other },
            },
            _ => Platform { key: None, install: Install::Other },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deb_install_is_a_package_and_is_never_replaced() {
        let p = Platform::detect("linux", "x86_64", None, Some(Path::new("/usr/bin/scormcraft-studio")));
        assert_eq!(p, Platform { key: None, install: Install::Package });
        assert_eq!(Platform::detect("linux", "x86_64", Some(""), Some(Path::new("/opt/SCORMCraft/bin/scormcraft"))).install, Install::Package);
    }

    #[test]
    fn an_appimage_is_found_by_its_environment() {
        let p = Platform::detect("linux", "x86_64", Some("/home/a/SCORMCraft.AppImage"), Some(Path::new("/tmp/.mount_x/usr/bin/scormcraft-studio")));
        assert_eq!(p.install, Install::AppImage("/home/a/SCORMCraft.AppImage".into()));
        assert_eq!(p.key, Some("linux-x86_64-appimage"));
    }

    #[test]
    fn a_development_build_is_left_alone() {
        assert_eq!(Platform::detect("linux", "x86_64", None, Some(Path::new("/home/a/src/target/debug/scormcraft-studio"))).install, Install::Other);
        assert_eq!(Platform::detect("macos", "aarch64", None, Some(Path::new("/Users/a/src/target/debug/scormcraft-studio"))).install, Install::Other);
        assert_eq!(Platform::detect("freebsd", "x86_64", None, None).install, Install::Other);
        assert_eq!(Platform::detect("linux", "aarch64", None, Some(Path::new("/usr/bin/x"))).install, Install::Other);
    }

    #[test]
    fn each_kind_of_windows_copy_is_told_apart() {
        let dir = std::env::temp_dir().join(format!("scormcraft-kinds-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("SCORMCraft.exe");
        let kind = || Platform::detect("windows", "x86_64", None, Some(&exe));
        assert_eq!(kind(), Platform { key: Some("windows-x86_64"), install: Install::Windows });
        std::fs::write(dir.join("uninstall.exe"), b"").unwrap();
        assert_eq!(kind(), Platform { key: Some("windows-x86_64-setup"), install: Install::WindowsSetup });
        // Portable wins: such a copy is never installed over.
        std::fs::write(dir.join("PORTABLE.txt"), b"").unwrap();
        assert_eq!(kind(), Platform { key: None, install: Install::Portable });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_mac_app_and_windows_are_recognised() {
        let p = Platform::detect("macos", "aarch64", None, Some(Path::new("/Applications/SCORMCraft.app/Contents/MacOS/SCORMCraft")));
        assert_eq!((p.key, p.install), (Some("darwin-aarch64"), Install::MacApp("/Applications/SCORMCraft.app".into())));
        assert_eq!(Platform::detect("macos", "x86_64", None, Some(Path::new("/Applications/SCORMCraft.app/Contents/MacOS/SCORMCraft"))).key, Some("darwin-x86_64"));
        assert_eq!(Platform::detect("windows", "x86_64", None, None).key, Some("windows-x86_64"));
    }
}
