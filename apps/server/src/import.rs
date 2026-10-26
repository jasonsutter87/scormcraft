//! Importing a course file as a new course: a PowerPoint deck, a SCORM
//! package or a Storyline `.story` file (all zips), a Podium course (JSON
//! with a `schemaVersion`), or a Lectern course (other JSON).
//!
//! Each import becomes a new course with a fresh id, so the same file can
//! be imported more than once. The files inside a package or deck are
//! uploaded as the organisation's assets first, and the course is pointed at
//! them.

use std::collections::BTreeMap;

use axum::body::Bytes;
use axum::extract::State;
use axum::response::Response;
use podium_auth::Permission;
use podium_core::schema::{Course, CourseError};
use podium_core::{Id, Issue, MimeType};
use podium_store::{AssetStore, CourseStore};
use serde_json::Value;

use crate::auth::Authed;
use crate::courses::response;
use crate::error::{ApiError, ApiPath as Path, ApiResult};
use crate::{created, tenant_path, AppState};

/// What an importer produced, ready to be saved.
struct Converted {
    course: Course,
    notes: Vec<String>,
    /// Files the course refers to that could not be kept.
    pending: usize,
    format: String,
}

pub async fn import_file(State(s): State<AppState>, authed: Authed, Path(tenant): Path<Id>, body: Bytes) -> ApiResult<Response> {
    authed.require(&s, &tenant, Permission::CreateCourses).await?;
    let _slot = s.limits.import(authed.user.id.as_str()).await?;
    let mut out = if !body.starts_with(b"PK\x03\x04") {
        json(&body)?
    } else if podium_pptx::is_pptx(&body) {
        pptx(&s, &tenant, &authed, &body).await?
    } else if podium_story::looks_like_story(&body) {
        storyline(&s, &tenant, &authed, &body).await?
    } else {
        scorm(&s, &tenant, &authed, &body).await?
    };
    out.course.id = Id::new();
    let rec = s.db.create_course(&tenant, out.course, Some(&authed.user.id)).await?;
    let location = tenant_path(&tenant, &format!("courses/{}", rec.id));
    created(location, podium_api::ImportResponse { course: response(rec), notes: out.notes, pending_assets: out.pending, format: out.format })
}

/// A Podium course is taken as it is; anything else is tried as Lectern.
fn json(body: &[u8]) -> ApiResult<Converted> {
    let text = std::str::from_utf8(body).map_err(|_| ApiError::Malformed("the file is neither a zip nor UTF-8 JSON".into()))?;
    let value: Value = serde_json::from_str(text).map_err(|e| ApiError::Malformed(format!("not JSON: {e}")))?;
    if value.get("schemaVersion").is_some() {
        let course = Course::from_value(value).map_err(|e| course_error(e, Vec::new()))?;
        return Ok(Converted { course, notes: Vec::new(), pending: 0, format: "podium".into() });
    }
    let out = podium_lectern_import::import(text).map_err(lectern_error)?;
    Ok(Converted { course: out.course, notes: out.notes, pending: out.assets.len(), format: "lectern".into() })
}

/// Convert a SCORM package, upload its files, and point the course at them.
async fn scorm(s: &AppState, tenant: &Id, authed: &Authed, body: &[u8]) -> ApiResult<Converted> {
    authed.require(s, tenant, Permission::UploadAssets).await?;
    let imported = podium_scorm::import(body).map_err(scorm_error)?;
    let format = match imported.scorm_version {
        Some(v) => format!("scorm {}", v.label().trim_start_matches("SCORM ")),
        None => "scorm".into(),
    };
    keep_files(s, tenant, authed, imported.course, imported.notes, imported.assets, "scorm-import", format).await
}

/// Convert a Storyline file, upload its media, and point the course at them.
async fn storyline(s: &AppState, tenant: &Id, authed: &Authed, body: &[u8]) -> ApiResult<Converted> {
    authed.require(s, tenant, Permission::UploadAssets).await?;
    let imported = podium_story::import(body).map_err(story_error)?;
    keep_files(s, tenant, authed, imported.course, imported.notes, imported.assets, "storyline-import", "storyline".into()).await
}

