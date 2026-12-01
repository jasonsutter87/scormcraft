//! What an organisation stores, for its quota: its media files plus the
//! documents of every saved revision of its courses. (A course's current
//! document is also its newest revision, so it is counted once.)

use scormcraft_core::Id;

use crate::{Database, Result, StoreError};

/// Bytes of media files an organisation has stored.
async fn asset_bytes(conn: &libsql::Connection, tenant: &Id) -> Result<u64> {
    let mut rows = conn.query("SELECT COALESCE(SUM(size), 0) FROM assets WHERE tenant_id = ?1", [tenant.as_str()]).await?;
    Ok(rows.next().await?.map(|r| r.get::<i64>(0)).transpose()?.unwrap_or(0).max(0) as u64)
}

async fn doc_bytes(conn: &libsql::Connection, tenant: &Id) -> Result<u64> {
    let mut rows = conn.query("SELECT bytes FROM tenant_doc_bytes WHERE tenant_id = ?1", [tenant.as_str()]).await?;
    Ok(rows.next().await?.map(|r| r.get::<i64>(0)).transpose()?.unwrap_or(0).max(0) as u64)
}

/// Add `delta` (negative when revisions are pruned) to the organisation's
/// stored-document total.
pub(crate) async fn add_doc_bytes(conn: &libsql::Connection, tenant: &Id, delta: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO tenant_doc_bytes (tenant_id, bytes) VALUES (?1, MAX(?2, 0))
         ON CONFLICT (tenant_id) DO UPDATE SET bytes = MAX(bytes + ?2, 0)",
        libsql::params![tenant.as_str(), delta],
    )
    .await?;
    Ok(())
}

pub(crate) async fn used(conn: &libsql::Connection, tenant: &Id) -> Result<u64> {
    Ok(asset_bytes(conn, tenant).await? + doc_bytes(conn, tenant).await?)
}

impl Database {
    /// Bytes the organisation has stored: media files and saved revisions.
    pub async fn storage_used(&self, tenant: &Id) -> Result<u64> {
        used(&*self.conn().await, tenant).await
    }

    /// `StorageFull` when storing `extra` more bytes would pass the quota.
    pub async fn ensure_room(&self, tenant: &Id, extra: u64) -> Result<()> {
        let quota = self.storage_quota();
        if quota > 0 && self.storage_used(tenant).await?.saturating_add(extra) > quota {
            return Err(StoreError::StorageFull { quota });
        }
        Ok(())
    }
}
