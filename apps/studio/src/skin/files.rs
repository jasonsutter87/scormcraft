//! `.scormskin` files on disk, in the Mac app: your own skins are kept in
//! `~/Documents/SCORMCraft/Skins` where you can copy them to someone else.
//! The web studio has no folder; it downloads and uploads instead.

use super::{parse, Skin, MAX_FILE};

/// How many files are read from the folder.
const MAX_FILES: usize = 48;

/// The skins folder (`SCORMCRAFT_SKINS_DIR` overrides it, for tests).
#[cfg(feature = "desktop")]
pub fn dir() -> Option<std::path::PathBuf> {
    if let Some(d) = std::env::var_os("SCORMCRAFT_SKINS_DIR") {
        return Some(d.into());
    }
    std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Documents/SCORMCraft/Skins"))
}

#[cfg(feature = "desktop")]
/// A safe file name for a skin: letters, digits and hyphens only.
pub fn file_name(skin: &Skin) -> String {
    let slug: String = skin.id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(48).collect();
    format!("{}.scormskin", if slug.is_empty() { "skin".into() } else { slug })
}

/// The skins in the folder; files that aren't valid skins are skipped.
#[cfg(feature = "desktop")]
pub async fn list() -> Vec<Skin> {
    dir().map(|d| read_dir(&d)).unwrap_or_default()
}

#[cfg(feature = "desktop")]
fn read_dir(dir: &std::path::Path) -> Vec<Skin> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "scormskin")).collect();
    paths.sort();
    let mut out = Vec::new();
    for p in paths.into_iter().take(MAX_FILES) {
        // A file that isn't a regular small file is not read.
        let ok = std::fs::symlink_metadata(&p).map(|m| m.is_file() && m.len() as usize <= MAX_FILE).unwrap_or(false);
        if !ok {
            continue;
        }
        if let Some(parsed) = std::fs::read_to_string(&p).ok().and_then(|t| parse(&t).ok()) {
            out.push(parsed.skin);
        }
    }
    out
}

#[cfg(not(feature = "desktop"))]
pub async fn list() -> Vec<Skin> {
    let _ = (MAX_FILES, MAX_FILE);
    let _ = parse;
    Vec::new()
}

/// Write `skin` into the folder; whether it was written.
#[cfg(feature = "desktop")]
pub fn save(skin: &Skin) -> bool {
    let Some(dir) = dir() else { return false };
    std::fs::create_dir_all(&dir).is_ok() && std::fs::write(dir.join(file_name(skin)), skin.to_file()).is_ok()
}

#[cfg(not(feature = "desktop"))]
pub fn save(_skin: &Skin) -> bool {
    false
}

/// Remove `skin`'s file from the folder.
#[cfg(feature = "desktop")]
pub fn remove(skin: &Skin) {
    if let Some(dir) = dir() {
        let _ = std::fs::remove_file(dir.join(file_name(skin)));
    }
}

#[cfg(not(feature = "desktop"))]
pub fn remove(_skin: &Skin) {}

#[cfg(all(test, feature = "desktop"))]
mod tests {
    use super::*;

    #[test]
    fn the_folder_holds_skins_and_ignores_the_rest() {
        let dir = std::env::temp_dir().join(format!("scormskins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut mine = super::super::classic();
        mine.name = "Mine".into();
        mine.id = super::super::user_id("Mine");
        std::fs::write(dir.join(file_name(&mine)), mine.to_file()).unwrap();
        std::fs::write(dir.join("junk.scormskin"), "not json").unwrap();
        std::fs::write(dir.join("huge.scormskin"), "x".repeat(MAX_FILE + 1)).unwrap();
        std::fs::write(dir.join("notes.txt"), mine.to_file()).unwrap();
        let found = read_dir(&dir);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Mine");
        assert_eq!(file_name(&mine), "user-mine.scormskin");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
