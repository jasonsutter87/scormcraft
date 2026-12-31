//! The studio with no server, as tryscormcraft.com/try runs it.
//!
//! [`send`] answers the studio's API requests inside the page, the way the
//! desktop app's built-in server does, for one person with one organisation.
//! Everything is kept in this browser (Cache Storage, see [`keep`]): courses,
//! uploaded files and theme packs. A visitor starts with the sample library.
//! A service worker (`try/sw.js`) serves the kept files at the same
//! `media/...` addresses a server would, so pictures and fonts load as usual.
//! Anything that needs a server (accounts, teams, review links, voiceover)
//! answers `503` with a sentence saying so.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use scormcraft_api::{
    error_code, AssetUsage, AssetUser, CommentCountsInfo, CourseResponse, CourseSummary, ErrorBody, ImportResponse, Me, Page,
    RevisionInfo, TenantInfo, ThemePackResponse, UpdateCourseRequest, UserInfo, VoicesResponse, API_PREFIX,
};
use scormcraft_core::access::Role;
use scormcraft_core::schema::{Asset, AssetType, Course, CourseError};
use scormcraft_core::{AssetPath, Id, Issue, MimeType, Timestamp, Validate};
use scormcraft_theme_packs::Package;
use serde::{Deserialize, Serialize};

use crate::http::{Req, Resp};
use crate::i18n::{mark, tr};
use crate::trf;

/// Where the studio is served from. Kept files live under it, so the service
/// worker (scoped to it) can answer for them.
pub const BASE: &str = "/try";

/// The courses a visitor starts with: the sample library (examples/courses).
const SAMPLES: &[&str] = &[
    include_str!(concat!(env!("OUT_DIR"), "/workplace-safety.json")),
    include_str!(concat!(env!("OUT_DIR"), "/phishing-awareness.json")),
    include_str!(concat!(env!("OUT_DIR"), "/customer-service.json")),
    include_str!(concat!(env!("OUT_DIR"), "/hiking-safety.json")),
];

/// Saved versions kept per course in this tab, newest last. Only the latest
/// is kept across reloads.
const MAX_REVISIONS: usize = 50;

/// Largest course document a save may send, as the server's JSON limit.
const MAX_JSON_BYTES: usize = 16 * 1024 * 1024;

/// Largest file an upload may send, as the server's limit.
const MAX_UPLOAD_BYTES: usize = 100 * 1024 * 1024;

/// Largest file an import may read. Everything happens in the visitor's tab.
const MAX_IMPORT_BYTES: usize = 200 * 1024 * 1024;
/// Most bytes an imported file's entries may expand to in the browser: the
/// page's memory is small next to a desktop's.
const MAX_EXPANDED_BYTES: u64 = 512 * 1024 * 1024;

/// Most a course's files may add up to in an export, as the server's limit.
const MAX_MEDIA_BYTES: usize = 512 * 1024 * 1024;

/// Where the browser version can't do something, it says so in these words.
const NEEDS_APP: &str = mark("This needs the SCORMCraft app. The version at tryscormcraft.com/try runs in your browser without a server; download the app to do this.");

/// Media types kept, with the asset kind and file extension each maps to (as
/// the server's store).
const ALLOWED: &[(&str, AssetType, &str)] = &[
    ("image/png", AssetType::Image, "png"),
    ("image/jpeg", AssetType::Image, "jpg"),
    ("image/gif", AssetType::Image, "gif"),
    ("image/webp", AssetType::Image, "webp"),
    ("image/avif", AssetType::Image, "avif"),
    ("image/svg+xml", AssetType::Image, "svg"),
    ("video/mp4", AssetType::Video, "mp4"),
    ("video/webm", AssetType::Video, "webm"),
    ("audio/mpeg", AssetType::Audio, "mp3"),
    ("audio/wav", AssetType::Audio, "wav"),
    ("audio/ogg", AssetType::Audio, "ogg"),
    ("audio/mp4", AssetType::Audio, "m4a"),
    ("font/woff2", AssetType::Font, "woff2"),
    ("font/woff", AssetType::Font, "woff"),
    ("font/ttf", AssetType::Font, "ttf"),
    ("font/otf", AssetType::Font, "otf"),
    ("application/pdf", AssetType::Document, "pdf"),
    ("text/vtt", AssetType::Document, "vtt"),
];

struct Saved {
    course: Course,
    at: Timestamp,
}

struct CourseEntry {
    created_at: Timestamp,
    /// Revision `n` is `revisions[n - 1 - dropped]`.
    revisions: Vec<Saved>,
    /// How many of the oldest revisions were dropped.
    dropped: u64,
}

impl CourseEntry {
    fn new(course: Course, at: Timestamp) -> Self {
        CourseEntry { created_at: at, revisions: vec![Saved { course, at }], dropped: 0 }
    }

    fn revision(&self) -> u64 {
        self.dropped + self.revisions.len() as u64
    }

    fn latest(&self) -> &Saved {
        self.revisions.last().expect("a course always has a revision")
    }

    fn response(&self) -> CourseResponse {
        let latest = self.latest();
        CourseResponse { id: latest.course.id.clone(), revision: self.revision(), course: latest.course.clone(), created_at: self.created_at, updated_at: latest.at }
    }

    fn push(&mut self, course: Course, at: Timestamp) {
        self.revisions.push(Saved { course, at });
        if self.revisions.len() > MAX_REVISIONS {
            self.revisions.remove(0);
            self.dropped += 1;
        }
    }
}

/// What a request changed, to be written to the browser's storage.
enum Dirty {
    State,
    Course(Id),
    DropCourse(Id),
    DropFile(String),
}

struct Store {
    user: UserInfo,
    tenant: TenantInfo,
    courses: BTreeMap<Id, CourseEntry>,
    assets: Vec<Asset>,
    themes: Vec<ThemePackResponse>,
    dirty: Vec<Dirty>,
}

