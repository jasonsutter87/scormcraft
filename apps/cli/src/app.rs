//! The SCORMCraft app's courses, for `scormcraft mcp`: through the
//! connection the app opens for AI assistants when the author turns it on
//! (AI assistants… in the app; see the studio's `desktop::bridge`).
//!
//! The app writes `mcp-bridge.json` (its port and a random token) into its
//! data folder, readable by this user only. Requests go to 127.0.0.1 with
//! that token, and the app answers them with the same checks as its own
//! editor: a save names the revision it was based on, so nothing an author
//! saved in the meantime is overwritten.

use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

use scormcraft_core::schema::Course;
use scormcraft_core::Id;
use serde_json::Value;

/// Largest answer read from the app (an export).
const MAX_ANSWER: usize = 1024 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(600);

pub const NOT_ON: &str = "SCORMCraft isn't open with AI assistants turned on. Open the SCORMCraft app, choose AI assistants… (in the course library's … menu, or File > Settings) and turn on \"Let AI assistants edit my courses\".";

/// The app's data folder, as the app works it out (`SCORMCRAFT_DATA_DIR`,
/// else the system's place for app data).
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

pub struct App {
    base: String,
    token: String,
    agent: ureq::Agent,
    pub tenant: Id,
}

pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
    /// The app's proof that it holds the token (see [`proof`]).
    proof: Option<String>,
    /// What an export for another tool left out.
    notes: Vec<String>,
}

/// Sent with a fresh random value on connecting; the app answers with
/// [`PROOF_HEADER`].
pub const NONCE_HEADER: &str = "x-scormcraft-nonce";
pub const PROOF_HEADER: &str = "x-scormcraft-proof";

/// What the app answers to `nonce`: a hash of the token and the nonce,
/// which only a program holding the token can work out.
pub fn proof(token: &str, nonce: &str) -> String {
    scormcraft_auth::token_hash(&format!("scormcraft-bridge-proof:{token}:{nonce}"))
}

impl Answer {
    fn json(&self) -> Result<Value, String> {
        serde_json::from_slice(&self.body).map_err(|e| format!("the app's answer wasn't JSON: {e}"))
    }

    /// The app's own words for a refusal.
    fn problem(&self) -> String {
        let v: Value = serde_json::from_slice(&self.body).unwrap_or(Value::Null);
        let mut msg = v.get("message").and_then(Value::as_str).unwrap_or("the app refused").to_owned();
        if let Some(issues) = v.get("issues").and_then(Value::as_array) {
            for i in issues.iter().take(20) {
                msg.push_str(&format!("\n  {}: {}", i.get("path").and_then(Value::as_str).unwrap_or(""), i.get("message").and_then(Value::as_str).unwrap_or("")));
            }
        }
        format!("{msg} ({})", self.status)
    }
}

