//! API errors and their HTTP mapping. Every error body is an [`ErrorBody`].

use axum::extract::rejection::PathRejection;
use axum::extract::{FromRequestParts, Path, Query};
use axum::http::header::{RETRY_AFTER, WWW_AUTHENTICATE};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use scormcraft_api::error_code as code;
use scormcraft_api::ErrorBody;
use scormcraft_core::Issue;
use scormcraft_store::StoreError;

#[derive(Debug)]
pub enum ApiError {
    /// No or an expired session.
    Unauthorized,
    /// A review link that is unknown, expired or withdrawn.
    ReviewLinkInvalid,
    /// Login with a wrong email or password.
    InvalidCredentials,
    Forbidden(&'static str),
    /// A cookie-authenticated write without the CSRF header.
    CsrfRequired,
    NotFound,
    Conflict { current: u64 },
    AlreadyExists(&'static str),
    /// Something still uses what was to be deleted; says what.
    InUse(String),
    /// The request parsed but breaks a rule; `issues` say where.
    Invalid(Vec<Issue>),
    /// The request could not be parsed.
    Malformed(String),
    PayloadTooLarge(String),
    UnsupportedMediaType(String),
    /// Too many requests from this caller; retry after this many seconds.
    RateLimited { retry_after: u64 },
    Internal(String),
    /// An optional part of the server, such as speech, isn't set up.
    Unavailable(String),
    /// Sign-up is closed on this server (`SCORMCRAFT_SIGNUP` is not `open`).
    SignupClosed,
    /// The organisation's storage is used up; `quota` is its size in bytes.
    StorageFull { quota: u64 },
    /// Another error, plus importer notes that explain it.
    Noted(Box<ApiError>, Vec<String>),
}

pub type ApiResult<T> = Result<T, ApiError>;

/// `10 GB`, `512 MB`: a size for a message people read.
fn human_bytes(n: u64) -> String {
    const GB: u64 = 1024 * 1024 * 1024;
    const MB: u64 = 1024 * 1024;
    if n >= GB && n.is_multiple_of(GB) {
        format!("{} GB", n / GB)
    } else if n >= GB {
        format!("{:.1} GB", n as f64 / GB as f64)
    } else {
        format!("{} MB", n.div_ceil(MB))
    }
}

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::NotFound => ApiError::NotFound,
            StoreError::Conflict { current, .. } => ApiError::Conflict { current },
            StoreError::AlreadyExists => ApiError::AlreadyExists("already exists"),
            StoreError::StorageFull { quota } => ApiError::StorageFull { quota },
            StoreError::TooLarge { limit } => ApiError::PayloadTooLarge(format!("over the {limit}-byte limit")),
            StoreError::Invalid(errs) => ApiError::Invalid(errs.0),
            other => ApiError::Internal(other.to_string()),
        }
    }
}

impl ApiError {
    pub fn invalid(field: &str, message: impl Into<String>) -> Self {
        ApiError::Invalid(vec![Issue { path: format!("/{field}"), message: message.into() }])
    }

    pub fn with_notes(self, notes: Vec<String>) -> Self {
        ApiError::Noted(Box::new(self), notes)
    }

    fn into_parts(self) -> (StatusCode, ErrorBody) {
        let plain = |status, code: &str, message: String| {
            (status, ErrorBody { error: code.into(), message, issues: vec![], current_revision: None, notes: vec![] })
        };
        match self {
            ApiError::Unauthorized => plain(StatusCode::UNAUTHORIZED, code::UNAUTHORIZED, "sign in required".into()),
            ApiError::ReviewLinkInvalid => plain(
                StatusCode::UNAUTHORIZED,
                code::UNAUTHORIZED,
                "this review link has expired or been withdrawn; ask whoever sent it for a new one".into(),
            ),
            ApiError::InvalidCredentials => {
                plain(StatusCode::UNAUTHORIZED, code::INVALID_CREDENTIALS, "email or password is incorrect".into())
            }
            ApiError::Forbidden(why) => plain(StatusCode::FORBIDDEN, code::FORBIDDEN, why.into()),
            ApiError::CsrfRequired => plain(
                StatusCode::FORBIDDEN,
                code::CSRF_REQUIRED,
                format!("cookie-authenticated writes need the {} header", scormcraft_api::CSRF_HEADER),
            ),
            ApiError::NotFound => plain(StatusCode::NOT_FOUND, code::NOT_FOUND, "not found".into()),
            ApiError::Conflict { current } => {
                let (s, mut b) = plain(
                    StatusCode::CONFLICT,
                    code::CONFLICT,
                    "the course was changed by someone else; reload and reapply your edit".into(),
                );
                b.current_revision = Some(current);
                (s, b)
            }
            ApiError::AlreadyExists(what) => plain(StatusCode::CONFLICT, code::ALREADY_EXISTS, what.into()),
            ApiError::InUse(what) => plain(StatusCode::CONFLICT, code::IN_USE, what),
            ApiError::Invalid(issues) => {
                let (s, mut b) = plain(StatusCode::UNPROCESSABLE_ENTITY, code::INVALID, "validation failed".into());
                b.issues = issues;
                (s, b)
            }
            ApiError::Malformed(msg) => plain(StatusCode::BAD_REQUEST, code::MALFORMED, msg),
            ApiError::PayloadTooLarge(msg) => plain(StatusCode::PAYLOAD_TOO_LARGE, code::PAYLOAD_TOO_LARGE, msg),
            ApiError::UnsupportedMediaType(msg) => {
                plain(StatusCode::UNSUPPORTED_MEDIA_TYPE, code::UNSUPPORTED_MEDIA_TYPE, msg)
            }
            ApiError::RateLimited { retry_after } => plain(
                StatusCode::TOO_MANY_REQUESTS,
                code::RATE_LIMITED,
                format!("too many requests; try again in {retry_after} s"),
            ),
            ApiError::Internal(detail) => {
                tracing::error!(%detail, "internal error");
                plain(StatusCode::INTERNAL_SERVER_ERROR, code::INTERNAL, "internal error".into())
            }
            ApiError::SignupClosed => plain(
                StatusCode::FORBIDDEN,
                code::SIGNUP_CLOSED,
                "Sign-up is closed on this server. Ask an owner of your organisation to invite you, or ask the server's administrator to open sign-up (SCORMCRAFT_SIGNUP=open).".into(),
            ),
            ApiError::StorageFull { quota } => plain(
                StatusCode::INSUFFICIENT_STORAGE,
                code::STORAGE_FULL,
                format!(
                    "Storage full: this organisation has used its {} of space. Delete files or courses you no longer need, or ask the server's administrator to raise SCORMCRAFT_STORAGE_QUOTA_GB.",
                    human_bytes(quota)
                ),
            ),
            ApiError::Unavailable(msg) => plain(StatusCode::SERVICE_UNAVAILABLE, code::UNAVAILABLE, msg),
            ApiError::Noted(inner, notes) => {
                let (s, mut b) = inner.into_parts();
                b.notes = notes;
                (s, b)
            }
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let unauthorized = matches!(self, ApiError::Unauthorized);
        let retry_after = match self {
            ApiError::RateLimited { retry_after } => Some(retry_after),
            _ => None,
        };
        let (status, body) = self.into_parts();
        let mut res = (status, Json(body)).into_response();
        if unauthorized {
            // RFC 9110 section 11.6.1: a 401 names the scheme it wants.
            res.headers_mut().insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer realm=\"scormcraft\""));
        }
        if let Some(secs) = retry_after {
            res.headers_mut().insert(RETRY_AFTER, HeaderValue::from(secs));
        }
        res
    }
}

