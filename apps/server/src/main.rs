//! `scormcraft-server`: configuration from the environment, then serve.
//!
//! - `SCORMCRAFT_ADDR`        listen address (default `127.0.0.1:8080`)
//! - `SCORMCRAFT_DB`          SQLite path or `libsql://` URL (default `scormcraft.db`)
//! - `SCORMCRAFT_DB_TOKEN`    auth token for a hosted libSQL database
//! - `SCORMCRAFT_MEDIA_DIR`   where uploaded files are kept (default `media`)
//! - `SCORMCRAFT_MAX_UPLOAD_MB` largest upload in MiB (default 100)
//! - `SCORMCRAFT_IMPORTS_PER_MINUTE` course and theme imports one user may make
//!   a minute (default 10)
//! - `SCORMCRAFT_SECURE_COOKIES` mark the session cookie `Secure` (default `1`;
//!   `0` only for plain-HTTP development)
//! - `SCORMCRAFT_STUDIO_DIR`  built studio to serve at `/` (optional)
//! - `SCORMCRAFT_KOKORO_DIR`  folder with the Kokoro speech model (`model.onnx`,
//!   `tokenizer.json`, `voices/`); without it voiceover generation answers
//!   `503`. Loaded on first use. Needs `espeak-ng` installed (or set
//!   `SCORMCRAFT_ESPEAK` to its path)
//! - `SCORMCRAFT_PLAYER_DIR`  built player (`apps/player-web`, built with
//!   `dx build --platform web --profile player`) that SCORM exports ship;
//!   without it the export endpoint answers `503`
//! - `SCORMCRAFT_TRUST_PROXY=1` take client addresses (for rate limits) from
//!   `X-Forwarded-For`; only behind a reverse proxy that sets it
//! - `SCORMCRAFT_PUBLIC_URL`  the address people reach the server at, for links
//!   in email (default `http://` and `SCORMCRAFT_ADDR`)
//! - `SCORMCRAFT_SMTP_URL`    SMTP server for email, such as
//!   `smtps://user:password@smtp.example.com:465` or
//!   `smtp://user:password@smtp.example.com:587?tls=required`; without it
//!   no email is sent, and each one is logged by recipient and subject
//! - `SCORMCRAFT_MAIL_FROM`   the `From` of that email, such as
//!   `SCORMCraft <scormcraft@example.com>` (required with `SCORMCRAFT_SMTP_URL`)
//!
//! - `STRIPE_SECRET_KEY` Stripe secret key (`sk_test_…` or `sk_live_…`);
//!   with it organisations get a free trial and then pay for a plan, and
//!   without it nothing is charged
//! - `STRIPE_WEBHOOK_SECRET` the signing secret (`whsec_…`) of the Stripe
//!   webhook that calls `/api/v1/billing/webhook`
//! - `SCORMCRAFT_TRIAL_DAYS`  how long a new organisation's free trial lasts
//!   (default 7)
//!
//! A forgotten password is reset with `scormcraft-reset-password <email>`, run
//! with the same `SCORMCRAFT_DB`.

use std::net::SocketAddr;
use std::sync::Arc;

use scormcraft_server::{app, AppState, BillingConfig, Config, MailConfig};
use scormcraft_store::{Database, LocalBlobStore};

