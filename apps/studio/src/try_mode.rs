//! The studio with no server, as tryscormcraft.com/try runs it.
//!
//! [`send`] answers the studio's API requests inside the page, the way the
//! desktop app's built-in server does, for one person with one organisation.
//! Courses live in this tab's memory and start as the sample library.
//! Anything that needs a server (accounts, teams, review links, voiceover)
//! answers `503` with a sentence saying so.

use std::cell::RefCell;
use std::collections::BTreeMap;

use scormcraft_api::{
    error_code, CommentCountsInfo, CourseResponse, CourseSummary, ErrorBody, Me, Page, RevisionInfo, TenantInfo, ThemePackResponse,
    UpdateCourseRequest, UserInfo, VoicesResponse, API_PREFIX,
};
use scormcraft_core::access::Role;
use scormcraft_core::schema::Course;
use scormcraft_core::{Id, Timestamp, Validate};
use serde::Serialize;

use crate::http::{Req, Resp};

/// The courses a visitor starts with: the sample library (examples/courses).
const SAMPLES: &[&str] = &[
    include_str!("../../../examples/courses/workplace-safety.json"),
    include_str!("../../../examples/courses/phishing-awareness.json"),
    include_str!("../../../examples/courses/customer-service.json"),
    include_str!("../../../examples/courses/hiking-safety.json"),
];

/// Saved versions kept per course, newest last. Older ones are dropped, so a
/// long session can't fill the tab's memory.
const MAX_REVISIONS: usize = 50;

/// Largest course document a save may send, as the server's JSON limit.
const MAX_JSON_BYTES: usize = 16 * 1024 * 1024;

/// Where the browser version can't do something, it says so in these words.
const NEEDS_APP: &str = "This needs the SCORMCraft app. The version at tryscormcraft.com/try runs in your browser without a server; download the app to do this.";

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

struct Store {
    user: UserInfo,
    tenant: TenantInfo,
    courses: BTreeMap<Id, CourseEntry>,
}

thread_local! {
    static STORE: RefCell<Option<Store>> = const { RefCell::new(None) };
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

fn seeded() -> Store {
    let at = now();
    let mut courses = BTreeMap::new();
    for json in SAMPLES {
        // The samples are checked by a test; one that fails to read is left out.
        if let Ok(course) = serde_json::from_str::<Course>(json) {
            courses.insert(course.id.clone(), CourseEntry { created_at: at, revisions: vec![Saved { course, at }], dropped: 0 });
        }
    }
    Store {
        user: UserInfo { id: Id::new(), email: String::new(), name: "You".into() },
        tenant: TenantInfo { id: Id::new(), name: "Try SCORMCraft".into(), slug: "try".into(), role: Role::Owner, suspended: false },
        courses,
    }
}

fn with_store<T>(f: impl FnOnce(&mut Store) -> T) -> T {
    STORE.with(|s| f(s.borrow_mut().get_or_insert_with(seeded)))
}

/// Answer `req` inside the page. Never `Err`: there is no network to fail.
pub async fn send(req: Req) -> Result<Resp, String> {
    Ok(with_store(|s| route(s, &req)))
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

fn not_found() -> Resp {
    error(404, error_code::NOT_FOUND, "not found")
}

fn needs_app() -> Resp {
    error(503, error_code::UNAVAILABLE, NEEDS_APP)
}

fn read_course<T: serde::de::DeserializeOwned>(req: &Req) -> Result<T, Resp> {
    let body = req.body.as_deref().unwrap_or_default();
    if body.len() > MAX_JSON_BYTES {
        return Err(error(413, error_code::PAYLOAD_TOO_LARGE, format!("over the {MAX_JSON_BYTES}-byte limit")));
    }
    serde_json::from_slice(body).map_err(|e| error(400, error_code::MALFORMED, e.to_string()))
}

fn checked(course: Course) -> Result<Course, Resp> {
    match course.check() {
        Ok(()) => Ok(course),
        Err(e) => Err(json(422, &ErrorBody { error: error_code::INVALID.into(), message: "validation failed".into(), issues: e.0, current_revision: None, notes: vec![] })),
    }
}

fn summary(e: &CourseEntry) -> CourseSummary {
    let latest = e.latest();
    let c = &latest.course;
    let language = c.metadata.language.as_str();
    CourseSummary {
        id: c.id.clone(),
        title: c.metadata.title.resolve(language, "en").unwrap_or("Untitled").to_owned(),
        revision: e.revision(),
        slide_count: c.scenes.iter().map(|s| s.slides.len() as u64).sum(),
        updated_at: latest.at,
    }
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
            let course = match read_course::<Course>(req).and_then(checked) {
                Ok(c) => c,
                Err(r) => return r,
            };
            if s.courses.contains_key(&course.id) {
                return error(409, error_code::ALREADY_EXISTS, "this organisation already has a course with that id");
            }
            let at = now();
            let entry = CourseEntry { created_at: at, revisions: vec![Saved { course: course.clone(), at }], dropped: 0 };
            let res = entry.response();
            s.courses.insert(course.id, entry);
            json(201, &res)
        }
        (_, ["courses", id, rest @ ..]) => {
            let Ok(id) = Id::try_from(id.to_string()) else { return not_found() };
            course_route(s, m, &id, rest, req)
        }
        ("GET", ["comments"]) => page(Vec::<CommentCountsInfo>::new()),
        ("GET", ["assets"]) => page(Vec::<scormcraft_api::AssetInfo>::new()),
        ("GET", ["assets", "usage"]) => json(200, &Vec::<scormcraft_api::AssetUsage>::new()),
        ("GET", ["themes"]) => {
            let at = now();
            let items: Vec<ThemePackResponse> = scormcraft_theme_packs::builtin::packages()
                .into_iter()
                .filter_map(Result::ok)
                .map(|p| ThemePackResponse { pack: p.pack, builtin: true, created_at: at, updated_at: at })
                .collect();
            page(items)
        }
        ("GET", ["voiceover", "voices"]) => json(200, &VoicesResponse { available: false, voices: vec![] }),
        _ => needs_app(),
    }
}

