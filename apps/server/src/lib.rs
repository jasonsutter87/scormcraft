//! SCORMCraft's HTTP API. [`app`] builds the router so tests can drive it
//! without a socket; `main.rs` adds configuration and serves it.

mod assets;
mod auth;
mod courses;
mod error;
mod export;
mod import;
mod headers;
mod limit;
mod listen;
mod local;
mod live;
mod lti;
mod lti_services;
mod mail;
mod members;
mod middleware;
mod openapi;
mod publish;
mod page;
mod receive;
mod review;
mod review_file;
mod review_report;
mod workflow;
mod serve;
mod session;
mod themes;
mod voiceover;

use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::http::header::LOCATION;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use scormcraft_store::{Assets, BlobStore, Database};
use tower_http::trace::TraceLayer;

pub use error::ApiError;
pub use limit::{Limits, Rate};
pub use review_file::{import_review_file, MAX_IMPORTED_REVIEWERS, review_copy, saved_course, SavedCourse, ImportReport, ReviewCopyFiles, IMPORTED_EMAIL};
pub use local::{ensure_profile, session_ttl as local_session_ttl, LocalError, LocalProfile, LOCAL_EMAIL, LOCAL_NAME, LOCAL_ORGANIZATION};
pub use mail::{Email, MailConfig, Outbox};
pub use scormcraft_store::RetentionPolicy;
pub use serve::{serve, ServeConfig};

/// Who may make an account on this server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Signup {
    /// The first account is made freely (it becomes the owner); after that
    /// only people with an invitation can sign up.
    #[default]
    Closed,
    /// Anyone can sign up (`SCORMCRAFT_SIGNUP=open`).
    Open,
}

#[derive(Debug, Clone)]
pub struct Config {
    /// Who may sign up. Closed by default.
    pub signup: Signup,
    /// Bytes of storage one organisation may use: media, imports and saved
    /// revisions together. 0 is no limit (the desktop app).
    pub storage_quota_bytes: u64,
    /// How long a request body may go without sending anything before the
    /// request is cut off.
    pub body_idle_timeout: std::time::Duration,
    /// Which saved revisions of a course are kept.
    pub retention: RetentionPolicy,
    pub session_ttl: chrono::Duration,
    /// Mark the session cookie `Secure`. On by default; browsers accept
    /// `Secure` cookies from `http://localhost` too, so turn it off only to
    /// serve plain HTTP to a browser that doesn't (Safari) in development.
    pub secure_cookies: bool,
    pub max_json_bytes: usize,
    /// Largest file an upload may send. Uploads are streamed to the blob
    /// store, so this bounds disk use per file, not memory.
    pub max_upload_bytes: usize,
    /// Largest course file `/import` accepts (a Storyline file, SCORM
    /// package or deck). The whole file is held in memory while it is
    /// converted, so a shared server keeps this at `max_upload_bytes`; the
    /// desktop app raises it to the importers' own ceiling. The media inside
    /// an import are stored up to this size each.
    pub max_import_bytes: usize,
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
    /// Where the Whisper models are, which make subtitles from a recording:
    /// the folder of one, or one holding `small` or `base`. Without it the
    /// listen endpoint answers `503`.
    pub whisper_dir: Option<std::path::PathBuf>,
    /// The built player (`apps/player-web`), which LMS exports ship. Without
    /// it the export endpoint answers `503`. Read on each export.
    pub player_dir: Option<std::path::PathBuf>,
    /// True inside the desktop app, where a missing player means a broken
    /// copy of the app (not a server to configure); picks the wording of the
    /// export error.
    pub desktop: bool,
    /// The address people reach the server at, without a trailing slash,
    /// for links in email (`https://scormcraft.example.com`).
    pub public_url: String,
    pub mail: MailConfig,
    /// Let a registered LMS be on a private network, or without HTTPS. Only
    /// where everyone who may register one may also reach that network.
    pub lti_private: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            signup: Signup::Closed,
            storage_quota_bytes: 0,
            body_idle_timeout: std::time::Duration::from_secs(30),
            retention: RetentionPolicy::default(),
            session_ttl: chrono::Duration::days(14),
            secure_cookies: true,
            max_json_bytes: 16 * 1024 * 1024,
            max_upload_bytes: 100 * 1024 * 1024,
            max_import_bytes: 100 * 1024 * 1024,
            studio_dir: None,
            limits: Limits::default(),
            trust_proxy: false,
            kokoro_dir: None,
            whisper_dir: None,
            player_dir: None,
            desktop: false,
            public_url: "http://127.0.0.1:8080".into(),
            mail: MailConfig::Off,
            lti_private: false,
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
    listener: Arc<listen::Listener>,
    mailer: Arc<mail::Mailer>,
    /// Held while a closed server decides whether a sign-up is the first
    /// account or an invited one, so two at once can't both be the first.
    signup_gate: Arc<tokio::sync::Mutex<()>>,
    /// Held while a tenant's built-in theme packs are installed.
    theme_seeding: Arc<tokio::sync::Mutex<()>>,
    /// The media paths each reviewed revision uses (revisions never change),
    /// so a page of images doesn't parse the course once per image.
    review_media: Arc<review::MediaCache>,
    /// The course player, as courses shared by link are served with it.
    player: Arc<publish::PlayerFiles>,
    /// The public keys of registered LMSs, as last fetched.
    lms_keys: Arc<lti::Keys>,
    /// Who has which course open.
    live: Arc<live::Hub>,
    /// The live sessions that are on.
    sessions: Arc<session::Sessions>,
    /// Held while a key to sign with for an LMS is made, so it is made once.
    lti_key_gate: Arc<tokio::sync::Mutex<()>>,
    /// Told when a learner may have a grade to send.
    grades_due: Arc<tokio::sync::Notify>,
    /// The theme packs every organisation is given: those built into the binary.
    builtin_packs: Arc<Vec<scormcraft_theme_packs::Package>>,
}

