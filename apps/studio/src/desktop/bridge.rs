//! A connection for AI assistants on this computer: `SCORMCraft mcp` (see
//! `scormcraft_cli::mcp`) talks to the courses in this app through it.
//!
//! Off until the author turns it on (AI assistants… in the course library's
//! menu or File > Settings). While on, the app listens on 127.0.0.1 only, at a
//! port the system picks, and writes the port and a fresh random token to
//! `mcp-bridge.json` in the data folder, readable by this user only. A
//! request is answered only if it:
//!
//! - carries that token (`Authorization: Bearer …`);
//! - names this address as its `Host`, so a web page can't reach it through
//!   a DNS name pointed at 127.0.0.1;
//! - comes from no web page: anything with `Origin` or `Sec-Fetch-*` headers,
//!   which browsers add, is refused;
//! - is for a course, its media, themes, voiceover or checking: accounts,
//!   members, invitations, review links and deleting courses are refused.
//!
//! Requests then go to the app's own server as the local profile, with the
//! same checks and limits as the studio's. The token changes each time the
//! connection starts, and the file is removed when it stops.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use http_body_util::BodyExt;
use scormcraft_core::Id;

use crate::i18n::tr;
use crate::trf;

/// The setting, in the data folder.
const SETTING_FILE: &str = "ai-assistants.json";
/// Where an assistant finds the connection, in the data folder.
pub const BRIDGE_FILE: &str = "mcp-bridge.json";
/// Largest response body read to learn a saved course's revision.
const MAX_SNIFF: usize = 64 * 1024 * 1024;

struct Running {
    task: tokio::task::JoinHandle<()>,
    file: PathBuf,
    token: String,
}

/// Limits on the listener. Only this computer connects, and one assistant
/// at a time, so they are tight: a program holding connections open without
/// sending anything is cut off before it can tie up the app.
const SERVE: scormcraft_server::ServeConfig = scormcraft_server::ServeConfig {
    header_timeout: std::time::Duration::from_secs(2),
    max_connections: 16,
    write_timeout: std::time::Duration::from_secs(30),
    min_body_rate: 1024,
    body_grace: std::time::Duration::from_secs(10),
    max_connections_per_ip: 0,
};

/// Header an assistant sends with a random value; the answer carries
/// [`PROOF_HEADER`], showing this is the app that wrote the token.
const NONCE_HEADER: &str = "x-scormcraft-nonce";
const PROOF_HEADER: &str = "x-scormcraft-proof";

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

/// Courses an assistant saved, and the revision it saved: the editor
/// reloads or flags a conflict when it sees one newer than its own.
static CHANGED: Mutex<Option<HashMap<Id, u64>>> = Mutex::new(None);

/// The newest revision of `course` an assistant saved, if any.
pub fn external_revision(course: &Id) -> Option<u64> {
    CHANGED.lock().ok()?.as_ref()?.get(course).copied()
}

fn note_change(course: Id, revision: u64) {
    if let Ok(mut m) = CHANGED.lock() {
        let m = m.get_or_insert_with(HashMap::new);
        let e = m.entry(course).or_insert(0);
        *e = (*e).max(revision);
    }
}

/// Whether the author has turned the connection on.
pub fn enabled() -> bool {
    let Some(dir) = super::server::runtime_and_data().map(|(_, d)| d) else { return false };
    std::fs::read(dir.join(SETTING_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v.get("enabled")?.as_bool())
        .unwrap_or(false)
}

/// Turn the connection on or off, and remember the choice.
pub fn set_enabled(on: bool) -> Result<(), String> {
    let (_, dir) = super::server::runtime_and_data().ok_or(tr("the server isn't running"))?;
    let tmp = dir.join(format!("{SETTING_FILE}.tmp"));
    std::fs::write(&tmp, serde_json::json!({ "enabled": on }).to_string()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(SETTING_FILE)).map_err(|e| e.to_string())?;
    if on {
        start()
    } else {
        stop();
        Ok(())
    }
}

/// Start the connection if the author turned it on (at launch).
pub fn start_if_enabled() {
    if enabled() {
        if let Err(e) = start() {
            eprintln!("SCORMCraft: couldn't start the AI-assistant connection: {e}");
        }
    } else if let Some((_, dir)) = super::server::runtime_and_data() {
        // Left by a run that didn't stop cleanly.
        let _ = std::fs::remove_file(dir.join(BRIDGE_FILE));
    }
}

/// Stop listening and remove the connection file.
pub fn stop() {
    if let Some(r) = RUNNING.lock().ok().and_then(|mut r| r.take()) {
        r.task.abort();
        remove_if_ours(&r.file, &r.token);
    }
}

/// Remove the connection file only if it holds `token`: another copy of the
/// app on the same data folder may have written its own since.
fn remove_if_ours(file: &Path, token: &str) {
    let theirs = std::fs::read(file).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).and_then(|v| v.get("token")?.as_str().map(str::to_owned));
    if theirs.as_deref() == Some(token) {
        let _ = std::fs::remove_file(file);
    }
}

