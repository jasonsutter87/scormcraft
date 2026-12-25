//! Users, tenant memberships and login sessions.

use async_trait::async_trait;
use scormcraft_auth::Role;
use scormcraft_core::{now, Id, Timestamp, Validator};
use serde::{Deserialize, Serialize};

use crate::rows::{db_time, parse_id, parse_time};
use crate::{Database, Result, StoreError, Tenant};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: Id,
    pub email: String,
    pub name: String,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Membership {
    pub tenant: Tenant,
    pub role: Role,
    /// An admin has turned this member's access off.
    #[serde(default)]
    pub suspended: bool,
}

/// A member of a tenant, as its members page lists them.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub user: User,
    pub role: Role,
    pub since: Timestamp,
    /// Their access is turned off (see [`UserStore::set_member_access`]).
    pub suspended: bool,
}

/// An invitation still waiting for its email to sign up.
#[derive(Debug, Clone, PartialEq)]
pub struct Invitation {
    pub email: String,
    pub role: Role,
    pub sent_at: Timestamp,
}

#[async_trait]
pub trait UserStore: Send + Sync {
    /// `password_hash` is a PHC string from `scormcraft_auth::hash_password`.
    async fn create_user(&self, email: &str, name: &str, password_hash: &str) -> Result<User>;
    async fn get_user(&self, id: &Id) -> Result<User>;
    /// The user and their password hash, for login.
    async fn find_login(&self, email: &str) -> Result<(User, String)>;
    /// Give the account with this email a new password and end all its
    /// sessions, so every device has to sign in again. `NotFound` if no
    /// account has the email.
    async fn set_password(&self, email: &str, password_hash: &str) -> Result<User>;
    /// The account's own change of name and email (each left as it is when
    /// `None`). `AlreadyExists` if another account has the email.
    async fn update_user(&self, id: &Id, name: Option<&str>, email: Option<&str>) -> Result<User>;
    /// The account's own change of password: every other session ends, the
    /// one in `keep` (the device making the change) stays signed in.
    async fn change_password(&self, id: &Id, password_hash: &str, keep: &str) -> Result<()>;

    /// Sign-up in one transaction: the user, a tenant named `organization`
    /// under the first free slug in `slugs`, and the user as its owner. On
    /// any failure nothing is kept, so a failed sign-up never strands the
    /// email. Invitations to the email are not taken up here: signing up
    /// proves nothing about the address (see [`UserStore::accept_invitation`]).
    async fn create_account(
        &self,
        email: &str,
        name: &str,
        password_hash: &str,
        organization: &str,
        slugs: &[String],
    ) -> Result<(User, Tenant)>;

    /// Add a member or change their role. Refused with `Invalid` (at
    /// `role`) when it would demote the tenant's last owner: an organisation
    /// always keeps one.
    async fn add_member(&self, tenant: &Id, user: &Id, role: Role) -> Result<()>;
    /// Invite an email, or invite it again: a new role, a new link (the old
    /// one stops working) and a fresh [`INVITATION_DAYS`]. `token_hash` is
    /// the hash of the token in the
    /// invitation's link, which is how it is accepted within
    /// [`INVITATION_DAYS`].
    async fn invite(&self, tenant: &Id, email: &str, role: Role, token_hash: &str) -> Result<()>;
    /// Take up the invitation whose link holds the token with this hash: the
    /// user joins its tenant in its role, and the invitation is spent.
    /// `NotFound` for no such live invitation; `Invalid` (at `email`) when it
    /// is for another address than the user's.
    async fn accept_invitation(&self, token_hash: &str, user: &Id) -> Result<(Id, Role)>;
    async fn invitation_role(&self, tenant: &Id, email: &str) -> Result<Option<Role>>;
    async fn member_role(&self, tenant: &Id, user: &Id) -> Result<Option<Role>>;
    /// A member's role and whether their access is turned off; `None` for
    /// someone not in the tenant.
    async fn member_access(&self, tenant: &Id, user: &Id) -> Result<Option<(Role, bool)>>;
    /// Turn a member's access off (`on` false) or back on. They stay in the
    /// tenant with their role. `NotFound` if they aren't in it, and refused
    /// with `Invalid` (at `user`) for the last owner whose access is on.
    async fn set_member_access(&self, tenant: &Id, user: &Id, on: bool) -> Result<()>;
    async fn memberships(&self, user: &Id) -> Result<Vec<Membership>>;
    /// The tenant's members, owners first, then by name.
    async fn members(&self, tenant: &Id) -> Result<Vec<Member>>;
    /// The tenant's invitations that haven't expired, newest first.
    async fn invitations(&self, tenant: &Id) -> Result<Vec<Invitation>>;
    /// Take someone out of the tenant. `NotFound` if they aren't in it, and
    /// refused with `Invalid` (at `user`) for the last owner.
    async fn remove_member(&self, tenant: &Id, user: &Id) -> Result<()>;
    /// Withdraw an invitation. `NotFound` if there is none for the email.
    async fn cancel_invitation(&self, tenant: &Id, email: &str) -> Result<()>;

