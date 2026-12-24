//! Sharing a course by link: `/play/{token}/` is a page where anyone who has
//! the address takes the course, on its own or in another site's frame.
//!
//! A course may hold scripts its author wrote (an `Embed` block), and this
//! page is on the studio's own address, where a signed-in person's session
//! is. So the page is sandboxed without `allow-same-origin`: the browser gives
//! it an origin of its own, with no cookies, no storage and no way to read an
//! answer from the API. That also means it can't remember a learner's place
//! between visits. Its files are readable from any origin, because to the
//! browser this page is one.

use std::collections::HashMap;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::header::{ACCESS_CONTROL_ALLOW_ORIGIN, CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, LOCATION};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use scormcraft_api::{PublicationInfo, PublicationState, PublishRequest, PLAY_PATH};
use scormcraft_auth::Permission;
use scormcraft_core::Id;
use scormcraft_store::{CourseStore, Publication, PublicationStore, StoreError};

use crate::auth::Authed;
use crate::error::{ApiPath as Path, ApiResult, JsonBody};
use crate::export::{checked, player_unavailable, read_player};
use crate::limit::ClientIp;
use crate::AppState;

/// The page's policy. No `allow-same-origin`: see the top of this file.
const PAGE_CSP: &str = "sandbox allow-scripts allow-forms allow-popups allow-popups-to-escape-sandbox allow-downloads; \
    object-src 'none'; base-uri 'none'; frame-ancestors *";

/// The built player as this page serves it, read once.
pub type PlayerFiles = tokio::sync::OnceCell<HashMap<String, Bytes>>;

fn info(p: Publication) -> PublicationInfo {
    PublicationInfo { path: format!("{PLAY_PATH}{}/", p.token), revision: p.revision, published_at: p.published_at }
}

pub async fn get(State(s): State<AppState>, authed: Authed, Path((tenant, course)): Path<(Id, Id)>) -> ApiResult<Json<PublicationState>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    s.db.get_course(&tenant, &course).await?;
    Ok(Json(PublicationState { publication: s.db.publication(&tenant, &course).await?.map(info) }))
}

/// Publish a revision, the newest unless one is named. A course that is
/// published already keeps its address.
pub async fn put(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course)): Path<(Id, Id)>,
    JsonBody(req): JsonBody<PublishRequest>,
) -> ApiResult<Json<PublicationState>> {
    authed.require(&s, &tenant, Permission::Publish).await?;
    player(&s).await?;
    s.limits.export.take(authed.user.id.as_str())?;
    let revision = match req.revision {
        Some(r) => r,
        None => s.db.get_course(&tenant, &course).await?.revision,
    };
    // One that the player would refuse to open is refused here, with the reason.
    let shown = checked(s.db.get_revision(&tenant, &course, revision).await?).await?;
    let media = scormcraft_store::cpu(move || scormcraft_export::media_refs(&shown).iter().map(|m| m.as_str().to_owned()).collect::<Vec<_>>())
        .await
        .map_err(|e| crate::error::ApiError::Internal(e.to_string()))?;
    let p = s.db.publish(&tenant, &course, revision, &scormcraft_auth::new_session_token(), &authed.user.id, &media).await?;
    Ok(Json(PublicationState { publication: Some(info(p)) }))
}