/// The parts of the store kept in one file; each course is a file of its own.
#[derive(Serialize, Deserialize)]
struct KeptState {
    user: UserInfo,
    tenant: TenantInfo,
    courses: Vec<Id>,
    assets: Vec<Asset>,
    themes: Vec<ThemePackResponse>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeptCourse {
    created_at: Timestamp,
    updated_at: Timestamp,
    revision: u64,
    course: Course,
}

/// The web player's files: path within the player, contents.
type PlayerFiles = std::rc::Rc<Vec<(String, Vec<u8>)>>;

thread_local! {
    static STORE: RefCell<Option<Store>> = const { RefCell::new(None) };
    /// The web player's files, fetched once for the first export.
    static PLAYER: RefCell<Option<PlayerFiles>> = const { RefCell::new(None) };
}

fn now() -> Timestamp {
    #[cfg(target_arch = "wasm32")]
    {
        Timestamp::from_timestamp_millis(web_sys::js_sys::Date::now() as i64).unwrap_or_default()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        scormcraft_core::now()
    }
}

fn samples(at: Timestamp) -> BTreeMap<Id, CourseEntry> {
    SAMPLES
        .iter()
        // The samples are checked by a test; one that fails to read is left out.
        .filter_map(|json| serde_json::from_str::<Course>(json).ok())
        .map(|c| (c.id.clone(), CourseEntry::new(c, at)))
        .collect()
}

fn fresh() -> Store {
    Store {
        user: UserInfo { id: Id::new(), email: String::new(), name: "You".into() },
        tenant: TenantInfo { id: Id::new(), name: "Try SCORMCraft".into(), slug: "try".into(), role: Role::Owner, suspended: false },
        courses: samples(now()),
        assets: Vec::new(),
        themes: Vec::new(),
        dirty: Vec::new(),
    }
}

fn with_store<T>(f: impl FnOnce(&mut Store) -> T) -> T {
    STORE.with(|s| f(s.borrow_mut().get_or_insert_with(fresh)))
}

// ---------------------------------------------------------------------------
// Keeping things in the browser.

fn state_key() -> String {
    format!("{BASE}/__data/state.json")
}

fn course_key(id: &Id) -> String {
    format!("{BASE}/__data/courses/{id}.json")
}

/// Where a `media/...` path of the organisation is kept, and served by the
/// service worker: the address the studio asks for it at ([`crate::api::media_base`]).
fn file_key(tenant: &Id, path: &str) -> String {
    format!("{BASE}{API_PREFIX}/tenants/{tenant}/{path}")
}

/// The browser's Cache Storage, as a key-value store of files.
#[cfg(target_arch = "wasm32")]
mod keep {
    use wasm_bindgen_futures::JsFuture;
    use web_sys::js_sys::Uint8Array;
    use web_sys::wasm_bindgen::JsCast;

    const CACHE: &str = "scormcraft-try-v1";

    async fn cache() -> Option<web_sys::Cache> {
        let caches = web_sys::window()?.caches().ok()?;
        JsFuture::from(caches.open(CACHE)).await.ok()?.dyn_into().ok()
    }

    pub async fn get(key: &str) -> Option<Vec<u8>> {
        let c = cache().await?;
        let r = JsFuture::from(c.match_with_str(key)).await.ok()?;
        let r: web_sys::Response = r.dyn_into().ok()?;
        let buf = JsFuture::from(r.array_buffer().ok()?).await.ok()?;
        Some(Uint8Array::new(&buf).to_vec())
    }

    /// Keep `bytes` at `key`, served with `mime`. Files are served like the
    /// server serves uploads: sandboxed, so an SVG can't run script here.
    pub async fn put(key: &str, bytes: &[u8], mime: &str) -> bool {
        let Some(c) = cache().await else { return false };
        let Ok(headers) = web_sys::Headers::new() else { return false };
        let _ = headers.set("content-type", mime);
        let _ = headers.set("x-content-type-options", "nosniff");
        let _ = headers.set("content-security-policy", "sandbox; default-src 'none'; style-src 'unsafe-inline'");
        let init = web_sys::ResponseInit::new();
        init.set_status(200);
        init.set_headers(&headers);
        let body = Uint8Array::from(bytes);
        let Ok(res) = web_sys::Response::new_with_opt_buffer_source_and_init(Some(&body), &init) else { return false };
        JsFuture::from(c.put_with_str(key, &res)).await.is_ok()
    }

    pub async fn delete(key: &str) {
        if let Some(c) = cache().await {
            let _ = JsFuture::from(c.delete_with_str(key)).await;
        }
    }

    /// Forget everything kept.
    pub async fn clear() {
        if let Some(caches) = web_sys::window().and_then(|w| w.caches().ok()) {
            let _ = JsFuture::from(caches.delete(CACHE)).await;
        }
    }

    /// A file of the site, such as the web player's.
    pub async fn fetch(url: &str) -> Option<Vec<u8>> {
        let res = gloo_net::http::Request::get(url).send().await.ok()?;
        if !res.ok() {
            return None;
        }
        res.binary().await.ok()
    }
}

/// Native builds (the tests) keep files in memory.
#[cfg(not(target_arch = "wasm32"))]
mod keep {
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static FILES: RefCell<HashMap<String, Vec<u8>>> = RefCell::new(HashMap::new());
    }

    pub async fn get(key: &str) -> Option<Vec<u8>> {
        FILES.with(|f| f.borrow().get(key).cloned())
    }

    pub async fn put(key: &str, bytes: &[u8], _mime: &str) -> bool {
        FILES.with(|f| f.borrow_mut().insert(key.to_owned(), bytes.to_vec()));
        true
    }

    pub async fn delete(key: &str) {
        FILES.with(|f| f.borrow_mut().remove(key));
    }

    pub async fn clear() {
        FILES.with(|f| f.borrow_mut().clear());
    }

    pub async fn fetch(_url: &str) -> Option<Vec<u8>> {
        None
    }
}

