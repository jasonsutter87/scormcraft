//! The desktop app's local profile: one person on one computer, so no
//! sign-in.
//!
//! The desktop app embeds this server and talks to its router in-process.
//! At startup it calls [`ensure_profile`], which finds (or makes) the one
//! local user and gives the app a session token to send with every request.
//! This is a plain function on the database: no route calls it, so the
//! standalone `scormcraft-server` cannot be asked to do it over the network,
//! and every request still has to carry a real session.

use scormcraft_core::{now, Id};
use scormcraft_store::{normalize_email, Database, StoreError, TenantStore, User, UserStore};

/// The email of the profile made on a computer with no users. It is not a
/// real address (`.invalid` never resolves) and is never shown.
pub const LOCAL_EMAIL: &str = "local@scormcraft.invalid";
/// What the local profile is called, and its organisation.
pub const LOCAL_NAME: &str = "Me";
pub const LOCAL_ORGANIZATION: &str = "My courses";

/// How long the desktop app's session lasts: effectively for good, since the
/// only person who could use it is the one at the keyboard.
pub fn session_ttl() -> chrono::Duration {
    chrono::Duration::days(3650)
}

/// What [`ensure_profile`] settled on.
#[derive(Debug, Clone)]
pub struct LocalProfile {
    pub user: User,
    /// A session for `user` the app should send; `None` when the one it
    /// already had (`existing`) is still good.
    pub new_token: Option<String>,
    /// The profile was made now, on an empty database.
    pub created: bool,
    /// The database held several users and this one was picked.
    pub picked_among: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum LocalError {
    #[error("{0}")]
    Store(#[from] StoreError),
    #[error("could not make the local profile: {0}")]
    Make(String),
}

/// Make sure the desktop app has a user and a session for them.
///
/// * No users: make a local owner with an organisation named "My courses".
///   Its password is random, hashed and thrown away: nobody can sign in as it.
/// * One user (for example migrated data): use it. Nothing is created, so no
///   course is orphaned.
/// * Several: use the one with the most courses (never a `.local` or
///   `.invalid` account over a real one; the earliest account on a tie), and
///   say so (`picked_among`). No account is changed or removed.
///
/// `existing` is the session token the app kept from last time: when it still
/// belongs to the chosen user it is kept, otherwise a new session of length
/// `ttl` is made.
pub async fn ensure_profile(db: &Database, ttl: chrono::Duration, existing: Option<&str>) -> Result<LocalProfile, LocalError> {
    let users = db.local_candidates().await?;
    let picked_among = users.len();
    let (user, created) = match users.into_iter().next() {
        Some(u) => (u, false),
        None => (make_profile(db).await?, true),
    };
    // A user with no organisation (a hand-edited database) gets one, so the
    // studio has somewhere to put courses.
    if db.memberships(&user.id).await?.is_empty() {
        give_organization(db, &user).await?;
    }
    if let Some(token) = existing {
        if db.session_user(&scormcraft_auth::token_hash(token)).await.is_ok_and(|u| u.id == user.id) {
            return Ok(LocalProfile { user, new_token: None, created, picked_among });
        }
    }
    let token = scormcraft_auth::new_session_token();
    db.create_session(&user.id, &scormcraft_auth::token_hash(&token), now() + ttl).await?;
    Ok(LocalProfile { user, new_token: Some(token), created, picked_among })
}

async fn make_profile(db: &Database) -> Result<User, LocalError> {
    debug_assert!(normalize_email(LOCAL_EMAIL).is_some());
    // 256 random bits; hashed here and never kept or shown.
    let password = scormcraft_auth::new_session_token();
    let hash = scormcraft_auth::hash_password(&password).map_err(|e| LocalError::Make(e.to_string()))?;
    let slugs: Vec<String> = std::iter::once("my-courses".to_owned())
        .chain((0..4).map(|_| format!("my-courses-{}", &Id::new().as_str()[..6])))
        .collect();
    let (user, _) = db.create_account(LOCAL_EMAIL, LOCAL_NAME, &hash, LOCAL_ORGANIZATION, &slugs).await?;
    Ok(user)
}

async fn give_organization(db: &Database, user: &User) -> Result<(), LocalError> {
    let mut last = None;
    for slug in ["my-courses".to_owned()].into_iter().chain((0..4).map(|_| format!("my-courses-{}", &Id::new().as_str()[..6]))) {
        match db.create_tenant(LOCAL_ORGANIZATION, &slug).await {
            Ok(t) => {
                db.add_member(&t.id, &user.id, scormcraft_auth::Role::Owner).await?;
                return Ok(());
            }
            Err(StoreError::AlreadyExists) => last = Some(StoreError::AlreadyExists),
            Err(e) => return Err(e.into()),
        }
    }
    Err(LocalError::Make(format!("no free organisation name: {:?}", last)))
}
