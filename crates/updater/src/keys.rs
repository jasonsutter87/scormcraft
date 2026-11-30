//! The public keys this build accepts (`update-keys.txt`, compiled in). More than
//! one can be listed, so a key can be rotated without stranding old installs.

use crate::verify::base64_decode;

const FILE: &str = include_str!("../update-keys.txt");

/// The id of the stand-in key committed before the real one exists.
pub const PLACEHOLDER: &str = "placeholder";

#[derive(Debug, Clone)]
pub struct Keys {
    signing: String,
    keys: Vec<(String, [u8; 32])>,
}

impl Keys {
    /// The keys compiled into this build.
    pub fn embedded() -> Keys {
        Keys::parse(FILE).expect("update-keys.txt is valid (a test checks it)")
    }

    pub fn from_parts(signing: &str, keys: Vec<(String, [u8; 32])>) -> Keys {
        Keys { signing: signing.into(), keys }
    }

    /// Parse the file: `signing <id>` and `key <id> <base64>` lines, `#` comments.
    pub fn parse(text: &str) -> Result<Keys, String> {
        let (mut signing, mut keys) = (None, Vec::new());
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = line.split_whitespace().collect();
            match parts.as_slice() {
                ["signing", id] if valid_id(id) => signing = Some((*id).to_owned()),
                ["key", id, b64] if valid_id(id) => {
                    let bytes: [u8; 32] = base64_decode(b64).and_then(|b| b.try_into().ok()).ok_or_else(|| format!("line {}: not a 32-byte base64 key", n + 1))?;
                    if keys.iter().any(|(k, _)| k == id) {
                        return Err(format!("line {}: key {id} is listed twice", n + 1));
                    }
                    if *id != PLACEHOLDER && bytes == [0u8; 32] {
                        return Err(format!("line {}: key {id} is all zeros", n + 1));
                    }
                    keys.push(((*id).to_owned(), bytes));
                }
                _ => return Err(format!("line {}: not understood", n + 1)),
            }
        }
        let signing = signing.ok_or("no `signing` line")?;
        if !keys.iter().any(|(k, _)| *k == signing) {
            return Err(format!("the signing key {signing} isn't listed"));
        }
        Ok(Keys { signing, keys })
    }

    /// The key to verify with, by id; never the placeholder.
    pub fn get(&self, id: &str) -> Option<&[u8; 32]> {
        if id == PLACEHOLDER {
            return None;
        }
        self.keys.iter().find(|(k, _)| k == id).map(|(_, v)| v)
    }

    /// The id CI signs with.
    pub fn signing_id(&self) -> &str {
        &self.signing
    }

    /// False while only the placeholder is present: nothing may be installed.
    pub fn usable(&self) -> bool {
        self.keys.iter().any(|(k, _)| k != PLACEHOLDER)
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

#[cfg(test)]
mod tests {
    use super::*;

    const K: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";

    #[test]
    fn the_committed_file_parses() {
        let k = Keys::embedded();
        assert!(k.signing_id().len() > 1);
    }

    #[test]
    fn the_placeholder_is_unusable() {
        let k = Keys::parse(&format!("signing placeholder\nkey placeholder {}\n", "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=")).unwrap();
        assert!(!k.usable());
        assert!(k.get("placeholder").is_none());
    }

    #[test]
    fn real_keys_and_a_rotation() {
        let k = Keys::parse(&format!("# c\nsigning v2\nkey v1 {K}\nkey v2 {K}\n")).unwrap();
        assert!(k.usable() && k.get("v1").is_some() && k.get("v2").is_some() && k.get("v3").is_none());
        assert_eq!(k.signing_id(), "v2");
    }

    #[test]
    fn refuses_bad_files() {
        for bad in ["", "signing v1\n", &format!("signing v1\nkey v2 {K}"), &format!("signing v1\nkey v1 {K}\nkey v1 {K}"), "signing v1\nkey v1 AAAA", &format!("signing v1\nkey v1 {K}\nwhat"), "signing v1\nkey v1 AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="] {
            assert!(Keys::parse(bad).is_err(), "{bad}");
        }
    }
}