    /// Every user, best candidate first, for the desktop app (one person, no
    /// sign-in) to find who that is: accounts with a real email before ones
    /// ending `.local` or `.invalid` (made by tools), then the most courses in
    /// the organisations they belong to, then the earliest account.
    async fn local_candidates(&self) -> Result<Vec<User>>;

    /// How many accounts exist.
    async fn user_count(&self) -> Result<u64>;
    /// Whether `email` has an invitation that can still be taken up. The
    /// invited person may sign up even where sign-up is closed.
    async fn has_open_invitation(&self, email: &str) -> Result<bool>;

    async fn create_session(&self, user: &Id, token_hash: &str, expires_at: Timestamp) -> Result<()>;
    /// Delete every session that has expired; how many were removed.
    async fn purge_expired_sessions(&self) -> Result<u64>;
    /// The user behind an unexpired session.
    async fn session_user(&self, token_hash: &str) -> Result<User>;
    async fn delete_session(&self, token_hash: &str) -> Result<()>;
}

/// How long an invitation waits for its email to sign up.
pub const INVITATION_DAYS: i64 = 30;

/// Lower-cased (ASCII only), trimmed email, or `None` if it doesn't look like
/// one. Case is folded for ASCII letters alone, and an address with a
/// non-ASCII character that case-folds to an ASCII letter (the Kelvin sign
/// for `k`, the long s for `s`, the dotless i) is refused rather than
/// matched with the plain address.
pub fn normalize_email(email: &str) -> Option<String> {
    let trimmed = email.trim();
    if trimmed.chars().any(|c| !c.is_ascii() && (c.to_lowercase().chain(c.to_uppercase()).any(|f| f.is_ascii()))) {
        return None;
    }
    let e = trimmed.to_ascii_lowercase();
    let (local, domain) = e.split_once('@')?;
    let ok = e.len() <= 320
        && !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !e.chars().any(|c| c.is_whitespace() || c.is_control());
    ok.then_some(e)
}

fn user_from(row: &libsql::Row, offset: i32) -> Result<User> {
    Ok(User {
        id: parse_id(row.get(offset)?)?,
        email: row.get(offset + 1)?,
        name: row.get(offset + 2)?,
        created_at: parse_time(row.get(offset + 3)?)?,
    })
}

fn parse_role(s: String) -> Result<Role> {
    Role::parse(&s).ok_or_else(|| StoreError::Corrupt(format!("unknown role {s:?}")))
}

/// A validated new user, not yet stored.
fn new_user(email: &str, name: &str, v: &mut Validator) -> Option<User> {
    let email = normalize_email(email);
    if email.is_none() {
        v.error("email", "is not a valid email address");
    }
    let name = scormcraft_core::text::clean_name(name);
    v.len_between("name", &name, 1, scormcraft_core::limits::MAX_NAME);
    Some(User { id: Id::new(), email: email?, name, created_at: now() })
}

async fn insert_user(conn: &libsql::Connection, user: &User, password_hash: &str) -> Result<()> {
    let res = conn
        .execute(
            "INSERT INTO users (id, email, name, password_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            libsql::params![user.id.as_str(), user.email.as_str(), user.name.as_str(), password_hash, db_time(user.created_at)],
        )
        .await;
    match res {
        Ok(_) => Ok(()),
        Err(e) if e.to_string().contains("UNIQUE") => Err(StoreError::AlreadyExists),
        Err(e) => Err(e.into()),
    }
}

/// The tenant's owners with access, other than `user`. An organisation always
/// keeps one, so an owner is only demoted, removed or turned off while another
/// remains.
async fn other_owners(conn: &libsql::Connection, tenant: &Id, user: &Id) -> Result<u64> {
    let mut rows = conn
        .query(
            "SELECT COUNT(*) FROM memberships WHERE tenant_id = ?1 AND role = ?2 AND user_id != ?3 AND suspended_at IS NULL",
            [tenant.as_str(), Role::Owner.as_str(), user.as_str()],
        )
        .await?;
    Ok(rows.next().await?.map(|r| r.get(0)).transpose()?.unwrap_or(0))
}

