//! Importing a course file as a new course: a PowerPoint deck, a SCORM
//! package or a Storyline `.story` file (all zips), a SCORMCraft course (JSON
//! with a `schemaVersion`).
//!
//! Each import becomes a new course with a fresh id, so the same file can
//! be imported more than once. The files inside a package or deck are
//! uploaded as the organisation's assets first, and the course is pointed at
//! them.

use std::collections::BTreeMap;

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use scormcraft_auth::Permission;
use scormcraft_core::schema::{Course, CourseError};
use scormcraft_core::{Id, Issue, MimeType};
use scormcraft_store::{AssetStore, CourseStore};
use serde_json::Value;

use crate::auth::Authed;
use crate::courses::response;
use crate::limit::ImportSlot;
use crate::error::{ApiError, ApiPath as Path, ApiQuery, ApiResult};
use crate::{created, tenant_path, AppState};

/// What an importer produced, ready to be saved.
struct Converted {
    course: Course,
    notes: Vec<String>,
    /// Files the course refers to that could not be kept.
    pending: usize,
    format: String,
}

/// Optional course language for an imported file. `language` is the author's
/// choice and always applies; `default_language` only fills in when the file
/// declares none (Rise packages especially). A SCORMCraft course keeps its
/// own, as a JSON file or inside a package SCORMCraft exported.
#[derive(serde::Deserialize)]
pub struct ImportQuery {
    language: Option<String>,
    default_language: Option<String>,
}

/// A tag the player has a catalog for, in its canonical spelling.
fn player_language(tag: &str) -> ApiResult<scormcraft_core::LocaleKey> {
    scormcraft_i18n::Lang::from_tag(tag)
        .and_then(|l| scormcraft_core::LocaleKey::try_from(l.tag()).ok())
        .ok_or_else(|| ApiError::Malformed(format!("unsupported language `{tag}`")))
}

pub async fn import_file(State(s): State<AppState>, authed: Authed, Path(tenant): Path<Id>, ApiQuery(q): ApiQuery<ImportQuery>, headers: HeaderMap, body: Body) -> ApiResult<Response> {
    authed.require(&s, &tenant, Permission::CreateCourses).await?;
    let chosen = q.language.as_deref().map(player_language).transpose()?;
    let fallback = q.default_language.as_deref().map(player_language).transpose()?;
    let limit = s.config.max_import_bytes;
    let (body, slot) = crate::receive::file(&s, authed.user.id.as_str(), &headers, body, limit, || too_big(limit)).await?;
    // Full already: say so before unpacking anything.
    s.db.ensure_room(&tenant, body.len() as u64).await?;
    let mut out = if !body.starts_with(b"PK\x03\x04") {
        // A course is JSON of at most `max_json_bytes` everywhere else, so a
        // bigger non-zip body is refused before it is parsed.
        if body.len() > s.config.max_json_bytes {
            return Err(ApiError::PayloadTooLarge(format!("a course file that is not a zip can be at most {} MiB", s.config.max_json_bytes >> 20)));
        }
        let body = body.clone();
        slot.run(move || json(&body)).await??
    } else if scormcraft_pptx::is_pptx(&body) {
        pptx(&s, &slot, &tenant, &authed, &body).await?
    } else if scormcraft_story::looks_like_story(&body) {
        storyline(&s, &slot, &tenant, &authed, &body).await?
    } else {
        scorm(&s, &slot, &tenant, &authed, &body, chosen.as_ref().map(|l| l.as_str().to_owned()), fallback.as_ref().map(|l| l.as_str().to_owned())).await?
    };
    // The SCORM importer has applied the default itself: it knows whether the
    // package declared a language. The other two fall back to a bare `en`
    // (Office and Storyline write a region, as in `en-US`).
    let target = chosen.or_else(|| fallback.filter(|_| matches!(out.format.as_str(), "pptx" | "storyline") && out.course.metadata.language.as_str() == "en"));
    if let Some(to) = target {
        if let Some(c) = out.course.with_language(to) {
            out.course = c;
        }
    }
    // A course is JSON of at most `max_json_bytes` everywhere else; one that
    // converts to more is refused rather than stored, and counts against the
    // organisation's room as the size it will take.
    let stored = serde_json::to_vec(&out.course)
        .map(|v| v.len())
        .unwrap_or(usize::MAX);
    if stored > s.config.max_json_bytes {
        return Err(ApiError::PayloadTooLarge(format!(
            "the imported course is over {} MiB once converted, the most SCORMCraft can store",
            s.config.max_json_bytes >> 20
        )));
    }
    // The files it unpacked may have filled the organisation's storage.
    s.db.ensure_room(&tenant, stored as u64).await?;
    out.course.id = Id::new();
    let rec = s.db.create_course(&tenant, out.course, Some(&authed.user.id)).await?;
    let location = tenant_path(&tenant, &format!("courses/{}", rec.id));
    created(location, scormcraft_api::ImportResponse { course: response(rec), notes: out.notes, pending_assets: out.pending, format: out.format })
}

