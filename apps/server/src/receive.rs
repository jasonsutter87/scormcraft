//! Taking in a file to import. It is written to a temporary file as it
//! arrives and read into memory only once the import has one of the server's
//! few slots, so however many are sent at once, and however slowly, they
//! don't fill the memory.

use axum::body::{Body, Bytes};
use axum::http::header::CONTENT_LENGTH;
use axum::http::HeaderMap;
use http_body_util::BodyExt;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use crate::error::{ApiError, ApiResult};
use crate::limit::ImportSlot;
use crate::AppState;

/// What `user` sent, at most `limit` bytes, and a slot to import it in.
/// `too_big` is what a longer file is told.
pub async fn file(s: &AppState, user: &str, headers: &HeaderMap, body: Body, limit: usize, too_big: impl Fn() -> String) -> ApiResult<(Bytes, ImportSlot)> {
    let _sending = s.limits.import(user)?;
    let declared = headers.get(CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
    if declared.is_some_and(|n| n > limit as u64) {
        return Err(ApiError::PayloadTooLarge(too_big()));
    }
    let kept = |e: std::io::Error| ApiError::Internal(format!("a file to import can't be kept in {}: {e}", std::env::temp_dir().display()));
    // It has no name, so nothing else opens it, and it goes when it is closed.
    let file = tokio::task::spawn_blocking(tempfile::tempfile).await.map_err(|e| ApiError::Internal(e.to_string()))?.map_err(kept)?;
    let mut file = tokio::fs::File::from_std(file);
    let mut body = body;
    let mut len = 0;
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|e| ApiError::Malformed(format!("the file didn't arrive whole: {e}")))?;
        let Some(data) = frame.data_ref() else { continue };
        len += data.len();
        if len > limit {
            return Err(ApiError::PayloadTooLarge(too_big()));
        }
        file.write_all(data).await.map_err(kept)?;
    }
    file.flush().await.map_err(kept)?;
    let slot = s.limits.import_slot().await?;
    file.rewind().await.map_err(kept)?;
    let mut file = file.into_std().await;
    let bytes = slot
        .run(move || {
            let mut bytes = Vec::with_capacity(len);
            std::io::Read::read_to_end(&mut file, &mut bytes).map(|_| bytes)
        })
        .await?
        .map_err(kept)?;
    Ok((bytes.into(), slot))
}