async fn role_of(conn: &libsql::Connection, tenant: &Id, user: &Id) -> Result<Option<Role>> {
    let mut rows = conn
        .query("SELECT role FROM memberships WHERE tenant_id = ?1 AND user_id = ?2", [tenant.as_str(), user.as_str()])
        .await?;
    rows.next().await?.map(|r| parse_role(r.get(0)?)).transpose()
}

#[async_trait]
impl UserStore for Database {
    async fn create_user(&self, email: &str, name: &str, password_hash: &str) -> Result<User> {
        let mut v = Validator::default();
        let user = new_user(email, name, &mut v);
        v.finish()?;
        let user = user.expect("validated");
        insert_user(&*self.conn().await, &user, password_hash).await?;
        Ok(user)
    }

    async fn create_account(
        &self,
        email: &str,
        name: &str,
        password_hash: &str,
        organization: &str,
        slugs: &[String],
    ) -> Result<(User, Tenant)> {
        let mut v = Validator::default();
        let user = new_user(email, name, &mut v);
        v.len_between("organization", organization, 1, scormcraft_core::limits::MAX_NAME);
        if slugs.is_empty() || !slugs.iter().all(|s| crate::tenants::valid_slug(s)) {
            v.error("slug", "must be 1-63 lowercase letters, digits or hyphens");
        }
        v.finish()?;
        let user = user.expect("validated");

        let conn = self.conn().await;
        // Dropped without `commit` on any early return, which rolls back.
        let tx = conn.transaction().await?;
        insert_user(&tx, &user, password_hash).await?;
        let mut tenant = None;
        for slug in slugs {
            let t = Tenant { id: Id::new(), name: organization.into(), slug: slug.clone(), created_at: user.created_at };
            let n = tx
                .execute(
                    "INSERT INTO tenants (id, name, slug, created_at) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (slug) DO NOTHING",
                    libsql::params![t.id.as_str(), t.name.as_str(), t.slug.as_str(), db_time(t.created_at)],
                )
                .await?;
            if n == 1 {
                tenant = Some(t);
                break;
            }
        }
        let tenant = tenant.ok_or(StoreError::NoFreeSlug)?;
        let at = db_time(user.created_at);
        tx.execute(
            "INSERT INTO memberships (tenant_id, user_id, role, created_at) VALUES (?1, ?2, ?3, ?4)",
            libsql::params![tenant.id.as_str(), user.id.as_str(), Role::Owner.as_str(), at.as_str()],
        )
        .await?;
        tx.commit().await?;
        Ok((user, tenant))
    }

    async fn get_user(&self, id: &Id) -> Result<User> {
        let conn = self.conn().await;
        let mut rows = conn
            .query("SELECT id, email, name, created_at FROM users WHERE id = ?1", [id.as_str()])
            .await?;
        user_from(&rows.next().await?.ok_or(StoreError::NotFound)?, 0)
    }

    async fn set_password(&self, email: &str, password_hash: &str) -> Result<User> {
        let (user, _) = self.find_login(email).await?;
        let conn = self.conn().await;
        let tx = conn.transaction().await?;
        tx.execute("UPDATE users SET password_hash = ?1 WHERE id = ?2", [password_hash, user.id.as_str()]).await?;
        tx.execute("DELETE FROM sessions WHERE user_id = ?1", [user.id.as_str()]).await?;
        tx.commit().await?;
        Ok(user)
    }

    async fn update_user(&self, id: &Id, name: Option<&str>, email: Option<&str>) -> Result<User> {
        let mut user = self.get_user(id).await?;
        let mut v = Validator::default();
        if let Some(name) = name {
            user.name = scormcraft_core::text::clean_name(name);
            v.len_between("name", &user.name, 1, scormcraft_core::limits::MAX_NAME);
        }
        if let Some(email) = email {
            match normalize_email(email) {
                Some(e) => user.email = e,
                None => v.error("email", "is not a valid email address"),
            }
        }
        v.finish()?;
        let res = self
            .conn()
            .await
            .execute("UPDATE users SET name = ?1, email = ?2 WHERE id = ?3", [user.name.as_str(), user.email.as_str(), id.as_str()])
            .await;
        match res {
            Ok(_) => Ok(user),
            Err(e) if e.to_string().contains("UNIQUE") => Err(StoreError::AlreadyExists),
            Err(e) => Err(e.into()),
        }
    }