/// Read what this browser kept, or start the sample library (with the
/// built-in theme packs installed). Run once, before the studio starts.
pub async fn load() {
    let kept = keep::get(&state_key()).await.and_then(|b| serde_json::from_slice::<KeptState>(&b).ok());
    let Some(kept) = kept else {
        let mut store = fresh();
        install_builtins(&mut store).await;
        store.dirty.push(Dirty::State);
        let ids: Vec<Id> = store.courses.keys().cloned().collect();
        store.dirty.extend(ids.into_iter().map(Dirty::Course));
        let dirty = std::mem::take(&mut store.dirty);
        STORE.with(|s| *s.borrow_mut() = Some(store));
        persist(dirty).await;
        return;
    };
    let mut courses = BTreeMap::new();
    for id in &kept.courses {
        let Some(c) = keep::get(&course_key(id)).await.and_then(|b| serde_json::from_slice::<KeptCourse>(&b).ok()) else { continue };
        let revision = c.revision.max(1);
        courses.insert(
            id.clone(),
            CourseEntry { created_at: c.created_at, revisions: vec![Saved { course: c.course, at: c.updated_at }], dropped: revision - 1 },
        );
    }
    let store = Store { user: kept.user, tenant: kept.tenant, courses, assets: kept.assets, themes: kept.themes, dirty: Vec::new() };
    STORE.with(|s| *s.borrow_mut() = Some(store));
}

/// Forget everything this browser kept and start again from the samples.
pub async fn start_over() {
    keep::clear().await;
    STORE.with(|s| *s.borrow_mut() = None);
}

async fn persist(dirty: Vec<Dirty>) {
    let mut seen = BTreeSet::new();
    for d in dirty {
        match d {
            Dirty::State => {
                if !seen.insert("state".to_owned()) {
                    continue;
                }
                let bytes = with_store(|s| {
                    serde_json::to_vec(&KeptState {
                        user: s.user.clone(),
                        tenant: s.tenant.clone(),
                        courses: s.courses.keys().cloned().collect(),
                        assets: s.assets.clone(),
                        themes: s.themes.clone(),
                    })
                });
                if let Ok(b) = bytes {
                    keep::put(&state_key(), &b, "application/json").await;
                }
            }
            Dirty::Course(id) => {
                if !seen.insert(format!("course:{id}")) {
                    continue;
                }
                let bytes = with_store(|s| {
                    s.courses.get(&id).map(|e| {
                        let latest = e.latest();
                        serde_json::to_vec(&KeptCourse { created_at: e.created_at, updated_at: latest.at, revision: e.revision(), course: latest.course.clone() })
                    })
                });
                if let Some(Ok(b)) = bytes {
                    keep::put(&course_key(&id), &b, "application/json").await;
                }
            }
            Dirty::DropCourse(id) => keep::delete(&course_key(&id)).await,
            Dirty::DropFile(key) => keep::delete(&key).await,
        }
    }
}

// ---------------------------------------------------------------------------
// Requests.

/// Answer `req` inside the page. Never `Err`: there is no network to fail.
pub async fn send(req: Req) -> Result<Resp, String> {
    let path = req.path.split(['?', '#']).next().unwrap_or_default().to_owned();
    let tenant = with_store(|s| s.tenant.id.to_string());
    let tenant_prefix = format!("{API_PREFIX}/tenants/{tenant}/");
    if let Some(rest) = path.strip_prefix(&tenant_prefix) {
        let parts: Vec<&str> = rest.split('/').collect();
        match (req.method, parts.as_slice()) {
            ("POST", ["assets"]) => return Ok(upload(&req).await),
            ("POST", ["import"]) => return Ok(import(&req).await),
            ("POST", ["themes"]) => return Ok(import_theme(&req).await),
            ("GET", ["media", file]) => {
                let Ok(t) = Id::try_from(tenant.clone()) else { return Ok(not_found()) };
                return Ok(match keep::get(&file_key(&t, &format!("media/{file}"))).await {
                    Some(body) => Resp { status: 200, headers: vec![], body },
                    None => not_found(),
                });
            }
            ("GET", ["courses", id, "export"]) => return Ok(export(id, &req).await),
            _ => {}
        }
    }
    let (res, dirty) = with_store(|s| {
        let r = route(s, &req);
        (r, std::mem::take(&mut s.dirty))
    });
    persist(dirty).await;
    Ok(res)
}

fn json<T: Serialize>(status: u16, body: &T) -> Resp {
    Resp { status, headers: vec![("content-type".into(), "application/json".into())], body: serde_json::to_vec(body).unwrap_or_default() }
}

fn page<T: Serialize>(items: Vec<T>) -> Resp {
    json(200, &Page { items, next_cursor: None })
}

fn no_content() -> Resp {
    Resp { status: 204, headers: Vec::new(), body: Vec::new() }
}

fn error(status: u16, code: &str, message: impl Into<String>) -> Resp {
    json(status, &ErrorBody { error: code.into(), message: message.into(), issues: vec![], current_revision: None, notes: vec![] })
}

fn invalid(issues: Vec<Issue>, notes: Vec<String>) -> Resp {
    json(422, &ErrorBody { error: error_code::INVALID.into(), message: tr("validation failed").into(), issues, current_revision: None, notes })
}

fn not_found() -> Resp {
    error(404, error_code::NOT_FOUND, tr("not found"))
}

fn needs_app() -> Resp {
    error(503, error_code::UNAVAILABLE, tr(NEEDS_APP))
}

fn too_large(limit: usize) -> Resp {
    error(413, error_code::PAYLOAD_TOO_LARGE, trf!("the browser version takes files up to {size} MiB", size = limit >> 20))
}

fn read_json<T: serde::de::DeserializeOwned>(req: &Req) -> Result<T, Resp> {
    let body = req.body.as_deref().unwrap_or_default();
    if body.len() > MAX_JSON_BYTES {
        return Err(too_large(MAX_JSON_BYTES));
    }
    serde_json::from_slice(body).map_err(|e| error(400, error_code::MALFORMED, e.to_string()))
}

fn checked(course: Course) -> Result<Course, Resp> {
    course.check().map(|()| course).map_err(|e| invalid(e.0, vec![]))
}

fn title_of(c: &Course) -> String {
    let language = c.metadata.language.as_str();
    c.metadata.title.resolve(language, "en").unwrap_or("Untitled").to_owned()
}

fn summary(e: &CourseEntry) -> CourseSummary {
    let latest = e.latest();
    let c = &latest.course;
    CourseSummary {
        id: c.id.clone(),
        title: title_of(c),
        revision: e.revision(),
        slide_count: c.scenes.iter().map(|s| s.slides.len() as u64).sum(),
        updated_at: latest.at,
    }
}

