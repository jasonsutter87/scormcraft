//! Compatibility with the product's old name.
//!
//! SCORMCraft used to be called Podium, and its settings were `PODIUM_*`
//! environment variables. [`adopt_legacy_env`] lets those keep working.

/// For every `PODIUM_X` variable that is set while `SCORMCRAFT_X` is not,
/// set `SCORMCRAFT_X` to the same value. The new name always wins. Call it
/// first thing in `main`, before the program reads its settings and before
/// it starts other threads.
pub fn adopt_legacy_env() {
    let old: Vec<(String, std::ffi::OsString)> = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v)))
        .filter(|(k, _)| k.starts_with("PODIUM_"))
        .collect();
    for (key, value) in old {
        let new = format!("SCORMCRAFT_{}", &key["PODIUM_".len()..]);
        if std::env::var_os(&new).is_none() {
            std::env::set_var(new, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_names_fill_in_missing_new_ones() {
        std::env::set_var("PODIUM_COMPAT_TEST_A", "old");
        std::env::set_var("PODIUM_COMPAT_TEST_B", "old");
        std::env::set_var("SCORMCRAFT_COMPAT_TEST_B", "new");
        adopt_legacy_env();
        assert_eq!(std::env::var("SCORMCRAFT_COMPAT_TEST_A").unwrap(), "old");
        assert_eq!(std::env::var("SCORMCRAFT_COMPAT_TEST_B").unwrap(), "new");
    }
}