/// Most bytes an imported zip's entries may expand to on this server: a small
/// multiple of what it accepts to upload, so a few KB of zeros cannot ask
/// for gigabytes of memory.
fn expanded_cap(s: &AppState) -> u64 {
    (s.config.max_import_bytes as u64)
        .saturating_mul(2)
        .saturating_add(32 << 20)
}

/// What a file over the import limit is told.
pub(crate) fn too_big(limit: usize) -> String {
    let mb = limit >> 20;
    if mb >= 1024 && mb.is_multiple_of(1024) {
        format!("the file is over {} GB, the most SCORMCraft can import", mb >> 10)
    } else {
        format!("the file is over {mb} MB, the most SCORMCraft can import")
    }
}

/// A SCORMCraft course is taken as it is; a lesson written as skill cards is made into one.
fn json(body: &[u8]) -> ApiResult<Converted> {
    let text = std::str::from_utf8(body).map_err(|_| ApiError::Malformed("the file is neither a zip nor UTF-8 JSON".into()))?;
    let value: Value = serde_json::from_str(text).map_err(|e| ApiError::Malformed(format!("not JSON: {e}")))?;
    if scormcraft_templates::cards::is_lesson(&value) {
        let course = scormcraft_templates::cards::course(value).map_err(ApiError::Malformed)?;
        return Ok(Converted { course, notes: Vec::new(), pending: 0, format: "cards".into() });
    }
    let course = Course::from_value(value).map_err(|e| course_error(e, Vec::new()))?;
    Ok(Converted { course, notes: Vec::new(), pending: 0, format: "scormcraft".into() })
}

/// Convert a SCORM package, upload its files, and point the course at them.
async fn scorm(s: &AppState, slot: &ImportSlot, tenant: &Id, authed: &Authed, body: &Bytes, language: Option<String>, default_language: Option<String>) -> ApiResult<Converted> {
    authed.require(s, tenant, Permission::UploadAssets).await?;
    let bytes = body.clone();
    let cap = expanded_cap(s);
    let imported = slot.run(move || scormcraft_scorm::import_with_language(&bytes, cap, language.as_deref(), default_language.as_deref()))
        .await?
        .map_err(scorm_error)?;
    let format = match imported.scorm_version {
        Some(v) => format!("scorm {}", v.label().trim_start_matches("SCORM ")),
        None => "scorm".into(),
    };
    keep_files(s, tenant, authed, imported.course, imported.notes, imported.assets, "scorm-import", format).await
}

/// Convert a Storyline file, upload its media, and point the course at them.
async fn storyline(s: &AppState, slot: &ImportSlot, tenant: &Id, authed: &Authed, body: &Bytes) -> ApiResult<Converted> {
    authed.require(s, tenant, Permission::UploadAssets).await?;
    let bytes = body.clone();
    let cap = expanded_cap(s);
    let imported = slot.run(move || scormcraft_story::import_limited(&bytes, cap))
        .await?
        .map_err(story_error)?;
    keep_files(
        s,
        tenant,
        authed,
        imported.course,
        imported.notes,
        imported.assets,
        "storyline-import",
        "storyline".into(),
    )
    .await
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
    assets: Vec<scormcraft_scorm::ImportAsset>,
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
    scormcraft_scorm::resolve(&mut course, &media, &BTreeMap::new()).map_err(|e| course_error(e, notes.clone()))?;
    Ok(Converted { course, notes, pending, format })
}