impl AppState {
    pub fn new(db: Database, blobs: Arc<dyn BlobStore>, config: Config) -> Self {
        let limits = Arc::new(limit::Limiters::new(&config.limits));
        db.set_storage_quota(config.storage_quota_bytes);
        db.set_retention(config.retention);
        let voiceover = Arc::new(voiceover::Voiceover::new(config.kokoro_dir.clone()));
        let listener = Arc::new(listen::Listener::new(config.whisper_dir.clone()));
        let mailer = Arc::new(mail::Mailer::new(&config.mail));
        Self {
            assets: Assets::new(db.clone(), blobs),
            db,
            config: Arc::new(config),
            limits,
            voiceover,
            listener,
            mailer,
            signup_gate: Arc::default(),
            review_media: Arc::default(),
            player: Arc::default(),
            lms_keys: Arc::default(),
            live: Arc::default(),
            sessions: Arc::default(),
            lti_key_gate: Arc::default(),
            grades_due: Arc::default(),
            theme_seeding: Arc::default(),
            builtin_packs: Arc::new(themes::shipped()),
        }
    }
}

impl AppState {
    /// Housekeeping for a long-running server: forget sessions that have
    /// expired and prune old course revisions. Returns how many of each.
    /// Run at start-up and then periodically (see [`AppState::spawn_maintenance`]).
    pub async fn run_maintenance(&self) -> Result<(u64, usize), scormcraft_store::StoreError> {
        use scormcraft_store::{LtiStore, UserStore};
        let sessions = self.db.purge_expired_sessions().await? + self.db.purge_expired_lti().await?;
        let revisions = self.db.prune_all_revisions().await?;
        Ok((sessions, revisions))
    }

    /// Run [`run_maintenance`](Self::run_maintenance) now and then every hour,
    /// on the current runtime.
    pub fn spawn_maintenance(&self) {
        let state = self.clone();
        tokio::spawn(async move {
            loop {
                match state.run_maintenance().await {
                    Ok((sessions, revisions)) if sessions + revisions as u64 > 0 => {
                        tracing::info!(sessions, revisions, "housekeeping: expired sessions and old revisions removed")
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!("housekeeping failed: {e}"),
                }
                tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
            }
        });
    }

    /// Give every organisation these theme packs instead of the ones built
    /// into the binary. For tests.
    pub fn with_builtin_packs(mut self, packs: Vec<scormcraft_theme_packs::Package>) -> Self {
        self.builtin_packs = Arc::new(packs);
        self
    }

    /// Keep email in memory, as if sent, for a test to read. For tests.
    pub fn with_outbox(mut self) -> (Self, Outbox) {
        let (mailer, outbox) = mail::Mailer::memory();
        self.mailer = Arc::new(mailer);
        (self, outbox)
    }
}

/// A `201 Created` with the new resource's URL in `Location`.
fn created<T: serde::Serialize>(location: String, body: T) -> error::ApiResult<Response> {
    let location = HeaderValue::try_from(location).map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok((StatusCode::CREATED, [(LOCATION, location)], Json(body)).into_response())
}

/// URL of a tenant-scoped resource, e.g. `tenant_path(&t, "courses/{id}")`.
fn tenant_path(tenant: &scormcraft_core::Id, rest: &str) -> String {
    format!("{}/tenants/{tenant}/{rest}", scormcraft_api::API_PREFIX)
}

/// A request path as logged: the token of a review link or a shared course is
/// a credential, so it is cut out, from the API's paths and from the pages'.
fn logged_path(path: &str) -> std::borrow::Cow<'_, str> {
    let api = format!("{}{}", scormcraft_api::API_PREFIX, scormcraft_api::REVIEW_PATH);
    for review in [api.as_str(), scormcraft_api::REVIEW_PATH, scormcraft_api::PLAY_PATH] {
        if let Some(rest) = path.strip_prefix(review) {
            let after = rest.find('/').map_or("", |i| &rest[i..]);
            return format!("{review}…{after}").into();
        }
    }
    path.into()
}

