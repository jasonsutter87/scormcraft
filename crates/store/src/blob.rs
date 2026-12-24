//! Byte storage for media. Keys are bundle-safe relative paths.
//!
//! Bytes are streamed both ways, so a large file is never held in memory
//! whole.

use std::path::PathBuf;
use std::pin::Pin;

use async_trait::async_trait;
use scormcraft_core::is_safe_asset_path;
use tokio::io::{AsyncRead, AsyncSeek, AsyncWriteExt};

use crate::{Result, StoreError};

/// Bytes that can be read from anywhere in them, so the end of a big file
/// costs no more than its start.
pub trait BlobRead: AsyncRead + AsyncSeek + Send {}
impl<T: AsyncRead + AsyncSeek + Send> BlobRead for T {}

/// A blob's bytes, read on demand.
pub type BlobReader = Pin<Box<dyn BlobRead>>;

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
    /// Make folders `0700` and files `0600` (Unix), for a single-user desktop install.
    owner_only: bool,
}

impl LocalBlobStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), owner_only: false }
    }

    /// Like [`LocalBlobStore::new`], but every folder and file it creates is
    /// readable by its owner only (folders `0700`, files `0600`; Unix).
    pub fn owner_only(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), owner_only: true }
    }

    async fn make_dir(&self, dir: &std::path::Path) -> std::io::Result<()> {
        #[cfg(unix)]
        if self.owner_only {
            return tokio::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).await;
        }
        tokio::fs::create_dir_all(dir).await
    }

    async fn create_file(&self, path: &std::path::Path) -> std::io::Result<tokio::fs::File> {
        #[cfg(unix)]
        if self.owner_only {
            return tokio::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path).await;
        }
        tokio::fs::File::create(path).await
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
            self.make_dir(dir).await?;
        }
        // Write then rename, so a reader never sees a partial file.
        let tmp = path.with_extension("partial");
        let written = async {
            let mut file = self.create_file(&tmp).await?;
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
