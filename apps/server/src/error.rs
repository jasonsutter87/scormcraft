//! API errors and their HTTP mapping. Every error body is an [`ErrorBody`].

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use podium_api::ErrorBody;
use podium_core::Issue;
use podium_store::StoreError;

#[derive(Debug)]
pub enum ApiError {
    Unauthorized,
    Forbidden(&'static str),
    NotFound,
    Conflict { current: u64 },
    AlreadyExists(&'static str),
    Invalid(Vec<Issue>),
    Malformed(String),
    Internal(String),
}

pub type ApiResult<T> = Result<T, ApiError>;

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::NotFound => ApiError::NotFound,
            StoreError::Conflict { current, .. } => ApiError::Conflict { current },
            StoreError::AlreadyExists => ApiError::AlreadyExists("already exists"),
            StoreError::Invalid(errs) => ApiError::Invalid(errs.0),
            other => ApiError::Internal(other.to_string()),
        }
    }
}

impl ApiError {
    pub fn invalid(field: &str, message: impl Into<String>) -> Self {
        ApiError::Invalid(vec![Issue { path: format!("/{field}"), message: message.into() }])
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message, issues, current_revision) = match self {
            ApiError::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized", "sign in required".into(), vec![], None),
            ApiError::Forbidden(why) => (StatusCode::FORBIDDEN, "forbidden", why.into(), vec![], None),
            ApiError::NotFound => (StatusCode::NOT_FOUND, "not_found", "not found".into(), vec![], None),
            ApiError::Conflict { current } => (
                StatusCode::CONFLICT,
                "conflict",
                "the course was changed by someone else; reload and reapply your edit".into(),
                vec![],
                Some(current),
            ),
            ApiError::AlreadyExists(what) => (StatusCode::CONFLICT, "already_exists", what.into(), vec![], None),
            ApiError::Invalid(issues) => {
                (StatusCode::UNPROCESSABLE_ENTITY, "invalid", "validation failed".into(), issues, None)
            }
            ApiError::Malformed(msg) => (StatusCode::BAD_REQUEST, "malformed", msg, vec![], None),
            ApiError::Internal(detail) => {
                tracing::error!(%detail, "internal error");
                (StatusCode::INTERNAL_SERVER_ERROR, "internal", "internal error".into(), vec![], None)
            }
        };
        let body = ErrorBody { error: code.into(), message, issues, current_revision };
        (status, Json(body)).into_response()
    }
}

/// JSON body extractor whose failures are [`ApiError::Malformed`] instead of
/// axum's plain-text rejections.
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
            Err(e) => Err(ApiError::Malformed(e.body_text())),
        }
    }
}
