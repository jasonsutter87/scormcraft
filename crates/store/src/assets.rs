//! Media assets: metadata in the database, bytes in a [`BlobStore`].

use std::sync::Arc;

use async_trait::async_trait;
use podium_core::schema::{Asset, AssetType, LocalizedString};
use podium_core::{now, AssetPath, Id, MimeType, Validate};

use crate::rows::db_time;
use crate::{BlobStore, Database, Result, StoreError};

/// An upload, before it has an id or a storage location.
#[derive(Debug, Clone)]
pub struct NewAsset {
    pub name: String,
    pub mime_type: MimeType,
    pub bytes: Vec<u8>,
    pub alt: Option<LocalizedString>,
    pub tags: Vec<String>,
}

#[async_trait]
pub trait AssetStore: Send + Sync {
    async fn create_asset(&self, tenant: &Id, upload: NewAsset, actor: Option<&Id>) -> Result<Asset>;
    async fn get_asset(&self, tenant: &Id, id: &Id) -> Result<Asset>;
    /// The asset and its bytes, by bundle path (`media/<id>.png`).
    async fn read_asset_by_path(&self, tenant: &Id, path: &str) -> Result<(Asset, Vec<u8>)>;
    async fn read_asset(&self, tenant: &Id, id: &Id) -> Result<(Asset, Vec<u8>)>;
    async fn list_assets(&self, tenant: &Id) -> Result<Vec<Asset>>;
    async fn delete_asset(&self, tenant: &Id, id: &Id) -> Result<()>;
}

/// Media types Podium accepts, and the asset kind and file extension each maps to.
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
}

fn blob_key(tenant: &Id, id: &Id) -> String {
    format!("{tenant}/{id}")
}

fn from_row(row: &libsql::Row) -> Result<Asset> {
    serde_json::from_str(&row.get::<String>(0)?).map_err(|e| StoreError::Corrupt(e.to_string()))
}

/// The Validation error for a media type outside [`ALLOWED`].
fn unsupported_type(mime: &MimeType) -> StoreError {
    let mut v = podium_core::Validator::default();
    v.error("mimeType", format!("unsupported media type {mime}"));
    v.finish().unwrap_err().into()
}

/// The record for a new upload. Its bytes are stored under its id.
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
        size: upload.bytes.len() as u64,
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
    /// Bytes are written before the row, and removed again if the row can't
    /// be inserted.
    async fn create_asset(&self, tenant: &Id, upload: NewAsset, actor: Option<&Id>) -> Result<Asset> {
        let (kind, ext) = classify(&upload.mime_type).ok_or_else(|| unsupported_type(&upload.mime_type))?;
        let asset = new_record(tenant, &upload, kind, ext, actor);
        asset.check()?;

        let key = blob_key(tenant, &asset.id);
        self.blobs.put(&key, &upload.bytes).await?;
        let conn = self.db.conn().await;
        if let Err(e) = insert_row(&conn, tenant, &asset, ext, &key).await {
            drop(conn);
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

    async fn read_asset_by_path(&self, tenant: &Id, path: &str) -> Result<(Asset, Vec<u8>)> {
        let conn = self.db.conn().await;
        let mut rows = conn
            .query("SELECT metadata FROM assets WHERE tenant_id = ?1 AND path = ?2", [tenant.as_str(), path])
            .await?;
        let asset = from_row(&rows.next().await?.ok_or(StoreError::NotFound)?)?;
        drop(rows);
        drop(conn);
        let bytes = self.blobs.get(&blob_key(tenant, &asset.id)).await?;
        Ok((asset, bytes))
    }

    async fn read_asset(&self, tenant: &Id, id: &Id) -> Result<(Asset, Vec<u8>)> {
        let asset = self.get_asset(tenant, id).await?;
        let bytes = self.blobs.get(&blob_key(tenant, id)).await?;
        Ok((asset, bytes))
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