fn query<'a>(req: &'a Req, name: &str) -> Option<&'a str> {
    let q = req.path.split_once('?')?.1;
    q.split('&').find_map(|kv| kv.strip_prefix(name)?.strip_prefix('='))
}

fn route(s: &mut Store, req: &Req) -> Resp {
    let path = req.path.split(['?', '#']).next().unwrap_or_default();
    let Some(rest) = path.strip_prefix(API_PREFIX) else { return not_found() };
    let parts: Vec<&str> = rest.trim_matches('/').split('/').collect();
    let m = req.method;
    match parts.as_slice() {
        ["me"] if m == "GET" => json(200, &Me { user: s.user.clone(), tenants: vec![s.tenant.clone()] }),
        ["auth", "signup"] if m == "GET" => json(200, &serde_json::json!({ "open": false })),
        ["tenants", t, rest @ ..] => {
            if *t != s.tenant.id.as_str() {
                return not_found();
            }
            tenant_route(s, m, rest, req)
        }
        _ => needs_app(),
    }
}

fn tenant_route(s: &mut Store, m: &str, parts: &[&str], req: &Req) -> Resp {
    match (m, parts) {
        ("GET", ["courses"]) => {
            let mut items: Vec<CourseSummary> = s.courses.values().map(summary).collect();
            items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.id.as_str().cmp(b.id.as_str())));
            page(items)
        }
        ("POST", ["courses"]) => {
            let course = match read_json::<Course>(req).and_then(checked) {
                Ok(c) => c,
                Err(r) => return r,
            };
            if s.courses.contains_key(&course.id) {
                return error(409, error_code::ALREADY_EXISTS, tr("this organisation already has a course with that id"));
            }
            let entry = CourseEntry::new(course.clone(), now());
            let res = entry.response();
            s.dirty.extend([Dirty::Course(course.id.clone()), Dirty::State]);
            s.courses.insert(course.id, entry);
            json(201, &res)
        }
        (_, ["courses", id, rest @ ..]) => {
            let Ok(id) = Id::try_from(id.to_string()) else { return not_found() };
            course_route(s, m, &id, rest, req)
        }
        ("GET", ["comments"]) => page(Vec::<CommentCountsInfo>::new()),
        ("GET", ["assets"]) => {
            let mut items = s.assets.clone();
            items.sort_by_key(|a| std::cmp::Reverse(a.created_at));
            page(items)
        }
        ("GET", ["assets", "usage"]) => json(200, &usage(s)),
        ("DELETE", ["assets", id]) => {
            let Some(i) = s.assets.iter().position(|a| a.id.as_str() == *id) else { return not_found() };
            if usage(s).iter().any(|u| u.asset_id.as_str() == *id) {
                return error(409, error_code::IN_USE, tr("a course or theme pack still uses this file"));
            }
            let a = s.assets.remove(i);
            s.dirty.extend([Dirty::DropFile(file_key(&s.tenant.id, a.path.as_str())), Dirty::State]);
            no_content()
        }
        ("GET", ["media", ..]) => {
            // The service worker answers these; without one (blocked, or a
            // first visit's first moment) they are simply not there.
            not_found()
        }
        ("GET", ["themes"]) => page(s.themes.clone()),
        ("DELETE", ["themes", id]) => {
            let before = s.themes.len();
            s.themes.retain(|t| t.pack.id != *id);
            if s.themes.len() == before {
                return not_found();
            }
            s.dirty.push(Dirty::State);
            no_content()
        }
        ("GET", ["voiceover", "voices"]) => json(200, &VoicesResponse { available: false, voices: vec![] }),
        _ => needs_app(),
    }
}

fn course_route(s: &mut Store, m: &str, id: &Id, parts: &[&str], req: &Req) -> Resp {
    match (m, parts) {
        ("GET", []) => s.courses.get(id).map_or_else(not_found, |e| json(200, &e.response())),
        ("GET", ["cover"]) => s.courses.get(id).map_or_else(not_found, |e| json(200, &e.latest().course.clone().into_cover())),
        ("PUT", []) => {
            let body = match read_json::<UpdateCourseRequest>(req) {
                Ok(b) => b,
                Err(r) => return r,
            };
            let Some(entry) = s.courses.get_mut(id) else { return not_found() };
            if body.revision != entry.revision() {
                return json(409, &ErrorBody {
                    error: error_code::CONFLICT.into(),
                    message: tr("the course was changed in another window; reload and reapply your edit").into(),
                    issues: vec![],
                    current_revision: Some(entry.revision()),
                    notes: vec![],
                });
            }
            let mut course = match checked(body.course) {
                Ok(c) => c,
                Err(r) => return r,
            };
            // The address names the course; the document can't move it.
            course.id = id.clone();
            entry.push(course, now());
            let res = json(200, &entry.response());
            s.dirty.push(Dirty::Course(id.clone()));
            res
        }
        ("DELETE", []) => match s.courses.remove(id) {
            Some(_) => {
                s.dirty.extend([Dirty::DropCourse(id.clone()), Dirty::State]);
                no_content()
            }
            None => not_found(),
        },
        ("GET", ["revisions"]) => {
            let Some(e) = s.courses.get(id) else { return not_found() };
            let items: Vec<RevisionInfo> = e
                .revisions
                .iter()
                .enumerate()
                .rev()
                .map(|(i, r)| RevisionInfo { revision: e.dropped + i as u64 + 1, saved_by: Some(s.user.id.clone()), saved_by_name: Some(s.user.name.clone()), saved_at: r.at })
                .collect();
            page(items)
        }
        ("GET", ["revisions", n]) => {
            let Some(e) = s.courses.get(id) else { return not_found() };
            let Some(i) = n.parse::<u64>().ok().and_then(|n| n.checked_sub(e.dropped + 1)) else { return not_found() };
            e.revisions.get(i as usize).map_or_else(not_found, |r| json(200, &r.course))
        }
        ("GET", ["comments"]) => page(Vec::<scormcraft_api::CommentInfo>::new()),
        ("POST", ["comments", "seen"]) => no_content(),
        _ => needs_app(),
    }
}

