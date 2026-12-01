//! Theme packs: importing a `.scormcrafttheme` file, and listing, reading and
//! deleting an organisation's packs.
//!
//! Importing uploads the pack's fonts and images as the organisation's
//! assets, tagged `theme:<id>`, and stores the pack with its paths pointing
//! at them. Courses copy what they use from a pack, including those asset
//! paths, so the assets stay when a pack is replaced or deleted: a course
//! that was themed with it keeps its fonts and pictures.
//!
//! The packs shipped in the binary are not served from the crate. Each
//! organisation gets its own copy, stored the same way as an import the first
//! time its packs are listed or read, because a pack's fonts and pictures
//! have to be assets the organisation can serve. They are refreshed when the
//! build carries a newer version. An organisation may delete a built-in pack,
//! which then stays deleted for it, or replace it by importing a pack with its
//! id.

use std::collections::BTreeMap;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use scormcraft_api::{Page, ThemePackResponse};
use scormcraft_auth::Permission;
use scormcraft_core::{Id, MimeType};
use scormcraft_store::{AssetStore, NewAsset, StoreError, ThemePackRecord, ThemePackStore};
use scormcraft_theme_packs::{is_newer, PackError, Package};

use crate::auth::Authed;
use crate::error::{ApiError, ApiPath as Path, ApiQuery, ApiResult};
use crate::page::{paginate, PageQuery};
use crate::{created, tenant_path, AppState};

fn response(r: ThemePackRecord) -> ThemePackResponse {
    ThemePackResponse { pack: r.pack, builtin: r.builtin, created_at: r.created_at, updated_at: r.updated_at }
}

/// The packs in the binary that are valid. An invalid one is logged and left
/// out; a test fails on it, so it doesn't ship.
pub fn shipped() -> Vec<Package> {
    scormcraft_theme_packs::builtin::packages()
        .into_iter()
        .filter_map(|r| match r {
            Ok(p) => Some(p),
            Err((id, e)) => {
                tracing::error!(pack = %id, error = %e, "a built-in theme pack is invalid and was skipped");
                None
            }
        })
        .collect()
}

pub async fn import(State(s): State<AppState>, authed: Authed, Path(tenant): Path<Id>, body: Bytes) -> ApiResult<Response> {
    authed.require(&s, &tenant, Permission::UploadAssets).await?;
    let _slot = s.limits.import(authed.user.id.as_str()).await?;
    let bytes = body.clone();
    let package = tokio::task::spawn_blocking(move || Package::from_zip(&bytes))
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .map_err(pack_error)?;
    let id = package.pack.id.clone();
    // A pack with a built-in's id replaces the built-in, whatever its version,
    // and is the organisation's own from then on.
    match s.db.get_theme_pack(&tenant, &id).await {
        Ok(existing) if existing.builtin => {}
        Ok(existing) if !is_newer(&package.pack.version, &existing.pack.version) => {
            return Err(ApiError::AlreadyExists("this version of the pack, or a newer one, is already installed"))
        }
        Ok(_) | Err(StoreError::NotFound) => {}
        Err(e) => return Err(e.into()),
    }
    let record = install(&s, &tenant, Some(&authed.user.id), package, false).await?;
    created(tenant_path(&tenant, &format!("themes/{id}")), response(record))
}

/// Upload the pack's files as assets and store the pack pointing at them.
/// Files already uploaded are removed again if the pack can't be stored.
async fn install(s: &AppState, tenant: &Id, actor: Option<&Id>, package: Package, builtin: bool) -> ApiResult<ThemePackRecord> {
    let tag = format!("theme:{}", package.pack.id);
    let limit = s.config.max_upload_bytes as u64;
    let mut paths = BTreeMap::new();
    let mut uploaded = Vec::new();
    let mut failure = None;
    for file in package.pack.referenced_files() {
        let Some(bytes) = package.files.get(&file) else { continue };
        let mime = Package::mime_of(&file).and_then(|m| MimeType::try_from(m).ok());
        let Some(mime) = mime else {
            failure = Some(ApiError::invalid("files", format!("{file} is not a file type SCORMCraft keeps")));
            break;
        };
        let name = file.rsplit('/').next().unwrap_or(&file).to_owned();
        let new = NewAsset { name, mime_type: mime, alt: None, tags: vec![tag.clone()] };
        let mut data: &[u8] = bytes;
        match s.assets.create_asset(tenant, new, &mut data, limit, actor).await {
            Ok(asset) => {
                paths.insert(file, asset.path.to_string());
                uploaded.push(asset.id);
            }
            Err(e) => {
                failure = Some(e.into());
                break;
            }
        }
    }
    let result = match failure {
        Some(e) => Err(e),
        None => s.db.put_theme_pack(tenant, package.pack.with_paths_replaced(&paths), builtin).await.map_err(ApiError::from),
    };
    if result.is_err() {
        for id in uploaded {
            let _ = s.assets.delete_asset(tenant, &id).await;
        }
    }
    result
}

/// Give the organisation its copy of each built-in pack, or a newer one. A
/// pack of the organisation's own with a built-in's id is left alone, and a
/// built-in it deleted isn't installed again.
async fn ensure_builtins(s: &AppState, tenant: &Id) -> ApiResult<()> {
    let wanted = &s.builtin_packs;
    if wanted.is_empty() {
        return Ok(());
    }
    // One at a time, so two requests can't both upload the same pack's files.
    let _one_at_a_time = s.theme_seeding.lock().await;
    let have = s.db.list_theme_packs(tenant).await?;
    let removed = s.db.removed_builtin_packs(tenant).await?;
    for package in wanted.iter() {
        let stale = match have.iter().find(|r| r.pack.id == package.pack.id) {
            None => !removed.contains(&package.pack.id),
            Some(r) => r.builtin && is_newer(&package.pack.version, &r.pack.version),
        };
        if stale {
            install(s, tenant, None, package.clone(), true).await?;
        }
    }
    Ok(())
}

pub async fn list(
    State(s): State<AppState>,
    authed: Authed,
    Path(tenant): Path<Id>,
    ApiQuery(q): ApiQuery<PageQuery>,
) -> ApiResult<Json<Page<ThemePackResponse>>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    ensure_builtins(&s, &tenant).await?;
    let items: Vec<_> = s.db.list_theme_packs(&tenant).await?.into_iter().map(response).collect();
    Ok(Json(paginate(items, &q, |p: &ThemePackResponse| crate::page::time_text_key(&p.updated_at, &p.pack.id))?))
}

pub async fn get(State(s): State<AppState>, authed: Authed, Path((tenant, id)): Path<(Id, String)>) -> ApiResult<Json<ThemePackResponse>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    ensure_builtins(&s, &tenant).await?;
    Ok(Json(response(s.db.get_theme_pack(&tenant, &id).await?)))
}

pub async fn delete(State(s): State<AppState>, authed: Authed, Path((tenant, id)): Path<(Id, String)>) -> ApiResult<StatusCode> {
    authed.require(&s, &tenant, Permission::UploadAssets).await?;
    s.db.delete_theme_pack(&tenant, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn pack_error(e: PackError) -> ApiError {
    match e {
        PackError::NotAZip(_) | PackError::UnsafePath(_) | PackError::NoManifest => ApiError::Malformed(e.to_string()),
        PackError::Limit(_) => ApiError::PayloadTooLarge(e.to_string()),
        other => ApiError::Invalid(other.issues()),
    }
}