/// Upload an importer's files as assets tagged `tag`, then swap the
/// placeholders in `course` for the uploaded paths. A file that can't be kept
/// is counted and noted; the course still imports.
#[allow(clippy::too_many_arguments)]
async fn keep_files(
    s: &AppState,
    tenant: &Id,
    authed: &Authed,
    mut course: Course,
    mut notes: Vec<String>,
    assets: Vec<podium_scorm::ImportAsset>,
    tag: &str,
    format: String,
) -> ApiResult<Converted> {
    let mut media = BTreeMap::new();
    let mut pending = 0;
    for a in assets {
        match upload(s, tenant, authed, &a, tag).await {
            Ok(path) => {
                media.insert(a.placeholder, path);
            }
            Err(why) => {
                pending += 1;
                notes.push(format!("Couldn't keep {}: {why}", a.source_path));
            }
        }
    }
    // Uploaded media is served to signed-in viewers only, so there are no
    // public https URLs to give embedded pages; they get the media paths.
    podium_scorm::resolve(&mut course, &media, &BTreeMap::new()).map_err(|e| course_error(e, notes.clone()))?;
    Ok(Converted { course, notes, pending, format })
}

/// Convert a PowerPoint deck, upload its pictures and media, and point the
/// course at them.
async fn pptx(s: &AppState, tenant: &Id, authed: &Authed, body: &[u8]) -> ApiResult<Converted> {
    authed.require(s, tenant, Permission::UploadAssets).await?;
    let imported = podium_pptx::import(body).map_err(pptx_error)?;
    keep_files(s, tenant, authed, imported.course, imported.notes, imported.assets, "pptx-import", "pptx".into()).await
}

/// Store one imported file as an asset, returning its media path.
async fn upload(s: &AppState, tenant: &Id, authed: &Authed, a: &podium_scorm::ImportAsset, tag: &str) -> Result<String, String> {
    let mime = MimeType::try_from(a.mime_type.clone()).map_err(|_| format!("{} is not a supported file type", a.mime_type))?;
    let new = podium_store::NewAsset { name: a.name.clone(), mime_type: mime, alt: None, tags: vec![tag.into()] };
    let mut bytes: &[u8] = &a.bytes;
    let limit = s.config.max_upload_bytes as u64;
    let asset = s.assets.create_asset(tenant, new, &mut bytes, limit, Some(&authed.user.id)).await.map_err(|e| e.to_string())?;
    Ok(asset.path.to_string())
}

fn course_error(e: CourseError, notes: Vec<String>) -> ApiError {
    match e {
        CourseError::Invalid(errs) => ApiError::Invalid(errs.0).with_notes(notes),
        other => ApiError::Invalid(vec![Issue { path: String::new(), message: other.to_string() }]).with_notes(notes),
    }
}

/// How a failed Lectern conversion is reported. The importer's notes ride
/// along, since they say why.
pub fn lectern_error(e: podium_lectern_import::ImportError) -> ApiError {
    use podium_lectern_import::ImportError;
    let msg = e.to_string();
    match e {
        ImportError::Invalid { error, notes } => course_error(error, notes),
        ImportError::NotJson(_) => ApiError::Malformed(msg),
        ImportError::NotACourse(_) => ApiError::Invalid(vec![Issue { path: String::new(), message: msg }]),
        ImportError::TooLarge => ApiError::PayloadTooLarge(msg),
    }
}

fn scorm_error(e: podium_scorm::ImportError) -> ApiError {
    use podium_scorm::ImportError;
    let msg = e.to_string();
    match e {
        ImportError::Invalid { error, notes } => course_error(error, notes),
        ImportError::TooLarge => ApiError::PayloadTooLarge(msg),
        ImportError::NotAZip(_) => ApiError::Malformed(msg),
        _ => ApiError::Invalid(vec![Issue { path: String::new(), message: msg }]),
    }
}

fn story_error(e: podium_story::ImportError) -> ApiError {
    use podium_story::ImportError;
    let msg = e.to_string();
    match e {
        ImportError::Invalid { error, notes } => course_error(error, notes),
        ImportError::TooLarge => ApiError::PayloadTooLarge(msg),
        ImportError::NotAZip(_) => ApiError::Malformed(msg),
        _ => ApiError::Invalid(vec![Issue { path: String::new(), message: msg }]),
    }
}

fn pptx_error(e: podium_pptx::ImportError) -> ApiError {
    use podium_pptx::ImportError;
    let msg = e.to_string();
    match e {
        ImportError::Invalid { error, notes } => course_error(error, notes),
        ImportError::TooLarge => ApiError::PayloadTooLarge(msg),
        ImportError::NotAZip(_) => ApiError::Malformed(msg),
        _ => ApiError::Invalid(vec![Issue { path: String::new(), message: msg }]),
    }
}
