//! Two layers every response passes through: request ids, and a net that
//! turns any error the handlers didn't build into an [`ErrorBody`].

use axum::extract::Request;
use axum::http::header::{ALLOW, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use scormcraft_api::{error_code as code, ErrorBody, REQUEST_ID_HEADER};
use scormcraft_core::Id;

/// Give the request an id (keeping a sane one the caller sent) and echo it on
/// the response, so a client report can be matched to a log line.
pub async fn request_id(mut req: Request, next: Next) -> Response {
    let sent = req
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|v| v.to_str().ok())
        .filter(|v| (1..=64).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
        .map(str::to_owned);
    let id = sent.unwrap_or_else(|| format!("req_{}", Id::new().as_str().replace('-', "")));
    let value = HeaderValue::from_str(&id).expect("ids are ASCII");
    req.headers_mut().insert(REQUEST_ID_HEADER, value.clone());
    let mut res = next.run(req).await;
    res.headers_mut().insert(REQUEST_ID_HEADER, value);
    res
}

/// Errors that come from axum or tower rather than a handler (405, 413,
/// 415, a rejected `Bytes` body) are plain text or empty. Under `/api` they
/// are rewritten to the shared error shape.
pub async fn json_errors(req: Request, next: Next) -> Response {
    let in_api = req.uri().path().starts_with("/api/");
    let res = next.run(req).await;
    let status = res.status();
    let is_json = res.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("application/json"));
    if !in_api || is_json || !(status.is_client_error() || status.is_server_error()) {
        return res;
    }
    let (parts, body) = res.into_parts();
    let (error, fallback) = match status {
        StatusCode::UNAUTHORIZED => (code::UNAUTHORIZED, "sign in required"),
        StatusCode::FORBIDDEN => (code::FORBIDDEN, "forbidden"),
        StatusCode::NOT_FOUND => (code::NOT_FOUND, "not found"),
        StatusCode::METHOD_NOT_ALLOWED => (code::METHOD_NOT_ALLOWED, "method not allowed"),
        StatusCode::PAYLOAD_TOO_LARGE => (code::PAYLOAD_TOO_LARGE, "request body too large"),
        StatusCode::UNSUPPORTED_MEDIA_TYPE => (code::UNSUPPORTED_MEDIA_TYPE, "unsupported content type"),
        StatusCode::UNPROCESSABLE_ENTITY => (code::INVALID, "validation failed"),
        StatusCode::TOO_MANY_REQUESTS => (code::RATE_LIMITED, "too many requests"),
        s if s.is_server_error() => (code::INTERNAL, "internal error"),
        _ => (code::MALFORMED, "bad request"),
    };
    // The rejection text is useful for client errors; never echo it for 5xx.
    let message = if status.is_client_error() {
        axum::body::to_bytes(body, 8 * 1024)
            .await
            .ok()
            .and_then(|b| String::from_utf8(b.to_vec()).ok())
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| fallback.into())
    } else {
        fallback.into()
    };
    let body = ErrorBody { error: error.into(), message, issues: vec![], current_revision: None, notes: vec![] };
    let mut res = (status, Json(body)).into_response();
    if let Some(allow) = parts.headers.get(ALLOW) {
        res.headers_mut().insert(ALLOW, allow.clone());
    }
    for name in [axum::http::header::WWW_AUTHENTICATE, axum::http::header::RETRY_AFTER, axum::http::header::CONTENT_RANGE] {
        if let Some(v) = parts.headers.get(&name) {
            res.headers_mut().insert(name, v.clone());
        }
    }
    res
}

/// Wrap the request body so that going `idle` without receiving anything
/// fails the read, instead of waiting for a client that has stopped sending.
/// A large upload on a slow link is fine: the clock restarts on each chunk.
pub async fn body_idle_timeout(idle: std::time::Duration, req: Request, next: Next) -> Response {
    if idle.is_zero() {
        return next.run(req).await;
    }
    let (parts, body) = req.into_parts();
    let body = axum::body::Body::new(tower_http::timeout::TimeoutBody::new(idle, body));
    next.run(Request::from_parts(parts, body)).await
}
