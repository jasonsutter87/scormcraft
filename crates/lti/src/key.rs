//! The key this server signs with when it asks an LMS for something: the class
//! list, or a place in the gradebook. The LMS checks it against the public half,
//! listed at an address it was given.

use aws_lc_rs::digest::{digest, SHA256};
use aws_lc_rs::encoding::AsDer;
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::{KeyPair, KeySize};
use aws_lc_rs::signature::{KeyPair as _, RSA_PKCS1_SHA256};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde_json::{json, Value};

/// How long, in seconds, a signed request may be used.
pub const ASSERTION_SECONDS: i64 = 5 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the signing key can't be made or read")]
pub struct KeyError;

/// An RSA key pair, for RS256. Its `Debug` shows nothing of it.
pub struct SigningKey {
    pair: KeyPair,
    kid: String,
}

impl std::fmt::Debug for SigningKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SigningKey").field("kid", &self.kid).finish_non_exhaustive()
    }
}

impl SigningKey {
    /// A new key. It takes a moment: not for an async thread.
    pub fn generate() -> Result<Self, KeyError> {
        KeyPair::generate(KeySize::Rsa2048).map(Self::of).map_err(|_| KeyError)
    }

    /// A key kept by [`SigningKey::to_pkcs8`].
    pub fn from_pkcs8(der: &[u8]) -> Result<Self, KeyError> {
        KeyPair::from_pkcs8(der).map(Self::of).map_err(|_| KeyError)
    }

    /// The whole key, private half included, to keep.
    pub fn to_pkcs8(&self) -> Result<Vec<u8>, KeyError> {
        self.pair.as_der().map(|der| der.as_ref().to_vec()).map_err(|_| KeyError)
    }

    fn of(pair: KeyPair) -> Self {
        // Named after its public half, so the same key always has the same name.
        let kid = URL_SAFE_NO_PAD.encode(digest(&SHA256, pair.public_key().as_ref()));
        Self { pair, kid }
    }

    /// The public half, as an LMS reads it (a JWK).
    pub fn public_jwk(&self) -> Value {
        let public = self.pair.public_key();
        let number = |bytes: &[u8]| URL_SAFE_NO_PAD.encode(bytes);
        json!({
            "kty": "RSA", "use": "sig", "alg": "RS256", "kid": self.kid,
            "n": number(public.modulus().big_endian_without_leading_zero()),
            "e": number(public.exponent().big_endian_without_leading_zero()),
        })
    }

    /// `claims` as a signed token.
    pub(crate) fn sign(&self, claims: &Value) -> Result<String, KeyError> {
        let part = |v: &Value| URL_SAFE_NO_PAD.encode(v.to_string());
        let signed = format!("{}.{}", part(&json!({ "alg": "RS256", "typ": "JWT", "kid": self.kid })), part(claims));
        let mut signature = vec![0; self.pair.public_modulus_len()];
        self.pair.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), signed.as_bytes(), &mut signature).map_err(|_| KeyError)?;
        Ok(format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature)))
    }

    /// Who we are, for the LMS at `token_url`, which gives an access token for
    /// it. `id` must never be used twice.
    pub fn client_assertion(&self, client_id: &str, token_url: &str, id: &str, now: i64) -> Result<String, KeyError> {
        self.sign(&json!({ "iss": client_id, "sub": client_id, "aud": token_url, "iat": now, "exp": now + ASSERTION_SECONDS, "jti": id }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_it_signs_checks_against_its_public_half_only() {
        let key = SigningKey::generate().unwrap();
        let kept = SigningKey::from_pkcs8(&key.to_pkcs8().unwrap()).unwrap();
        assert_eq!(key.public_jwk(), kept.public_jwk());

        let token = kept.client_assertion("tool-1", "https://lms.example/token", "once", 1000).unwrap();
        let claims = crate::signed_claims(&token, &json!({ "keys": [key.public_jwk()] })).unwrap();
        assert_eq!(claims, json!({ "iss": "tool-1", "sub": "tool-1", "aud": "https://lms.example/token", "iat": 1000, "exp": 1300, "jti": "once" }));

        // Another key, even under this one's name.
        let mut other = SigningKey::generate().unwrap().public_jwk();
        assert_ne!(other["kid"], key.public_jwk()["kid"]);
        other["kid"] = key.public_jwk()["kid"].clone();
        assert_eq!(crate::signed_claims(&token, &json!({ "keys": [other] })), Err(crate::LaunchError::Signature));
    }

    #[test]
    fn its_private_half_is_not_shown() {
        let key = SigningKey::generate().unwrap();
        let jwk = key.public_jwk();
        let mut names: Vec<_> = jwk.as_object().unwrap().keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["alg", "e", "kid", "kty", "n", "use"]);
        assert_eq!(format!("{key:?}"), format!("SigningKey {{ kid: {}, .. }}", jwk["kid"]));
        assert!(SigningKey::from_pkcs8(b"not a key").is_err());
    }
}