impl App {
    /// Connect to the running app.
    pub fn connect() -> Result<App, String> {
        let file = data_dir().join("mcp-bridge.json");
        let text = std::fs::read_to_string(&file).map_err(|_| NOT_ON.to_owned())?;
        let v: Value = serde_json::from_str(&text).map_err(|_| NOT_ON.to_owned())?;
        let port = v.get("port").and_then(Value::as_u64).filter(|p| (1..=65535).contains(p)).ok_or(NOT_ON)?;
        let token = v.get("token").and_then(Value::as_str).ok_or(NOT_ON)?.to_owned();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            // Straight to 127.0.0.1: a proxy set in the environment would see the token.
            .proxy(None)
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(TIMEOUT))
            .user_agent("scormcraft-mcp")
            .build()
            .into();
        let mut app = App { base: format!("http://127.0.0.1:{port}"), token, agent, tenant: Id::new() };
        // The app proves it holds the token before anything it says is
        // trusted: after a crash, another program could be on the old port.
        let nonce = Id::new().to_string();
        let me = app.call_with("GET", &format!("{}/me", scormcraft_api::API_PREFIX), None, None, Some(&nonce)).map_err(|_| NOT_ON.to_owned())?;
        if me.status != 200 {
            return Err(if me.status == 401 { NOT_ON.to_owned() } else { me.problem() });
        }
        if me.proof.as_deref() != Some(proof(&app.token, &nonce).as_str()) {
            return Err(format!("the program answering on port {port} isn't SCORMCraft. {NOT_ON}"));
        }
        let tenant = me.json()?.pointer("/tenants/0/id").and_then(Value::as_str).map(str::to_owned).ok_or("the app has no course library")?;
        app.tenant = Id::try_from(tenant.as_str()).map_err(|e| e.to_string())?;
        Ok(app)
    }

    fn call(&self, method: &str, path: &str, body: Option<&[u8]>, content_type: Option<&str>) -> Result<Answer, String> {
        self.call_with(method, path, body, content_type, None)
    }

    fn call_with(&self, method: &str, path: &str, body: Option<&[u8]>, content_type: Option<&str>, nonce: Option<&str>) -> Result<Answer, String> {
        let url = format!("{}{path}", self.base);
        let auth = format!("Bearer {}", self.token);
        let res = match (method, body) {
            ("GET", _) => {
                let r = self.agent.get(&url).header("authorization", &auth);
                match nonce {
                    Some(n) => r.header(NONCE_HEADER, n).call(),
                    None => r.call(),
                }
            }
            ("POST", Some(b)) => self.agent.post(&url).header("authorization", &auth).content_type(content_type.unwrap_or("application/json")).send(b),
            ("PUT", Some(b)) => self.agent.put(&url).header("authorization", &auth).content_type(content_type.unwrap_or("application/json")).send(b),
            _ => return Err(format!("{method} without a body")),
        };
        let mut res = res.map_err(|e| format!("couldn't reach the SCORMCraft app ({e}). {NOT_ON}"))?;
        let status = res.status().as_u16();
        let proof = res.headers().get(PROOF_HEADER).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let notes = res.headers().get(scormcraft_api::EXPORT_NOTES_HEADER).and_then(|v| serde_json::from_slice(v.as_bytes()).ok()).unwrap_or_default();
        let mut body = Vec::new();
        res.body_mut().as_reader().take(MAX_ANSWER as u64 + 1).read_to_end(&mut body).map_err(|e| e.to_string())?;
        if body.len() > MAX_ANSWER {
            return Err("the app's answer was too large".into());
        }
        Ok(Answer { status, body, proof, notes })
    }

    fn tenant_path(&self, rest: &str) -> String {
        format!("{}/tenants/{}/{rest}", scormcraft_api::API_PREFIX, self.tenant)
    }

    /// The courses in the library: (id, title, slides, revision).
    pub fn courses(&self) -> Result<Vec<(String, String, u64, u64)>, String> {
        let a = self.call("GET", &self.tenant_path("courses"), None, None)?;
        if a.status != 200 {
            return Err(a.problem());
        }
        let v = a.json()?;
        Ok(v.get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|c| {
                (
                    c.get("id").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    c.get("title").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    c.get("slideCount").and_then(Value::as_u64).unwrap_or(0),
                    c.get("revision").and_then(Value::as_u64).unwrap_or(0),
                )
            })
            .collect())
    }

    /// A course and the revision it is at.
    pub fn course(&self, id: &str) -> Result<(Course, u64), String> {
        let a = self.call("GET", &self.tenant_path(&format!("courses/{id}")), None, None)?;
        if a.status == 404 {
            return Err(format!("the app has no course {id}; see app_courses"));
        }
        if a.status != 200 {
            return Err(a.problem());
        }
        record(&a.json()?)
    }

    /// Save `course` over `revision`. Fails if someone saved since.
    pub fn save(&self, course: &Course, revision: u64) -> Result<u64, String> {
        let body = serde_json::to_vec(&serde_json::json!({ "revision": revision, "course": course })).map_err(|e| e.to_string())?;
        let a = self.call("PUT", &self.tenant_path(&format!("courses/{}", course.id)), Some(&body), None)?;
        match a.status {
            200 => Ok(record(&a.json()?)?.1),
            409 => Err("not saved: the course was changed in the app since you read it. Read it again (course_inspect) and redo the change.".into()),
            _ => Err(format!("not saved: {}", a.problem())),
        }
    }

    /// Add `course` to the library.
    pub fn create(&self, course: &Course) -> Result<(Course, u64), String> {
        let body = serde_json::to_vec(course).map_err(|e| e.to_string())?;
        let a = self.call("POST", &self.tenant_path("courses"), Some(&body), None)?;
        if a.status != 201 && a.status != 200 {
            return Err(a.problem());
        }
        record(&a.json()?)
    }

    /// Import a file (as the library's Import course does): the new course, and notes.
    pub fn import(&self, bytes: &[u8]) -> Result<(Course, Vec<String>), String> {
        let a = self.call("POST", &self.tenant_path("import"), Some(bytes), Some("application/octet-stream"))?;
        if a.status != 201 && a.status != 200 {
            return Err(a.problem());
        }
        let v = a.json()?;
        let (course, _) = record(v.get("course").ok_or("the app's answer had no course")?)?;
        let notes = v.get("notes").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
        Ok((course, notes))
    }

    /// Upload a file; returns the path a course uses for it.
    pub fn upload(&self, name: &str, mime: &str, bytes: &[u8]) -> Result<String, String> {
        let q = percent(name);
        let a = self.call("POST", &self.tenant_path(&format!("assets?name={q}")), Some(bytes), Some(mime))?;
        if a.status != 201 && a.status != 200 {
            return Err(format!("{name}: {}", a.problem()));
        }
        a.json()?.get("path").and_then(Value::as_str).map(str::to_owned).ok_or_else(|| "the app's answer had no path".into())
    }

    /// The library's files: (path, name, bytes, used).
    pub fn assets(&self) -> Result<Vec<(String, String, u64)>, String> {
        let a = self.call("GET", &self.tenant_path("assets"), None, None)?;
        if a.status != 200 {
            return Err(a.problem());
        }
        let v = a.json()?;
        let items = v.get("items").and_then(Value::as_array).cloned().or_else(|| v.as_array().cloned()).unwrap_or_default();
        Ok(items
            .iter()
            .map(|x| {
                (
                    x.get("path").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    x.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    x.get("size").or_else(|| x.get("sizeBytes")).and_then(Value::as_u64).unwrap_or(0),
                )
            })
            .collect())
    }

    /// One of the library's files, by the `media/…` path a course uses.
    pub fn media(&self, path: &str) -> Result<Vec<u8>, String> {
        let name = path.strip_prefix(crate::folder::MEDIA_DIR).ok_or_else(|| format!("{path} isn't in the library"))?;
        let a = self.call("GET", &self.tenant_path(&format!("media/{}", percent(name))), None, None)?;
        if a.status != 200 {
            return Err(format!("{path}: {}", a.problem()));
        }
        Ok(a.body)
    }

    /// The course packaged by the app (`scorm12`, `scorm2004`, `xapi`, `cmi5`, `imscc`, `web`),
    /// or as a project for another tool (`story`, `pptx`) with what that left out.
    pub fn export(&self, id: &str, format: &str) -> Result<(Vec<u8>, Vec<String>), String> {
        let a = self.call("GET", &self.tenant_path(&format!("courses/{id}/export?format={format}")), None, None)?;
        if a.status != 200 {
            return Err(a.problem());
        }
        Ok((a.body, a.notes))
    }
}

