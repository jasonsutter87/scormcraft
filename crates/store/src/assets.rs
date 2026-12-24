//! Media assets: metadata in the database, bytes in a [`BlobStore`].

use std::sync::Arc;

use async_trait::async_trait;
use scormcraft_core::schema::{Asset, AssetType, LocalizedString};
use scormcraft_core::{now, AssetPath, Id, MimeType, Validate};

use tokio::io::{AsyncRead, AsyncReadExt};

use crate::blob::BlobReader;
use crate::rows::db_time;
use crate::{BlobStore, Database, Result, StoreError};

/// An upload's description, before it has an id or a storage location. The
/// bytes are streamed separately.
#[derive(Debug, Clone)]
pub struct NewAsset {
    pub name: String,
    pub mime_type: MimeType,
    pub alt: Option<LocalizedString>,
    pub tags: Vec<String>,
}

#[async_trait]
pub trait AssetStore: Send + Sync {
    /// Stream `data` into storage and record it. More than `max_bytes` is
    /// [`StoreError::TooLarge`] and an empty file is `Invalid`; either way
    /// nothing is kept.
    async fn create_asset(
        &self,
        tenant: &Id,
        upload: NewAsset,
        data: &mut (dyn AsyncRead + Send + Unpin),
        max_bytes: u64,
        actor: Option<&Id>,
    ) -> Result<Asset>;
    async fn get_asset(&self, tenant: &Id, id: &Id) -> Result<Asset>;
    /// The asset and a reader for its bytes, by bundle path (`media/<id>.png`).
    async fn open_asset_by_path(&self, tenant: &Id, path: &str) -> Result<(Asset, BlobReader, u64)>;
    async fn open_asset(&self, tenant: &Id, id: &Id) -> Result<(Asset, BlobReader, u64)>;
    async fn list_assets(&self, tenant: &Id) -> Result<Vec<Asset>>;
    async fn delete_asset(&self, tenant: &Id, id: &Id) -> Result<()>;
}

/// Media types SCORMCraft accepts, and the asset kind and file extension each maps to.
const ALLOWED: &[(&str, AssetType, &str)] = &[
    ("image/png", AssetType::Image, "png"),
    ("image/jpeg", AssetType::Image, "jpg"),
    ("image/gif", AssetType::Image, "gif"),
    ("image/webp", AssetType::Image, "webp"),
    ("image/avif", AssetType::Image, "avif"),
    ("image/svg+xml", AssetType::Image, "svg"),
    ("video/mp4", AssetType::Video, "mp4"),
    ("video/webm", AssetType::Video, "webm"),
    ("audio/mpeg", AssetType::Audio, "mp3"),
    ("audio/wav", AssetType::Audio, "wav"),
    ("audio/ogg", AssetType::Audio, "ogg"),
    ("audio/mp4", AssetType::Audio, "m4a"),
    ("font/woff2", AssetType::Font, "woff2"),
    ("font/woff", AssetType::Font, "woff"),
    ("font/ttf", AssetType::Font, "ttf"),
    ("font/otf", AssetType::Font, "otf"),
    ("application/pdf", AssetType::Document, "pdf"),
    ("text/vtt", AssetType::Document, "vtt"),
];

fn classify(mime: &MimeType) -> Option<(AssetType, &'static str)> {
    let m = mime.as_str().to_ascii_lowercase();
    ALLOWED.iter().find(|(t, ..)| *t == m).map(|(_, k, e)| (*k, *e))
}

/// The asset store: the database for metadata plus a blob store for bytes.
#[derive(Clone)]
pub struct Assets {
    db: Database,
    blobs: Arc<dyn BlobStore>,
}

impl Assets {
    pub fn new(db: Database, blobs: Arc<dyn BlobStore>) -> Self {
        Self { db, blobs }
    }

    /// Changes whenever a course of the organisation is made or saved.
    pub async fn courses_version(&self, tenant: &Id) -> Result<(u64, u64)> {
        let conn = self.db.conn().await;
        let mut rows = conn.query(&format!("SELECT {COURSES_VERSION}"), [tenant.as_str()]).await?;
        let row = rows.next().await?.ok_or(StoreError::NotFound)?;
        Ok((row.get(0)?, row.get(1)?))
    }