pub async fn delete(State(s): State<AppState>, authed: Authed, Path((tenant, course)): Path<(Id, Id)>) -> ApiResult<StatusCode> {
    authed.require(&s, &tenant, Permission::Publish).await?;
    s.db.unpublish(&tenant, &course).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn player(s: &AppState) -> ApiResult<&HashMap<String, Bytes>> {
    s.player
        .get_or_try_init(|| async {
            let desktop = s.config.desktop;
            let dir = s.config.player_dir.clone().ok_or_else(|| player_unavailable(desktop, "no player directory configured"))?;
            let files = tokio::task::spawn_blocking(move || read_player(&dir, desktop)).await.map_err(|e| crate::error::ApiError::Internal(e.to_string()))??;
            Ok(scormcraft_export::hosted_player(files).into_iter().map(|(p, b)| (p, Bytes::from(b))).collect())
        })
        .await
}

/// Without the `/` at the end, the page's own files wouldn't be found.
pub async fn redirect(Path(token): Path<String>) -> Response {
    // Only what a token is made of goes back into the address.
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
        return gone();
    }
    match HeaderValue::from_str(&format!("{PLAY_PATH}{token}/")) {
        Ok(to) => (StatusCode::PERMANENT_REDIRECT, [(LOCATION, to)]).into_response(),
        Err(_) => gone(),
    }
}

pub async fn page(state: State<AppState>, ip: ClientIp, Path(token): Path<String>, headers: HeaderMap) -> Response {
    file(state, ip, Path((token, "index.html".into())), headers).await
}

pub async fn file(State(s): State<AppState>, ClientIp(ip): ClientIp, Path((token, path)): Path<(String, String)>, headers: HeaderMap) -> Response {
    let mut res = match serve(&s, &ip, &token, &path, &headers).await {
        Ok(Some(res)) => res,
        Ok(None) if path == "index.html" => gone(),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => e.into_response(),
    };
    res.headers_mut().insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    res
}

/// One file of a published course; `None` when there is no such thing.
async fn serve(s: &AppState, ip: &str, token: &str, path: &str, headers: &HeaderMap) -> ApiResult<Option<Response>> {
    s.limits.play(ip)?;
    let p = match s.db.published_at(token).await {
        Ok(p) => p,
        Err(StoreError::NotFound) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if path == scormcraft_export::COURSE_PATH {
        s.limits.play_course(ip)?;
        let course = s.db.get_revision(&p.tenant_id, &p.course_id, p.revision).await?;
        let body = scormcraft_store::cpu(move || serde_json::to_vec(&course)).await.map_err(|e| crate::error::ApiError::Internal(e.to_string()))?;
        let body = body.map_err(|e| crate::error::ApiError::Internal(e.to_string()))?;
        return Ok(Some(([(CONTENT_TYPE, "application/json"), (CACHE_CONTROL, "no-cache")], body).into_response()));
    }
    if let Some(name) = path.strip_prefix("media/") {
        // Only what the published version uses: not a key to the
        // organisation's other files.
        if !s.db.publication_uses(&p.tenant_id, &p.course_id, path).await? {
            return Ok(None);
        }
        return crate::assets::media_file(s, &p.tenant_id, name, headers).await.map(Some);
    }
    let Some(bytes) = player(s).await?.get(path).cloned() else { return Ok(None) };
    if path == "index.html" {
        return Ok(Some(html(StatusCode::OK, bytes)));
    }
    // Checked each time, as the studio's files are: their names may stay the
    // same from one build to the next.
    Ok(Some(([(CONTENT_TYPE, content_type(path)), (CACHE_CONTROL, "no-cache")], bytes).into_response()))
}

fn html(status: StatusCode, body: impl Into<Bytes>) -> Response {
    let headers = [(CONTENT_TYPE, "text/html; charset=utf-8"), (CONTENT_SECURITY_POLICY, PAGE_CSP), (CACHE_CONTROL, "no-cache")];
    (status, headers, body.into()).into_response()
}

fn gone() -> Response {
    html(
        StatusCode::NOT_FOUND,
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>Course not found</title>\
         <body style=\"font:18px/1.5 system-ui,sans-serif;margin:15vh auto;max-width:32em;padding:0 1em\"><h1 style=\"font-size:1.4em\">This course isn’t here</h1>\
         <p>It may have been taken down, or the link may be incomplete. Ask the person who sent it to you for a new one.</p></body></html>",
    )
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default() {
        "js" | "mjs" => "text/javascript",
        "wasm" => "application/wasm",
        "css" => "text/css",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        _ => "application/octet-stream",
    }
}
