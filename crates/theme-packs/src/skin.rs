//! A player skin in a `.scormcraftplayerskin` zip: `skin.json`, its pictures and
//! sound in `media/`, and its fonts in `fonts/`. See `docs/player-skins.md`.

use scormcraft_core::schema::{is_pack_id, FontEntry, Skin};
use scormcraft_core::{Validate, Validator};
use serde::{Deserialize, Serialize};

use crate::pack::{check_fonts, parse_version, PackFormatError};

/// What `skin.json` holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SkinPack {
    /// The format version: always `1`.
    pub scormcraft_player_skin: u32,
    /// `[a-z0-9-]{1,64}`.
    pub id: String,
    /// `major.minor.patch`.
    pub version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub skin: Skin,
    /// Fonts the displays use. A course that takes the skin gets them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<FontEntry>,
}

impl SkinPack {
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a skin serializes")
    }

    pub fn from_json(json: &str) -> Result<Self, PackFormatError> {
        let de = &mut serde_json::Deserializer::from_str(json);
        serde_path_to_error::deserialize(de).map_err(|e| PackFormatError { path: e.path().to_string(), message: e.into_inner().to_string() })
    }

    /// The files it needs, each once.
    pub fn files(&self) -> std::collections::BTreeSet<&str> {
        self.skin.files().map(|f| f.as_str()).chain(self.fonts.iter().filter_map(|f| f.url.as_deref())).collect()
    }
}

impl Validate for SkinPack {
    fn validate(&self, v: &mut Validator) {
        if self.scormcraft_player_skin != 1 {
            v.error("scormcraftPlayerSkin", "must be 1; this skin is for another version of SCORMCraft");
        }
        if !is_pack_id(&self.id) {
            v.error("id", "must be 1-64 lowercase letters, digits or hyphens");
        }
        if parse_version(&self.version).is_none() {
            v.error("version", "must be major.minor.patch, e.g. 1.0.0");
        }
        v.max_len("description", &self.description, scormcraft_core::limits::MAX_TEXT);
        v.nested("skin", &self.skin);
        check_fonts(&self.fonts, false, v);
        if self.skin.files().any(|f| !f.as_str().starts_with("media/")) {
            v.error("skin", "its pictures and sound must be in media/, like \"media/art.svg\"");
        }
    }
}

#[cfg(feature = "archive")]
pub use package::{builtin, SkinPackage};

#[cfg(feature = "archive")]
mod package {
    use std::collections::BTreeMap;

    use scormcraft_core::{Issue, Validate};

    use super::SkinPack;
    use crate::archive::{file_problem, manifest, read_zip, write_zip, PackError};

    const SKIN: &str = "skin.json";

    /// A skin and its files, keyed by their path in the zip.
    #[derive(Debug, Clone, PartialEq)]
    pub struct SkinPackage {
        pub pack: SkinPack,
        pub files: BTreeMap<String, Vec<u8>>,
    }

    impl SkinPackage {
        /// Read and check a zip. Files the skin doesn't use are left out.
        pub fn from_zip(bytes: &[u8]) -> Result<Self, PackError> {
            Self::from_files(read_zip(bytes, SKIN)?)
        }

        /// Check a skin read from `files`: `skin.json`, and what it uses.
        pub fn from_files(mut files: BTreeMap<String, Vec<u8>>) -> Result<Self, PackError> {
            let pack = SkinPack::from_json(&manifest(&mut files, SKIN)?).map_err(|e| PackError::BadManifest(SKIN, e))?;
            let mut issues = pack.check().err().map(|e| e.0).unwrap_or_default();
            let used = pack.files();
            files.retain(|path, _| used.contains(path.as_str()));
            for path in &used {
                let why = match files.get(*path) {
                    None => Some("is used but isn't in the zip"),
                    // Each file is what its place needs, also when it has two.
                    Some(bytes) => {
                        let sound = pack.skin.click.as_ref().is_some_and(|c| c.as_str() == *path);
                        let picture = pack.skin.pictures().any(|p| p.as_str() == *path);
                        sound.then(|| sound_problem(path, bytes)).flatten().or_else(|| (picture || !sound).then(|| file_problem(path, bytes)).flatten())
                    }
                };
                if let Some(why) = why {
                    issues.push(Issue { path: String::new(), message: format!("{path}: {why}") });
                }
            }
            if issues.is_empty() { Ok(Self { pack, files }) } else { Err(PackError::Invalid(issues)) }
        }

        pub fn to_zip(&self) -> Vec<u8> {
            write_zip(SKIN, &self.pack.to_json(), &self.files)
        }
    }

    macro_rules! skin {
        ($id:literal, $($file:literal),+) => {
            &[$(($file, include_bytes!(concat!("../skins/", $id, "/", $file)) as &[u8])),+]
        };
    }

    /// The skins that ship with SCORMCraft, from `skins/<id>/` in this crate.
    const BUILTIN: &[&[(&str, &[u8])]] = &[skin!(
        "pocket", "skin.json", "media/shell.svg", "media/left-lit.svg", "media/left-pressed.svg", "media/right-lit.svg", "media/right-pressed.svg",
        "media/a-lit.svg", "media/a-pressed.svg", "media/b-lit.svg", "media/b-pressed.svg", "media/start-pressed.svg"
    ), skin!(
        "brick", "skin.json", "media/shell.svg", "media/left-lit.svg", "media/left-pressed.svg", "media/right-lit.svg", "media/right-pressed.svg",
        "media/a-lit.svg", "media/a-pressed.svg", "media/b-lit.svg", "media/b-pressed.svg", "media/select-pressed.svg", "media/start-pressed.svg"
    )];

