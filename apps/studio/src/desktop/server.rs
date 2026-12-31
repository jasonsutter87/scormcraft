//! The SCORMCraft server, running inside the Mac app.
//!
//! Requests never touch the network: each goes straight to the server's
//! router on its own runtime. The app keeps the session cookie the server
//! hands out, in the data folder (readable by the user only), so a
//! signed-in author stays signed in between launches.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::Router;
use http_body_util::BodyExt;
use scormcraft_api::SESSION_COOKIE;
use scormcraft_server::{app, AppState, Config, MailConfig};
use scormcraft_store::{Database, LocalBlobStore};
use tower::ServiceExt;

use crate::http::{Req, Resp};

struct Embedded {
    router: Router,
    runtime: tokio::runtime::Runtime,
    data: PathBuf,
    session: Mutex<Option<String>>,
    /// The embedded server's state, for what the app does in-process rather
    /// than over a request (the local profile, review files).
    state: AppState,
}

static SERVER: OnceLock<Embedded> = OnceLock::new();

/// Where the app keeps its database, media and session: `SCORMCRAFT_DATA_DIR`,
/// else the system's place for app data: `~/Library/Application Support/SCORMCraft`
/// on a Mac, `%APPDATA%\SCORMCraft` on Windows, `$XDG_DATA_HOME/scormcraft` (or
/// `~/.local/share/scormcraft`) on Linux.
pub fn data_dir() -> PathBuf {
    let var = |k: &str| std::env::var_os(k).filter(|d| !d.is_empty()).map(PathBuf::from);
    if let Some(d) = var("SCORMCRAFT_DATA_DIR") {
        return d;
    }
    let home = || var("HOME").unwrap_or_else(|| ".".into());
    if cfg!(target_os = "windows") {
        var("APPDATA").unwrap_or_else(home).join("SCORMCraft")
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support/SCORMCraft")
    } else {
        var("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share")).join("scormcraft")
    }
}

/// The data folder the app used under its old name, Podium: the same place
/// as [`data_dir`], with the old folder name. `None` when `SCORMCRAFT_DATA_DIR`
/// is set, because that folder is the user's own choice.
fn legacy_data_dir() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|d| !d.is_empty()).map(PathBuf::from);
    if var("SCORMCRAFT_DATA_DIR").is_some() {
        return None;
    }
    let home = || var("HOME").unwrap_or_else(|| ".".into());
    Some(if cfg!(target_os = "windows") {
        var("APPDATA").unwrap_or_else(home).join("Podium")
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support/Podium")
    } else {
        var("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share")).join("podium")
    })
}

/// On the first launch after the rename, move the Podium data folder to the
/// new name and its `podium.db` to `scormcraft.db` (with the SQLite
/// side files). Nothing is touched when the new folder or database already
/// exists, and a failed move leaves the old data where it was.
fn migrate_legacy_data(data: &Path) {
    if let Some(old) = legacy_data_dir() {
        if old.is_dir() && !data.exists() {
            if let Err(e) = std::fs::rename(&old, data) {
                eprintln!("could not move {} to {}: {e}", old.display(), data.display());
            }
        }
    }
    rename_legacy_db(data);
}

/// Rename `podium.db` and its SQLite side files to `scormcraft.db…`. The
/// decision is made once, before anything moves, so the side files travel
/// with the database: `-wal` can hold committed changes not yet written back
/// into the main file, and leaving it behind would hide them. The database
/// itself moves last.
fn rename_legacy_db(data: &Path) {
    if !data.join("podium.db").is_file() || data.join("scormcraft.db").exists() {
        return;
    }
    for suffix in ["-wal", "-shm", "-journal", ""] {
        let (old, new) = (data.join(format!("podium.db{suffix}")), data.join(format!("scormcraft.db{suffix}")));
        if old.is_file() && !new.exists() {
            if let Err(e) = std::fs::rename(&old, &new) {
                eprintln!("could not rename {} to {}: {e}", old.display(), new.display());
            }
        }
    }
}