/// Which courses and theme packs use each file.
fn usage(s: &Store) -> Vec<AssetUsage> {
    let mut by_path: BTreeMap<String, AssetUsage> = BTreeMap::new();
    let entry = |m: &mut BTreeMap<String, AssetUsage>, path: &str| -> Option<String> {
        let a = s.assets.iter().find(|a| a.path.as_str() == path)?;
        m.entry(path.to_owned()).or_insert_with(|| AssetUsage { asset_id: a.id.clone(), courses: vec![], themes: vec![] });
        Some(path.to_owned())
    };
    for e in s.courses.values() {
        let c = &e.latest().course;
        for src in scormcraft_export::media_refs(c) {
            if let Some(p) = entry(&mut by_path, src.as_str()) {
                by_path.get_mut(&p).expect("just added").courses.push(AssetUser { id: c.id.clone(), title: title_of(c) });
            }
        }
    }
    for t in &s.themes {
        for f in t.pack.referenced_files() {
            if let Some(p) = entry(&mut by_path, &f) {
                by_path.get_mut(&p).expect("just added").themes.push(t.pack.name.clone());
            }
        }
    }
    by_path.into_values().collect()
}

// ---------------------------------------------------------------------------
// Files: uploads, imports, theme packs and exports.

/// Keep a file as one of the organisation's assets; its record, or why not.
async fn keep_file(tenant: &Id, name: &str, mime: &str, tags: Vec<String>, bytes: &[u8]) -> Result<Asset, String> {
    let mime = mime.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    let (_, kind, ext) = ALLOWED.iter().find(|(t, ..)| *t == mime).ok_or_else(|| trf!("{mime} is not a file type SCORMCraft keeps", mime = mime))?;
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err(trf!("over the {size} MiB limit", size = MAX_UPLOAD_BYTES >> 20));
    }
    let id = Id::new();
    let path = AssetPath::try_from(format!("media/{id}.{ext}")).map_err(|e| e.to_string())?;
    if !keep::put(&file_key(tenant, path.as_str()), bytes, &mime).await {
        return Err(tr("this browser would not store it (it may be full, or in a private window)").into());
    }
    let at = now();
    Ok(Asset {
        id,
        tenant_id: Some(tenant.clone()),
        name: name.to_owned(),
        kind: *kind,
        mime_type: MimeType::try_from(mime).map_err(|e| e.to_string())?,
        path,
        size: bytes.len() as u64,
        dimensions: None,
        duration: None,
        alt: None,
        tags,
        uploaded_by: None,
        created_at: at,
        updated_at: at,
    })
}

async fn upload(req: &Req) -> Resp {
    let name: String = query(req, "name").unwrap_or_default().chars().filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_')).collect();
    if name.is_empty() {
        return invalid(vec![Issue { path: "/name".into(), message: "?name= is required".into() }], vec![]);
    }
    let mime = req.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-type")).map(|(_, v)| v.clone()).unwrap_or_default();
    let bytes = req.body.as_deref().unwrap_or_default();
    if bytes.len() > MAX_UPLOAD_BYTES {
        return too_large(MAX_UPLOAD_BYTES);
    }
    // The type is only a claim: the file must start the way that kind of file does.
    let kind = mime.split(';').next().unwrap_or_default().trim();
    if !bytes.is_empty() && scormcraft_core::media::recognises(kind) && !scormcraft_core::media::looks_like(kind, bytes) {
        return invalid(vec![Issue { path: "/file".into(), message: trf!("{name} is not really {kind}: its contents are something else", name = name, kind = kind) }], vec![]);
    }
    if scormcraft_core::media::too_heavy(kind, bytes) {
        return invalid(vec![Issue { path: "/file".into(), message: trf!("{name} is too much to draw: it repeats its parts too many times, or can't be read", name = name) }], vec![]);
    }
    let tenant = with_store(|s| s.tenant.id.clone());
    match keep_file(&tenant, &name, &mime, vec![], bytes).await {
        Ok(asset) => {
            with_store(|s| s.assets.push(asset.clone()));
            persist(vec![Dirty::State]).await;
            json(201, &asset)
        }
        Err(why) => invalid(vec![Issue { path: "/file".into(), message: why }], vec![]),
    }
}

/// What an importer produced, before its files are kept.
struct Converted {
    course: Course,
    notes: Vec<String>,
    assets: Vec<scormcraft_scorm::ImportAsset>,
    tag: &'static str,
    format: String,
}

fn course_error(e: CourseError, notes: Vec<String>) -> Resp {
    match e {
        CourseError::Invalid(errs) => invalid(errs.0, notes),
        other => invalid(vec![Issue { path: String::new(), message: other.to_string() }], notes),
    }
}

/// An importer's error, by what kind it is (the importers share these shapes).
macro_rules! import_error {
    ($e:expr, $ty:path) => {{
        use $ty as E;
        let msg = $e.to_string();
        match $e {
            E::Invalid { error, notes } => course_error(error, notes),
            E::TooLarge => error(413, error_code::PAYLOAD_TOO_LARGE, msg),
            E::NotAZip(_) => error(400, error_code::MALFORMED, msg),
            _ => invalid(vec![Issue { path: String::new(), message: msg }], vec![]),
        }
    }};
}

fn convert(body: &[u8]) -> Result<Converted, Resp> {
    if !body.starts_with(b"PK\x03\x04") {
        if body.len() > MAX_JSON_BYTES {
            return Err(too_large(MAX_JSON_BYTES));
        }
        let text = std::str::from_utf8(body).map_err(|_| error(400, error_code::MALFORMED, tr("the file is neither a zip nor UTF-8 JSON")))?;
        let value: serde_json::Value = serde_json::from_str(text).map_err(|e| error(400, error_code::MALFORMED, trf!("not JSON: {reason}", reason = e)))?;
        if scormcraft_templates::cards::is_lesson(&value) {
            let course = scormcraft_templates::cards::course(value).map_err(|e| error(400, error_code::MALFORMED, e))?;
            return Ok(Converted { course, notes: vec![], assets: vec![], tag: "", format: "cards".into() });
        }
        let course = Course::from_value(value).map_err(|e| course_error(e, vec![]))?;
        return Ok(Converted { course, notes: vec![], assets: vec![], tag: "", format: "scormcraft".into() });
    }
    if scormcraft_pptx::is_pptx(body) {
        let i = scormcraft_pptx::import_limited(body, MAX_EXPANDED_BYTES).map_err(|e| import_error!(e, scormcraft_pptx::ImportError))?;
        return Ok(Converted { course: i.course, notes: i.notes, assets: i.assets, tag: "pptx-import", format: "pptx".into() });
    }
    if scormcraft_story::looks_like_story(body) {
        let i = scormcraft_story::import_limited(body, MAX_EXPANDED_BYTES).map_err(|e| import_error!(e, scormcraft_story::ImportError))?;
        return Ok(Converted { course: i.course, notes: i.notes, assets: i.assets, tag: "storyline-import", format: "storyline".into() });
    }
    let i = scormcraft_scorm::import_limited(body, MAX_EXPANDED_BYTES).map_err(|e| import_error!(e, scormcraft_scorm::ImportError))?;
    let format = match i.scorm_version {
        Some(v) => format!("scorm {}", v.label().trim_start_matches("SCORM ")),
        None => "scorm".into(),
    };
    Ok(Converted { course: i.course, notes: i.notes, assets: i.assets, tag: "scorm-import", format })
}

