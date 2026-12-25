//! What an organisation stores, for its quota: its media files, the theme
//! packs it added, the documents of every saved revision of its courses, and where
//! the learners its LMSs sent stand. (A course's current document is also its
//! newest revision, so it is counted once.)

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

/// What the learners an organisation's LMSs sent take. Triggers keep the total
/// (see the migrations).
pub(crate) async fn lti_bytes(conn: &libsql::Connection, tenant: &Id) -> Result<u64> {
    let mut rows = conn.query("SELECT bytes FROM tenant_lti_bytes WHERE tenant_id = ?1", [tenant.as_str()]).await?;
    Ok(rows.next().await?.map(|r| r.get::<i64>(0)).transpose()?.unwrap_or(0).max(0) as u64)
}

/// How many theme packs an organisation added, and their size together,
/// leaving out `except`. The ones SCORMCraft installs aren't counted.
pub(crate) async fn theme_packs(conn: &libsql::Connection, tenant: &Id, except: &str) -> Result<(usize, u64)> {
    let mut rows = conn
        .query(
            "SELECT COUNT(*), COALESCE(SUM(bytes), 0) FROM theme_packs WHERE tenant_id = ?1 AND builtin = 0 AND id <> ?2",
            [tenant.as_str(), except],
        )
        .await?;
    let Some(row) = rows.next().await? else { return Ok((0, 0)) };
    Ok((row.get::<i64>(0)?.max(0) as usize, row.get::<i64>(1)?.max(0) as u64))
}

pub(crate) async fn used(conn: &libsql::Connection, tenant: &Id) -> Result<u64> {
    Ok(asset_bytes(conn, tenant).await? + doc_bytes(conn, tenant).await? + theme_packs(conn, tenant, "").await?.1 + lti_bytes(conn, tenant).await?)
}

/// Room set aside for an upload that is being written; given back on drop
/// (by then the stored row counts for itself).
pub struct Reservation {
    map: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, u64>>>,
    tenant: String,
    /// Bytes the upload may take.
    pub allowed: u64,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut m = self.map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = m.get_mut(&self.tenant) {
            *n = n.saturating_sub(self.allowed);
            if *n == 0 {
                m.remove(&self.tenant);
            }
        }
    }
}

impl Database {
    /// Set aside room for one upload of at most `max_bytes`: what is left of
    /// the quota after what is stored and what other uploads in flight have
    /// reserved, capped at `max_bytes`. `StorageFull` when none is left.
    /// Concurrent uploads therefore cannot overshoot the quota.
    pub async fn reserve_storage(&self, tenant: &Id, max_bytes: u64) -> Result<Reservation> {
        let quota = self.storage_quota();
        let _gate = self.reserve_gate.lock().await;
        // Read the reservations before the stored total: an upload that
        // finishes in between is then counted twice (safe), never missed.
        let held = self.reserved.lock().unwrap_or_else(|e| e.into_inner()).get(tenant.as_str()).copied().unwrap_or(0);
        let mut allowed = max_bytes;
        if quota > 0 {
            let used = self.storage_used(tenant).await?.saturating_add(held);
            if used >= quota {
                return Err(StoreError::StorageFull { quota });
            }
            allowed = allowed.min(quota - used);
        }
        *self.reserved.lock().unwrap_or_else(|e| e.into_inner()).entry(tenant.as_str().to_owned()).or_insert(0) += allowed;
        Ok(Reservation { map: self.reserved.clone(), tenant: tenant.as_str().to_owned(), allowed })
    }

    /// Bytes the organisation has stored: media files, theme packs, saved revisions and learners' places.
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