#[cfg(test)]
mod legacy_db_tests {
    use super::rename_legacy_db;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("scormcraft-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn side_files_move_with_the_database() {
        let dir = temp("migrate");
        for f in ["podium.db", "podium.db-wal", "podium.db-shm"] {
            std::fs::write(dir.join(f), f).unwrap();
        }
        rename_legacy_db(&dir);
        for (f, body) in [("scormcraft.db", "podium.db"), ("scormcraft.db-wal", "podium.db-wal"), ("scormcraft.db-shm", "podium.db-shm")] {
            assert_eq!(std::fs::read_to_string(dir.join(f)).unwrap(), body, "{f}");
        }
        assert!(!dir.join("podium.db-wal").exists(), "the WAL must not be left behind");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_moves_when_the_new_database_exists() {
        let dir = temp("migrate-keep");
        for f in ["podium.db", "podium.db-wal", "scormcraft.db"] {
            std::fs::write(dir.join(f), f).unwrap();
        }
        rename_legacy_db(&dir);
        assert!(dir.join("podium.db-wal").exists());
        assert_eq!(std::fs::read_to_string(dir.join("scormcraft.db")).unwrap(), "scormcraft.db");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The first of `candidates` that exists, for the speech model and the
/// player that exports ship: beside the app when packaged, else in the
/// source tree when run from it.
fn found(env: &str, candidates: &[PathBuf]) -> Option<PathBuf> {
    if let Some(d) = std::env::var_os(env).filter(|d| !d.is_empty()) {
        return Some(d.into());
    }
    candidates.iter().find(|p| p.exists()).cloned()
}

/// The web player built into the program (see build.rs).
mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded_player.rs"));
}

/// The built-in player, unpacked into `data` once per build: for a Windows
/// or Linux package, which carries no player files of its own.
fn unpacked_player(data: &Path) -> Option<PathBuf> {
    if embedded::FILES.is_empty() {
        return None;
    }
    // The file names carry content hashes, so they name this build's player.
    let stamp = embedded::FILES.iter().fold(0u64, |h, (name, bytes)| {
        name.bytes().chain(bytes.len().to_le_bytes()).fold(h, |h, b| h.rotate_left(5) ^ u64::from(b).wrapping_mul(0x100000001b3))
    });
    let dir = data.join("player").join(format!("{}-{stamp:016x}", env!("CARGO_PKG_VERSION")));
    if dir.join("index.html").is_file() {
        return Some(dir);
    }
    let tmp = dir.with_extension("partial");
    let _ = std::fs::remove_dir_all(&tmp);
    for (name, bytes) in embedded::FILES {
        let path = tmp.join(name);
        std::fs::create_dir_all(path.parent()?).ok()?;
        std::fs::write(&path, bytes).ok()?;
    }
    std::fs::rename(&tmp, &dir).ok()?;
    Some(dir)
}

fn resources() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
        // SCORMCraft.app/Contents/MacOS/scormcraft-studio -> Contents/Resources
        if let Some(contents) = dir.parent() {
            roots.push(contents.join("Resources"));
            // A Linux package: /usr/bin/scormcraft-studio -> /usr/lib/scormcraft-studio
            roots.push(contents.join("lib/scormcraft-studio"));
        }
        // A Windows install keeps its resources beside the program.
        roots.push(dir.to_path_buf());
    }
    roots.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
    roots
}

/// The speech model's folder: one set by hand or packed with the app, else
/// where a download goes.
pub fn voices_dir() -> PathBuf {
    found("SCORMCRAFT_KOKORO_DIR", &resources().iter().map(|r| r.join("models/kokoro")).collect::<Vec<_>>()).unwrap_or_else(super::voices::dir)
}

/// The same for the models that make subtitles from a recording.
fn listener_dir() -> PathBuf {
    found("SCORMCRAFT_WHISPER_DIR", &[]).unwrap_or_else(super::listener::dir)
}

