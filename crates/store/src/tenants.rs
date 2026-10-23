//! Tenants: the organisations that own courses and assets.

use async_trait::async_trait;
use podium_core::{now, Id, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{Database, Result, StoreError};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tenant {
    pub id: Id,
    pub name: String,
    /// URL-safe handle, unique across Podium.
    pub slug: String,
    pub created_at: Timestamp,
}

#[async_trait]
pub trait TenantStore: Send + Sync {
    async fn create_tenant(&self, name: &str, slug: &str) -> Result<Tenant>;
    async fn get_tenant(&self, id: &Id) -> Result<Tenant>;
}

pub(crate) fn parse_id(s: String) -> Result<Id> {
    Id::try_from(s).map_err(|e| StoreError::Corrupt(e.to_string()))
}

pub(crate) fn parse_time(s: String) -> Result<Timestamp> {
    chrono::DateTime::parse_from_rfc3339(&s)
        .map(|t| t.with_timezone(&chrono::Utc))
        .map_err(|e| StoreError::Corrupt(e.to_string()))
}

fn valid_slug(s: &str) -> bool {
    (1..=63).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
}

#[async_trait]
impl TenantStore for Database {
    async fn create_tenant(&self, name: &str, slug: &str) -> Result<Tenant> {
        let mut issues = podium_core::Validator::default();
        issues.len_between("name", name, 1, podium_core::limits::MAX_NAME);
        if !valid_slug(slug) {
            issues.error("slug", "must be 1-63 lowercase letters, digits or hyphens");
        }
        issues.finish()?;

        let tenant = Tenant { id: Id::new(), name: name.into(), slug: slug.into(), created_at: now() };
        let conn = self.conn().await;
        let res = conn
            .execute(
                "INSERT INTO tenants (id, name, slug, created_at) VALUES (?1, ?2, ?3, ?4)",
                libsql::params![tenant.id.as_str(), name, slug, tenant.created_at.to_rfc3339()],
            )
            .await;
        match res {
            Ok(_) => Ok(tenant),
            Err(e) if e.to_string().contains("UNIQUE") => Err(StoreError::AlreadyExists),
            Err(e) => Err(e.into()),
        }
    }

    async fn get_tenant(&self, id: &Id) -> Result<Tenant> {
        let conn = self.conn().await;
        let mut rows = conn
            .query("SELECT id, name, slug, created_at FROM tenants WHERE id = ?1", [id.as_str()])
            .await?;
        let row = rows.next().await?.ok_or(StoreError::NotFound)?;
        Ok(Tenant {
            id: parse_id(row.get(0)?)?,
            name: row.get(1)?,
            slug: row.get(2)?,
            created_at: parse_time(row.get(3)?)?,
        })
    }
}