fn start() -> Result<(), String> {
    let mut running = RUNNING.lock().map_err(|e| e.to_string())?;
    if running.is_some() {
        return Ok(());
    }
    let (rt, dir) = super::server::runtime_and_data().ok_or(tr("the server isn't running"))?;
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|e| trf!("listening on 127.0.0.1: {reason}", reason = e))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let token = scormcraft_auth::new_session_token();
    let expected = scormcraft_auth::token_hash(&token);
    let file = dir.join(BRIDGE_FILE);
    write_owner_only(
        &file,
        &serde_json::json!({ "port": port, "token": token, "pid": std::process::id(), "version": env!("CARGO_PKG_VERSION") }).to_string(),
    )
    .map_err(|e| format!("{}: {e}", file.display()))?;

    let listener = {
        let _in = rt.enter();
        tokio::net::TcpListener::from_std(listener).map_err(|e| e.to_string())?
    };
    let secret = token.clone();
    let app = axum::Router::new().fallback(move |req: Request<Body>| {
        let (expected, secret) = (expected.clone(), secret.clone());
        async move { handle(req, port, &expected, &secret).await }
    });
    let task = rt.spawn(async move {
        if let Err(e) = scormcraft_server::serve(listener, app, SERVE).await {
            eprintln!("SCORMCraft: the AI-assistant connection stopped: {e}");
        }
    });
    *running = Some(Running { task, file, token });
    Ok(())
}

/// Write `text` to a new file only this user can read, replacing any old one.
fn write_owner_only(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let _ = std::fs::remove_file(path);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)?.write_all(text.as_bytes())
}

fn refuse(status: StatusCode, why: &'static str) -> Response {
    (status, axum::Json(serde_json::json!({ "error": "refused", "message": why }))).into_response()
}

/// Is this request one the connection may make?
pub(crate) fn allowed(method: &Method, path: &str) -> bool {
    let api = scormcraft_api::API_PREFIX;
    let Some(rest) = path.strip_prefix(api) else { return false };
    if path.contains("..") || path.contains("//") {
        return false;
    }
    match rest {
        "/me" => return method == Method::GET,
        "/openapi.json" => return method == Method::GET,
        "/validate" => return method == Method::POST,
        _ => {}
    }
    let Some(rest) = rest.strip_prefix("/tenants/") else { return false };
    let mut parts = rest.splitn(2, '/');
    let (_tenant, rest) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let seg: Vec<&str> = rest.split('/').collect();
    match seg.as_slice() {
        ["courses"] => method == Method::GET || method == Method::POST,
        // Reading and saving a course; deleting one is left to the author.
        ["courses", _] => method == Method::GET || method == Method::PUT,
        ["courses", _, "export" | "revisions" | "slides" | "comments"] => method == Method::GET,
        ["courses", _, "revisions", _] => method == Method::GET,
        ["import"] => method == Method::POST,
        ["assets"] => method == Method::GET || method == Method::POST,
        ["assets", "usage"] => method == Method::GET,
        ["assets", _] => method == Method::GET,
        ["assets", _, "content"] => method == Method::GET,
        ["media", _] => method == Method::GET,
        ["themes"] => method == Method::GET || method == Method::POST,
        ["themes", _] => method == Method::GET,
        ["voiceover", "voices"] => method == Method::GET,
        ["voiceover", "generate"] => method == Method::POST,
        _ => false,
    }
}