/// Start the server: open (or create) the database and media folder.
pub fn start() -> Result<(), String> {
    let data = data_dir();
    migrate_legacy_data(&data);
    // Owner-only: the folder 0700, the database, session and media files 0600 (also for installs made before).
    super::private::create_dir(&data.join("media")).map_err(|e| format!("{}: {e}", data.display()))?;
    let ours = super::private::tighten(&data) == super::private::Outcome::Tightened;
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().thread_name("scormcraft-server").build().map_err(|e| e.to_string())?;
    let db_url = std::env::var("SCORMCRAFT_DB").unwrap_or_else(|_| data.join("scormcraft.db").display().to_string());
    if std::env::var_os("SCORMCRAFT_DB").is_none() {
        super::private::create_file(&data.join("scormcraft.db"));
    }
    let db = runtime.block_on(Database::open(&db_url, None)).map_err(|e| format!("database {db_url}: {e}"))?;
    let roots = resources();
    let pick = |env: &str, rel: &str| found(env, &roots.iter().map(|r| r.join(rel)).collect::<Vec<_>>());
    let public_url = std::env::var("SCORMCRAFT_PUBLIC_URL").unwrap_or_default().trim_end_matches('/').to_owned();
    let config = Config {
        // Nothing travels over a network, so there is no HTTPS to require.
        secure_cookies: false,
        // Where the voices are, or will be once they are downloaded.
        kokoro_dir: Some(voices_dir()),
        whisper_dir: Some(listener_dir()),
        player_dir: pick("SCORMCRAFT_PLAYER_DIR", "player")
            .or_else(|| pick("SCORMCRAFT_PLAYER_DIR", "target/dx/scormcraft-player-web/release/web/public"))
            .or_else(|| unpacked_player(&data)),
        desktop: true,
        // One person's own memory and disk: a big Storyline file (video-heavy
        // courses run to hundreds of MB) imports up to the importers' ceiling.
        max_import_bytes: 1024 * 1024 * 1024,
        limits: scormcraft_server::Limits { import_time: std::time::Duration::from_secs(600), ..Default::default() },
        public_url: public_url.clone(),
        mail: MailConfig::Off,
        // One person, one computer: the session doesn't lapse.
        session_ttl: scormcraft_server::local_session_ttl(),
        // Old revisions are pruned here too, so a long editing session
        // doesn't grow the database without bound. The same two settings as
        // the server's (`SCORMCRAFT_REVISIONS_KEEP`, `SCORMCRAFT_REVISIONS_DAILY_DAYS`).
        retention: scormcraft_server::RetentionPolicy::from_env().unwrap_or_else(|e| {
            eprintln!("scormcraft: {e}; using the defaults");
            scormcraft_server::RetentionPolicy::default()
        }),
        ..Config::default()
    };
    if config.player_dir.is_none() {
        eprintln!("scormcraft: no course player found (set SCORMCRAFT_PLAYER_DIR, or build it: cd apps/player-web && dx build --platform web --profile player); export is unavailable");
    }
    // SQLite's -wal and -shm files exist now; make sure they are private too.
    if ours {
        super::private::tighten(&data);
    }
    let blobs = Arc::new(LocalBlobStore::owner_only(data.join("media")));
    let state = AppState::new(db, blobs, config);
    let router = app(state.clone());
    {
        // Housekeeping now and then: old revisions and expired sessions.
        let _in_runtime = runtime.enter();
        state.spawn_maintenance();
    }
    let session = std::fs::read_to_string(data.join("session")).ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    let embedded = Embedded { router, runtime, data, session: Mutex::new(session), state };
    // No sign-in on the desktop: the one local profile is signed in here,
    // in-process, before the window opens.
    sign_in_locally(&embedded)?;
    SERVER.set(embedded).map_err(|_| "the server is already running".to_owned())
}