    /// The built-in skins, read and checked like anyone's.
    pub fn builtin() -> Vec<SkinPackage> {
        let read = |files: &&[(&str, &[u8])]| SkinPackage::from_files(files.iter().map(|(p, b)| ((*p).to_owned(), b.to_vec())).collect()).ok();
        BUILTIN.iter().filter_map(read).collect()
    }

    /// Most bytes of a click. It plays at every press.
    const MAX_CLICK: usize = 512 * 1024;

    fn sound_problem(path: &str, b: &[u8]) -> Option<&'static str> {
        if b.len() > MAX_CLICK {
            return Some("is too long for a click: more than 512 KB");
        }
        let ok = match path.rsplit('.').next().map(str::to_ascii_lowercase).as_deref() {
            Some("mp3") => b.starts_with(b"ID3") || matches!(b, [0xff, x, ..] if x & 0xe0 == 0xe0),
            Some("wav") => b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WAVE"),
            Some("ogg") => b.starts_with(b"OggS"),
            _ => return Some("is not a sound type a skin can have (mp3, wav, ogg)"),
        };
        (!ok).then_some("doesn't look like its file type")
    }

    #[cfg(test)]
    mod tests {
        use serde_json::{json, Value};

        use super::*;

        fn files(change: impl FnOnce(&mut Value)) -> BTreeMap<String, Vec<u8>> {
            let mut doc = json!({
                "scormcraftPlayerSkin": 1, "id": "radio", "version": "1.0.0",
                "skin": {
                    "name": "Radio", "art": "media/art.svg", "width": 1600.0, "height": 1000.0,
                    "screen": { "x": 200.0, "y": 100.0, "width": 1200.0, "height": 675.0 },
                    "zones": [{ "action": "next", "rect": { "x": 0.0, "y": 0.0, "width": 90.0, "height": 90.0 }, "images": { "pressed": "media/p.png" } }],
                    "click": "media/click.wav"
                },
                "fonts": [{ "id": "00000001-0000-4000-8000-000000000000", "family": "Pixel", "source": "uploaded", "url": "fonts/Pixel.woff2" }]
            });
            change(&mut doc);
            [
                ("skin.json", doc.to_string().into_bytes()),
                ("media/art.svg", b"<svg xmlns='http://www.w3.org/2000/svg'><rect/></svg>".to_vec()),
                ("media/p.png", b"\x89PNG....".to_vec()),
                ("media/click.wav", b"RIFF....WAVEfmt ".to_vec()),
                ("media/unused.png", b"\x89PNG....".to_vec()),
                ("fonts/Pixel.woff2", b"wOF2....".to_vec()),
            ]
            .map(|(p, b)| (p.to_owned(), b))
            .into()
        }

        fn why(files: BTreeMap<String, Vec<u8>>) -> String {
            SkinPackage::from_files(files).unwrap_err().to_string()
        }

        #[test]
        fn a_skin_survives_its_zip_without_what_it_does_not_use() {
            let p = SkinPackage::from_files(files(|_| {})).unwrap();
            assert_eq!(p.files.len(), 4);
            assert_eq!(SkinPackage::from_zip(&p.to_zip()).unwrap(), p);
        }

        #[test]
        fn bad_skins_say_what_is_wrong() {
            let without = |path: &str| {
                let mut f = files(|_| {});
                f.remove(path);
                why(f)
            };
            assert!(without("skin.json").contains("no skin.json"));
            assert!(without("media/art.svg").contains("isn't in the zip"));
            assert!(without("fonts/Pixel.woff2").contains("isn't in the zip"));
            let with = |path: &str, bytes: &[u8]| {
                let mut f = files(|_| {});
                f.insert(path.into(), bytes.into());
                why(f)
            };
            assert!(with("media/click.wav", b"<script>").contains("doesn't look like"));
            assert!(with("media/click.wav", &[0; MAX_CLICK + 1]).contains("too long"));
            assert!(with("media/p.png", b"<html>").contains("doesn't look like"));
            assert!(why(files(|d| d["skin"]["art"] = json!("media/click.wav"))).contains("not a font or image"), "one file, two places");
            assert!(why(files(|d| d["skin"]["click"] = json!("media/p.png"))).contains("not a sound"));
            assert!(why(files(|d| d["skin"]["art"] = json!("fonts/Pixel.woff2"))).contains("must be in media/"));
            assert!(why(files(|d| d["scormcraftPlayerSkin"] = json!(2))).contains("another version"));
            assert!(why(files(|d| d["script"] = json!("x"))).contains("unknown field"));
            assert!(why(files(|d| d["skin"]["zones"] = json!([]))).contains("skin/zones"));
        }

        #[test]
        fn the_built_in_skins_work_and_use_every_file() {
            let all = builtin();
            assert_eq!(all.len(), BUILTIN.len(), "one is refused");
            for (skin, files) in all.iter().zip(BUILTIN) {
                assert_eq!(skin.files.len() + 1, files.len(), "{} has a file it doesn't use", skin.pack.id);
                // It shows in a window of 1280 by 720, and in the studio's editor.
                assert!(skin.pack.skin.fits(1024.0, 560.0), "{}", skin.pack.id);
            }
        }

        #[test]
        fn a_theme_is_not_a_skin() {
            assert!(crate::Package::from_files(files(|_| {})).unwrap_err().to_string().contains("no theme.json"));
        }
    }
}