    /// Delete an asset, unless a course was made or saved since `version`, or
    /// one shared by link shows it: then nothing happens, and the answer is
    /// `false`.
    pub async fn delete_asset_at(&self, tenant: &Id, id: &Id, version: (u64, u64)) -> Result<bool> {
        let conn = self.db.conn().await;
        let n = conn
            .execute(
                &format!("DELETE FROM assets WHERE tenant_id = ?1 AND id = ?2 AND (?3, ?4) = (SELECT {COURSES_VERSION})
                     AND NOT EXISTS (SELECT 1 FROM publication_media m
                        JOIN courses c ON c.tenant_id = m.tenant_id AND c.id = m.course_id AND c.deleted_at IS NULL
                        WHERE m.tenant_id = ?1 AND m.path LIKE 'media/' || ?2 || '.%')"),
                libsql::params![tenant.as_str(), id.as_str(), version.0, version.1],
            )
            .await?;
        drop(conn);
        if n > 0 {
            self.blobs.delete(&blob_key(tenant, id)).await?;
            return Ok(true);
        }
        // Gone already, or is it the courses?
        self.get_asset(tenant, id).await.map(|_| false)
    }
}

/// How many courses the organisation has, with those in the bin, and how
/// often they were saved: both only grow.
const COURSES_VERSION: &str = "COUNT(*), COALESCE(SUM(revision), 0) FROM courses WHERE tenant_id = ?1";

/// Is this a kind of file that is kept at all? The same error as storing it.
pub fn check_kind(mime: &MimeType) -> Result<()> {
    classify(mime).map(|_| ()).ok_or_else(|| unsupported_type(mime))
}

fn blob_key(tenant: &Id, id: &Id) -> String {
    format!("{tenant}/{id}")
}

fn from_row(row: &libsql::Row) -> Result<Asset> {
    serde_json::from_str(&row.get::<String>(0)?).map_err(|e| StoreError::Corrupt(e.to_string()))
}

/// The Validation error for a media type outside [`ALLOWED`].
fn unsupported_type(mime: &MimeType) -> StoreError {
    let mut v = scormcraft_core::Validator::default();
    v.error("mimeType", format!("unsupported media type {mime}"));
    v.finish().unwrap_err().into()
}

/// The record for a new upload. Its bytes are stored under its id.
/// `size` is filled in once the bytes are stored.
fn new_record(tenant: &Id, upload: &NewAsset, kind: AssetType, ext: &str, actor: Option<&Id>) -> Asset {
    let id = Id::new();
    let at = now();
    Asset {
        // Courses store this path verbatim (`media/<id>.<ext>`), the server
        // serves it at `/api/v1/tenants/{t}/media/{file}` and exports bundle it
        // there, so the shape is permanent.
        path: AssetPath::try_from(format!("media/{id}.{ext}")).expect("generated path is safe"),
        id,
        tenant_id: Some(tenant.clone()),
        name: upload.name.clone(),
        kind,
        mime_type: upload.mime_type.clone(),
        size: 0,
        dimensions: None,
        duration: None,
        alt: upload.alt.clone(),
        tags: upload.tags.clone(),
        uploaded_by: actor.map(|a| a.to_string()),
        created_at: at,
        updated_at: at,
    }
}

/// `metadata` is the whole record and what every read decodes; the other
/// columns are copies for querying. `kind` receives the extension (see the
/// note on `MIGRATIONS`).
async fn insert_row(conn: &libsql::Connection, tenant: &Id, asset: &Asset, ext: &str, key: &str) -> Result<()> {
    let meta = serde_json::to_string(asset).map_err(|e| StoreError::Corrupt(e.to_string()))?;
    conn.execute(
        "INSERT INTO assets (id, tenant_id, name, kind, mime_type, size, blob_key, metadata, created_at, path)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        libsql::params![
            asset.id.as_str(),
            tenant.as_str(),
            asset.name.as_str(),
            ext,
            asset.mime_type.as_str(),
            asset.size,
            key,
            meta,
            db_time(asset.created_at),
            asset.path.as_str()
        ],
    )
    .await?;
    Ok(())
}

