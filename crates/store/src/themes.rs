//! Theme packs, stored once per organisation and shared by all its courses.
//!
//! A pack is kept as its validated JSON. The font and media paths in it
//! already point at the organisation's uploaded assets (the server uploads
//! them first); this module only stores and returns the document.

use async_trait::async_trait;
use scormcraft_core::{now, Id, Timestamp};
use scormcraft_theme_packs::ThemePack;

use crate::rows::{db_time, parse_time};
use crate::{Database, Result, StoreError};

#[derive(Debug, Clone, PartialEq)]
pub struct ThemePackRecord {
    pub pack: ThemePack,
    /// Shipped with SCORMCraft and kept in step with the build, not imported.
    pub builtin: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Scoped to a tenant, like every store; another tenant's pack is
/// indistinguishable from a missing one. Pack ids are unique per tenant.
#[async_trait]
pub trait ThemePackStore: Send + Sync {
    /// Store `pack`, replacing the tenant's pack of the same id (which keeps
    /// its creation time). The pack is checked as stored first.
    async fn put_theme_pack(&self, tenant: &Id, pack: ThemePack, builtin: bool) -> Result<ThemePackRecord>;
    async fn get_theme_pack(&self, tenant: &Id, id: &str) -> Result<ThemePackRecord>;
    /// Every pack of the tenant, by id.
    async fn list_theme_packs(&self, tenant: &Id) -> Result<Vec<ThemePackRecord>>;
    /// Deleting a built-in pack also records that the tenant removed it.
    async fn delete_theme_pack(&self, tenant: &Id, id: &str) -> Result<()>;
    /// Ids of the built-in packs the tenant deleted, by id.
    async fn removed_builtin_packs(&self, tenant: &Id) -> Result<Vec<String>>;
}

fn from_row(row: &libsql::Row) -> Result<ThemePackRecord> {
    let corrupt = |e: &dyn std::fmt::Display| StoreError::Corrupt(e.to_string());
    Ok(ThemePackRecord {
        pack: serde_json::from_str(&row.get::<String>(0)?).map_err(|e| corrupt(&e))?,
        builtin: row.get::<i64>(1)? != 0,
        created_at: parse_time(row.get(2)?)?,
        updated_at: parse_time(row.get(3)?)?,
    })
}

const COLUMNS: &str = "document, builtin, created_at, updated_at";

#[async_trait]
impl ThemePackStore for Database {
    async fn put_theme_pack(&self, tenant: &Id, pack: ThemePack, builtin: bool) -> Result<ThemePackRecord> {
        pack.check_stored()?;
        let document = serde_json::to_string(&pack).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        let at = now();
        let conn = self.conn().await;
        conn.execute(
            "INSERT INTO theme_packs (tenant_id, id, name, version, builtin, document, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
             ON CONFLICT (tenant_id, id) DO UPDATE SET
                name = excluded.name, version = excluded.version, builtin = excluded.builtin,
                document = excluded.document, updated_at = excluded.updated_at",
            libsql::params![
                tenant.as_str(),
                pack.id.as_str(),
                pack.name.as_str(),
                pack.version.as_str(),
                builtin as i64,
                document,
                db_time(at)
            ],
        )
        .await?;
        let mut rows = conn
            .query(
                &format!("SELECT {COLUMNS} FROM theme_packs WHERE tenant_id = ?1 AND id = ?2"),
                [tenant.as_str(), pack.id.as_str()],
            )
            .await?;
        from_row(&rows.next().await?.ok_or(StoreError::NotFound)?)
    }

    async fn get_theme_pack(&self, tenant: &Id, id: &str) -> Result<ThemePackRecord> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(&format!("SELECT {COLUMNS} FROM theme_packs WHERE tenant_id = ?1 AND id = ?2"), [tenant.as_str(), id])
            .await?;
        from_row(&rows.next().await?.ok_or(StoreError::NotFound)?)
    }

    async fn list_theme_packs(&self, tenant: &Id) -> Result<Vec<ThemePackRecord>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(&format!("SELECT {COLUMNS} FROM theme_packs WHERE tenant_id = ?1 ORDER BY id"), [tenant.as_str()])
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(from_row(&row)?);
        }
        Ok(out)
    }

    async fn delete_theme_pack(&self, tenant: &Id, id: &str) -> Result<()> {
        let conn = self.conn().await;
        let tx = conn.transaction().await?;
        let mut rows = tx.query("SELECT builtin FROM theme_packs WHERE tenant_id = ?1 AND id = ?2", [tenant.as_str(), id]).await?;
        let builtin = rows.next().await?.ok_or(StoreError::NotFound)?.get::<i64>(0)? != 0;
        drop(rows);
        tx.execute("DELETE FROM theme_packs WHERE tenant_id = ?1 AND id = ?2", [tenant.as_str(), id]).await?;
        if builtin {
            tx.execute(
                "INSERT INTO removed_builtin_packs (tenant_id, id, removed_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT (tenant_id, id) DO NOTHING",
                libsql::params![tenant.as_str(), id, db_time(now())],
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn removed_builtin_packs(&self, tenant: &Id) -> Result<Vec<String>> {
        let conn = self.conn().await;
        let mut rows = conn.query("SELECT id FROM removed_builtin_packs WHERE tenant_id = ?1 ORDER BY id", [tenant.as_str()]).await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(row.get::<String>(0)?);
        }
        Ok(out)
    }
}
