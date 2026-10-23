//! The machine-readable description of this API. `openapi.json` is written
//! by hand and kept honest by `tests/openapi.rs`, which fails when a route,
//! method, `$ref` or error code and the document disagree.

use axum::http::header::CONTENT_TYPE;

pub const DOCUMENT: &str = include_str!("../openapi.json");

pub async fn document() -> ([(axum::http::HeaderName, &'static str); 1], &'static str) {
    ([(CONTENT_TYPE, "application/json")], DOCUMENT)
}