#[async_trait]
impl AssetStore for Assets {
    /// Bytes are written before the row, and removed again if they break a
    /// rule or the row can't be inserted.
    async fn create_asset(
        &self,
        tenant: &Id,
        upload: NewAsset,
        data: &mut (dyn AsyncRead + Send + Unpin),
        max_bytes: u64,
        actor: Option<&Id>,
    ) -> Result<Asset> {
        let (kind, ext) = classify(&upload.mime_type).ok_or_else(|| unsupported_type(&upload.mime_type))?;
        let mut asset = new_record(tenant, &upload, kind, ext, actor);
        asset.check()?;

        let key = blob_key(tenant, &asset.id);
        // The organisation's room left, if it has a quota: a file that
        // doesn't fit is cut off the same way one over the size limit is.
        let quota = self.db.storage_quota();
        let reservation = self.db.reserve_storage(tenant, max_bytes).await?;
        let allowed = reservation.allowed;
        // One byte over the limit is enough to know it is too large.
        let mut limited = data.take(allowed.saturating_add(1));
        let size = self.blobs.put(&key, &mut limited).await?;
        asset.size = size;
        let stored = async {
            if size > allowed {
                return Err(if allowed < max_bytes { StoreError::StorageFull { quota } } else { StoreError::TooLarge { limit: max_bytes } });
            }
            if size == 0 {
                let mut v = scormcraft_core::Validator::default();
                v.error("body", "file is empty");
                v.finish()?;
            }
            asset.check()?;
            insert_row(&*self.db.conn().await, tenant, &asset, ext, &key).await
        }
        .await;
        if let Err(e) = stored {
            let _ = self.blobs.delete(&key).await;
            return Err(e);
        }
        Ok(asset)
    }

    async fn get_asset(&self, tenant: &Id, id: &Id) -> Result<Asset> {
        let conn = self.db.conn().await;
        let mut rows = conn
            .query("SELECT metadata FROM assets WHERE id = ?1 AND tenant_id = ?2", [id.as_str(), tenant.as_str()])
            .await?;
        from_row(&rows.next().await?.ok_or(StoreError::NotFound)?)
    }

    async fn open_asset_by_path(&self, tenant: &Id, path: &str) -> Result<(Asset, BlobReader, u64)> {
        let conn = self.db.conn().await;
        let mut rows = conn
            .query("SELECT metadata FROM assets WHERE tenant_id = ?1 AND path = ?2", [tenant.as_str(), path])
            .await?;
        let asset = from_row(&rows.next().await?.ok_or(StoreError::NotFound)?)?;
        drop(rows);
        drop(conn);
        let (bytes, len) = self.blobs.open(&blob_key(tenant, &asset.id)).await?;
        Ok((asset, bytes, len))
    }

    async fn open_asset(&self, tenant: &Id, id: &Id) -> Result<(Asset, BlobReader, u64)> {
        let asset = self.get_asset(tenant, id).await?;
        let (bytes, len) = self.blobs.open(&blob_key(tenant, id)).await?;
        Ok((asset, bytes, len))
    }

    async fn list_assets(&self, tenant: &Id) -> Result<Vec<Asset>> {
        let conn = self.db.conn().await;
        let mut rows = conn
            .query("SELECT metadata FROM assets WHERE tenant_id = ?1 ORDER BY created_at DESC", [tenant.as_str()])
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(from_row(&row)?);
        }
        Ok(out)
    }

    async fn delete_asset(&self, tenant: &Id, id: &Id) -> Result<()> {
        let conn = self.db.conn().await;
        let n = conn
            .execute("DELETE FROM assets WHERE id = ?1 AND tenant_id = ?2", [id.as_str(), tenant.as_str()])
            .await?;
        drop(conn);
        if n == 0 {
            return Err(StoreError::NotFound);
        }
        self.blobs.delete(&blob_key(tenant, id)).await
    }
}

