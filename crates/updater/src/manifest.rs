//! `latest.json`: what the newest release is and where each platform's file is.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::{host, verify::base64_decode, version::Version};

/// The manifest and the files are never bigger than this.
pub const MAX_MANIFEST_BYTES: usize = 256 * 1024;
pub const MAX_UPDATE_BYTES: u64 = 400 * 1024 * 1024;
const MAX_NOTES_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Asset {
    pub url: String,
    /// Base64 Ed25519 signature of the file.
    pub signature: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: String,
    /// Which accepted public key signed this release.
    pub key_id: String,
    pub platforms: BTreeMap<String, Asset>,
}

impl Manifest {
    /// Parse and check the manifest. Unknown fields and platforms are ignored.
    pub fn parse(bytes: &[u8]) -> Result<Manifest, String> {
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err("the update manifest is too large".into());
        }
        let m: Manifest = serde_json::from_slice(bytes).map_err(|e| format!("the update manifest isn't valid: {e}"))?;
        m.check()?;
        Ok(m)
    }

    fn check(&self) -> Result<(), String> {
        Version::parse(&self.version).ok_or_else(|| format!("the manifest's version {:?} isn't a version", self.version))?;
        // The string is later used in file names: only plain characters, and no build metadata.
        if !crate::version::is_plain_version(&self.version) {
            return Err(format!("the manifest's version {:?} has characters a version number shouldn't", self.version));
        }
        if self.key_id.is_empty() || self.key_id.len() > 32 {
            return Err("the manifest names no signing key".into());
        }
        if self.notes.len() > MAX_NOTES_BYTES {
            return Err("the release notes are too long".into());
        }
        for (name, a) in &self.platforms {
            let bad = |why: &str| Err(format!("{name}: {why}"));
            if !host::is_release_url(&a.url) {
                return bad("the file isn't on this project's GitHub releases");
            }
            if a.size == 0 || a.size > MAX_UPDATE_BYTES {
                return bad("the size is out of range");
            }
            if a.sha256.len() != 64 || !a.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return bad("the SHA-256 isn't 64 hex digits");
            }
            if base64_decode(&a.signature).is_none_or(|s| s.len() != 64) {
                return bad("the signature isn't an Ed25519 signature");
            }
        }
        Ok(())
    }

    pub fn version(&self) -> Version {
        Version::parse(&self.version).expect("checked on parse")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sig() -> String {
        crate::verify::testkey::base64_encode(&[7u8; 64])
    }
    const URL: &str = "https://github.com/jasonsutter87/scormcraft/releases/download/v0.1.1/SCORMCraft.app.tar.gz";

    fn json(version: &str, url: &str, sha: &str, size: u64, sig: &str) -> String {
        format!(r#"{{"version":"{version}","notes":"New things","pub_date":"2026-12-01T00:00:00Z","key_id":"v1","platforms":{{"darwin-aarch64":{{"url":"{url}","signature":"{sig}","size":{size},"sha256":"{sha}"}}}},"extra":1}}"#)
    }

    fn sha() -> String {
        "ab".repeat(32)
    }

    #[test]
    fn a_good_manifest_parses() {
        let m = Manifest::parse(json("0.1.1", URL, &sha(), 1000, &sig()).as_bytes()).unwrap();
        assert_eq!(m.version, "0.1.1");
        assert_eq!(m.key_id, "v1");
        assert_eq!(m.platforms["darwin-aarch64"].size, 1000);
        assert!(m.version().is_newer_than(&Version::parse("0.1.0").unwrap()));
    }

    #[test]
    fn a_bad_manifest_is_refused() {
        let ok = |v: &str, u: &str, h: &str, s: u64, g: &str| Manifest::parse(json(v, u, h, s, g).as_bytes());
        assert!(ok("0.1.1", URL, &sha(), 1000, &sig()).is_ok());
        for v in ["0.1.1+build", "0.1.1+../../x", "0.1.1+a&b", "v0.1.1", "0.1.1 ", "0.1.1%2e"] {
            assert!(ok(v, URL, &sha(), 1000, &sig()).is_err(), "{v}");
        }
        assert!(ok("latest", URL, &sha(), 1000, &sig()).is_err());
        assert!(ok("0.1.1", "https://evil.example/a.tar.gz", &sha(), 1000, &sig()).is_err());
        assert!(ok("0.1.1", "http://github.com/jasonsutter87/scormcraft/releases/download/v1/a", &sha(), 1000, &sig()).is_err());
        assert!(ok("0.1.1", URL, "abc", 1000, &sig()).is_err());
        assert!(ok("0.1.1", URL, &"zz".repeat(32), 1000, &sig()).is_err());
        assert!(ok("0.1.1", URL, &sha(), 0, &sig()).is_err());
        assert!(ok("0.1.1", URL, &sha(), MAX_UPDATE_BYTES + 1, &sig()).is_err());
        assert!(ok("0.1.1", URL, &sha(), 1000, "AAAA").is_err());
        assert!(Manifest::parse(b"{}").is_err());
        assert!(Manifest::parse(b"not json").is_err());
        assert!(Manifest::parse(&vec![b' '; MAX_MANIFEST_BYTES + 1]).is_err());
        assert!(Manifest::parse(br#"{"version":"1.0.0","key_id":"","platforms":{}}"#).is_err());
    }

    #[test]
    fn no_platforms_is_fine_and_unknown_ones_are_kept_apart() {
        let m = Manifest::parse(br#"{"version":"1.0.0","key_id":"v1","platforms":{}}"#).unwrap();
        assert!(m.platforms.is_empty() && m.notes.is_empty());
    }
}
