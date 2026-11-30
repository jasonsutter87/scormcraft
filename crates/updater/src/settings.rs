//! The one setting: whether to check for updates by itself (on unless turned off).

use std::path::Path;

const FILE: &str = "update-settings.json";

pub fn auto_update(dir: &Path) -> bool {
    std::fs::read(dir.join(FILE)).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).and_then(|v| v.get("auto_update")?.as_bool()).unwrap_or(true)
}

pub fn set_auto_update(dir: &Path, on: bool) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, serde_json::json!({ "auto_update": on }).to_string())?;
    std::fs::rename(tmp, dir.join(FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_by_default_and_remembers_off() {
        let dir = std::env::temp_dir().join(format!("scormcraft-upd-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(auto_update(&dir));
        set_auto_update(&dir, false).unwrap();
        assert!(!auto_update(&dir));
        set_auto_update(&dir, true).unwrap();
        assert!(auto_update(&dir));
        std::fs::write(dir.join(FILE), "garbage").unwrap();
        assert!(auto_update(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
