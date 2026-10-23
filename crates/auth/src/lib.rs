//! Authentication and authorisation primitives: tenant roles and what they
//! permit, password hashing, and session tokens. Storage lives in
//! `podium-store`; HTTP wiring lives in the server.

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

// ---------------------------------------------------------------------------
// Roles and permissions
// ---------------------------------------------------------------------------

/// A member's role within a tenant, from most to least privileged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Admin,
    Author,
    Reviewer,
    Viewer,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Admin => "admin",
            Role::Author => "author",
            Role::Reviewer => "reviewer",
            Role::Viewer => "viewer",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "owner" => Role::Owner,
            "admin" => Role::Admin,
            "author" => Role::Author,
            "reviewer" => Role::Reviewer,
            "viewer" => Role::Viewer,
            _ => return None,
        })
    }

    pub fn allows(self, p: Permission) -> bool {
        use Permission::*;
        match self {
            Role::Owner => true,
            Role::Admin => p != ManageBilling,
            Role::Author => matches!(p, ViewCourses | EditCourses | CreateCourses | UploadAssets | Publish | Comment),
            Role::Reviewer => matches!(p, ViewCourses | Comment),
            Role::Viewer => p == ViewCourses,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Permission {
    ViewCourses,
    CreateCourses,
    EditCourses,
    DeleteCourses,
    UploadAssets,
    Publish,
    Comment,
    ManageMembers,
    ManageBranding,
    ManageBilling,
}

// ---------------------------------------------------------------------------
// Passwords
// ---------------------------------------------------------------------------

pub const MIN_PASSWORD_LEN: usize = 10;
pub const MAX_PASSWORD_LEN: usize = 256;

#[derive(Debug, thiserror::Error)]
pub enum PasswordError {
    #[error("password must be {MIN_PASSWORD_LEN}-{MAX_PASSWORD_LEN} characters")]
    BadLength,
    #[error("password hashing failed")]
    Hash,
}

/// Hash with Argon2id and a random salt. The result is a PHC string that
/// records its own parameters, so they can be raised later.
pub fn hash_password(password: &str) -> Result<String, PasswordError> {
    let len = password.chars().count();
    if !(MIN_PASSWORD_LEN..=MAX_PASSWORD_LEN).contains(&len) {
        return Err(PasswordError::BadLength);
    }
    let salt = SaltString::encode_b64(&rand::random::<[u8; 16]>()).map_err(|_| PasswordError::Hash)?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|_| PasswordError::Hash)
}

pub fn verify_password(password: &str, phc: &str) -> bool {
    PasswordHash::new(phc)
        .map(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
        .unwrap_or(false)
}

/// A hash to verify against when the account doesn't exist, so a login
/// for an unknown email takes as long as one with a wrong password.
pub fn dummy_hash() -> &'static str {
    static H: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    H.get_or_init(|| hash_password("not-a-real-password").expect("hashing works"))
}

// ---------------------------------------------------------------------------
// Session tokens
// ---------------------------------------------------------------------------

/// A new random session token: 256 bits, hex-encoded. Give it to the
/// client; store only [`token_hash`].
pub fn new_session_token() -> String {
    hex::encode(rand::random::<[u8; 32]>())
}

/// What the database stores for a token. A leaked table can't be replayed.
pub fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_hash_and_verify() {
        let h = hash_password("correct horse battery").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_password("correct horse battery", &h));
        assert!(!verify_password("wrong horse battery", &h));
        assert!(!verify_password("anything", "not a phc string"));
        assert!(matches!(hash_password("short"), Err(PasswordError::BadLength)));
    }

    #[test]
    fn tokens_are_unique_and_hash_stably() {
        let (a, b) = (new_session_token(), new_session_token());
        assert_ne!(a, b);
        assert_eq!(a.len(), 64);
        assert_eq!(token_hash(&a), token_hash(&a));
        assert_ne!(token_hash(&a), a);
    }

    #[test]
    fn role_permissions() {
        assert!(Role::Owner.allows(Permission::ManageBilling));
        assert!(!Role::Admin.allows(Permission::ManageBilling));
        assert!(Role::Admin.allows(Permission::ManageMembers));
        assert!(Role::Author.allows(Permission::EditCourses));
        assert!(!Role::Author.allows(Permission::DeleteCourses));
        assert!(Role::Reviewer.allows(Permission::Comment));
        assert!(!Role::Reviewer.allows(Permission::EditCourses));
        assert!(!Role::Viewer.allows(Permission::Comment));
        for r in [Role::Owner, Role::Admin, Role::Author, Role::Reviewer, Role::Viewer] {
            assert_eq!(Role::parse(r.as_str()), Some(r));
            assert!(r.allows(Permission::ViewCourses));
        }
    }
}