/// Why an imported file is not kept when its bytes are not what its name says.
fn disguised(a: &scormcraft_scorm::ImportAsset) -> Option<String> {
    let mime = a.mime_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    let head = &a.bytes[..a.bytes.len().min(scormcraft_core::media::HEAD_BYTES)];
    if scormcraft_core::media::too_heavy(&mime, &a.bytes) {
        return Some(trf!("{name} is too much to draw: it repeats its parts too many times, or can't be read", name = a.name));
    }
    (scormcraft_core::media::recognises(&mime) && !scormcraft_core::media::looks_like(&mime, head)).then(|| trf!("{name} is not a {mime} file", name = a.name, mime = mime))
}

/// Get the fonts Storyline imports are given, the first time one needs them:
/// they are most of a megabyte, so the program doesn't carry them. Without
/// them the import still works, and its notes say which fonts are missing.
async fn fetch_fonts() {
    #[cfg(target_arch = "wasm32")]
    {
        if scormcraft_fonts::ready() {
            return;
        }
        let files = scormcraft_fonts::FACES.iter().map(|f| async move {
            let res = gloo_net::http::Request::get(&f.address()).send().await.ok().filter(|r| r.ok())?;
            Some((f.file, res.binary().await.ok()?))
        });
        if let Some(files) = futures_util::future::join_all(files).await.into_iter().collect::<Option<Vec<_>>>() {
            scormcraft_fonts::provide(files);
        }
    }
}

async fn import(req: &Req) -> Resp {
    let body = req.body.as_deref().unwrap_or_default();
    if body.len() > MAX_IMPORT_BYTES {
        let msg = trf!("the browser version imports files up to {size} MB; the desktop app imports up to 1 GB", size = MAX_IMPORT_BYTES >> 20);
        return error(413, error_code::PAYLOAD_TOO_LARGE, msg);
    }
    if scormcraft_story::looks_like_story(body) {
        fetch_fonts().await;
    }
    let Converted { mut course, mut notes, assets, tag, format } = match convert(body) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let tenant = with_store(|s| s.tenant.id.clone());
    let mut media = BTreeMap::new();
    let mut kept = Vec::new();
    let mut pending = 0;
    for a in assets {
        let kept_as = match disguised(&a) {
            Some(why) => Err(why),
            None => keep_file(&tenant, &a.name, &a.mime_type, vec![tag.into()], &a.bytes).await,
        };
        match kept_as {
            Ok(asset) => {
                media.insert(a.placeholder, asset.path.to_string());
                kept.push(asset);
            }
            Err(why) => {
                pending += 1;
                notes.push(trf!("Couldn't keep {file}: {why}", file = a.source_path, why = why));
            }
        }
    }
    if let Err(e) = scormcraft_scorm::resolve(&mut course, &media, &BTreeMap::new()) {
        for a in &kept {
            keep::delete(&file_key(&tenant, a.path.as_str())).await;
        }
        return course_error(e, notes);
    }
    course.id = Id::new();
    if let Err(e) = course.check() {
        return invalid(e.0, notes);
    }
    let res = with_store(|s| {
        s.assets.extend(kept);
        let entry = CourseEntry::new(course.clone(), now());
        let res = entry.response();
        s.courses.insert(course.id.clone(), entry);
        res
    });
    persist(vec![Dirty::Course(course.id.clone()), Dirty::State]).await;
    json(201, &ImportResponse { course: res, notes, pending_assets: pending, format })
}

/// Keep a theme pack's files and add the pack, pointed at them.
async fn install(tenant: &Id, package: Package, builtin: bool) -> Result<(ThemePackResponse, Vec<Asset>), String> {
    let tag = format!("theme:{}", package.pack.id);
    let mut paths = BTreeMap::new();
    let mut kept = Vec::new();
    for file in package.pack.referenced_files() {
        let Some(bytes) = package.files.get(&file) else { continue };
        let mime = Package::mime_of(&file).ok_or_else(|| trf!("{file} is not a file type SCORMCraft keeps", file = file))?;
        let name = file.rsplit('/').next().unwrap_or(&file).to_owned();
        match keep_file(tenant, &name, mime, vec![tag.clone()], bytes).await {
            Ok(a) => {
                paths.insert(file, a.path.to_string());
                kept.push(a);
            }
            Err(why) => {
                for a in &kept {
                    keep::delete(&file_key(tenant, a.path.as_str())).await;
                }
                return Err(why);
            }
        }
    }
    let at = now();
    Ok((ThemePackResponse { pack: package.pack.with_paths_replaced(&paths), builtin, created_at: at, updated_at: at }, kept))
}

async fn install_builtins(store: &mut Store) {
    for package in scormcraft_theme_packs::builtin::packages().into_iter().filter_map(Result::ok) {
        if let Ok((pack, files)) = install(&store.tenant.id, package, true).await {
            store.assets.extend(files);
            store.themes.push(pack);
        }
    }
}