/// Convert a PowerPoint deck, upload its pictures and media, and point the
/// course at them.
async fn pptx(s: &AppState, slot: &ImportSlot, tenant: &Id, authed: &Authed, body: &Bytes) -> ApiResult<Converted> {
    authed.require(s, tenant, Permission::UploadAssets).await?;
    let bytes = body.clone();
    let cap = expanded_cap(s);
    let imported = slot.run(move || scormcraft_pptx::import_limited(&bytes, cap))
        .await?
        .map_err(pptx_error)?;
    keep_files(
        s,
        tenant,
        authed,
        imported.course,
        imported.notes,
        imported.assets,
        "pptx-import",
        "pptx".into(),
    )
    .await
}

/// Store one imported file as an asset, returning its media path.
async fn upload(
    s: &AppState,
    tenant: &Id,
    authed: &Authed,
    a: &scormcraft_scorm::ImportAsset,
    tag: &str,
) -> Result<String, String> {
    let mime = MimeType::try_from(a.mime_type.clone())
        .map_err(|_| format!("{} is not a supported file type", a.mime_type))?;
    // The file's name only says what it is meant to be: its bytes must agree,
    // as they must for an upload.
    if scormcraft_core::media::recognises(mime.as_str())
        && !scormcraft_core::media::looks_like(
            mime.as_str(),
            &a.bytes[..a.bytes.len().min(scormcraft_core::media::HEAD_BYTES)],
        )
    {
        return Err(format!("{} is not a {} file", a.name, mime.as_str()));
    }
    if mime.as_str().eq_ignore_ascii_case("image/svg+xml") {
        let bytes = a.bytes.clone();
        let heavy = scormcraft_store::cpu(move || scormcraft_core::media::too_heavy("image/svg+xml", &bytes)).await.map_err(|e| e.to_string())?;
        if heavy {
            return Err(format!("{} is too much to draw", a.name));
        }
    }
    let new = scormcraft_store::NewAsset {
        name: a.name.clone(),
        mime_type: mime,
        alt: None,
        tags: vec![tag.into()],
    };
    let mut bytes: &[u8] = &a.bytes;
    // A video inside an imported course may be bigger than a single upload
    // could be; the import's own limit bounds it.
    let limit = s.config.max_upload_bytes.max(s.config.max_import_bytes) as u64;
    let asset = s.assets.create_asset(tenant, new, &mut bytes, limit, Some(&authed.user.id)).await.map_err(|e| e.to_string())?;
    Ok(asset.path.to_string())
}

fn course_error(e: CourseError, notes: Vec<String>) -> ApiError {
    match e {
        CourseError::Invalid(errs) => ApiError::Invalid(errs.0).with_notes(notes),
        other => ApiError::Invalid(vec![Issue { path: String::new(), message: other.to_string() }]).with_notes(notes),
    }
}

fn scorm_error(e: scormcraft_scorm::ImportError) -> ApiError {
    use scormcraft_scorm::ImportError;
    let msg = e.to_string();
    match e {
        ImportError::Invalid { error, notes } => course_error(error, notes),
        ImportError::TooLarge => ApiError::PayloadTooLarge(msg),
        ImportError::NotAZip(_) => ApiError::Malformed(msg),
        _ => ApiError::Invalid(vec![Issue { path: String::new(), message: msg }]),
    }
}

fn story_error(e: scormcraft_story::ImportError) -> ApiError {
    use scormcraft_story::ImportError;
    let msg = e.to_string();
    match e {
        ImportError::Invalid { error, notes } => course_error(error, notes),
        ImportError::TooLarge => ApiError::PayloadTooLarge(msg),
        ImportError::NotAZip(_) => ApiError::Malformed(msg),
        _ => ApiError::Invalid(vec![Issue { path: String::new(), message: msg }]),
    }
}

fn pptx_error(e: scormcraft_pptx::ImportError) -> ApiError {
    use scormcraft_pptx::ImportError;
    let msg = e.to_string();
    match e {
        ImportError::Invalid { error, notes } => course_error(error, notes),
        ImportError::TooLarge => ApiError::PayloadTooLarge(msg),
        ImportError::NotAZip(_) => ApiError::Malformed(msg),
        _ => ApiError::Invalid(vec![Issue { path: String::new(), message: msg }]),
    }
}