/// Find or make the local profile and keep a session for it (see
/// `scormcraft_server::ensure_profile`).
fn sign_in_locally(s: &Embedded) -> Result<(), String> {
    let existing = s.session.lock().ok().and_then(|t| t.clone());
    let profile = s
        .runtime
        .block_on(scormcraft_server::ensure_profile(&s.state.db, scormcraft_server::local_session_ttl(), existing.as_deref()))
        .map_err(|e| e.to_string())?;
    if profile.created {
        eprintln!("SCORMCraft: made the local profile on this computer.");
    }
    if profile.picked_among > 1 {
        eprintln!(
            "SCORMCraft: this database has {} users; using {} (the most recently active owner). The others are untouched.",
            profile.picked_among, profile.user.email
        );
    }
    if let Some(token) = profile.new_token {
        if let Ok(mut t) = s.session.lock() {
            *t = Some(token.clone());
        }
        write_private(&s.data.join("session"), &token);
    }
    Ok(())
}

/// Send `req` to the server and wait for its answer. If the session was
/// lost (the session file deleted, the database edited) the local profile is
/// signed in again and the request retried once.
pub async fn send(req: Req) -> Result<Resp, String> {
    let s = SERVER.get().ok_or("the server isn't running")?;
    let first = dispatch(s, req.clone()).await?;
    if first.status != 401 || req.path.starts_with("/api/v1/review/") {
        return Ok(first);
    }
    if sign_in_locally(s).is_err() {
        return Ok(first);
    }
    dispatch(s, req).await
}

async fn dispatch(s: &Embedded, req: Req) -> Result<Resp, String> {
    let mut b = axum::http::Request::builder().method(req.method).uri(&req.path);
    for (k, v) in &req.headers {
        b = b.header(*k, v);
    }
    if let Some(token) = s.session.lock().ok().and_then(|t| t.clone()) {
        b = b.header("cookie", format!("{SESSION_COOKIE}={token}"));
    }
    let mut request = b.body(Body::from(req.body.unwrap_or_default())).map_err(|e| e.to_string())?;
    request.extensions_mut().insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))));
    let router = s.router.clone();
    let answer = s
        .runtime
        .spawn(async move {
            let res = match router.oneshot(request).await {
                Ok(res) => res,
                Err(never) => match never {},
            };
            let (parts, body) = res.into_parts();
            let bytes = body.collect().await.map_err(|e| e.to_string())?.to_bytes().to_vec();
            Ok::<_, String>((parts, bytes))
        })
        .await
        .map_err(|e| e.to_string())??;
    let (parts, body) = answer;
    for cookie in parts.headers.get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()) {
        keep_session(s, cookie);
    }
    let headers = parts.headers.iter().filter_map(|(k, v)| Some((k.as_str().to_owned(), v.to_str().ok()?.to_owned()))).collect();
    Ok(Resp { status: parts.status.as_u16(), headers, body })
}

/// The server's runtime and data folder, for the AI-assistant connection
/// (`super::bridge`), which listens on this runtime.
pub(crate) fn runtime_and_data() -> Option<(tokio::runtime::Handle, PathBuf)> {
    SERVER.get().map(|s| (s.runtime.handle().clone(), s.data.clone()))
}

/// Answer a request that came over the AI-assistant connection, already
/// checked by `super::bridge`, as the local profile: whatever cookie or
/// credentials it carried are replaced by the app's own session.
pub(crate) async fn forward(mut request: axum::http::Request<Body>) -> axum::response::Response {
    use axum::response::IntoResponse;
    let Some(s) = SERVER.get() else {
        return (axum::http::StatusCode::SERVICE_UNAVAILABLE, "SCORMCraft is starting").into_response();
    };
    let headers = request.headers_mut();
    headers.remove(axum::http::header::COOKIE);
    headers.remove(axum::http::header::AUTHORIZATION);
    if let Some(token) = s.session.lock().ok().and_then(|t| t.clone()) {
        if let Ok(v) = axum::http::HeaderValue::from_str(&format!("{SESSION_COOKIE}={token}")) {
            headers.insert(axum::http::header::COOKIE, v);
        }
    }
    // The bridge checked the token, which is what the CSRF header stands for
    // on the studio's own requests: a web page can't have sent this one.
    request.headers_mut().insert(scormcraft_api::CSRF_HEADER, axum::http::HeaderValue::from_static("1"));
    request.extensions_mut().insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))));
    match s.router.clone().oneshot(request).await {
        Ok(mut res) => {
            // The session is the app's; the assistant never sees it.
            res.headers_mut().remove(axum::http::header::SET_COOKIE);
            res
        }
        Err(never) => match never {},
    }
}