pub fn app(state: AppState) -> Router {
    let tenant = Router::new()
        .route("/courses", get(courses::list).post(courses::create))
        // These take the raw body too (see `receive`): a SCORM package or
        // Storyline file may be as large as an upload.
        .route("/import", post(import::import_file))
        .route("/courses/{course}", get(courses::get).put(courses::update).delete(courses::delete))
        .route("/courses/{course}/export", get(export::export))
        .route("/courses/{course}/cover", get(courses::cover))
        .route("/courses/{course}/live", get(live::join))
        .route("/courses/{course}/revisions", get(courses::revisions))
        .route("/courses/{course}/revisions/{revision}", get(courses::revision))
        .route("/courses/{course}/slides", get(courses::slides))
        // Uploads take the raw body, which `DefaultBodyLimit` doesn't
        // cover; the handler enforces `max_upload_bytes` as it streams.
        .route("/assets", get(assets::list).post(assets::upload))
        .route("/assets/usage", get(assets::usage))
        .route("/assets/{asset}", get(assets::get).delete(assets::delete))
        .route("/assets/{asset}/content", get(assets::content))
        .route("/media/{file}", get(assets::media))
        // A `.scormcrafttheme` zip, like an import, so it may be as large as an upload.
        .route("/themes", get(themes::list).post(themes::import))
        .route("/themes/{theme}", get(themes::get).delete(themes::delete))
        .route("/voiceover/voices", get(voiceover::voices))
        .route("/voiceover/generate", post(voiceover::generate))
        .route("/voiceover/listen", get(listen::info).post(listen::listen).layer(DefaultBodyLimit::max(listen::MAX_BODY)))
        .route("/members", get(members::list).post(members::add))
        .route("/members/{user}", axum::routing::delete(members::remove))
        .route("/members/{user}/access", post(members::set_access))
        .route("/lti-platforms", get(lti::list).post(lti::add))
        .route("/lti-platforms/{platform}", axum::routing::put(lti::update).delete(lti::remove))
        .route("/lti-platforms/{platform}/classes", get(lti_services::classes))
        .route("/lti-platforms/{platform}/classes/{class}", get(lti_services::learners))
        .route("/invitations/cancel", post(members::cancel_invitation))
        .route("/courses/{course}/review-links", get(review::links).post(review::create_link))
        .route("/courses/{course}/review-links/{link}", get(review::link).delete(review::revoke_link))
        .route("/courses/{course}/review-links/{link}/renew", post(review::renew_link))
        .route("/courses/{course}/publication", get(publish::get).put(publish::put).delete(publish::delete))
        .route("/courses/{course}/session", post(session::start))
        .route("/courses/{course}/comments", get(review::comments).post(review::add_comment))
        .route("/courses/{course}/comments/seen", post(review::mark_seen))
        .route("/courses/{course}/comments/{comment}/resolved", axum::routing::put(review::set_resolved))
        .route("/courses/{course}/comments/{comment}/reactions", axum::routing::put(review::set_reaction))
        .route("/courses/{course}/approvals", get(workflow::approvals))
        .route("/courses/{course}/slides/{slide}/approval", axum::routing::put(workflow::set_approval))
        .route("/courses/{course}/review-report", get(review_report::report))
        .route("/courses/{course}/compare", get(workflow::compare))
        .route("/review-queue", get(workflow::queue))
        .route("/comments", get(review::counts));

    let studio = state.config.studio_dir.clone();
    let v1 = Router::new()
        .route("/openapi.json", get(openapi::document))
        .route("/auth/signup", get(auth::signup_status).post(auth::signup))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/me", get(auth::me).patch(auth::update_me))
        .route("/me/password", post(auth::change_password))
        // The token is in the body: the link that carries it keeps it after
        // a `#`, which never reaches a server or its logs.
        .route("/invitations/accept", post(members::accept_invitation))
        .route("/validate", post(courses::validate))
        // A reviewer's link: the token in the path is the credential.
        .route("/review/{token}", get(review::session))
        .route("/review/{token}/media/{file}", get(review::media))
        .route("/review/{token}/comments", get(review::reviewer_comments).post(review::reviewer_comment))
        .route("/review/{token}/comments/{comment}/reactions", axum::routing::put(review::reviewer_reaction))
        .nest("/tenants/{tenant}", tenant);
    let mut router = Router::new()
        .route("/healthz", get(|| async { "ok" }))
        // Where the studio's preview runs a course's JavaScript.
        .route(
            scormcraft_api::SCRIPT_FRAME_PATH,
            get(|| async { ([(axum::http::header::CONTENT_SECURITY_POLICY, headers::SCRIPT_CSP)], axum::response::Html(scormcraft_core::SCRIPT_FRAME)) }),
        )
        // A course shared by link; the token in the path is the credential.
        .route("/play/{token}", get(publish::redirect))
        .route("/play/{token}/", get(publish::page))
        // A live session: where its code is typed, and its players' connections.
        .route(scormcraft_api::JOIN_PATH, get(session::join))
        .route("/play/{token}/live", get(session::connect))
        // Where a learner sent by an LMS stands.
        .route("/play/{token}/progress", get(publish::progress).post(publish::save_progress).layer(DefaultBodyLimit::max(publish::MAX_PROGRESS)))
        .route("/play/{token}/{*file}", get(publish::file))
        .route("/lti/{platform}/login", get(lti::login).post(lti::login_post).layer(DefaultBodyLimit::max(lti::MAX_BODY)))
        .route("/lti/{platform}/launch", post(lti::launch).layer(DefaultBodyLimit::max(lti::MAX_BODY)))
        .route("/lti/{platform}/keys", get(lti::keys))
        .route("/lti/course/{course}", get(lti::course))
        .nest(scormcraft_api::API_PREFIX, v1)
        // Unknown API paths (including an unversioned `/api/me`) are JSON
        // 404s, never the studio page.
        .route("/api/{*rest}", axum::routing::any(|| async { ApiError::NotFound }));
    // Read once: the policy allows the page's own inline scripts by hash.
    let studio_csp = studio.as_ref().map(|dir| {
        let index = std::fs::read_to_string(dir.join("index.html")).unwrap_or_default();
        HeaderValue::from_str(&headers::studio_csp(&index)).expect("the policy is ASCII")
    });
    let policy = headers::Policy { studio_csp, hsts: state.config.public_url.starts_with("https://") };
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
    let body_timeout = state.config.body_idle_timeout;
    router
        .layer(DefaultBodyLimit::max(state.config.max_json_bytes))
        // A client that stops sending its body is cut off, not waited for.
        .layer(axum::middleware::from_fn(move |req, next| middleware::body_idle_timeout(body_timeout, req, next)))
        .layer(axum::middleware::from_fn(middleware::json_errors))
        .layer(TraceLayer::new_for_http().make_span_with(|req: &axum::http::Request<_>| {
            let id = req.headers().get(scormcraft_api::REQUEST_ID_HEADER).and_then(|v| v.to_str().ok()).unwrap_or("");
            tracing::info_span!("request", request_id = %id, method = %req.method(), uri = %logged_path(req.uri().path()))
        }))
        // Outermost, so the trace span can see the id.
        .layer(axum::middleware::from_fn(middleware::request_id))
        // Around everything, so no response leaves without them.
        .layer(axum::middleware::from_fn(move |req, next| headers::security_headers(policy.clone(), req, next)))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::logged_path;

    #[test]
    fn review_tokens_stay_out_of_the_logs() {
        assert_eq!(logged_path("/api/v1/review/abc123"), "/api/v1/review/…");
        assert_eq!(logged_path("/api/v1/review/abc123/media/x.png"), "/api/v1/review/…/media/x.png");
        assert_eq!(logged_path("/api/v1/me"), "/api/v1/me");
        assert_eq!(logged_path("/play/abc123/media/x.png"), "/play/…/media/x.png");
        assert_eq!(logged_path("/review/abc123"), "/review/…", "the reviewer's page");
    }
}
