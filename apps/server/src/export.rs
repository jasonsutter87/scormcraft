//! LMS export: a course as a SCORM package, from `GET .../export`.
//!
//! The package is built in memory from the course's last saved revision,
//! the files it refers to (read from the asset store), and the built
//! player on disk (`Config::player_dir`). A project for Storyline or
//! PowerPoint comes from the same address and needs no player.

use std::collections::HashMap;
use std::path::Path as FsPath;

use axum::extract::State;
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::{HeaderName, HeaderValue};
use axum::response::{IntoResponse, Response};
use scormcraft_auth::Permission;
use scormcraft_core::{Id, MediaSrc};
use scormcraft_export::{export_linked_cartridge, export_scorm, media_refs, ExportError, Version};
use scormcraft_handoff::{HandoffError, Tool};
use scormcraft_store::{AssetStore, CourseStore};
use serde::Deserialize;
use tokio::io::AsyncReadExt;

use crate::auth::Authed;
use crate::error::{ApiError, ApiPath as Path, ApiQuery, ApiResult};
use crate::AppState;

/// Most the course's files may add up to. The package is built in memory.
const MAX_MEDIA_BYTES: u64 = 512 * 1024 * 1024;

/// Most the player build may add up to, and the deepest it may nest.
const MAX_PLAYER_BYTES: u64 = 64 * 1024 * 1024;
const MAX_PLAYER_DEPTH: usize = 8;

/// What a person is told when the course player is missing. The technical
/// detail (which setting, which folder) goes to the log, not to the screen.
pub(crate) fn player_missing_message(desktop: bool) -> &'static str {
    if desktop {
        "This copy of SCORMCraft is missing its course player, so it can't export. Download SCORMCraft again from tryscormcraft.com."
    } else {
        "This server has no course player installed, so it can't export. Ask the person who runs this server to install it."
    }
}

/// The error for a missing or unusable player; `detail` is logged only.
pub(crate) fn player_unavailable(desktop: bool, detail: &str) -> ApiError {
    tracing::warn!(detail, "export unavailable: no usable course player (set SCORMCRAFT_PLAYER_DIR to the built player: apps/player-web, `dx build --platform web --profile player`)");
    ApiError::Unavailable(player_missing_message(desktop).into())
}

/// Packages made at once. Each holds the course's files, and what it makes of
/// them, in memory; more wait their turn.
static TURNS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
/// Of those, projects for other tools: they can take long, and a package for an
/// LMS isn't to wait for several.
static PROJECT_TURNS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
/// Longest anyone waits for a turn before being told to try again.
const TURN_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Deserialize)]
pub struct ExportQuery {
    format: Option<String>,
    /// One language of a course that has several: the package holds only
    /// that one, as if the course were written in it.
    language: Option<String>,
}

