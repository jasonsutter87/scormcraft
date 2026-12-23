//! Asset endpoints. Uploads are the raw file as the request body, with its
//! media type in `Content-Type` and its name in `?name=`.
//!
//! File bodies are streamed in both directions: an upload goes to the blob
//! store as it arrives and stops at `Config::max_upload_bytes`, and a
//! download is read from the store as it is sent.

use std::collections::{HashMap, HashSet};

use axum::body::Body;
use axum::extract::State;
use axum::http::header::{ACCEPT_RANGES, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG, IF_NONE_MATCH, RANGE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use http_body_util::BodyExt;
use scormcraft_api::{AssetInfo, AssetUsage, AssetUser, Page};
use scormcraft_auth::Permission;
use scormcraft_core::{Id, MimeType};
use scormcraft_store::{PublicationStore, AssetStore, BlobReader, CourseStore, NewAsset, StoreError, ThemePackStore};
use serde::Deserialize;
use tokio::io::AsyncReadExt;
use tokio_util::io::{ReaderStream, StreamReader};

use crate::auth::Authed;
use crate::error::{ApiError, ApiPath as Path, ApiQuery, ApiResult};
use crate::page::{paginate, time_key, PageQuery};
use crate::{created, tenant_path, AppState};

#[derive(Deserialize)]
pub struct UploadQuery {
    name: Option<String>,
}

pub async fn upload(
    State(s): State<AppState>,
    authed: Authed,
    Path(tenant): Path<Id>,
    ApiQuery(q): ApiQuery<UploadQuery>,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    authed.require(&s, &tenant, Permission::UploadAssets).await?;
    s.limits.upload(authed.user.id.as_str())?;
    let name = q.name.filter(|n| !n.trim().is_empty()).ok_or_else(|| ApiError::invalid("name", "?name= is required"))?;
    let mime = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or("").trim().to_owned())
        .and_then(|v| MimeType::try_from(v).ok())
        .ok_or_else(|| ApiError::invalid("contentType", "a valid Content-Type header is required"))?;
    scormcraft_store::check_kind(&mime)?;
    let limit = s.config.max_upload_bytes as u64;
    // A declared length over the limit is refused before reading anything;
    // the store enforces the limit on the bytes themselves either way.
    let declared = headers.get(CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
    if declared.is_some_and(|n| n > limit) {
        return Err(scormcraft_store::StoreError::TooLarge { limit }.into());
    }
    let mut data = StreamReader::new(body.map_err(std::io::Error::other).into_data_stream());
    // The type is only a claim: the file must start the way that kind of
    // file does, so nothing else can be kept as "a picture".
    let mut head = Vec::with_capacity(scormcraft_core::media::HEAD_BYTES);
    (&mut data).take(scormcraft_core::media::HEAD_BYTES as u64).read_to_end(&mut head).await.map_err(|e| ApiError::invalid("file", e.to_string()))?;
    // An empty body goes on to be refused as empty.
    if !head.is_empty() && scormcraft_core::media::recognises(mime.as_str()) && !scormcraft_core::media::looks_like(mime.as_str(), &head) {
        return Err(ApiError::invalid("file", format!("{name} is not really {mime}: its contents are something else")));
    }
    // A drawing is read whole: a small one can take minutes to draw.
    // Whatever it is said to be: a web host goes by the name.
    let svg = "image/svg+xml";
    let looks_drawn = scormcraft_core::media::looks_like(svg, &head);
    // Anything else by its first bytes can't be drawn, except that UTF-16
    // text starts as a sound may.
    let something_else = scormcraft_core::media::recognises(mime.as_str()) && !head.starts_with(b"\xff\xfe");
    let drawing = mime.as_str().eq_ignore_ascii_case(svg) || looks_drawn || (name.trim().to_ascii_lowercase().ends_with(".svg") && !something_else);
    if drawing {
        (&mut data).take(scormcraft_core::media::MAX_SVG as u64).read_to_end(&mut head).await.map_err(|e| ApiError::invalid("file", e.to_string()))?;
        let (whole, heavy) = scormcraft_store::cpu(move || {
            let heavy = scormcraft_core::media::too_heavy("image/svg+xml", &head);
            (head, heavy)
        })
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?;
        if heavy {
            let why = if looks_drawn { "is too much to draw: it repeats its parts too many times, or can't be read" } else { "is not a drawing: its contents are something else" };
            return Err(ApiError::invalid("file", format!("{name} {why}")));
        }
        head = whole;
    }
    let mut data = std::io::Cursor::new(head).chain(data);
    let upload = NewAsset { name, mime_type: mime, alt: None, tags: Vec::new() };
    let asset = s.assets.create_asset(&tenant, upload, &mut data, limit, Some(&authed.user.id)).await?;
    created(tenant_path(&tenant, &format!("assets/{}", asset.id)), asset)
}

pub async fn list(
    State(s): State<AppState>,
    authed: Authed,
    Path(tenant): Path<Id>,
    ApiQuery(q): ApiQuery<PageQuery>,
) -> ApiResult<Json<Page<AssetInfo>>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    let items = s.assets.list_assets(&tenant).await?;
    Ok(Json(paginate(items, &q, |a: &AssetInfo| time_key(&a.created_at, &a.id))?))
}