    async fn change_password(&self, id: &Id, password_hash: &str, keep: &str) -> Result<()> {
        let conn = self.conn().await;
        let tx = conn.transaction().await?;
        let n = tx.execute("UPDATE users SET password_hash = ?1 WHERE id = ?2", [password_hash, id.as_str()]).await?;
        if n == 0 {
            return Err(StoreError::NotFound);
        }
        tx.execute("DELETE FROM sessions WHERE user_id = ?1 AND token_hash != ?2", [id.as_str(), keep]).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn find_login(&self, email: &str) -> Result<(User, String)> {
        let email = normalize_email(email).ok_or(StoreError::NotFound)?;
        let conn = self.conn().await;
        let mut rows = conn
            .query("SELECT id, email, name, created_at, password_hash FROM users WHERE email = ?1", [email])
            .await?;
        let row = rows.next().await?.ok_or(StoreError::NotFound)?;
        Ok((user_from(&row, 0)?, row.get(4)?))
    }

    async fn add_member(&self, tenant: &Id, user: &Id, role: Role) -> Result<()> {
        let conn = self.conn().await;
        // The owner count and the change in one transaction, so two owners
        // demoting each other at once can't both succeed.
        let tx = conn.transaction().await?;
        if role != Role::Owner && role_of(&tx, tenant, user).await? == Some(Role::Owner) && other_owners(&tx, tenant, user).await? == 0 {
            let mut v = Validator::default();
            v.error("role", "the organisation's last owner can't be demoted; make someone else owner first");
            v.finish()?;
        }
        tx.execute(
            "INSERT INTO memberships (tenant_id, user_id, role, created_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (tenant_id, user_id) DO UPDATE SET role = excluded.role",
            libsql::params![tenant.as_str(), user.as_str(), role.as_str(), db_time(now())],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn invite(&self, tenant: &Id, email: &str, role: Role, token_hash: &str) -> Result<()> {
        let mut v = Validator::default();
        let email = normalize_email(email);
        if email.is_none() {
            v.error("email", "is not a valid email address");
        }
        v.finish()?;
        let conn = self.conn().await;
        conn.execute(
            "INSERT INTO invitations (tenant_id, email, role, created_at, token_hash) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (tenant_id, email) DO UPDATE SET role = excluded.role, created_at = excluded.created_at, token_hash = excluded.token_hash",
            libsql::params![tenant.as_str(), email.expect("validated"), role.as_str(), db_time(now()), token_hash],
        )
        .await?;
        Ok(())
    }

    async fn accept_invitation(&self, token_hash: &str, user: &Id) -> Result<(Id, Role)> {
        let conn = self.conn().await;
        let tx = conn.transaction().await?;
        let cutoff = db_time(now() - chrono::Duration::days(INVITATION_DAYS));
        let mut rows = tx
            .query(
                "SELECT tenant_id, email, role FROM invitations WHERE token_hash = ?1 AND created_at > ?2",
                libsql::params![token_hash, cutoff],
            )
            .await?;
        let row = rows.next().await?.ok_or(StoreError::NotFound)?;
        let (tenant, email, role): (String, String, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
        drop(rows);
        let role = parse_role(role)?;
        let mut users = tx.query("SELECT email FROM users WHERE id = ?1", [user.as_str()]).await?;
        let mine: String = users.next().await?.ok_or(StoreError::NotFound)?.get(0)?;
        drop(users);
        if normalize_email(&mine).as_deref() != Some(email.as_str()) {
            let mut v = Validator::default();
            v.error("email", "this invitation is for another email address");
            v.finish()?;
        }
        tx.execute(
            "INSERT INTO memberships (tenant_id, user_id, role, created_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (tenant_id, user_id) DO NOTHING",
            libsql::params![tenant.as_str(), user.as_str(), role.as_str(), db_time(now())],
        )
        .await?;
        tx.execute("DELETE FROM invitations WHERE token_hash = ?1", [token_hash]).await?;
        tx.commit().await?;
        Ok((Id::try_from(tenant).map_err(|e| StoreError::Corrupt(e.to_string()))?, role))
    }

    async fn invitation_role(&self, tenant: &Id, email: &str) -> Result<Option<Role>> {
        let Some(email) = normalize_email(email) else { return Ok(None) };
        let conn = self.conn().await;
        let mut rows = conn
            .query("SELECT role FROM invitations WHERE tenant_id = ?1 AND email = ?2", [tenant.as_str(), email.as_str()])
            .await?;
        rows.next().await?.map(|r| parse_role(r.get(0)?)).transpose()
    }

    async fn member_role(&self, tenant: &Id, user: &Id) -> Result<Option<Role>> {
        role_of(&*self.conn().await, tenant, user).await
    }

    async fn member_access(&self, tenant: &Id, user: &Id) -> Result<Option<(Role, bool)>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT role, suspended_at IS NOT NULL FROM memberships WHERE tenant_id = ?1 AND user_id = ?2",
                [tenant.as_str(), user.as_str()],
            )
            .await?;
        rows.next().await?.map(|r| Ok((parse_role(r.get(0)?)?, r.get::<i64>(1)? != 0))).transpose()
    }

    async fn set_member_access(&self, tenant: &Id, user: &Id, on: bool) -> Result<()> {
        let conn = self.conn().await;
        // Counted and changed in one transaction, like a demotion.
        let tx = conn.transaction().await?;
        match role_of(&tx, tenant, user).await? {
            None => return Err(StoreError::NotFound),
            Some(Role::Owner) if !on && other_owners(&tx, tenant, user).await? == 0 => {
                let mut v = Validator::default();
                v.error("user", "the organisation's last owner can't be turned off; make someone else owner first");
                v.finish()?;
            }
            Some(_) => {}
        }
        // Turning off someone already off keeps when it first happened.
        let sql = if on {
            "UPDATE memberships SET suspended_at = NULL WHERE tenant_id = ?1 AND user_id = ?2"
        } else {
            "UPDATE memberships SET suspended_at = COALESCE(suspended_at, ?3) WHERE tenant_id = ?1 AND user_id = ?2"
        };
        tx.execute(sql, libsql::params![tenant.as_str(), user.as_str(), db_time(now())]).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn memberships(&self, user: &Id) -> Result<Vec<Membership>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT t.id, t.name, t.slug, t.created_at, m.role, m.suspended_at IS NOT NULL FROM memberships m
                 JOIN tenants t ON t.id = m.tenant_id WHERE m.user_id = ?1 ORDER BY t.name",
                [user.as_str()],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(r) = rows.next().await? {
            out.push(Membership {
                tenant: Tenant {
                    id: parse_id(r.get(0)?)?,
                    name: r.get(1)?,
                    slug: r.get(2)?,
                    created_at: parse_time(r.get(3)?)?,
                },
                role: parse_role(r.get(4)?)?,
                suspended: r.get::<i64>(5)? != 0,
            });
        }
        Ok(out)
    }

    async fn members(&self, tenant: &Id) -> Result<Vec<Member>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT u.id, u.email, u.name, u.created_at, m.role, m.created_at, m.suspended_at IS NOT NULL FROM memberships m
                 JOIN users u ON u.id = m.user_id WHERE m.tenant_id = ?1",
                [tenant.as_str()],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(r) = rows.next().await? {
            out.push(Member {
                user: user_from(&r, 0)?,
                role: parse_role(r.get(4)?)?,
                since: parse_time(r.get(5)?)?,
                suspended: r.get::<i64>(6)? != 0,
            });
        }
        out.sort_by(|a, b| a.role.cmp(&b.role).then_with(|| a.user.name.to_lowercase().cmp(&b.user.name.to_lowercase())));
        Ok(out)
    }

    async fn invitations(&self, tenant: &Id) -> Result<Vec<Invitation>> {
        let conn = self.conn().await;
        let cutoff = db_time(now() - chrono::Duration::days(INVITATION_DAYS));
        let mut rows = conn
            .query(
                "SELECT email, role, created_at FROM invitations WHERE tenant_id = ?1 AND created_at > ?2
                 ORDER BY created_at DESC",
                [tenant.as_str(), cutoff.as_str()],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(r) = rows.next().await? {
            out.push(Invitation { email: r.get(0)?, role: parse_role(r.get(1)?)?, sent_at: parse_time(r.get(2)?)? });
        }
        Ok(out)
    }

    async fn remove_member(&self, tenant: &Id, user: &Id) -> Result<()> {
        let conn = self.conn().await;
        // Counted and removed in one transaction, like a demotion.
        let tx = conn.transaction().await?;
        match role_of(&tx, tenant, user).await? {
            None => return Err(StoreError::NotFound),
            Some(Role::Owner) => {
                if other_owners(&tx, tenant, user).await? == 0 {
                    let mut v = Validator::default();
                    v.error("user", "the organisation's last owner can't be removed; make someone else owner first");
                    v.finish()?;
                }
            }
            Some(_) => {}
        }
        tx.execute("DELETE FROM memberships WHERE tenant_id = ?1 AND user_id = ?2", [tenant.as_str(), user.as_str()]).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn cancel_invitation(&self, tenant: &Id, email: &str) -> Result<()> {
        let Some(email) = normalize_email(email) else { return Err(StoreError::NotFound) };
        let conn = self.conn().await;
        let n = conn.execute("DELETE FROM invitations WHERE tenant_id = ?1 AND email = ?2", [tenant.as_str(), email.as_str()]).await?;
        if n == 0 {
            return Err(StoreError::NotFound);
        }
        Ok(())
    }

    async fn local_candidates(&self) -> Result<Vec<User>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT u.id, u.email, u.name, u.created_at FROM users u
                 ORDER BY (u.email LIKE '%.local' OR u.email LIKE '%.invalid'),
                    (SELECT COUNT(*) FROM courses c JOIN memberships m ON m.tenant_id = c.tenant_id
                     WHERE m.user_id = u.id AND c.deleted_at IS NULL) DESC,
                    u.created_at, u.id",
                (),
            )
            .await?;
        let mut out = Vec::new();
        while let Some(r) = rows.next().await? {
            out.push(user_from(&r, 0)?);
        }
        Ok(out)
    }

    async fn user_count(&self) -> Result<u64> {
        let conn = self.conn().await;
        let mut rows = conn.query("SELECT COUNT(*) FROM users", ()).await?;
        Ok(rows.next().await?.map(|r| r.get::<i64>(0)).transpose()?.unwrap_or(0).max(0) as u64)
    }

    async fn has_open_invitation(&self, email: &str) -> Result<bool> {
        let Some(email) = normalize_email(email) else { return Ok(false) };
        let cutoff = db_time(now() - chrono::Duration::days(INVITATION_DAYS));
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT 1 FROM invitations WHERE email = ?1 AND token_hash IS NOT NULL AND created_at > ?2 LIMIT 1",
                libsql::params![email, cutoff],
            )
            .await?;
        Ok(rows.next().await?.is_some())
    }