/// A review copy of the course as saved, made in-process.
pub async fn review_copy(tenant: scormcraft_core::Id, course: scormcraft_core::Id) -> Result<scormcraft_server::ReviewCopyFiles, String> {
    let s = SERVER.get().ok_or("the server isn't running")?;
    let state = s.state.clone();
    s.runtime.spawn(async move { scormcraft_server::review_copy(&state, &tenant, &course).await }).await.map_err(|e| e.to_string())?
}

/// A review document (PDF or Word) of the course as saved, made in-process.
/// Returns a file name and the document. Slide pictures are drawn by a
/// browser on this computer, which takes a while, so this runs off the
/// window's thread.
pub async fn review_document(
    tenant: scormcraft_core::Id,
    course: scormcraft_core::Id,
    parts: scormcraft_cli::review_doc::Parts,
    language: Option<String>,
    format: scormcraft_cli::review_doc::Format,
) -> Result<(String, scormcraft_cli::review_doc::Made), String> {
    use scormcraft_cli::review_doc;
    let s = SERVER.get().ok_or("the server isn't running")?;
    let state = s.state.clone();
    s.runtime
        .spawn(async move {
            let want = |src: &scormcraft_core::MediaSrc| parts.pictures && scormcraft_cli::picture::drawn_media(src);
            let saved = scormcraft_server::saved_course(&state, &tenant, &course, want).await?;
            let made = tokio::task::spawn_blocking(move || review_doc::make(&saved.course, &saved.media, &parts, language.as_deref(), format).map(|m| (saved.name, m)))
                .await
                .map_err(|e| e.to_string())??;
            Ok((format!("{}.{}", made.0, format.extension()), made.1))
        })
        .await
        .map_err(|e| e.to_string())?
}

/// How far a video is, and the way to stop it: shared by the window and the
/// thread that makes it.
#[derive(Clone, Default)]
pub struct VideoJob(Arc<VideoState>);

#[derive(Default)]
struct VideoState {
    percent: std::sync::atomic::AtomicU32,
    stop: std::sync::atomic::AtomicBool,
}

