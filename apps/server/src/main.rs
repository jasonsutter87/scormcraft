//! `scormcraft-server`: configuration from the environment, then serve.
//!
//! - `SCORMCRAFT_ADDR`        listen address (default `127.0.0.1:8080`)
//! - `SCORMCRAFT_DB`          SQLite file path (default `scormcraft.db`)
//! - `SCORMCRAFT_MEDIA_DIR`   where uploaded files are kept (default `media`)
//! - `SCORMCRAFT_MAX_UPLOAD_MB` largest upload in MiB (default 100)
//! - `SCORMCRAFT_IMPORT_TIMEOUT_SECS` how long one import may take (default 120)
//! - `SCORMCRAFT_IMPORTS_PER_MINUTE` course and theme imports one user may make
//!   a minute (default 10)
//! - `SCORMCRAFT_UPLOADS_PER_MINUTE` single-file uploads one user may make a
//!   minute (default 60)
//! - `SCORMCRAFT_SIGNUP`      `open` lets anyone create an account; by default
//!   sign-up is closed: the first account becomes the owner, and after that
//!   only invited people can join
//! - `SCORMCRAFT_STORAGE_QUOTA_GB` storage one organisation may use for media,
//!   imports and saved revisions together (default 10; `0` for no limit)
//! - `SCORMCRAFT_HEADER_TIMEOUT_SECS` longest a client may take to send a
//!   request's headers, and the longest an idle connection is kept (default 15)
//! - `SCORMCRAFT_BODY_TIMEOUT_SECS` longest a request body may go without
//!   sending anything (default 30)
//! - `SCORMCRAFT_MAX_CONNECTIONS` connections open at once (default 512; keep it
//!   under the open-file limit)
//! - `SCORMCRAFT_REVISIONS_KEEP` saved revisions kept per course (default 100;
//!   `0` keeps every one)
//! - `SCORMCRAFT_REVISIONS_DAILY_DAYS` beyond those, the last save of each day
//!   is kept for this many days (default 90); named revisions are always kept
//! - `SCORMCRAFT_SECURE_COOKIES` mark the session cookie `Secure` (default `1`;
//!   `0` only for plain-HTTP development)
//! - `SCORMCRAFT_STUDIO_DIR`  built studio to serve at `/` (optional)
//! - `SCORMCRAFT_KOKORO_DIR`  folder with the Kokoro speech model (`model.onnx`,
//!   `tokenizer.json`, `voices/`); without it voiceover generation answers
//!   `503`. Loaded on first use. English needs its dictionaries
//!   there too (`scormcraft voices <folder>` downloads it all); other
//!   languages need `espeak-ng` installed (or set
//!   `SCORMCRAFT_ESPEAK` to its path)
//! - `SCORMCRAFT_WHISPER_DIR` folder with a Whisper model, which makes
//!   subtitles from a recording (`scormcraft listener <folder>` downloads it);
//!   without it the studio doesn't offer that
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
//! - `SCORMCRAFT_LTI_PRIVATE=1` let an LMS connected by LTI be on a private
//!   network or without HTTPS; by default its addresses must be public
//!
//! A forgotten password is reset with `scormcraft-reset-password <email>`, run
//! with the same `SCORMCRAFT_DB`.

use std::sync::Arc;

use scormcraft_server::{app, serve, AppState, Config, MailConfig, RetentionPolicy, ServeConfig, Signup};
use scormcraft_store::{Database, LocalBlobStore};

fn env(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_owned())
}

/// A number from the environment, or `default` when it isn't set.
fn number<T: std::str::FromStr>(key: &str, default: T) -> Result<T, String>
where
    T::Err: std::fmt::Display,
{
    match std::env::var(key) {
        Ok(v) => v.trim().parse::<T>().map_err(|e| format!("{key}: {e}")),
        Err(_) => Ok(default),
    }
}