async fn import_theme(req: &Req) -> Resp {
    let body = req.body.as_deref().unwrap_or_default();
    if body.len() > MAX_UPLOAD_BYTES {
        return too_large(MAX_UPLOAD_BYTES);
    }
    let package = match Package::from_zip(body) {
        Ok(p) => p,
        Err(e) => return invalid(vec![Issue { path: String::new(), message: e.to_string() }], vec![]),
    };
    let tenant = with_store(|s| s.tenant.id.clone());
    match install(&tenant, package, false).await {
        Ok((pack, files)) => {
            with_store(|s| {
                s.themes.retain(|t| t.pack.id != pack.pack.id);
                s.themes.push(pack.clone());
                s.assets.extend(files);
            });
            persist(vec![Dirty::State]).await;
            json(201, &pack)
        }
        Err(why) => invalid(vec![Issue { path: "/files".into(), message: why }], vec![]),
    }
}

/// The web player exports ship, from `{BASE}/player/` (listed in its `files.json`).
async fn player() -> Result<PlayerFiles, Resp> {
    if let Some(p) = PLAYER.with(|p| p.borrow().clone()) {
        return Ok(p);
    }
    let missing = || error(503, error_code::UNAVAILABLE, tr("The course player didn't load, so this can't export right now. Reload the page and try again."));
    let list = keep::fetch(&format!("{BASE}/player/files.json")).await.ok_or_else(missing)?;
    let names: Vec<String> = serde_json::from_slice(&list).map_err(|_| missing())?;
    let mut files = Vec::new();
    for name in names {
        // The list is the site's own; still, only plain relative paths.
        if name.is_empty() || name.starts_with('/') || name.split('/').any(|p| p == ".." || p.is_empty()) {
            return Err(missing());
        }
        let bytes = keep::fetch(&format!("{BASE}/player/{name}")).await.ok_or_else(missing)?;
        files.push((name, bytes));
    }
    if !files.iter().any(|(p, _)| p == "index.html") {
        return Err(missing());
    }
    let files = std::rc::Rc::new(files);
    PLAYER.with(|p| *p.borrow_mut() = Some(files.clone()));
    Ok(files)
}

