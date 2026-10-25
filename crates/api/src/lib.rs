//! Request and response bodies for Podium's HTTP API, shared by the server
//! and its clients (studio, CLI). Depends only on `podium-core`, so it builds
//! for WebAssembly.

use podium_core::schema::{Asset, Course};
use podium_core::{Id, Issue, Timestamp};
use serde::{Deserialize, Serialize};

pub use podium_core::access::Role;

/// Header the server requires on cookie-authenticated writes, as CSRF
/// protection. Browsers won't add it cross-site without a CORS preflight.
pub const CSRF_HEADER: &str = "x-podium-csrf";
/// Name of the HttpOnly session cookie set for browser clients.
pub const SESSION_COOKIE: &str = "podium_session";
/// Version prefix of every route. A breaking change ships as `/api/v2`
/// alongside it; see `docs/reviews/04-api-architect.md`.
pub const API_PREFIX: &str = "/api/v1";
/// Response header carrying the id that appears in the server's logs for the
/// request. Quote it when reporting a problem.
pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// Default and largest page size of list endpoints.
pub const DEFAULT_PAGE_SIZE: usize = 50;
pub const MAX_PAGE_SIZE: usize = 200;

/// One page of a list endpoint. Pass `next_cursor` back as `?cursor=` for the
/// next page; `None` means this was the last. Cursors are opaque.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
}

// ---------------------------------------------------------------------------
// Auth
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignupRequest {
    pub email: String,
    pub password: String,
    pub name: String,
    /// Name of the organisation (tenant) to create; the user becomes owner.
    pub organization: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInfo {
    pub id: Id,
    pub email: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TenantInfo {
    pub id: Id,
    pub name: String,
    pub slug: String,
    pub role: Role,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub user: UserInfo,
    pub tenants: Vec<TenantInfo>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionResponse {
    /// Bearer token for non-browser clients. Browsers also get it as an
    /// HttpOnly cookie.
    pub token: String,
    pub expires_at: Timestamp,
    pub me: Me,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddMemberRequest {
    /// The person's email. If it has no account yet it is invited, and
    /// becomes a member on signing up within 30 days; the response is the
    /// same either way, so it doesn't reveal who has an account.
    pub email: String,
    pub role: Role,
}

// ---------------------------------------------------------------------------
// Courses
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseResponse {
    pub id: Id,
    pub revision: u64,
    pub course: Course,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCourseRequest {
    /// The revision this edit was based on. A save over a newer revision
    /// fails with `409 conflict`.
    pub revision: u64,
    pub course: Course,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseSummary {
    pub id: Id,
    pub title: String,
    pub revision: u64,
    pub slide_count: u64,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevisionInfo {
    pub revision: u64,
    pub saved_by: Option<Id>,
    pub saved_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideEntry {
    pub slide_id: Id,
    pub scene_id: Id,
    pub position: u32,
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationReport {
    pub valid: bool,
    pub issues: Vec<Issue>,
}

pub type AssetInfo = Asset;

/// Result of importing a course file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResponse {
    pub course: CourseResponse,
    /// What the importer changed or could not keep, for the person importing.
    pub notes: Vec<String>,
    /// Files the course refers to that were not stored (a Lectern asset
    /// library, or package files of a type Podium doesn't keep).
    pub pending_assets: usize,
    /// What the file was: `podium`, `lectern`, `storyline`, or `scorm …` with its version.
    #[serde(default)]
    pub format: String,
}

// ---------------------------------------------------------------------------
// Theme packs
// ---------------------------------------------------------------------------

/// A theme pack stored for an organisation. Its font and media paths point
/// at the organisation's uploaded assets (`media/<id>.woff2`), so a course
/// that copies them can load them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemePackResponse {
    pub pack: podium_theme_packs::ThemePack,
    /// Shipped with Podium. An organisation may delete a built-in pack, or replace
    /// it by importing a pack with its id.
    pub builtin: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

// ---------------------------------------------------------------------------
// Voiceover
// ---------------------------------------------------------------------------

/// A voice the server can speak with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceInfo {
    /// What to send as `voice` when generating, such as `af_heart`.
    pub id: String,
    pub name: String,
    /// English name of the language, such as "American English".
    pub language: String,
    /// BCP 47 tag of the language, such as `en-US`.
    pub locale: String,
    /// `female` or `male`.
    pub gender: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoicesResponse {
    /// False when the server has no speech model; `voices` is then empty.
    pub available: bool,
    pub voices: Vec<VoiceInfo>,
}

fn one() -> f64 {
    1.0
}

/// Ask for a spoken recording of `text`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateVoiceoverRequest {
    /// The script, up to 50 000 characters.
    pub text: String,
    /// A voice `id` from the voices list.
    pub voice: String,
    /// 0.5 to 2.0; 1.0 (the default) is normal speed.
    #[serde(default = "one")]
    pub speed: f64,
}

/// When one sentence is heard in the recording, in ms from its start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceoverSentence {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

/// A generated recording, stored as an asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceoverResponse {
    pub asset: AssetInfo,
    /// The asset's bundle path, ready to use as a slide audio source.
    pub src: String,
    pub duration_ms: u64,
    /// One entry per sentence, in order: the subtitles.
    pub sentences: Vec<VoiceoverSentence>,
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// The `error` codes the server emits. Clients should branch on these, never
/// on `message`. The OpenAPI document lists the same set, and a test keeps
/// the two equal.
pub mod error_code {
    pub const UNAUTHORIZED: &str = "unauthorized";
    pub const INVALID_CREDENTIALS: &str = "invalid_credentials";
    pub const FORBIDDEN: &str = "forbidden";
    pub const CSRF_REQUIRED: &str = "csrf_required";
    pub const NOT_FOUND: &str = "not_found";
    pub const METHOD_NOT_ALLOWED: &str = "method_not_allowed";
    pub const CONFLICT: &str = "conflict";
    pub const ALREADY_EXISTS: &str = "already_exists";
    pub const MALFORMED: &str = "malformed";
    pub const PAYLOAD_TOO_LARGE: &str = "payload_too_large";
    pub const UNSUPPORTED_MEDIA_TYPE: &str = "unsupported_media_type";
    pub const INVALID: &str = "invalid";
    /// `429`; the `Retry-After` header says how many seconds to wait.
    pub const RATE_LIMITED: &str = "rate_limited";
    pub const INTERNAL: &str = "internal";
    /// `503`; an optional part of the server, such as speech, isn't set up.
    pub const UNAVAILABLE: &str = "unavailable";

    pub const ALL: &[&str] = &[
        UNAUTHORIZED,
        INVALID_CREDENTIALS,
        FORBIDDEN,
        CSRF_REQUIRED,
        NOT_FOUND,
        METHOD_NOT_ALLOWED,
        CONFLICT,
        ALREADY_EXISTS,
        MALFORMED,
        PAYLOAD_TOO_LARGE,
        UNSUPPORTED_MEDIA_TYPE,
        INVALID,
        RATE_LIMITED,
        INTERNAL,
        UNAVAILABLE,
    ];
}

/// Body of every non-2xx response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorBody {
    /// Stable machine-readable code, one of [`error_code::ALL`].
    pub error: String,
    pub message: String,
    /// Validation issues, for `invalid`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<Issue>,
    /// The latest revision, for `conflict`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_revision: Option<u64>,
    /// What an importer changed before it gave up, for a failed import. They
    /// usually explain the `issues`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}