fn signup() -> Result<Signup, String> {
    match env("SCORMCRAFT_SIGNUP", "closed").trim().to_ascii_lowercase().as_str() {
        "open" => Ok(Signup::Open),
        "closed" | "" => Ok(Signup::Closed),
        other => Err(format!("SCORMCRAFT_SIGNUP: expected `open` or `closed`, not `{other}`")),
    }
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
    let max_import_bytes = match std::env::var("SCORMCRAFT_MAX_IMPORT_MB") {
        Ok(mb) => mb.parse::<usize>().map_err(|e| format!("SCORMCRAFT_MAX_IMPORT_MB: {e}"))? * 1024 * 1024,
        Err(_) => defaults.max_import_bytes,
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
    limits.upload_per_user = scormcraft_server::Rate::new(number("SCORMCRAFT_UPLOADS_PER_MINUTE", 60u32)?, std::time::Duration::from_secs(60));
    limits.import_time = std::time::Duration::from_secs(number("SCORMCRAFT_IMPORT_TIMEOUT_SECS", 120u64)?.max(1));
    let quota_gb = number("SCORMCRAFT_STORAGE_QUOTA_GB", 10.0f64)?;
    if !quota_gb.is_finite() || quota_gb < 0.0 {
        return Err("SCORMCRAFT_STORAGE_QUOTA_GB: must be 0 (no limit) or more".into());
    }
    let serve_config = ServeConfig {
        header_timeout: std::time::Duration::from_secs(number("SCORMCRAFT_HEADER_TIMEOUT_SECS", 15u64)?.max(1)),
        max_connections: number("SCORMCRAFT_MAX_CONNECTIONS", 512usize)?.max(1),
        write_timeout: std::time::Duration::from_secs(number("SCORMCRAFT_WRITE_TIMEOUT_SECS", 30u64)?.max(1)),
        min_body_rate: number("SCORMCRAFT_MIN_BODY_RATE", 1024u64)?,
        // Behind a proxy every client shares its address, so no per-address cap.
        max_connections_per_ip: number("SCORMCRAFT_MAX_CONNECTIONS_PER_IP", if env("SCORMCRAFT_TRUST_PROXY", "0") == "1" { 0 } else { 64usize })?,
        ..ServeConfig::default()
    };
    let config = Config {
        signup: signup()?,
        storage_quota_bytes: (quota_gb * 1024.0 * 1024.0 * 1024.0) as u64,
        body_idle_timeout: std::time::Duration::from_secs(number("SCORMCRAFT_BODY_TIMEOUT_SECS", 30u64)?),
        retention: RetentionPolicy::from_env()?,
        max_upload_bytes,
        max_import_bytes,
        limits,
        secure_cookies: env("SCORMCRAFT_SECURE_COOKIES", "1") != "0",
        studio_dir: std::env::var("SCORMCRAFT_STUDIO_DIR").ok().map(Into::into),
        trust_proxy: env("SCORMCRAFT_TRUST_PROXY", "0") == "1",
        kokoro_dir: std::env::var("SCORMCRAFT_KOKORO_DIR").ok().filter(|d| !d.is_empty()).map(Into::into),
        whisper_dir: std::env::var("SCORMCRAFT_WHISPER_DIR").ok().filter(|d| !d.is_empty()).map(Into::into),
        player_dir: std::env::var("SCORMCRAFT_PLAYER_DIR").ok().filter(|d| !d.is_empty()).map(Into::into),
        public_url,
        mail,
        lti_private: env("SCORMCRAFT_LTI_PRIVATE", "0") == "1",
        ..defaults
    };

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    if !config.secure_cookies && !listener.local_addr()?.ip().is_loopback() {
        tracing::warn!(%addr, "SCORMCRAFT_SECURE_COOKIES=0 on a non-loopback address: session cookies can be sent over plain HTTP");
    }
    tracing::info!(%addr, db = %db_url, "scormcraft-server listening");
    match config.signup {
        Signup::Closed => tracing::info!("sign-up is closed: the first account becomes the owner, then people join by invitation (SCORMCRAFT_SIGNUP=open to change)"),
        Signup::Open => tracing::warn!("sign-up is open: anyone who can reach this server can create an account"),
    }
    match &config.mail {
        MailConfig::Off => tracing::info!("no SCORMCRAFT_SMTP_URL: email (review links, comment news) is logged, not sent"),
        MailConfig::Smtp { from, .. } => tracing::info!(%from, public_url = %config.public_url, "sending email"),
    }
    let state = AppState::new(db, blobs, config);
    state.spawn_maintenance();
    state.spawn_grades();
    // Peer addresses feed the per-client rate limits; `serve` also enforces
    // the header timeout and the connection cap.
    serve(listener, app(state), serve_config).await?;
    Ok(())
}