fn course_route(s: &mut Store, m: &str, id: &Id, parts: &[&str], req: &Req) -> Resp {
    match (m, parts) {
        ("GET", []) => s.courses.get(id).map_or_else(not_found, |e| json(200, &e.response())),
        ("PUT", []) => {
            let body = match read_course::<UpdateCourseRequest>(req) {
                Ok(b) => b,
                Err(r) => return r,
            };
            let Some(entry) = s.courses.get_mut(id) else { return not_found() };
            if body.revision != entry.revision() {
                return json(409, &ErrorBody {
                    error: error_code::CONFLICT.into(),
                    message: "the course was changed in another window; reload and reapply your edit".into(),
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
            json(200, &entry.response())
        }
        ("DELETE", []) => match s.courses.remove(id) {
            Some(_) => no_content(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn call(method: &'static str, path: &str, body: Option<serde_json::Value>) -> Resp {
        let mut req = Req::new(method, path);
        if let Some(b) = body {
            req = req.body(serde_json::to_vec(&b).unwrap());
        }
        with_store(|s| route(s, &req))
    }

    fn tenant() -> String {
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
    fn starts_with_the_samples() {
        let res = call("GET", &format!("/api/v1/tenants/{}/courses?limit=100", tenant()), None);
        assert_eq!(res.status, 200);
        let page: Page<CourseSummary> = serde_json::from_slice(&res.body).unwrap();
        assert_eq!(page.items.len(), SAMPLES.len());
        assert!(page.items.iter().all(|c| c.slide_count > 0 && c.revision == 1));
    }

    #[test]
    fn saves_check_the_revision() {
        let t = tenant();
        let id = with_store(|s| s.courses.keys().next().unwrap().clone());
        let url = format!("/api/v1/tenants/{t}/courses/{id}");
        let got: CourseResponse = serde_json::from_slice(&call("GET", &url, None).body).unwrap();
        let mut course = got.course.clone();
        course.metadata.title = serde_json::from_value(serde_json::json!({ "en": "Renamed" })).unwrap();

        let ok = call("PUT", &url, Some(serde_json::json!({ "revision": got.revision, "course": course })));
        assert_eq!(ok.status, 200);
        let saved: CourseResponse = serde_json::from_slice(&ok.body).unwrap();
        assert_eq!(saved.revision, got.revision + 1);

        let stale = call("PUT", &url, Some(serde_json::json!({ "revision": got.revision, "course": course })));
        assert_eq!(stale.status, 409);
        let body: ErrorBody = serde_json::from_slice(&stale.body).unwrap();
        assert_eq!(body.current_revision, Some(saved.revision));

        let old = call("GET", &format!("{url}/revisions/{}", got.revision), None);
        assert_eq!(old.status, 200);
    }

    #[test]
    fn keeps_a_bounded_history() {
        let t = tenant();
        let id = with_store(|s| s.courses.keys().next().unwrap().clone());
        let url = format!("/api/v1/tenants/{t}/courses/{id}");
        for _ in 0..MAX_REVISIONS + 5 {
            let got: CourseResponse = serde_json::from_slice(&call("GET", &url, None).body).unwrap();
            assert_eq!(call("PUT", &url, Some(serde_json::json!({ "revision": got.revision, "course": got.course }))).status, 200);
        }
        let list: Page<RevisionInfo> = serde_json::from_slice(&call("GET", &format!("{url}/revisions"), None).body).unwrap();
        assert_eq!(list.items.len(), MAX_REVISIONS);
        assert_eq!(call("GET", &format!("{url}/revisions/1"), None).status, 404);
    }

    #[test]
    fn other_tenants_and_server_features_are_refused() {
        assert_eq!(call("GET", &format!("/api/v1/tenants/{}/courses", Id::new()), None).status, 404);
        let res = call("POST", &format!("/api/v1/tenants/{}/members", tenant()), Some(serde_json::json!({})));
        assert_eq!(res.status, 503);
        assert_eq!(call("POST", "/api/v1/auth/login", Some(serde_json::json!({}))).status, 503);
    }
}
