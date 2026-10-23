//! Podium's HTTP API. [`app`] builds the router so tests can drive it
//! without a socket; `main.rs` adds configuration and serves it.

mod assets;
mod auth;
mod courses;
mod error;

use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};
use axum::Router;
use podium_store::{Assets, BlobStore, Database};
use tower_http::trace::TraceLayer;

pub use error::ApiError;

#[derive(Debug, Clone)]
pub struct Config {
    pub session_ttl: chrono::Duration,
    /// Mark the session cookie `Secure`; on whenever served over HTTPS.
    pub secure_cookies: bool,
    pub max_json_bytes: usize,
    pub max_upload_bytes: usize,
    /// Built studio files to serve at `/`, if any. Unknown paths fall back to
    /// its `index.html` so the studio's own routes work.
    pub studio_dir: Option<std::path::PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            session_ttl: chrono::Duration::days(14),
            secure_cookies: false,
            max_json_bytes: 16 * 1024 * 1024,
            max_upload_bytes: 512 * 1024 * 1024,
            studio_dir: None,
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub assets: Assets,
    pub config: Arc<Config>,
}

impl AppState {
    pub fn new(db: Database, blobs: Arc<dyn BlobStore>, config: Config) -> Self {
        Self { assets: Assets::new(db.clone(), blobs), db, config: Arc::new(config) }
    }
}

pub fn app(state: AppState) -> Router {
    let upload_limit = DefaultBodyLimit::max(state.config.max_upload_bytes);
    let tenant = Router::new()
        .route("/courses", get(courses::list).post(courses::create))
        .route("/import/lectern", post(courses::import_lectern))
        .route("/courses/{course}", get(courses::get).put(courses::update).delete(courses::delete))
        .route("/courses/{course}/revisions", get(courses::revisions))
        .route("/courses/{course}/revisions/{revision}", get(courses::revision))
        .route("/courses/{course}/slides", get(courses::slides))
        .route("/assets", get(assets::list).post(assets::upload).layer(upload_limit))
        .route("/assets/{asset}", get(assets::get).delete(assets::delete))
        .route("/assets/{asset}/content", get(assets::content))
        .route("/media/{file}", get(assets::media))
        .route("/members", post(auth::add_member));

    let studio = state.config.studio_dir.clone();
    let mut router = Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/api/auth/signup", post(auth::signup))
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/logout", post(auth::logout))
        .route("/api/me", get(auth::me))
        .route("/api/validate", post(courses::validate))
        .nest("/api/tenants/{tenant}", tenant)
        // Unknown API paths are JSON 404s, never the studio page.
        .route("/api/{*rest}", axum::routing::any(|| async { ApiError::NotFound }));
    if let Some(dir) = studio {
        let index = dir.join("index.html");
        router = router.fallback_service(
            tower_http::services::ServeDir::new(dir).fallback(tower_http::services::ServeFile::new(index)),
        );
    }
    router
        .layer(DefaultBodyLimit::max(state.config.max_json_bytes))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