pub async fn export(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, id)): Path<(Id, Id)>,
    ApiQuery(q): ApiQuery<ExportQuery>,
) -> ApiResult<Response> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    let format = q.format.as_deref().unwrap_or_default();
    // Checked before any work, as every request that gets here is expensive.
    let kind = match (Tool::parse(format), Version::parse(format)) {
        (Some(tool), _) => Kind::Project(tool),
        (None, Some(version)) => {
            Kind::Package(version, s.config.player_dir.clone().ok_or_else(|| player_unavailable(s.config.desktop, "no player directory configured"))?)
        }
        (None, None) => return Err(ApiError::invalid("format", "?format= must be scorm12, scorm2004, xapi, cmi5, imscc, web, embed, story or pptx")),
    };
    let desktop = s.config.desktop;
    s.limits.export.take(authed.user.id.as_str())?;

    // Held until the package is made, even if nobody waits for it any more.
    // One package at a time for each person, so nobody has all the turns.
    let turn = tokio::time::timeout(TURN_WAIT, async {
        let own = s.limits.own_export(authed.user.id.as_str()).await?;
        let project = match kind {
            Kind::Project(_) => Some(PROJECT_TURNS.acquire().await.map_err(|e| ApiError::Internal(e.to_string()))?),
            Kind::Package(..) => None,
        };
        let turn = TURNS.acquire().await.map_err(|e| ApiError::Internal(e.to_string()))?;
        Ok::<_, ApiError>((own, project, turn))
    })
    .await
    .map_err(|_| ApiError::RateLimited { retry_after: 15 })??;

    let record = s.db.get_course(&tenant, &id).await?;
    // A course stored before a rule existed is refused here, with the reason,
    // not packaged into something the player then refuses to open.
    let course = checked(record.course).await?;
    let (course, suffix) = match q.language.as_deref() {
        None => (course, String::new()),
        Some(code) => {
            let locale = scormcraft_core::LocaleKey::try_from(code).map_err(|_| ApiError::invalid("language", "?language= must be a language code such as es or pt-BR"))?;
            if !course.metadata.supported_locales.contains(&locale) {
                return Err(ApiError::invalid("language", "the course has no such language"));
            }
            let suffix = format!("-{}", file_stem(locale.as_str()));
            let packed = scormcraft_store::cpu(move || course.for_language(&locale)).await.map_err(|e| ApiError::Internal(e.to_string()))?;
            (packed.ok_or_else(|| ApiError::Internal("the course could not be cut down to one language".into()))?, suffix)
        }
    };

    let media = collect_media(&s, &tenant, &course).await?;

    let title = {
        let language = course.metadata.language.as_str();
        course.metadata.title.resolve(language, language).unwrap_or_default().to_owned()
    };
    let stem = format!("{}{suffix}", file_stem(&title));
    let (version, dir) = match kind {
        Kind::Package(version, dir) => (version, dir),
        Kind::Project(tool) => {
            let made = tokio::task::spawn_blocking(move || {
                let _turn = turn;
                scormcraft_core::deadline::within(PROJECT_TIME, || scormcraft_handoff::export(&course, tool, |src| media.get(src).cloned()))
            })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .map_err(|_| ApiError::Unavailable("this course took too long to export".into()))?
            .map_err(|e| match e {
                HandoffError::Empty | HandoffError::TooMuch => ApiError::invalid("scenes", e.to_string()),
                e => ApiError::Internal(e.to_string()),
            })?;
            let mut res = attachment(made.bytes, tool.mime(), &format!("{stem}.{}", tool.name()))?;
            res.headers_mut().insert(EXPORT_NOTES, notes_header(&made.notes));
            return Ok(res);
        }
    };
    let link = if version == Version::CommonCartridge { crate::publish::lms_url(&s, &tenant, &id).await? } else { None };
    let zip = tokio::task::spawn_blocking(move || {
        let _turn = turn;
        if let Some(link) = link {
            return export_linked_cartridge(&course, |src: &MediaSrc| media.get(src).cloned(), &link).map_err(refused);
        }
        let player = read_player(&dir, desktop)?;
        export_scorm(&course, |src: &MediaSrc| media.get(src).cloned(), &player, version).map_err(refused)
    })
    .await
    .map_err(|e| ApiError::Internal(e.to_string()))??;

    attachment(zip, "application/zip", &format!("{stem}{}", version.file_ending()))
}

/// What to make: a package with its version and the player's folder, or a
/// project for another tool.
enum Kind {
    Package(Version, std::path::PathBuf),
    Project(Tool),
}

/// Longest a project may take to make: it draws icons and crops pictures.
const PROJECT_TIME: std::time::Duration = std::time::Duration::from_secs(20);

/// What a project for another tool doesn't have, as a JSON list in ASCII.
const EXPORT_NOTES: HeaderName = HeaderName::from_static(scormcraft_api::EXPORT_NOTES_HEADER);
/// Longest that header may be; proxies refuse a response with much more.
const MAX_NOTES_HEADER: usize = 4000;

fn notes_header(notes: &[String]) -> HeaderValue {
    let mut notes: Vec<String> = notes.iter().map(|n| n.chars().filter(|c| matches!(c, ' '..='~')).collect()).collect();
    loop {
        let json = serde_json::to_string(&notes).unwrap_or_default();
        if json.len() <= MAX_NOTES_HEADER {
            return HeaderValue::from_str(&json).unwrap_or_else(|_| HeaderValue::from_static("[]"));
        }
        notes.pop();
    }
}

