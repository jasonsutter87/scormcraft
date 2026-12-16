//! Theme packs, stored once per organisation and shared by all its courses.
//!
//! A pack is kept as its validated JSON. The font and media paths in it
//! already point at the organisation's uploaded assets (the server uploads
//! them first); this module only stores and returns the document.

use async_trait::async_trait;
use scormcraft_core::{now, Id, Issue, Timestamp, ValidationErrors};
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

/// What listing packs' versions needs, without reading their documents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemePackVersion {
    pub id: String,
    pub version: String,
    pub builtin: bool,
}

/// Largest stored pack document, in bytes. The shipped ones are under 400 KB.
pub const MAX_PACK_DOCUMENT: usize = scormcraft_theme_packs::archive::MAX_MANIFEST_BYTES;
/// Most packs an organisation may add, besides the shipped ones.
pub const MAX_TENANT_PACKS: usize = 50;
/// Most bytes those packs' documents may take together. Listing reads them all.
pub const MAX_TENANT_PACK_BYTES: u64 = 16 * 1024 * 1024;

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
    /// The id and version of every pack of the tenant, by id.
    async fn theme_pack_versions(&self, tenant: &Id) -> Result<Vec<ThemePackVersion>>;
    /// Deleting a built-in pack also records that the tenant removed it.
    async fn delete_theme_pack(&self, tenant: &Id, id: &str) -> Result<()>;
    /// Ids of the built-in packs the tenant deleted, by id.
    async fn removed_builtin_packs(&self, tenant: &Id) -> Result<Vec<String>>;
}

/// A pack's row as read, its document not parsed yet: that is done once the
/// database connection, which every request shares, has been given back.
struct Stored {
    document: String,
    builtin: bool,
    created_at: Timestamp,
    updated_at: Timestamp,
}

impl Stored {
    fn read(row: &libsql::Row) -> Result<Stored> {
        Ok(Stored {
            document: row.get(0)?,
            builtin: row.get::<i64>(1)? != 0,
            created_at: parse_time(row.get(2)?)?,
            updated_at: parse_time(row.get(3)?)?,
        })
    }

    fn parse(self) -> Result<ThemePackRecord> {
        Ok(ThemePackRecord {
            pack: serde_json::from_str(&self.document).map_err(|e| StoreError::Corrupt(e.to_string()))?,
            builtin: self.builtin,
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }
}

/// [`crate::cpu`], for work that can fail.
async fn on_cpu<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    crate::cpu(work).await.map_err(|e| StoreError::Corrupt(e.to_string()))?
}

const COLUMNS: &str = "document, builtin, created_at, updated_at";

#[async_trait]
impl ThemePackStore for Database {
    async fn put_theme_pack(&self, tenant: &Id, pack: ThemePack, builtin: bool) -> Result<ThemePackRecord> {
        let (pack, document) = on_cpu(move || {
            pack.check_stored()?;
            let document = serde_json::to_string(&pack).map_err(|e| StoreError::Corrupt(e.to_string()))?;
            Ok((pack, document))
        })
        .await?;
        let bytes = document.len() as u64;
        let at = now();
        let conn = self.conn().await;
        if !builtin {
            if document.len() > MAX_PACK_DOCUMENT {
                return Err(StoreError::TooLarge { limit: MAX_PACK_DOCUMENT as u64 });
            }
            let (count, stored) = crate::usage::theme_packs(&conn, tenant, &pack.id).await?;
            if count >= MAX_TENANT_PACKS || stored + bytes > MAX_TENANT_PACK_BYTES {
                let message = format!(
                    "an organisation can keep {MAX_TENANT_PACKS} theme packs of its own, {} MB together; delete one first",
                    MAX_TENANT_PACK_BYTES / (1024 * 1024)
                );
                return Err(StoreError::Invalid(ValidationErrors(vec![Issue { path: String::new(), message }])));
            }
            let quota = self.storage_quota();
            if quota > 0 && crate::usage::used(&conn, tenant).await?.saturating_add(bytes) > quota {
                return Err(StoreError::StorageFull { quota });
            }
        }
        conn.execute(
            "INSERT INTO theme_packs (tenant_id, id, name, version, builtin, document, created_at, updated_at, bytes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?8)
             ON CONFLICT (tenant_id, id) DO UPDATE SET
                name = excluded.name, version = excluded.version, builtin = excluded.builtin,
                document = excluded.document, updated_at = excluded.updated_at, bytes = excluded.bytes",
            libsql::params![
                tenant.as_str(),
                pack.id.as_str(),
                pack.name.as_str(),
                pack.version.as_str(),
                builtin as i64,
                document,
                db_time(at),
                bytes as i64
            ],
        )
        .await?;
        let mut rows =
            conn.query("SELECT created_at, updated_at FROM theme_packs WHERE tenant_id = ?1 AND id = ?2", [tenant.as_str(), pack.id.as_str()]).await?;
        let row = rows.next().await?.ok_or(StoreError::NotFound)?;
        Ok(ThemePackRecord { builtin, created_at: parse_time(row.get(0)?)?, updated_at: parse_time(row.get(1)?)?, pack })
    }

    async fn get_theme_pack(&self, tenant: &Id, id: &str) -> Result<ThemePackRecord> {
        let stored = {
            let conn = self.conn().await;
            let mut rows = conn
                .query(&format!("SELECT {COLUMNS} FROM theme_packs WHERE tenant_id = ?1 AND id = ?2"), [tenant.as_str(), id])
                .await?;
            Stored::read(&rows.next().await?.ok_or(StoreError::NotFound)?)?
        };
        on_cpu(move || stored.parse()).await
    }

    async fn list_theme_packs(&self, tenant: &Id) -> Result<Vec<ThemePackRecord>> {
        let stored = {
            let conn = self.conn().await;
            let mut rows = conn
                .query(&format!("SELECT {COLUMNS} FROM theme_packs WHERE tenant_id = ?1 ORDER BY id"), [tenant.as_str()])
                .await?;
            let mut out = Vec::new();
            while let Some(row) = rows.next().await? {
                out.push(Stored::read(&row)?);
            }
            out
        };
        on_cpu(move || stored.into_iter().map(Stored::parse).collect()).await
    }

    async fn theme_pack_versions(&self, tenant: &Id) -> Result<Vec<ThemePackVersion>> {
        let conn = self.conn().await;
        let mut rows = conn.query("SELECT id, version, builtin FROM theme_packs WHERE tenant_id = ?1 ORDER BY id", [tenant.as_str()]).await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(ThemePackVersion { id: row.get(0)?, version: row.get(1)?, builtin: row.get::<i64>(2)? != 0 });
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