async fn handle(req: Request<Body>, port: u16, expected: &str, token: &str) -> Response {
    let h = req.headers();
    let host_ok = h.get(header::HOST).and_then(|v| v.to_str().ok()).is_some_and(|v| v == format!("127.0.0.1:{port}") || v == format!("localhost:{port}"));
    if !host_ok {
        return refuse(StatusCode::MISDIRECTED_REQUEST, "this connection only answers 127.0.0.1");
    }
    if h.contains_key(header::ORIGIN) || h.keys().any(|k| k.as_str().starts_with("sec-fetch-")) {
        return refuse(StatusCode::FORBIDDEN, "web pages can't use this connection");
    }
    let given = h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "));
    if !given.is_some_and(|t| scormcraft_auth::token_hash(t) == expected) {
        return refuse(StatusCode::UNAUTHORIZED, "a valid token is required (see mcp-bridge.json)");
    }
    let (method, path) = (req.method().clone(), req.uri().path().to_owned());
    if !allowed(&method, &path) {
        return refuse(StatusCode::FORBIDDEN, "AI assistants can't do that in SCORMCraft");
    }
    let nonce = h.get(NONCE_HEADER).and_then(|v| v.to_str().ok()).filter(|n| n.len() <= 128).map(str::to_owned);
    let mut res = super::server::forward(req).await;
    if let Some(n) = nonce {
        if let Ok(v) = axum::http::HeaderValue::from_str(&scormcraft_cli::app::proof(token, &n)) {
            res.headers_mut().insert(PROOF_HEADER, v);
        }
    }
    let saves = (method == Method::PUT && path.contains("/courses/")) || (method == Method::POST && (path.ends_with("/courses") || path.ends_with("/import")));
    if !saves || !res.status().is_success() {
        return res;
    }
    // Note the saved revision, so an open editor can catch up.
    let (parts, body) = res.into_parts();
    let bytes = match http_body_util::Limited::new(body, MAX_SNIFF).collect().await {
        Ok(b) => b.to_bytes(),
        Err(_) => return refuse(StatusCode::INTERNAL_SERVER_ERROR, "the answer was too large"),
    };
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) {
        let rec = v.get("course").filter(|c| c.get("revision").is_some()).unwrap_or(&v);
        if let (Some(id), Some(rev)) = (rec.get("id").and_then(|x| x.as_str()), rec.get("revision").and_then(|x| x.as_u64())) {
            if let Ok(id) = Id::try_from(id) {
                note_change(id, rev);
            }
        }
    }
    Response::from_parts(parts, Body::from(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(rest: &str) -> String {
        format!("{}/tenants/7b4c2f9e-1d2a-4b3c-9e8f-0a1b2c3d4e5f/{rest}", scormcraft_api::API_PREFIX)
    }

    #[test]
    fn only_our_own_connection_file_is_removed() {
        let d = std::env::temp_dir().join(format!("scormcraft-bridge-file-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join(BRIDGE_FILE);
        std::fs::write(&f, r#"{"port":1,"token":"theirs"}"#).unwrap();
        remove_if_ours(&f, "mine");
        assert!(f.exists(), "another copy of the app wrote it");
        remove_if_ours(&f, "theirs");
        assert!(!f.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_course_work_is_allowed() {
        let api = scormcraft_api::API_PREFIX;
        for (m, p) in [
            (Method::GET, format!("{api}/me")),
            (Method::GET, t("courses")),
            (Method::POST, t("courses")),
            (Method::GET, t("courses/abc")),
            (Method::PUT, t("courses/abc")),
            (Method::GET, t("courses/abc/export")),
            (Method::POST, t("import")),
            (Method::POST, t("assets")),
            (Method::GET, t("media/x.png")),
            (Method::POST, t("themes")),
            (Method::POST, t("voiceover/generate")),
            (Method::POST, format!("{api}/validate")),
        ] {
            assert!(allowed(&m, &p), "{m} {p}");
        }
        for (m, p) in [
            (Method::DELETE, t("courses/abc")),
            (Method::DELETE, t("assets/abc")),
            (Method::DELETE, t("themes/abc")),
            (Method::GET, t("members")),
            (Method::POST, t("members")),
            (Method::POST, t("invitations/cancel")),
            (Method::POST, t("courses/abc/review-links")),
            (Method::POST, t("courses/abc/comments")),
            (Method::POST, format!("{api}/auth/login")),
            (Method::POST, format!("{api}/me/password")),
            (Method::PATCH, format!("{api}/me")),
            (Method::GET, format!("{api}/review/tok")),
            (Method::GET, "/healthz".to_owned()),
            (Method::GET, t("courses/../members")),
            (Method::GET, "/anything".to_owned()),
        ] {
            assert!(!allowed(&m, &p), "{m} {p} must be refused");
        }
    }
}

/// The whole path, headless: the app's server in a scratch data folder, the
/// connection turned on, and `scormcraft mcp`'s own JSON-RPC handler working
/// on the app's courses through it. No window, no real data.
#[cfg(test)]
mod end_to_end {
    use serde_json::{json, Value};

    fn tool(name: &str, args: Value) -> (bool, String) {
        let msg = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
        let r = scormcraft_cli::mcp::handle(&msg.to_string()).expect("a reply");
        let res = &r["result"];
        assert!(res.is_object(), "{name}: {r}");
        (res["isError"].as_bool().unwrap(), res["content"][0]["text"].as_str().unwrap().to_owned())
    }

    fn ok(name: &str, args: Value) -> String {
        let (err, text) = tool(name, args);
        assert!(!err, "{name}: {text}");
        text
    }

    /// A raw request to the connection, for what the MCP never sends.
    fn raw(port: u16, method: &str, path: &str, headers: &[(&str, &str)]) -> u16 {
        let agent: ureq::Agent = ureq::Agent::config_builder().proxy(None).http_status_as_error(false).build().into();
        let url = format!("http://127.0.0.1:{port}{path}");
        let mut req = match method {
            "DELETE" => agent.delete(&url),
            _ => agent.get(&url),
        };
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        req.call().map(|r| r.status().as_u16()).unwrap_or(0)
    }

    #[test]
    fn an_assistant_builds_a_course_in_the_app() {
        let data = std::env::temp_dir().join(format!("scormcraft-bridge-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        // SAFETY: set before anything else in this test process reads them.
        // A proxy in the environment must not see the token: the MCP goes
        // straight to 127.0.0.1, so this dead proxy changes nothing.
        unsafe {
            std::env::set_var("SCORMCRAFT_DATA_DIR", &data);
            std::env::set_var("HTTP_PROXY", "http://127.0.0.1:9");
            std::env::set_var("ALL_PROXY", "http://127.0.0.1:9");
        }
        super::super::server::start().unwrap();

        // Off: nothing listens, and the MCP says how to turn it on.
        assert!(!super::enabled());
        let (err, text) = tool("app_courses", json!({}));
        assert!(err && text.contains("AI assistants"), "{text}");

        super::set_enabled(true).unwrap();
        let file = data.join(super::BRIDGE_FILE);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600, "only this user may read the token");
        }
        let bridge: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let port = bridge["port"].as_u64().unwrap() as u16;
        let token = bridge["token"].as_str().unwrap().to_owned();
        let bearer = format!("Bearer {token}");
        let me = format!("{}/me", scormcraft_api::API_PREFIX);

        // The checks on every request.
        assert_eq!(raw(port, "GET", &me, &[]), 401, "no token");
        assert_eq!(raw(port, "GET", &me, &[("authorization", "Bearer nope")]), 401, "wrong token");
        assert_eq!(raw(port, "GET", &me, &[("authorization", &bearer)]), 200);
        assert_eq!(raw(port, "GET", &me, &[("authorization", &bearer), ("origin", "https://evil.example")]), 403, "a web page");
        assert_eq!(raw(port, "GET", &me, &[("authorization", &bearer), ("sec-fetch-site", "cross-site")]), 403, "a web page");
        assert_eq!(raw(port, "GET", &me, &[("authorization", &bearer), ("host", "evil.example")]), 421, "DNS rebinding");

        // Build a course in the app, as an assistant would.
        let created = ok("course_create", json!({ "path": "app:", "title": "Fire Safety Basics" }));
        let id = created.split("app:").nth(1).unwrap().split_whitespace().next().unwrap().to_owned();
        let path = format!("app:{id}");
        assert!(ok("app_courses", json!({})).contains("Fire Safety Basics"));
        ok("slide_add", json!({ "path": path, "design": "steps", "title": "If you discover a fire",
            "items": [{ "title": "Raise the alarm" }, { "title": "Get out" }, { "title": "Stay out" }], "buttons": ["Next"] }));
        ok("quiz_add", json!({ "path": path, "kind": "true-false", "prompt": "Use the lift in a fire?", "correctAnswer": false }));
        let pic = data.join("logo.png");
        std::fs::write(&pic, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\0\0\0\rIDATx\x9cc\xf8\x0f\0\0\x01\x01\0\x05\x18\xd8N\0\0\0\0IEND\xaeB`\x82").unwrap();
        let src = ok("media_add", json!({ "path": path, "file": pic }));
        ok("slide_add", json!({ "path": path, "title": "Our brand", "image": { "src": src, "alt": "Logo" } }));
        assert!(ok("media_list", json!({ "path": path })).contains("used by this course"));
        let themes = ok("themes_list", json!({}));
        ok("theme_apply", json!({ "path": path, "pack": themes.split_whitespace().next().unwrap() }));
        ok("a11y_check", json!({ "path": path }));
        let outline = ok("course_inspect", json!({ "path": path }));
        assert!(outline.contains("If you discover a fire") && outline.contains("[quiz]"), "{outline}");

        // The editor would catch up: the app noted the assistant's save.
        let cid = scormcraft_core::Id::try_from(id.as_str()).unwrap();
        assert!(super::external_revision(&cid).is_some_and(|r| r >= 5), "{:?}", super::external_revision(&cid));

        // A save over a stale revision is refused, not merged.
        let target = scormcraft_cli::target::Target::at(&path).unwrap();
        let c = target.load().unwrap();
        ok("course_edit", json!({ "path": path, "ops": [{ "op": "renameScene", "id": c.scenes[0].id.to_string(), "name": "Basics" }] }));
        let err = target.save(&c).unwrap_err();
        assert!(err.contains("changed in the app"), "{err}");

        // What an assistant may not do.
        let tenant = scormcraft_cli::app::App::connect().unwrap().tenant;
        let course_url = format!("{}/tenants/{tenant}/courses/{id}", scormcraft_api::API_PREFIX);
        assert_eq!(raw(port, "DELETE", &course_url, &[("authorization", &bearer)]), 403, "deleting a course");
        let members = format!("{}/tenants/{tenant}/members", scormcraft_api::API_PREFIX);
        assert_eq!(raw(port, "GET", &members, &[("authorization", &bearer)]), 403, "members");

        // Programs that connect and send nothing are cut off, and can't
        // keep a real request out for long.
        let idle: Vec<std::net::TcpStream> = (0..40).filter_map(|_| std::net::TcpStream::connect(("127.0.0.1", port)).ok()).collect();
        let started = std::time::Instant::now();
        assert_eq!(raw(port, "GET", &me, &[("authorization", &bearer)]), 200, "a real request still gets through");
        assert!(started.elapsed() < std::time::Duration::from_secs(20), "{:?}", started.elapsed());
        let mut first = idle.into_iter().next().unwrap();
        first.set_read_timeout(Some(std::time::Duration::from_secs(10))).unwrap();
        let mut buf = [0u8; 1];
        let closed = matches!(std::io::Read::read(&mut first, &mut buf), Ok(0) | Err(_));
        assert!(closed, "an idle connection is closed");

        // Off again: the file goes and nothing answers.
        super::set_enabled(false).unwrap();
        assert!(!file.exists());
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(raw(port, "GET", &me, &[("authorization", &bearer)]), 0, "the port is closed");
        let (err, _) = tool("app_courses", json!({}));
        assert!(err);
        let _ = std::fs::remove_dir_all(&data);
    }
}
