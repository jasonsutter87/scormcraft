//! Users, tenant memberships and login sessions.

use async_trait::async_trait;
use podium_auth::Role;
use podium_core::{now, Id, Timestamp, Validator};
use serde::{Deserialize, Serialize};

use crate::tenants::{parse_id, parse_time};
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
}

#[async_trait]
pub trait UserStore: Send + Sync {
    /// `password_hash` is a PHC string from `podium_auth::hash_password`.
    async fn create_user(&self, email: &str, name: &str, password_hash: &str) -> Result<User>;
    async fn get_user(&self, id: &Id) -> Result<User>;
    /// The user and their password hash, for login.
    async fn find_login(&self, email: &str) -> Result<(User, String)>;

    async fn add_member(&self, tenant: &Id, user: &Id, role: Role) -> Result<()>;
    async fn member_role(&self, tenant: &Id, user: &Id) -> Result<Option<Role>>;
    async fn memberships(&self, user: &Id) -> Result<Vec<Membership>>;

    async fn create_session(&self, user: &Id, token_hash: &str, expires_at: Timestamp) -> Result<()>;
    /// The user behind an unexpired session.
    async fn session_user(&self, token_hash: &str) -> Result<User>;
    async fn delete_session(&self, token_hash: &str) -> Result<()>;
}

/// Lower-cased, trimmed email, or `None` if it doesn't look like one.
pub fn normalize_email(email: &str) -> Option<String> {
    let e = email.trim().to_lowercase();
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

#[async_trait]
impl UserStore for Database {
    async fn create_user(&self, email: &str, name: &str, password_hash: &str) -> Result<User> {
        let mut v = Validator::default();
        let email = normalize_email(email);
        if email.is_none() {
            v.error("email", "is not a valid email address");
        }
        v.len_between("name", name.trim(), 1, podium_core::limits::MAX_NAME);
        v.finish()?;

        let user = User { id: Id::new(), email: email.unwrap(), name: name.trim().into(), created_at: now() };
        let conn = self.conn().await;
        let res = conn
            .execute(
                "INSERT INTO users (id, email, name, password_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                libsql::params![
                    user.id.as_str(),
                    user.email.as_str(),
                    user.name.as_str(),
                    password_hash,
                    user.created_at.to_rfc3339()
                ],
            )
            .await;
        match res {
            Ok(_) => Ok(user),
            Err(e) if e.to_string().contains("UNIQUE") => Err(StoreError::AlreadyExists),
            Err(e) => Err(e.into()),
        }
    }

    async fn get_user(&self, id: &Id) -> Result<User> {
        let conn = self.conn().await;
        let mut rows = conn
            .query("SELECT id, email, name, created_at FROM users WHERE id = ?1", [id.as_str()])
            .await?;
        user_from(&rows.next().await?.ok_or(StoreError::NotFound)?, 0)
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
        conn.execute(
            "INSERT INTO memberships (tenant_id, user_id, role, created_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (tenant_id, user_id) DO UPDATE SET role = excluded.role",
            libsql::params![tenant.as_str(), user.as_str(), role.as_str(), now().to_rfc3339()],
        )
        .await?;
        Ok(())
    }

    async fn member_role(&self, tenant: &Id, user: &Id) -> Result<Option<Role>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT role FROM memberships WHERE tenant_id = ?1 AND user_id = ?2",
                [tenant.as_str(), user.as_str()],
            )
            .await?;
        match rows.next().await? {
            None => Ok(None),
            Some(r) => {
                let s: String = r.get(0)?;
                Role::parse(&s).map(Some).ok_or_else(|| StoreError::Corrupt(format!("unknown role {s:?}")))
            }
        }
    }

    async fn memberships(&self, user: &Id) -> Result<Vec<Membership>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT t.id, t.name, t.slug, t.created_at, m.role FROM memberships m
                 JOIN tenants t ON t.id = m.tenant_id WHERE m.user_id = ?1 ORDER BY t.name",
                [user.as_str()],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(r) = rows.next().await? {
            let role: String = r.get(4)?;
            out.push(Membership {
                tenant: Tenant {
                    id: parse_id(r.get(0)?)?,
                    name: r.get(1)?,
                    slug: r.get(2)?,
                    created_at: parse_time(r.get(3)?)?,
                },
                role: Role::parse(&role).ok_or_else(|| StoreError::Corrupt(format!("unknown role {role:?}")))?,
            });
        }
        Ok(out)
    }

    async fn create_session(&self, user: &Id, token_hash: &str, expires_at: Timestamp) -> Result<()> {
        let conn = self.conn().await;
        conn.execute(
            "INSERT INTO sessions (token_hash, user_id, created_at, expires_at) VALUES (?1, ?2, ?3, ?4)",
            libsql::params![token_hash, user.as_str(), now().to_rfc3339(), expires_at.to_rfc3339()],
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
    }
}
