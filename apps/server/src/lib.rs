//! Podium's HTTP API. [`app`] builds the router so tests can drive it
//! without a socket; `main.rs` adds configuration and serves it.

mod assets;
mod auth;
mod courses;
mod error;
mod export;
mod import;
mod headers;
mod limit;
mod middleware;
mod openapi;
mod page;
mod themes;
mod voiceover;

use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::http::header::LOCATION;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use podium_store::{Assets, BlobStore, Database};
use tower_http::trace::TraceLayer;

pub use error::ApiError;
pub use limit::{Limits, Rate};

#[derive(Debug, Clone)]
pub struct Config {
    pub session_ttl: chrono::Duration,
    /// Mark the session cookie `Secure`. On by default; browsers accept
    /// `Secure` cookies from `http://localhost` too, so turn it off only to
    /// serve plain HTTP to a browser that doesn't (Safari) in development.
    pub secure_cookies: bool,
    pub max_json_bytes: usize,
    /// Largest file an upload may send. Uploads are streamed to the blob
    /// store, so this bounds disk use per file, not memory.
    pub max_upload_bytes: usize,
    /// Built studio files to serve at `/`, if any. Unknown paths fall back to
    /// its `index.html` so the studio's own routes work.
    pub studio_dir: Option<std::path::PathBuf>,
    pub limits: Limits,
    /// Take the client address for rate limits from the last
    /// `X-Forwarded-For` entry. Only for a server that is reachable solely
    /// through a reverse proxy that sets that header; otherwise a client
    /// could pick its own address.
    pub trust_proxy: bool,
    /// Where the Kokoro speech model is installed (`model.onnx`,
    /// `tokenizer.json`, `voices/`). Without it the voiceover endpoints
    /// answer `503`. The model is loaded on first use, not at startup.
    pub kokoro_dir: Option<std::path::PathBuf>,
    /// The built player (`apps/player-web`), which LMS exports ship. Without
    /// it the export endpoint answers `503`. Read on each export.
    pub player_dir: Option<std::path::PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            session_ttl: chrono::Duration::days(14),
            secure_cookies: true,
            max_json_bytes: 16 * 1024 * 1024,
            max_upload_bytes: 100 * 1024 * 1024,
            studio_dir: None,
            limits: Limits::default(),
            trust_proxy: false,
            kokoro_dir: None,
            player_dir: None,
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub assets: Assets,
    pub config: Arc<Config>,
    pub limits: Arc<limit::Limiters>,
    voiceover: Arc<voiceover::Voiceover>,
    /// Held while a tenant's built-in theme packs are installed.
    theme_seeding: Arc<tokio::sync::Mutex<()>>,
    /// The theme packs every organisation is given: those built into the binary.
    builtin_packs: Arc<Vec<podium_theme_packs::Package>>,
}

impl AppState {
    pub fn new(db: Database, blobs: Arc<dyn BlobStore>, config: Config) -> Self {
        let limits = Arc::new(limit::Limiters::new(&config.limits));
        let voiceover = Arc::new(voiceover::Voiceover::new(config.kokoro_dir.clone()));
        Self { assets: Assets::new(db.clone(), blobs), db, config: Arc::new(config), limits, voiceover, theme_seeding: Arc::default(), builtin_packs: Arc::new(themes::shipped()) }
    }
}

impl AppState {
    /// Give every organisation these theme packs instead of the ones built
    /// into the binary. For tests.
    pub fn with_builtin_packs(mut self, packs: Vec<podium_theme_packs::Package>) -> Self {
        self.builtin_packs = Arc::new(packs);
        self
    }
}

/// A `201 Created` with the new resource's URL in `Location`.
fn created<T: serde::Serialize>(location: String, body: T) -> error::ApiResult<Response> {
    let location = HeaderValue::try_from(location).map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok((StatusCode::CREATED, [(LOCATION, location)], Json(body)).into_response())
}