/// `s` as one part of an address.
fn percent(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// (course, revision) from a course record (`{ id, revision, course }`).
fn record(v: &Value) -> Result<(Course, u64), String> {
    let revision = v.get("revision").and_then(Value::as_u64).ok_or("the app's answer had no revision")?;
    let course: Course = serde_json::from_value(v.get("course").cloned().ok_or("the app's answer had no course")?).map_err(|e| e.to_string())?;
    Ok((course, revision))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program on the port that doesn't hold the token (after a crash,
    /// another program may have it) is caught before anything it says is used.
    #[test]
    fn an_impostor_on_the_port_is_refused() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(2) {
                let mut s = stream.unwrap();
                let mut buf = [0u8; 4096];
                let _ = std::io::Read::read(&mut s, &mut buf);
                let body = r#"{"user":{},"tenants":[{"id":"7b4c2f9e-1d2a-4b3c-9e8f-0a1b2c3d4e5f"}]}"#;
                let _ = std::io::Write::write_all(&mut s, format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).as_bytes());
            }
        });
        let d = std::env::temp_dir().join(format!("scormcraft-impostor-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("mcp-bridge.json"), format!(r#"{{"port":{port},"token":"t"}}"#)).unwrap();
        // SAFETY: only this test reads the variable in this process.
        unsafe { std::env::set_var("SCORMCRAFT_DATA_DIR", &d) };
        let err = App::connect().err().expect("refused");
        assert!(err.contains("isn't SCORMCraft"), "{err}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_proof_depends_on_token_and_nonce() {
        assert_eq!(proof("a", "n"), proof("a", "n"));
        assert_ne!(proof("a", "n"), proof("b", "n"));
        assert_ne!(proof("a", "n"), proof("a", "m"));
    }
}