impl VideoJob {
    pub fn percent(&self) -> u32 {
        self.0.percent.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn stop(&self) {
        self.0.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// A video of the course as saved, made in-process and written to `out`. A
/// browser on this computer plays the course, which takes minutes for a long
/// one, so this runs off the window's thread.
pub async fn course_video(tenant: scormcraft_core::Id, course: scormcraft_core::Id, options: scormcraft_cli::video::Options, out: PathBuf, job: VideoJob) -> Result<scormcraft_cli::video::Made, String> {
    use std::sync::atomic::Ordering::Relaxed;
    let s = SERVER.get().ok_or("the server isn't running")?;
    let state = s.state.clone();
    s.runtime
        .spawn(async move {
            let player = state.config.player_dir.clone().ok_or("this copy of SCORMCraft is missing its course player. Download SCORMCraft again from tryscormcraft.com")?;
            let saved = scormcraft_server::saved_course(&state, &tenant, &course, |_| true).await?;
            tokio::task::spawn_blocking(move || {
                let player = scormcraft_cli::folder::read_player(&player)?;
                scormcraft_cli::video::make(&saved.course, saved.media, &player, &options, &out, &mut |p| {
                    job.0.percent.store((p.done * 100.0) as u32, Relaxed);
                    !job.0.stop.load(Relaxed)
                })
            })
            .await
            .map_err(|e| e.to_string())?
        })
        .await
        .map_err(|e| e.to_string())?
}

/// Import a reviewer's comments file into the course, in-process.
pub async fn import_review(tenant: scormcraft_core::Id, course: scormcraft_core::Id, bytes: Vec<u8>) -> Result<scormcraft_server::ImportReport, String> {
    use scormcraft_store::UserStore;
    let s = SERVER.get().ok_or("the server isn't running")?;
    let state = s.state.clone();
    let token = s.session.lock().ok().and_then(|t| t.clone()).ok_or("no local profile")?;
    s.runtime
        .spawn(async move {
            let actor = state.db.session_user(&scormcraft_auth::token_hash(&token)).await.map_err(|e| e.to_string())?;
            scormcraft_server::import_review_file(&state, &tenant, &course, &actor, &bytes).await
        })
        .await
        .map_err(|e| e.to_string())?
}

/// Write a review copy's files into a new folder `name` inside `parent`
/// (`name-2`, `name-3`… if it exists); the folder made.
pub fn write_folder(parent: &Path, name: &str, files: &[(String, Vec<u8>)]) -> Result<PathBuf, String> {
    let mut dir = parent.join(name);
    let mut n = 2;
    while dir.exists() {
        dir = parent.join(format!("{name}-{n}"));
        n += 1;
    }
    for (path, bytes) in files {
        let rel = Path::new(path);
        if rel.is_absolute() || rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
            return Err(format!("unsafe path in the review copy: {path}"));
        }
        let target = dir.join(rel);
        if let Some(d) = target.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        std::fs::write(&target, bytes).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    Ok(dir)
}

/// Remember (or forget, on `Max-Age=0`) the session a `Set-Cookie` gives.
fn keep_session(s: &Embedded, cookie: &str) {
    let Some(value) = session_value(cookie) else { return };
    let path = s.data.join("session");
    if let Ok(mut t) = s.session.lock() {
        *t = value.clone();
    }
    match value {
        Some(token) => write_private(&path, &token),
        None => {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// The session token a `Set-Cookie` sets: `Some(Some(token))`, or
/// `Some(None)` when it clears it; `None` for other cookies.
fn session_value(cookie: &str) -> Option<Option<String>> {
    let (pair, attrs) = cookie.split_once(';').unwrap_or((cookie, ""));
    let value = pair.trim().strip_prefix(SESSION_COOKIE)?.strip_prefix('=')?;
    let cleared = value.is_empty() || attrs.split(';').any(|a| a.trim().eq_ignore_ascii_case("max-age=0"));
    Some((!cleared).then(|| value.to_owned()))
}

fn write_private(path: &Path, text: &str) {
    use std::io::Write;
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    o.mode(0o600);
    if let Ok(mut f) = o.open(path) {
        let _ = f.write_all(text.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_session_cookie_is_kept_and_cleared() {
        assert_eq!(session_value("scormcraft_session=abc; HttpOnly; Path=/; Max-Age=3600"), Some(Some("abc".into())));
        assert_eq!(session_value("scormcraft_session=; Max-Age=0"), Some(None));
        assert_eq!(session_value("scormcraft_session=abc; Max-Age=0"), Some(None));
        assert_eq!(session_value("other=1"), None);
    }

    #[test]
    fn the_built_in_player_unpacks_once_per_build() {
        if embedded::FILES.is_empty() {
            return; // built without a player to embed
        }
        let data = std::env::temp_dir().join(format!("scormcraft-player-test-{}", std::process::id()));
        let dir = unpacked_player(&data).expect("unpacked");
        assert!(dir.join("index.html").is_file());
        // Again: the same folder, already there.
        assert_eq!(unpacked_player(&data), Some(dir));
        std::fs::remove_dir_all(data).unwrap();
    }
}