pub async fn get(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, id)): Path<(Id, Id)>,
) -> ApiResult<Json<AssetInfo>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    Ok(Json(s.assets.get_asset(&tenant, &id).await?))
}

/// The file itself. Served with a sandboxing CSP so an uploaded SVG or PDF
/// can't run script in SCORMCraft's origin. An id names one upload's bytes
/// forever, so browsers may cache it for good.
pub async fn content(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, id)): Path<(Id, Id)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    let (asset, bytes, len) = s.assets.open_asset(&tenant, &id).await?;
    serve(&asset, bytes, len, &headers, "private, max-age=31536000, immutable").await
}

/// A file by its bundle path, `media/<file>`: the same relative paths a
/// course uses, so the studio resolves media like an exported course does.
/// A path is not a promise about content, so browsers revalidate it every
/// time (cheaply: a matching `If-None-Match` gets `304`).
pub async fn media(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, file)): Path<(Id, String)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    media_file(&s, &tenant, &file, &headers).await
}

/// `media/<file>` of a tenant, to whoever the caller has already let in:
/// a member above, or a reviewer's link.
pub(crate) async fn media_file(s: &AppState, tenant: &Id, file: &str, headers: &HeaderMap) -> ApiResult<Response> {
    let path = format!("media/{file}");
    if !scormcraft_core::is_safe_asset_path(&path) {
        return Err(ApiError::NotFound);
    }
    let (asset, bytes, len) = s.assets.open_asset_by_path(tenant, &path).await?;
    serve(&asset, bytes, len, headers, "private, no-cache").await
}

/// The asset id is the validator: every upload gets a new id, and an
/// asset's bytes never change.
fn etag(asset: &AssetInfo) -> String {
    format!("\"{}\"", asset.id)
}

fn not_modified(headers: &HeaderMap, etag: &str) -> bool {
    let Some(sent) = headers.get(IF_NONE_MATCH).and_then(|v| v.to_str().ok()) else { return false };
    sent.split(',').map(str::trim).any(|t| t == "*" || t == etag || t.strip_prefix("W/") == Some(etag))
}

/// The bytes a `Range` header asks for, as an inclusive `(first, last)`:
/// `None` without one (or with one SCORMCraft doesn't answer, such as several
/// ranges), `Some(Err(()))` when it lies past the end.
fn byte_range(req: &HeaderMap, len: u64) -> Option<Result<(u64, u64), ()>> {
    let spec = req.get(RANGE)?.to_str().ok()?.trim().strip_prefix("bytes=")?;
    if spec.contains(',') {
        return None;
    }
    let (a, b) = spec.split_once('-')?;
    let (a, b) = (a.trim(), b.trim());
    let range = if a.is_empty() {
        // The last `b` bytes.
        let n: u64 = b.parse().ok()?;
        (n > 0 && len > 0).then(|| (len.saturating_sub(n), len - 1))
    } else {
        let first: u64 = a.parse().ok()?;
        let last = if b.is_empty() { len.saturating_sub(1) } else { b.parse::<u64>().ok()?.min(len.saturating_sub(1)) };
        (first < len && first <= last).then_some((first, last))
    };
    Some(range.ok_or(()))
}

