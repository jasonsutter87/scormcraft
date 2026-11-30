//! Byte storage for media. Keys are bundle-safe relative paths.
//!
//! Bytes are streamed both ways, so a large file is never held in memory
//! whole.

use std::path::PathBuf;
use std::pin::Pin;

use async_trait::async_trait;
use scormcraft_core::is_safe_asset_path;
use tokio::io::{AsyncRead, AsyncWriteExt};

use crate::{Result, StoreError};

/// A blob's bytes, read on demand.
pub type BlobReader = Pin<Box<dyn AsyncRead + Send>>;

#[async_trait]
pub trait BlobStore: Send + Sync {
    /// Store everything `src` yields under `key` and return the byte count.
    /// Readers never see a partial blob, and a failed write (including an
    /// error from `src`) leaves nothing behind.
    async fn put(&self, key: &str, src: &mut (dyn AsyncRead + Send + Unpin)) -> Result<u64>;
    /// The blob's bytes and its length.
    async fn open(&self, key: &str) -> Result<(BlobReader, u64)>;
    async fn delete(&self, key: &str) -> Result<()>;
}

/// Blobs as files under a root directory.
#[derive(Debug, Clone)]
pub struct LocalBlobStore {
    root: PathBuf,
}

impl LocalBlobStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn path(&self, key: &str) -> Result<PathBuf> {
        if !is_safe_asset_path(key) {
            return Err(StoreError::Corrupt(format!("unsafe blob key {key:?}")));
        }
        Ok(self.root.join(key))
    }
}

#[async_trait]
impl BlobStore for LocalBlobStore {
    async fn put(&self, key: &str, src: &mut (dyn AsyncRead + Send + Unpin)) -> Result<u64> {
        let path = self.path(key)?;
        if let Some(dir) = path.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        // Write then rename, so a reader never sees a partial file.
        let tmp = path.with_extension("partial");
        let written = async {
            let mut file = tokio::fs::File::create(&tmp).await?;
            let n = tokio::io::copy(src, &mut file).await?;
            file.flush().await?;
            Ok::<_, std::io::Error>(n)
        }
        .await;
        match written {
            Ok(n) => {
                tokio::fs::rename(&tmp, &path).await?;
                Ok(n)
            }
            Err(e) => {
                let _ = tokio::fs::remove_file(&tmp).await;
                Err(e.into())
            }
        }
    }

    async fn open(&self, key: &str) -> Result<(BlobReader, u64)> {
        match tokio::fs::File::open(self.path(key)?).await {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(StoreError::NotFound),
            Err(e) => Err(e.into()),
            Ok(f) => {
                let len = f.metadata().await?.len();
                Ok((Box::pin(f), len))
            }
        }
    }

    async fn delete(&self, key: &str) -> Result<()> {
        match tokio::fs::remove_file(self.path(key)?).await {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => Ok(other?),
        }
    }
}
