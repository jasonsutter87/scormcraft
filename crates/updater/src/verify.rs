//! Ed25519 signature and SHA-256 checks, and the base64 the signatures are written in.
//! The signature is plain Ed25519 over the whole file, as `openssl pkeyutl -sign -rawin` makes it.

use crate::keys::Keys;

/// Why something was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// The key isn't one this app accepts (or is the placeholder).
    UnknownKey(String),
    BadSignatureEncoding,
    BadSignature,
    WrongSize { expected: u64, got: u64 },
    WrongHash,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::UnknownKey(id) => write!(f, "the update is signed with a key this app doesn't accept ({id})"),
            Refused::BadSignatureEncoding => f.write_str("the signature isn't a valid Ed25519 signature"),
            Refused::BadSignature => f.write_str("the signature doesn't match the file"),
            Refused::WrongSize { expected, got } => write!(f, "the file is {got} bytes, the manifest says {expected}"),
            Refused::WrongHash => f.write_str("the file's SHA-256 doesn't match the manifest"),
        }
    }
}

/// Check `signature_b64` over `data` against the accepted key `key_id`.
pub fn verify_signature(keys: &Keys, key_id: &str, data: &[u8], signature_b64: &str) -> Result<(), Refused> {
    let key = keys.get(key_id).ok_or_else(|| Refused::UnknownKey(key_id.to_owned()))?;
    let sig = base64_decode(signature_b64).filter(|s| s.len() == 64).ok_or(Refused::BadSignatureEncoding)?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key.as_slice()).verify(data, &sig).map_err(|_| Refused::BadSignature)
}

/// Size, SHA-256 and signature of a downloaded file, in that order.
pub fn verify_file(keys: &Keys, key_id: &str, data: &[u8], size: u64, sha256_hex_lower: &str, signature_b64: &str) -> Result<(), Refused> {
    if data.len() as u64 != size {
        return Err(Refused::WrongSize { expected: size, got: data.len() as u64 });
    }
    if !sha256_hex(data).eq_ignore_ascii_case(sha256_hex_lower) {
        return Err(Refused::WrongHash);
    }
    verify_signature(keys, key_id, data, signature_b64)
}

pub fn sha256_hex(data: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, data).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// Standard base64 (with padding); `None` for anything else.
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let s = s.trim().as_bytes();
    if s.is_empty() || !s.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    for (i, chunk) in s.chunks(4).enumerate() {
        let last = (i + 1) * 4 == s.len();
        let mut n = 0u32;
        let mut pad = 0;
        for &c in chunk {
            let v = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                b'=' if last => {
                    pad += 1;
                    0
                }
                _ => return None,
            };
            if pad > 0 && c != b'=' {
                return None;
            }
            n = n << 6 | v as u32;
        }
        if pad > 2 {
            return None;
        }
        let bytes = n.to_be_bytes();
        out.extend_from_slice(&bytes[1..4 - pad]);
    }
    Some(out)
}

#[cfg(test)]
pub(crate) mod testkey {
    //! A throwaway Ed25519 key for tests (made in memory, never written anywhere).
    use ring::signature::{Ed25519KeyPair, KeyPair};

    pub struct TestKey(Ed25519KeyPair);

    pub fn base64_encode(data: &[u8]) -> String {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in data.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                if i <= c.len() {
                    s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    s.push('=');
                }
            }
        }
        s
    }

    impl TestKey {
        pub fn new() -> TestKey {
            let rng = ring::rand::SystemRandom::new();
            let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
            TestKey(Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap())
        }
        pub fn public(&self) -> [u8; 32] {
            self.0.public_key().as_ref().try_into().unwrap()
        }
        pub fn sign(&self, data: &[u8]) -> String {
            base64_encode(self.0.sign(data).as_ref())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testkey::*;
    use super::*;

    fn keys(k: &TestKey) -> Keys {
        Keys::from_parts("v1", vec![("v1".into(), k.public())])
    }

    #[test]
    fn base64_round_trips_and_refuses_junk() {
        for data in [&b""[..], b"a", b"ab", b"abc", b"abcd", &[0u8, 255, 128, 7, 9]] {
            if !data.is_empty() {
                assert_eq!(base64_decode(&base64_encode(data)).unwrap(), data);
            }
        }
        for bad in ["", "abc", "ab=c", "====", "a===", "ab!d", "=AAA"] {
            assert!(base64_decode(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_good_file_verifies() {
        let k = TestKey::new();
        let data = b"the update".to_vec();
        let sig = k.sign(&data);
        assert_eq!(verify_signature(&keys(&k), "v1", &data, &sig), Ok(()));
        assert_eq!(verify_file(&keys(&k), "v1", &data, data.len() as u64, &sha256_hex(&data), &sig), Ok(()));
    }

    #[test]
    fn a_tampered_file_is_refused() {
        let k = TestKey::new();
        let data = b"the update".to_vec();
        let sig = k.sign(&data);
        let mut bad = data.clone();
        bad[0] ^= 1;
        assert_eq!(verify_signature(&keys(&k), "v1", &bad, &sig), Err(Refused::BadSignature));
        // Same size, hash re-computed by an attacker who can edit the manifest but not sign.
        assert_eq!(verify_file(&keys(&k), "v1", &bad, bad.len() as u64, &sha256_hex(&bad), &sig), Err(Refused::BadSignature));
        // Hash and size are checked first.
        assert_eq!(verify_file(&keys(&k), "v1", &bad, bad.len() as u64, &sha256_hex(&data), &sig), Err(Refused::WrongHash));
        assert!(matches!(verify_file(&keys(&k), "v1", &bad[1..], bad.len() as u64, &sha256_hex(&data), &sig), Err(Refused::WrongSize { .. })));
    }

    #[test]
    fn a_signature_from_another_key_is_refused() {
        let (ours, theirs) = (TestKey::new(), TestKey::new());
        let data = b"the update".to_vec();
        assert_eq!(verify_signature(&keys(&ours), "v1", &data, &theirs.sign(&data)), Err(Refused::BadSignature));
        assert_eq!(verify_signature(&keys(&ours), "v9", &data, &ours.sign(&data)), Err(Refused::UnknownKey("v9".into())));
    }

    #[test]
    fn a_malformed_signature_is_refused() {
        let k = TestKey::new();
        let data = b"x";
        for bad in ["", "not base64!", "AAAA", &base64_encode(&[0u8; 65])] {
            assert_eq!(verify_signature(&keys(&k), "v1", data, bad), Err(Refused::BadSignatureEncoding), "{bad}");
        }
    }

    #[test]
    fn the_placeholder_key_never_verifies() {
        let k = TestKey::new();
        let data = b"x";
        // Even a signature that is valid for the placeholder's bytes is refused.
        let keys = Keys::from_parts("placeholder", vec![("placeholder".into(), k.public())]);
        assert!(!keys.usable());
        assert_eq!(verify_signature(&keys, "placeholder", data, &k.sign(data)), Err(Refused::UnknownKey("placeholder".into())));
    }
}