fn env(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_owned())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    scormcraft_core::compat::adopt_legacy_env();
    // ONNX Runtime (Kokoro) logs every allocation at info; keep its warnings only.
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,ort=warn".into()))
        .init();

    let db_url = env("SCORMCRAFT_DB", "scormcraft.db");
    let db = Database::open(&db_url, std::env::var("SCORMCRAFT_DB_TOKEN").ok()).await?;
    let blobs = Arc::new(LocalBlobStore::new(env("SCORMCRAFT_MEDIA_DIR", "media")));
    let defaults = Config::default();
    let max_upload_bytes = match std::env::var("SCORMCRAFT_MAX_UPLOAD_MB") {
        Ok(mb) => mb.parse::<usize>().map_err(|e| format!("SCORMCRAFT_MAX_UPLOAD_MB: {e}"))? * 1024 * 1024,
        Err(_) => defaults.max_upload_bytes,
    };
    let addr = env("SCORMCRAFT_ADDR", "127.0.0.1:8080");
    let mail = match std::env::var("SCORMCRAFT_SMTP_URL").ok().filter(|u| !u.is_empty()) {
        Some(url) => {
            let from = std::env::var("SCORMCRAFT_MAIL_FROM").map_err(|_| "SCORMCRAFT_MAIL_FROM is required with SCORMCRAFT_SMTP_URL")?;
            MailConfig::smtp(&url, &from)?
        }
        None => MailConfig::Off,
    };
    let public_url = env("SCORMCRAFT_PUBLIC_URL", &format!("http://{addr}")).trim_end_matches('/').to_owned();
    let mut limits = defaults.limits.clone();
    if let Ok(n) = std::env::var("SCORMCRAFT_IMPORTS_PER_MINUTE") {
        let n = n.parse::<u32>().map_err(|e| format!("SCORMCRAFT_IMPORTS_PER_MINUTE: {e}"))?;
        limits.import_per_user = scormcraft_server::Rate::new(n, std::time::Duration::from_secs(60));
    }
    let billing = match std::env::var("STRIPE_SECRET_KEY").ok().filter(|k| !k.is_empty()) {
        Some(key) => {
            let mut b = BillingConfig::new(key, std::env::var("STRIPE_WEBHOOK_SECRET").ok().filter(|k| !k.is_empty()));
            if let Ok(days) = std::env::var("SCORMCRAFT_TRIAL_DAYS") {
                b.trial_days = days.parse().map_err(|e| format!("SCORMCRAFT_TRIAL_DAYS: {e}"))?;
            }
            Some(b)
        }
        None => None,
    };
    let config = Config {
        billing,
        max_upload_bytes,
        limits,
        secure_cookies: env("SCORMCRAFT_SECURE_COOKIES", "1") != "0",
        studio_dir: std::env::var("SCORMCRAFT_STUDIO_DIR").ok().map(Into::into),
        trust_proxy: env("SCORMCRAFT_TRUST_PROXY", "0") == "1",
        kokoro_dir: std::env::var("SCORMCRAFT_KOKORO_DIR").ok().filter(|d| !d.is_empty()).map(Into::into),
        player_dir: std::env::var("SCORMCRAFT_PLAYER_DIR").ok().filter(|d| !d.is_empty()).map(Into::into),
        public_url,
        mail,
        ..defaults
    };

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    if !config.secure_cookies && !listener.local_addr()?.ip().is_loopback() {
        tracing::warn!(%addr, "SCORMCRAFT_SECURE_COOKIES=0 on a non-loopback address: session cookies can be sent over plain HTTP");
    }
    tracing::info!(%addr, db = %db_url, "scormcraft-server listening");
    match &config.mail {
        MailConfig::Off => tracing::info!("no SCORMCRAFT_SMTP_URL: email (review links, comment news) is logged, not sent"),
        MailConfig::Smtp { from, .. } => tracing::info!(%from, public_url = %config.public_url, "sending email"),
    }
    match &config.billing {
        None => tracing::info!("no STRIPE_SECRET_KEY: nothing is charged"),
        Some(b) => {
            let mode = if b.secret_key.starts_with("sk_live_") { "live" } else { "test" };
            tracing::info!(mode, trial_days = b.trial_days, "billing through Stripe");
            if b.webhook_secret.is_none() {
                tracing::warn!("no STRIPE_WEBHOOK_SECRET: Stripe's events are refused, so plans never take effect");
            }
        }
    }
    // Peer addresses feed the per-client rate limits.
    let service = app(AppState::new(db, blobs, config)).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, service).await?;
    Ok(())
}