/// Path parameters whose failures are an [`ErrorBody`], not axum's plain text.
pub struct ApiPath<T>(pub T);

impl<S, T> FromRequestParts<S> for ApiPath<T>
where
    T: serde::de::DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        match Path::<T>::from_request_parts(parts, state).await {
            Ok(Path(v)) => Ok(ApiPath(v)),
            // The route and the handler disagree: our bug, not the caller's.
            Err(e @ PathRejection::MissingPathParams(_)) => Err(ApiError::Internal(e.body_text())),
            Err(e) => Err(ApiError::Malformed(e.body_text())),
        }
    }
}

/// Query string whose failures are an [`ErrorBody`].
pub struct ApiQuery<T>(pub T);

impl<S, T> FromRequestParts<S> for ApiQuery<T>
where
    T: serde::de::DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        Query::<T>::from_request_parts(parts, state)
            .await
            .map(|Query(v)| ApiQuery(v))
            .map_err(|e| ApiError::Malformed(e.body_text()))
    }
}

/// A [`JsonBody`] that holds a course. A parsed course is many times the size
/// of its JSON, so only a few requests may hold one at a time; the others
/// keep their unread JSON and wait. The turn lasts until the handler is done.
pub struct CourseBody<T>(pub T, pub tokio::sync::SemaphorePermit<'static>);

/// Requests that may hold a parsed course at once.
const COURSE_TURNS: usize = 8;
static COURSE_BODIES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(COURSE_TURNS);

impl<S, T> axum::extract::FromRequest<S> for CourseBody<T>
where
    T: serde::de::DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request(req: axum::extract::Request, state: &S) -> Result<Self, ApiError> {
        let (parts, body) = req.into_parts();
        // The whole body first, so a slow upload doesn't hold a turn.
        let head = axum::extract::Request::from_parts(parts.clone(), body);
        let bytes = axum::body::Bytes::from_request(head, state).await.map_err(|e| match e.status() {
            StatusCode::PAYLOAD_TOO_LARGE => ApiError::PayloadTooLarge(e.body_text()),
            _ => ApiError::Malformed(e.body_text()),
        })?;
        let turn = COURSE_BODIES.acquire().await.map_err(|e| ApiError::Internal(e.to_string()))?;
        let JsonBody(value) = JsonBody::<T>::from_request(axum::extract::Request::from_parts(parts, bytes.into()), state).await?;
        Ok(CourseBody(value, turn))
    }
}

/// JSON body extractor whose failures are an [`ErrorBody`]: bad syntax is
/// `malformed`, a document of the wrong shape is `invalid`, a missing
/// content type or an oversized body get their own codes.
pub struct JsonBody<T>(pub T);

impl<S, T> axum::extract::FromRequest<S> for JsonBody<T>
where
    T: serde::de::DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request(req: axum::extract::Request, state: &S) -> Result<Self, ApiError> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(v)) => Ok(JsonBody(v)),
            Err(e) => {
                let text = e.body_text();
                Err(match e.status() {
                    StatusCode::UNPROCESSABLE_ENTITY => {
                        ApiError::Invalid(vec![Issue { path: String::new(), message: text }])
                    }
                    StatusCode::UNSUPPORTED_MEDIA_TYPE => ApiError::UnsupportedMediaType(text),
                    StatusCode::PAYLOAD_TOO_LARGE => ApiError::PayloadTooLarge(text),
                    _ => ApiError::Malformed(text),
                })
            }
        }
    }
}