fn attachment(bytes: Vec<u8>, mime: &'static str, name: &str) -> ApiResult<Response> {
    let len = bytes.len();
    let mut res = bytes.into_response();
    let h = res.headers_mut();
    h.insert(CONTENT_TYPE, HeaderValue::from_static(mime));
    h.insert(CONTENT_LENGTH, HeaderValue::from(len as u64));
    h.insert(CONTENT_DISPOSITION, HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")).map_err(|e| ApiError::Internal(e.to_string()))?);
    h.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(res)
}

/// The course, once it passes validation. Off the async runtime: it walks the
/// whole course.
pub(crate) async fn checked(course: scormcraft_core::schema::Course) -> ApiResult<scormcraft_core::schema::Course> {
    use scormcraft_core::Validate;
    scormcraft_store::cpu(move || course.check().map(|()| course))
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .map_err(|e| ApiError::Invalid(e.0))
}

/// The files `course` refers to, read from the tenant's asset store. A
/// reference to a file the tenant doesn't have is left out.
pub(crate) async fn collect_media(s: &AppState, tenant: &Id, course: &scormcraft_core::schema::Course) -> ApiResult<HashMap<MediaSrc, Vec<u8>>> {
    collect_media_where(s, tenant, course, |_| true).await
}

/// The same, for the files `want` picks only (a document of slide pictures
/// has no use for the course's sound and video).
pub(crate) async fn collect_media_where(s: &AppState, tenant: &Id, course: &scormcraft_core::schema::Course, want: impl Fn(&MediaSrc) -> bool) -> ApiResult<HashMap<MediaSrc, Vec<u8>>> {
    let mut media = HashMap::new();
    let mut total = 0u64;
    // Collecting the references walks the whole course, so it runs off the
    // async runtime.
    let snapshot = course.clone();
    let refs = tokio::task::spawn_blocking(move || media_refs(&snapshot)).await.map_err(|e| ApiError::Internal(e.to_string()))?;
    for src in refs.into_iter().filter(|s| want(s)) {
        let Ok((_, mut reader, len)) = s.assets.open_asset_by_path(tenant, src.as_str()).await else { continue };
        total += len;
        if total > MAX_MEDIA_BYTES {
            return Err(ApiError::PayloadTooLarge(format!("the course's files are over the {} MiB export limit", MAX_MEDIA_BYTES >> 20)));
        }
        let mut bytes = Vec::with_capacity(len as usize);
        reader.read_to_end(&mut bytes).await.map_err(|e| ApiError::Internal(e.to_string()))?;
        media.insert(src, bytes);
    }
    Ok(media)
}

/// The built player's files as (path from `dir`, bytes). Hidden files
/// (`.DS_Store`, dx's `.manifest.json`) and symbolic links are left out.
pub(crate) fn read_player(dir: &FsPath, desktop: bool) -> ApiResult<Vec<(String, Vec<u8>)>> {
    fn walk(dir: &FsPath, prefix: &str, depth: usize, total: &mut u64, out: &mut Vec<(String, Vec<u8>)>) -> std::io::Result<()> {
        if depth > MAX_PLAYER_DEPTH {
            return Err(std::io::Error::other("the player build nests too deeply"));
        }
        let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<Result<_, _>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = entry.file_type()?;
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            let path = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            if kind.is_dir() {
                walk(&entry.path(), &path, depth + 1, total, out)?;
            } else {
                *total += entry.metadata()?.len();
                if *total > MAX_PLAYER_BYTES {
                    return Err(std::io::Error::other("the player build is too large"));
                }
                out.push((path, std::fs::read(entry.path())?));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, "", 0, &mut 0, &mut out).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => player_unavailable(desktop, &format!("the player folder is missing ({e})")),
        _ => ApiError::Internal(format!("reading the player build: {e}")),
    })?;
    if !out.iter().any(|(p, _)| p == "index.html") {
        return Err(player_unavailable(desktop, "the player folder has no index.html"));
    }
    Ok(out)
}

/// A file name for a course title: letters and digits, with runs of
/// anything else as one hyphen. Header-safe by construction.
pub(crate) fn file_stem(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let stem: String = out.trim_end_matches('-').chars().take(80).collect();
    if stem.is_empty() { "course".into() } else { stem.trim_end_matches('-').to_owned() }
}

fn refused(e: ExportError) -> ApiError {
    match e {
        ExportError::TooLarge => ApiError::PayloadTooLarge(e.to_string()),
        e => ApiError::Internal(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_come_from_titles() {
        assert_eq!(file_stem("Safety 101"), "Safety-101");
        assert_eq!(file_stem("  Fire & Rescue: \"Basics\"! "), "Fire-Rescue-Basics");
        assert_eq!(file_stem("Sécurité"), "S-curit");
        assert_eq!(file_stem("日本語"), "course");
        assert_eq!(file_stem(""), "course");
        assert_eq!(file_stem(&"a".repeat(200)).len(), 80);
    }

    #[test]
    fn notes_fit_in_a_header() {
        assert_eq!(notes_header(&["a \"b\"\n\u{e9}".into()]), r#"["a \"b\""]"#);
        let long = notes_header(&vec!["x".repeat(100); 100]);
        assert!(long.len() <= MAX_NOTES_HEADER && long.to_str().unwrap().ends_with("\"]"));
    }

    #[tokio::test]
    async fn a_course_that_breaks_a_rule_is_not_packaged() {
        let id = |n: u32| format!("{n:08x}-0000-4000-8000-000000000000");
        // A component that holds an instance of itself: stored by an older
        // version, say.
        let doc = serde_json::json!({
            "id": id(1), "metadata": { "title": { "en": "T" } },
            "components": [{ "id": id(9), "name": "Loop", "blocks": [{ "id": id(10), "type": "component-instance", "componentId": id(9),
                "position": { "x": 0, "y": 0 }, "size": { "width": 1, "height": 1 } }] }],
            "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "A", "type": "content" }] }]
        });
        let course = scormcraft_core::schema::Course::decode(doc).unwrap();
        match checked(course).await {
            Err(ApiError::Invalid(issues)) => assert!(issues.iter().any(|i| i.message.contains("contains itself")), "{issues:?}"),
            other => panic!("{:?}", other.map(|_| ())),
        }
    }
}