/// An asset's bytes, or the range of them asked for (which media players
/// need to seek: WebKit won't seek audio or video without it).
async fn serve(asset: &AssetInfo, bytes: BlobReader, len: u64, req: &HeaderMap, cache: &'static str) -> ApiResult<Response> {
    let tag = etag(asset);
    let mut res = if not_modified(req, &tag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else if let Some(Err(())) = byte_range(req, len) {
        let mut res = (StatusCode::RANGE_NOT_SATISFIABLE, "range not satisfiable").into_response();
        res.headers_mut().insert(CONTENT_RANGE, HeaderValue::from_str(&format!("bytes */{len}")).map_err(|e| ApiError::Internal(e.to_string()))?);
        res
    } else {
        let range = byte_range(req, len).and_then(Result::ok);
        let mut res = match range {
            Some((first, last)) => {
                // The store's reader only reads forward: skip to the range.
                let mut bytes = bytes;
                tokio::io::copy(&mut (&mut bytes).take(first), &mut tokio::io::sink())
                    .await
                    .map_err(|e| ApiError::Internal(e.to_string()))?;
                let mut res = Body::from_stream(ReaderStream::new(bytes.take(last - first + 1))).into_response();
                *res.status_mut() = StatusCode::PARTIAL_CONTENT;
                res.headers_mut().insert(
                    CONTENT_RANGE,
                    HeaderValue::from_str(&format!("bytes {first}-{last}/{len}")).map_err(|e| ApiError::Internal(e.to_string()))?,
                );
                res
            }
            None => Body::from_stream(ReaderStream::new(bytes)).into_response(),
        };
        let h = res.headers_mut();
        h.insert(CONTENT_TYPE, HeaderValue::from_str(asset.mime_type.as_str()).map_err(|e| ApiError::Internal(e.to_string()))?);
        h.insert(CONTENT_LENGTH, HeaderValue::from(range.map_or(len, |(first, last)| last - first + 1)));
        h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
        h.insert("content-security-policy", HeaderValue::from_static("sandbox; default-src 'none'; style-src 'unsafe-inline'"));
        res
    };
    let h = res.headers_mut();
    h.insert(ETAG, HeaderValue::from_str(&tag).map_err(|e| ApiError::Internal(e.to_string()))?);
    h.insert(CACHE_CONTROL, HeaderValue::from_static(cache));
    h.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    Ok(res)
}

/// Deleting an asset a course still uses would leave a hole in that
/// course, so it is refused, naming the courses.
pub async fn delete(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, id)): Path<(Id, Id)>,
) -> ApiResult<StatusCode> {
    authed.require(&s, &tenant, Permission::UploadAssets).await?;
    s.limits.usage(authed.user.id.as_str())?;
    let asset = s.assets.get_asset(&tenant, &id).await?;
    // A course shared by link may show an older version than the one that is
    // looked at below.
    for p in s.db.publications(&tenant).await? {
        if crate::review::used_media(&s, &tenant, &p.course_id, p.revision).await?.contains(asset.path.as_str()) {
            let title = crate::review::title(&s.db.get_revision(&tenant, &p.course_id, p.revision).await?);
            return Err(ApiError::InUse(format!("used by the published version of the course “{title}”; publish a newer version or stop sharing it first")));
        }
    }
    let mut seen = s.limits.look(tenant.as_str()).await?;
    // A course saved while the others were read may use it by now: look at
    // what changed, and delete only if nothing did since.
    for _ in 0..5 {
        let version = s.assets.courses_version(&tenant).await?;
        if let Some(u) = usage_of(&s, &tenant, &mut seen).await?.into_iter().find(|u| u.asset_id == id) {
            let mut users: Vec<String> = u.courses.iter().map(|c| format!("the course “{}”", c.title)).collect();
            users.extend(u.themes.iter().map(|t| format!("the theme “{t}”")));
            return Err(ApiError::InUse(format!("used by {}; take it out of those first", users.join(", "))));
        }
        if s.assets.delete_asset_at(&tenant, &id, version).await? {
            return Ok(StatusCode::NO_CONTENT);
        }
    }
    Err(ApiError::InUse("courses are being saved right now; try again in a moment".into()))
}

/// Which courses use each asset, for the Assets page.
pub async fn usage(
    State(s): State<AppState>,
    authed: Authed,
    Path(tenant): Path<Id>,
) -> ApiResult<Json<Vec<AssetUsage>>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    s.limits.usage(authed.user.id.as_str())?;
    let mut seen = s.limits.look(tenant.as_str()).await?;
    Ok(Json(usage_of(&s, &tenant, &mut seen).await?))
}

/// What an organisation's courses were last found to use, so that only those
/// saved since are read again.
#[derive(Debug, Default)]
pub struct Seen {
    /// The assets looked for, and what finds them in a text.
    assets: HashMap<Id, usize>,
    names: Option<Names>,
    /// The revision of each course that was read, and the assets it uses.
    courses: HashMap<Id, (u64, Vec<u32>)>,
}