    async fn purge_expired_sessions(&self) -> Result<u64> {
        let conn = self.conn().await;
        Ok(conn.execute("DELETE FROM sessions WHERE expires_at < ?1", [db_time(now())]).await?)
    }

    async fn create_session(&self, user: &Id, token_hash: &str, expires_at: Timestamp) -> Result<()> {
        let conn = self.conn().await;
        conn.execute(
            "INSERT INTO sessions (token_hash, user_id, created_at, expires_at) VALUES (?1, ?2, ?3, ?4)",
            libsql::params![token_hash, user.as_str(), db_time(now()), db_time(expires_at)],
        )
        .await?;
        Ok(())
    }

    async fn session_user(&self, token_hash: &str) -> Result<User> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT u.id, u.email, u.name, u.created_at, s.expires_at FROM sessions s
                 JOIN users u ON u.id = s.user_id WHERE s.token_hash = ?1",
                [token_hash],
            )
            .await?;
        let row = rows.next().await?.ok_or(StoreError::NotFound)?;
        if parse_time(row.get(4)?)? <= now() {
            drop(rows);
            conn.execute("DELETE FROM sessions WHERE token_hash = ?1", [token_hash]).await?;
            return Err(StoreError::NotFound);
        }
        user_from(&row, 0)
    }

    async fn delete_session(&self, token_hash: &str) -> Result<()> {
        let conn = self.conn().await;
        conn.execute("DELETE FROM sessions WHERE token_hash = ?1", [token_hash]).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_email;

    #[test]
    fn emails() {
        assert_eq!(normalize_email("  Ada@Example.COM "), Some("ada@example.com".into()));
        for bad in ["", "ada", "ada@", "@x.com", "ada@localhost", "a da@x.com", "ada@x."] {
            assert_eq!(normalize_email(bad), None, "{bad}");
        }
        // A look-alike that case-folds to ASCII is refused, never matched.
        for lookalike in ["\u{212A}elvin@example.com", "ada@\u{17F}chool.example.com", "\u{131}da@example.com"] {
            assert_eq!(normalize_email(lookalike), None, "{lookalike}");
        }
    }
}