/// A file name for a course title, as the server makes it.
fn file_stem(title: &str) -> String {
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

async fn export(id: &str, req: &Req) -> Resp {
    let Some(version) = query(req, "format").and_then(scormcraft_export::Version::parse) else {
        return invalid(vec![Issue { path: "/format".into(), message: "?format= must be scorm12, scorm2004, xapi, cmi5, imscc, web or embed".into() }], vec![]);
    };
    let Ok(id) = Id::try_from(id.to_owned()) else { return not_found() };
    let Some((tenant, course)) = with_store(|s| s.courses.get(&id).map(|e| (s.tenant.id.clone(), e.latest().course.clone()))) else { return not_found() };
    let player = match player().await {
        Ok(p) => p,
        Err(r) => return r,
    };
    let mut media = std::collections::HashMap::new();
    let mut total = 0;
    for src in scormcraft_export::media_refs(&course) {
        let Some(bytes) = keep::get(&file_key(&tenant, src.as_str())).await else { continue };
        total += bytes.len();
        if total > MAX_MEDIA_BYTES {
            return error(413, error_code::PAYLOAD_TOO_LARGE, trf!("the course's files are over the {size} MiB export limit", size = MAX_MEDIA_BYTES >> 20));
        }
        media.insert(src, bytes);
    }
    let zip = match scormcraft_export::export_scorm(&course, |src| media.get(src).cloned(), &player, version) {
        Ok(z) => z,
        Err(e) => return error(500, error_code::INTERNAL, e.to_string()),
    };
    let name = format!("{}{}", file_stem(&title_of(&course)), version.file_ending());
    Resp {
        status: 200,
        headers: vec![("content-type".into(), "application/zip".into()), ("content-disposition".into(), format!("attachment; filename=\"{name}\""))],
        body: zip,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scormcraft_api::AssetInfo;

    fn block<T>(f: impl std::future::Future<Output = T>) -> T {
        futures_util::FutureExt::now_or_never(f).expect("nothing here waits")
    }

    fn call(method: &'static str, path: &str, body: Option<Vec<u8>>, mime: Option<&str>) -> Resp {
        let mut req = Req::new(method, path);
        if let Some(m) = mime {
            req = req.header("content-type", m);
        }
        if let Some(b) = body {
            req = req.body(b);
        }
        block(send(req)).unwrap()
    }

    fn call_json(method: &'static str, path: &str, body: Option<serde_json::Value>) -> Resp {
        call(method, path, body.map(|b| serde_json::to_vec(&b).unwrap()), Some("application/json"))
    }

    /// A fresh store, as a first visit has.
    fn start() -> String {
        block(start_over());
        block(load());
        with_store(|s| s.tenant.id.to_string())
    }

    #[test]
    fn every_sample_is_a_valid_course() {
        for json in SAMPLES {
            let course: Course = serde_json::from_str(json).expect("sample reads");
            course.check().expect("sample is valid");
        }
    }

    #[test]
    fn starts_with_the_samples_and_theme_packs() {
        let t = start();
        let res = call_json("GET", &format!("/api/v1/tenants/{t}/courses?limit=100"), None);
        assert_eq!(res.status, 200);
        let page: Page<CourseSummary> = serde_json::from_slice(&res.body).unwrap();
        assert_eq!(page.items.len(), SAMPLES.len());
        assert!(page.items.iter().all(|c| c.slide_count > 0 && c.revision == 1));
        let themes: Page<ThemePackResponse> = serde_json::from_slice(&call_json("GET", &format!("/api/v1/tenants/{t}/themes"), None).body).unwrap();
        assert!(!themes.items.is_empty());
        // Their files are kept where the service worker serves them.
        for f in themes.items.iter().flat_map(|p| p.pack.referenced_files()) {
            assert!(f.starts_with("media/"), "{f}");
            assert!(block(keep::get(&file_key(&Id::try_from(t.clone()).unwrap(), &f))).is_some(), "{f}");
        }
    }

    #[test]
    fn saves_check_the_revision_and_survive_a_reload() {
        let t = start();
        let id = with_store(|s| s.courses.keys().next().unwrap().clone());
        let url = format!("/api/v1/tenants/{t}/courses/{id}");
        let got: CourseResponse = serde_json::from_slice(&call_json("GET", &url, None).body).unwrap();
        let mut course = got.course.clone();
        course.metadata.title = serde_json::from_value(serde_json::json!({ "en": "Renamed" })).unwrap();

        let ok = call_json("PUT", &url, Some(serde_json::json!({ "revision": got.revision, "course": course })));
        assert_eq!(ok.status, 200);
        let saved: CourseResponse = serde_json::from_slice(&ok.body).unwrap();
        assert_eq!(saved.revision, got.revision + 1);

        let stale = call_json("PUT", &url, Some(serde_json::json!({ "revision": got.revision, "course": course })));
        assert_eq!(stale.status, 409);
        let body: ErrorBody = serde_json::from_slice(&stale.body).unwrap();
        assert_eq!(body.current_revision, Some(saved.revision));
        assert_eq!(call_json("GET", &format!("{url}/revisions/{}", got.revision), None).status, 200);

        // A reload reads back what was kept: same organisation, the new title and revision.
        STORE.with(|s| *s.borrow_mut() = None);
        block(load());
        assert_eq!(with_store(|s| s.tenant.id.to_string()), t);
        let again: CourseResponse = serde_json::from_slice(&call_json("GET", &url, None).body).unwrap();
        assert_eq!(again.revision, saved.revision);
        assert_eq!(title_of(&again.course), "Renamed");
    }

    #[test]
    fn keeps_a_bounded_history() {
        let t = start();
        let id = with_store(|s| s.courses.keys().next().unwrap().clone());
        let url = format!("/api/v1/tenants/{t}/courses/{id}");
        for _ in 0..MAX_REVISIONS + 5 {
            let got: CourseResponse = serde_json::from_slice(&call_json("GET", &url, None).body).unwrap();
            assert_eq!(call_json("PUT", &url, Some(serde_json::json!({ "revision": got.revision, "course": got.course }))).status, 200);
        }
        let list: Page<RevisionInfo> = serde_json::from_slice(&call_json("GET", &format!("{url}/revisions"), None).body).unwrap();
        assert_eq!(list.items.len(), MAX_REVISIONS);
        assert_eq!(call_json("GET", &format!("{url}/revisions/1"), None).status, 404);
    }

    #[test]
    fn uploads_are_kept_and_refused_by_type() {
        let t = start();
        let png = b"\x89PNG\r\n\x1a\nfake".to_vec();
        let res = call("POST", &format!("/api/v1/tenants/{t}/assets?name=pic.png"), Some(png.clone()), Some("image/png"));
        assert_eq!(res.status, 201);
        let a: AssetInfo = serde_json::from_slice(&res.body).unwrap();
        assert_eq!(block(keep::get(&file_key(&a.tenant_id.clone().unwrap(), a.path.as_str()))), Some(png));
        let html = call("POST", &format!("/api/v1/tenants/{t}/assets?name=x.html"), Some(b"<script>".to_vec()), Some("text/html"));
        assert_eq!(html.status, 422);
        let fake = call("POST", &format!("/api/v1/tenants/{t}/assets?name=fake.png"), Some(b"<html>not a picture".to_vec()), Some("image/png"));
        assert_eq!(fake.status, 422, "a page sent as a picture is refused");
        assert_eq!(call_json("DELETE", &format!("/api/v1/tenants/{t}/assets/{}", a.id), None).status, 204);
    }

    #[test]
    fn imports_a_course_file_as_a_new_course() {
        let t = start();
        let json = SAMPLES[0].as_bytes().to_vec();
        let res = call("POST", &format!("/api/v1/tenants/{t}/import"), Some(json), Some("application/octet-stream"));
        assert_eq!(res.status, 201, "{}", String::from_utf8_lossy(&res.body));
        let imported: ImportResponse = serde_json::from_slice(&res.body).unwrap();
        assert_eq!(imported.format, "scormcraft");
        assert_eq!(with_store(|s| s.courses.len()), SAMPLES.len() + 1);
        let junk = call("POST", &format!("/api/v1/tenants/{t}/import"), Some(b"PK\x03\x04junk".to_vec()), None);
        assert!((400..500).contains(&junk.status));
    }

    #[test]
    fn export_needs_the_player() {
        let t = start();
        let id = with_store(|s| s.courses.keys().next().unwrap().clone());
        // Native tests have no site to fetch the player from.
        let res = call_json("GET", &format!("/api/v1/tenants/{t}/courses/{id}/export?format=scorm12"), None);
        assert_eq!(res.status, 503);
        // With one, the package is made.
        PLAYER.with(|p| *p.borrow_mut() = Some(std::rc::Rc::new(vec![("index.html".into(), b"<!doctype html><title>p</title>".to_vec())])));
        let res = call_json("GET", &format!("/api/v1/tenants/{t}/courses/{id}/export?format=scorm12"), None);
        assert_eq!(res.status, 200, "{}", String::from_utf8_lossy(&res.body));
        assert!(res.body.starts_with(b"PK"));
        assert!(res.header("content-disposition").unwrap().contains("-scorm12.zip"));
    }

    #[test]
    fn other_tenants_and_server_features_are_refused() {
        let t = start();
        assert_eq!(call_json("GET", &format!("/api/v1/tenants/{}/courses", Id::new()), None).status, 404);
        assert_eq!(call_json("POST", &format!("/api/v1/tenants/{t}/members"), Some(serde_json::json!({}))).status, 503);
        assert_eq!(call_json("POST", "/api/v1/auth/login", Some(serde_json::json!({}))).status, 503);
    }

    #[test]
    fn imported_files_must_be_what_their_names_say() {
        let asset = |name: &str, mime: &str, bytes: &[u8]| scormcraft_scorm::ImportAsset {
            source_path: name.into(),
            placeholder: String::new(),
            name: name.into(),
            mime_type: mime.into(),
            bytes: bytes.to_vec(),
        };
        assert!(disguised(&asset("a.png", "image/png", b"<html><script>x</script></html>")).is_some());
        assert!(disguised(&asset("a.png", "image/png", b"\x89PNG\r\n\x1a\nrest")).is_none());
    }

    #[test]
    fn file_names_come_from_titles() {
        assert_eq!(file_stem("Safety 101"), "Safety-101");
        assert_eq!(file_stem("日本語"), "course");
    }
}
