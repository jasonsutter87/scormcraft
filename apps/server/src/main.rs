//! `podium-server`: configuration from the environment, then serve.
//!
//! - `PODIUM_ADDR`        listen address (default `127.0.0.1:8080`)
//! - `PODIUM_DB`          SQLite path or `libsql://` URL (default `podium.db`)
//! - `PODIUM_DB_TOKEN`    auth token for a hosted libSQL database
//! - `PODIUM_MEDIA_DIR`   where uploaded files are kept (default `media`)
//! - `PODIUM_MAX_UPLOAD_MB` largest upload in MiB (default 100)
//! - `PODIUM_SECURE_COOKIES` mark the session cookie `Secure` (default `1`;
//!   `0` only for plain-HTTP development)
//! - `PODIUM_STUDIO_DIR`  built studio to serve at `/` (optional)
//! - `PODIUM_KOKORO_DIR`  folder with the Kokoro speech model (`model.onnx`,
//!   `tokenizer.json`, `voices/`); without it voiceover generation answers
//!   `503`. Loaded on first use. Needs `espeak-ng` installed (or set
//!   `PODIUM_ESPEAK` to its path)
//! - `PODIUM_PLAYER_DIR`  built player (`apps/player-web`, built with
//!   `dx build --platform web --profile player`) that SCORM exports ship;
//!   without it the export endpoint answers `503`
//! - `PODIUM_TRUST_PROXY=1` take client addresses (for rate limits) from
//!   `X-Forwarded-For`; only behind a reverse proxy that sets it
//!
//! A forgotten password is reset with `podium-reset-password <email>`, run
//! with the same `PODIUM_DB`.

use std::net::SocketAddr;
use std::sync::Arc;

use podium_server::{app, AppState, Config};
use podium_store::{Database, LocalBlobStore};

fn env(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_owned())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // ONNX Runtime (Kokoro) logs every allocation at info; keep its warnings only.
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,ort=warn".into()))
        .init();

    let db_url = env("PODIUM_DB", "podium.db");
    let db = Database::open(&db_url, std::env::var("PODIUM_DB_TOKEN").ok()).await?;
    let blobs = Arc::new(LocalBlobStore::new(env("PODIUM_MEDIA_DIR", "media")));
    let defaults = Config::default();
    let max_upload_bytes = match std::env::var("PODIUM_MAX_UPLOAD_MB") {
        Ok(mb) => mb.parse::<usize>().map_err(|e| format!("PODIUM_MAX_UPLOAD_MB: {e}"))? * 1024 * 1024,
        Err(_) => defaults.max_upload_bytes,
    };
    let config = Config {
        max_upload_bytes,
        secure_cookies: env("PODIUM_SECURE_COOKIES", "1") != "0",
        studio_dir: std::env::var("PODIUM_STUDIO_DIR").ok().map(Into::into),
        trust_proxy: env("PODIUM_TRUST_PROXY", "0") == "1",
        kokoro_dir: std::env::var("PODIUM_KOKORO_DIR").ok().filter(|d| !d.is_empty()).map(Into::into),
        player_dir: std::env::var("PODIUM_PLAYER_DIR").ok().filter(|d| !d.is_empty()).map(Into::into),
        ..defaults
    };

    let addr = env("PODIUM_ADDR", "127.0.0.1:8080");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    if !config.secure_cookies && !listener.local_addr()?.ip().is_loopback() {
        tracing::warn!(%addr, "PODIUM_SECURE_COOKIES=0 on a non-loopback address: session cookies can be sent over plain HTTP");
    }
    tracing::info!(%addr, db = %db_url, "podium-server listening");
    // Peer addresses feed the per-client rate limits.
    let service = app(AppState::new(db, blobs, config)).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, service).await?;
    Ok(())
}