/// URL of a tenant-scoped resource, e.g. `tenant_path(&t, "courses/{id}")`.
fn tenant_path(tenant: &podium_core::Id, rest: &str) -> String {
    format!("{}/tenants/{tenant}/{rest}", podium_api::API_PREFIX)
}

pub fn app(state: AppState) -> Router {
    let tenant = Router::new()
        .route("/courses", get(courses::list).post(courses::create))
        .route("/import/lectern", post(courses::import_lectern))
        // A SCORM package or Storyline file may be as large as an upload.
        .route("/import", post(import::import_file).layer(DefaultBodyLimit::max(state.config.max_upload_bytes)))
        .route("/courses/{course}", get(courses::get).put(courses::update).delete(courses::delete))
        .route("/courses/{course}/export", get(export::export))
        .route("/courses/{course}/revisions", get(courses::revisions))
        .route("/courses/{course}/revisions/{revision}", get(courses::revision))
        .route("/courses/{course}/slides", get(courses::slides))
        // Uploads take the raw body, which `DefaultBodyLimit` doesn't
        // cover; the handler enforces `max_upload_bytes` as it streams.
        .route("/assets", get(assets::list).post(assets::upload))
        .route("/assets/{asset}", get(assets::get).delete(assets::delete))
        .route("/assets/{asset}/content", get(assets::content))
        .route("/media/{file}", get(assets::media))
        // A `.podiumtheme` zip, like an import, so it may be as large as an upload.
        .route("/themes", get(themes::list).post(themes::import).layer(DefaultBodyLimit::max(state.config.max_upload_bytes)))
        .route("/themes/{theme}", get(themes::get).delete(themes::delete))
        .route("/voiceover/voices", get(voiceover::voices))
        .route("/voiceover/generate", post(voiceover::generate))
        .route("/members", post(auth::add_member));

    let studio = state.config.studio_dir.clone();
    let v1 = Router::new()
        .route("/openapi.json", get(openapi::document))
        .route("/auth/signup", post(auth::signup))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/me", get(auth::me))
        .route("/validate", post(courses::validate))
        .nest("/tenants/{tenant}", tenant);
    let mut router = Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .nest(podium_api::API_PREFIX, v1)
        // Unknown API paths (including an unversioned `/api/me`) are JSON
        // 404s, never the studio page.
        .route("/api/{*rest}", axum::routing::any(|| async { ApiError::NotFound }));
    // Read once: the policy allows the page's own inline scripts by hash.
    let studio_csp = studio.as_ref().map(|dir| {
        let index = std::fs::read_to_string(dir.join("index.html")).unwrap_or_default();
        HeaderValue::from_str(&headers::studio_csp(&index)).expect("the policy is ASCII")
    });
    if let Some(dir) = studio {
        let index = dir.join("index.html");
        let files = tower_http::services::ServeDir::new(dir).fallback(tower_http::services::ServeFile::new(index));
        // The studio's file names don't change between builds, so browsers
        // must check each time (a 304 when unchanged) or they mix builds.
        router = router.fallback_service(tower_http::set_header::SetResponseHeader::overriding(
            files,
            axum::http::header::CACHE_CONTROL,
            HeaderValue::from_static("no-cache"),
        ));
    }
    router
        .layer(DefaultBodyLimit::max(state.config.max_json_bytes))
        .layer(axum::middleware::from_fn(middleware::json_errors))
        .layer(TraceLayer::new_for_http().make_span_with(|req: &axum::http::Request<_>| {
            let id = req.headers().get(podium_api::REQUEST_ID_HEADER).and_then(|v| v.to_str().ok()).unwrap_or("");
            tracing::info_span!("request", request_id = %id, method = %req.method(), uri = %req.uri().path())
        }))
        // Outermost, so the trace span can see the id.
        .layer(axum::middleware::from_fn(middleware::request_id))
        // Around everything, so no response leaves without them.
        .layer(axum::middleware::from_fn(move |req, next| headers::security_headers(studio_csp.clone(), req, next)))
        .with_state(state)
}