/// Every asset a course or theme pack uses, with what uses it. A document
/// uses an asset when it names the asset's path (`media/…`) or its id
/// anywhere: a course's pictures and sounds, the fonts a theme brought in,
/// a pack's own fonts and pictures.
///
/// Each document is read once for all assets, on the blocking pool, and only
/// a few at a time on the whole server: a course can be many megabytes.
async fn usage_of(s: &AppState, tenant: &Id, seen: &mut Seen) -> ApiResult<Vec<AssetUsage>> {
    let assets = s.assets.list_assets(tenant).await?;
    if assets.is_empty() {
        return Ok(Vec::new());
    }
    let mut out: Vec<AssetUsage> =
        assets.iter().map(|a| AssetUsage { asset_id: a.id.clone(), courses: Vec::new(), themes: Vec::new() }).collect();
    // A new file may be in courses that were read before it was looked for.
    let names = match &seen.names {
        Some(names) if assets.iter().all(|a| seen.assets.contains_key(&a.id)) => names.clone(),
        _ => {
            let places = assets.iter().enumerate().map(|(i, a)| (a.id.clone(), i)).collect();
            let names = on_cpu(move || Names::of(&assets)).await??;
            *seen = Seen { assets: places, names: Some(names.clone()), courses: HashMap::new() };
            names
        }
    };
    // From a place in `seen` to one in `out`; a deleted file has none.
    let mut place = vec![None; seen.assets.len()];
    for (i, u) in out.iter().enumerate() {
        place[seen.assets[&u.asset_id]] = Some(i);
    }
    let courses = s.db.list_courses(tenant).await?;
    let there: HashSet<&Id> = courses.iter().map(|c| &c.id).collect();
    seen.courses.retain(|id, _| there.contains(id));
    for summary in &courses {
        if seen.courses.get(&summary.id).is_none_or(|(revision, _)| *revision != summary.revision) {
            let _turn = SEARCHES.acquire().await.expect("the semaphore is never closed");
            let record = match s.db.get_course(tenant, &summary.id).await {
                Ok(r) => r,
                // Deleted since the list was read.
                Err(StoreError::NotFound) => continue,
                Err(e) => return Err(e.into()),
            };
            let (revision, names) = (record.revision, names.clone());
            let used = on_cpu(move || Ok::<_, ApiError>(names.in_text(&to_json(&record.course)?))).await??;
            seen.courses.insert(summary.id.clone(), (revision, used.into_iter().map(|i| i as u32).collect()));
        }
        for i in seen.courses[&summary.id].1.iter().filter_map(|&i| place[i as usize]) {
            out[i].courses.push(AssetUser { id: summary.id.clone(), title: summary.title.clone() });
        }
    }
    let _turn = SEARCHES.acquire().await.expect("the semaphore is never closed");
    let packs = s.db.list_theme_packs(tenant).await?;
    let found = on_cpu(move || {
        packs.iter().map(|r| Ok((r.pack.name.clone(), names.in_text(&to_json(&r.pack)?)))).collect::<ApiResult<Vec<_>>>()
    });
    for (name, used) in found.await?? {
        for i in used.into_iter().filter_map(|i| place[i]) {
            out[i].themes.push(name.clone());
        }
    }
    out.retain(|u| !u.courses.is_empty() || !u.themes.is_empty());
    Ok(out)
}

/// Documents being searched for assets at once, on the whole server.
static SEARCHES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

async fn on_cpu<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> ApiResult<T> {
    scormcraft_store::cpu(work).await.map_err(|e| ApiError::Internal(e.to_string()))
}

/// The paths (in quotes) and ids of a list of assets, found in one pass over a text.
#[derive(Debug, Clone)]
struct Names(aho_corasick::AhoCorasick);

impl Names {
    fn of(assets: &[AssetInfo]) -> ApiResult<Self> {
        let names = assets.iter().flat_map(|a| [format!("\"{}\"", a.path), a.id.as_str().to_owned()]);
        aho_corasick::AhoCorasick::new(names).map(Self).map_err(|e| ApiError::Internal(e.to_string()))
    }

    /// Which assets, by their place in the list, `text` names.
    fn in_text(&self, text: &str) -> std::collections::BTreeSet<usize> {
        // Overlapping, because an id can be part of a path or of another name.
        self.0.find_overlapping_iter(text).map(|m| m.pattern().as_usize() / 2).collect()
    }
}

/// A stored document as JSON text, to search for an asset's path or id.
fn to_json(v: &impl serde::Serialize) -> ApiResult<String> {
    serde_json::to_string(v).map_err(|e| ApiError::Internal(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_found_in_one_pass_however_many_there_are() {
        let names: Vec<String> = (0..5_000).flat_map(|i| [format!("\"media/{i}.png\""), format!("asset-{i:05}")]).collect();
        let names = Names(aho_corasick::AhoCorasick::new(names).unwrap());
        let text = format!(r#"{{"a":"media/7.png","b":"x/asset-00042/y","c":"media/9.pngx","d":"{}"}}"#, "media/ asset-".repeat(200_000));
        let start = std::time::Instant::now();
        assert_eq!(names.in_text(&text).into_iter().collect::<Vec<_>>(), [7, 42]);
        assert!(start.elapsed().as_secs() < 10, "took {:?}", start.elapsed());
    }
}
