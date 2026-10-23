//! Asset endpoints. Uploads are the raw file as the request body, with its
//! media type in `Content-Type` and its name in `?name=`.

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use podium_api::AssetInfo;
use podium_auth::Permission;
use podium_core::{Id, MimeType};
use podium_store::{AssetStore, NewAsset};
use serde::Deserialize;

use crate::auth::Authed;
use crate::error::{ApiError, ApiResult};
use crate::AppState;

#[derive(Deserialize)]
pub struct UploadQuery {
    name: String,
}

pub async fn upload(
    State(s): State<AppState>,
    Path(tenant): Path<Id>,
    Query(q): Query<UploadQuery>,
    authed: Authed,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<AssetInfo>)> {
    authed.require(&s, &tenant, Permission::UploadAssets).await?;
    let mime = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or("").trim().to_owned())
        .and_then(|v| MimeType::try_from(v).ok())
        .ok_or_else(|| ApiError::invalid("contentType", "a valid Content-Type header is required"))?;
    if body.is_empty() {
        return Err(ApiError::invalid("body", "file is empty"));
    }
    let upload = NewAsset { name: q.name, mime_type: mime, bytes: body.to_vec(), alt: None, tags: Vec::new() };
    let asset = s.assets.create_asset(&tenant, upload, Some(&authed.user.id)).await?;
    Ok((StatusCode::CREATED, Json(asset)))
}

pub async fn list(State(s): State<AppState>, Path(tenant): Path<Id>, authed: Authed) -> ApiResult<Json<Vec<AssetInfo>>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    Ok(Json(s.assets.list_assets(&tenant).await?))
}

pub async fn get(
    State(s): State<AppState>,
    Path((tenant, id)): Path<(Id, Id)>,
    authed: Authed,
) -> ApiResult<Json<AssetInfo>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    Ok(Json(s.assets.get_asset(&tenant, &id).await?))
}

/// The file itself. Served with a sandboxing CSP so an uploaded SVG or PDF
/// can't run script in Podium's origin.
pub async fn content(
    State(s): State<AppState>,
    Path((tenant, id)): Path<(Id, Id)>,
    authed: Authed,
) -> ApiResult<Response> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    let (asset, bytes) = s.assets.read_asset(&tenant, &id).await?;
    serve(&asset, bytes)
}

/// A file by its bundle path, `media/<file>`: the same relative paths a
/// course uses, so the studio resolves media like an exported course does.
pub async fn media(
    State(s): State<AppState>,
    Path((tenant, file)): Path<(Id, String)>,
    authed: Authed,
) -> ApiResult<Response> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    let path = format!("media/{file}");
    if !podium_core::is_safe_asset_path(&path) {
        return Err(ApiError::NotFound);
    }
    let (asset, bytes) = s.assets.read_asset_by_path(&tenant, &path).await?;
    serve(&asset, bytes)
}

fn serve(asset: &AssetInfo, bytes: Vec<u8>) -> ApiResult<Response> {
    let mut res = bytes.into_response();
    let h = res.headers_mut();
    h.insert(CONTENT_TYPE, HeaderValue::from_str(asset.mime_type.as_str()).map_err(|e| ApiError::Internal(e.to_string()))?);
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("content-security-policy", HeaderValue::from_static("sandbox; default-src 'none'; style-src 'unsafe-inline'"));
    h.insert(CACHE_CONTROL, HeaderValue::from_static("private, max-age=31536000, immutable"));
    Ok(res)
}

pub async fn delete(
    State(s): State<AppState>,
    Path((tenant, id)): Path<(Id, Id)>,
    authed: Authed,
) -> ApiResult<StatusCode> {
    authed.require(&s, &tenant, Permission::UploadAssets).await?;
    s.assets.delete_asset(&tenant, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}
