//! What this server asks of an LMS by itself (LTI Advantage): to take a
//! learner's grade, and for a class list.
//!
//! Each time, the LMS is first asked for a short-lived access token, with a
//! statement signed by the key this server has for it. Only then does it take the request.
//!
//! Grades wait in the database until the LMS has them (see
//! `LtiStore::save_lti_progress`), so nothing is lost when either side is
//! down. Class lists are shown and not kept.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::Json;
use scormcraft_api::{LtiClassInfo, LtiClassLearners, LtiGradeInfo, LtiLearnerInfo};
use scormcraft_auth::{new_session_token, Permission};
use scormcraft_core::{now, Id};
use scormcraft_lti::{SigningKey, NAMES_SCOPE, SCORE_SCOPE};
use scormcraft_store::{DueGrade, GradeState, LtiClass, LtiLearner, LtiStore, NewLtiPlatform, StoreError};
use serde_json::{json, Value};

use crate::auth::Authed;
use crate::error::{ApiError, ApiPath as Path, ApiResult};
use crate::lti::agent;
use crate::AppState;

/// Most grades sent before looking again at what is due.
const BATCH: u32 = 200;
/// How long one LMS may hold up the others.
const TURN: Duration = Duration::from_secs(30);
/// How often to look for grades to try again.
const LOOK: Duration = Duration::from_secs(60);
/// How long to wait after each failure, in minutes. After the last one, about
/// four days on, it is given up.
const WAITS: [i64; 12] = [1, 5, 30, 120, 360, 720, 720, 720, 720, 720, 720, 720];
/// Largest answer read, most pages of a class list, and most people on it.
const MAX_ANSWER: u64 = 2 * 1024 * 1024;
const MAX_PAGES: usize = 50;
const MAX_MEMBERS: usize = 5000;

// --- Asking an LMS ---------------------------------------------------------

/// Why the LMS didn't do what it was asked, for the person who set it up.
#[derive(Debug, Clone, PartialEq)]
struct Failed {
    why: String,
    /// There was no answer at all, so there is no point in asking for more.
    silent: bool,
}

fn failed(why: impl Into<String>) -> Failed {
    Failed { why: why.into(), silent: false }
}

type Answer = ureq::http::Response<ureq::Body>;

fn answered(res: Result<Answer, ureq::Error>, what: &str) -> Result<Answer, Failed> {
    match res {
        Ok(res) if res.status().is_success() => Ok(res),
        Ok(res) => Err(failed(format!("{what} answered {}", res.status().as_u16()))),
        Err(ureq::Error::StatusCode(code)) => Err(failed(format!("{what} answered {code}"))),
        Err(e) => Err(Failed { why: format!("{what} can't be reached: {e}"), silent: true }),
    }
}

fn json_of(res: &mut Answer, what: &str) -> Result<Value, Failed> {
    let text = res.body_mut().with_config().limit(MAX_ANSWER).read_to_string().map_err(|e| failed(format!("{what} can't be read: {e}")))?;
    serde_json::from_str(&text).map_err(|_| failed(format!("{what} didn't answer with JSON")))
}

/// An LMS, and what it takes to be let in.
struct Lms {
    settings: NewLtiPlatform,
    key: Arc<SigningKey>,
    agent: ureq::Agent,
}

impl Lms {
    async fn of(s: &AppState, platform: &Id, settings: NewLtiPlatform) -> Result<Self, ApiError> {
        Ok(Self { settings, key: s.signing_key(platform).await?, agent: agent(s.config.lti_private) })
    }

    /// The `Authorization` for requests under `scope`.
    fn let_in(&self, scope: &str) -> Result<String, Failed> {
        const WHAT: &str = "the LMS's access token URL";
        let lms = &self.settings;
        let audience = if lms.token_audience.is_empty() { &lms.token_url } else { &lms.token_audience };
        let who = self.key.client_assertion(&lms.client_id, audience, &new_session_token(), now().timestamp()).map_err(|e| failed(e.to_string()))?;
        let form = [
            ("grant_type", "client_credentials"),
            ("client_assertion_type", "urn:ietf:params:oauth:client-assertion-type:jwt-bearer"),
            ("client_assertion", &who),
            ("scope", scope),
        ];
        let mut res = answered(self.agent.post(&lms.token_url).header("accept", "application/json").send_form(form), WHAT)?;
        let token = json_of(&mut res, WHAT)?;
        let token = token.get("access_token").and_then(Value::as_str).filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_graphic()));
        token.map(|t| format!("Bearer {t}")).ok_or_else(|| failed(format!("{WHAT} gave no token")))
    }

    fn send(&self, grade: &DueGrade, auth: &str) -> Result<(), Failed> {
        const WHAT: &str = "the LMS's gradebook";
        let body = score(grade).to_string();
        let req = self.agent.post(scores_url(&grade.gradebook)).header("authorization", auth).header("content-type", "application/vnd.ims.lis.v1.score+json");
        answered(req.send(body), WHAT).map(drop)
    }

    /// Send what can be sent in a turn: each grade tried, and how it went.
    fn send_all(&self, grades: Vec<DueGrade>) -> Vec<(DueGrade, Result<(), Failed>)> {
        let start = Instant::now();
        let auth = match self.let_in(SCORE_SCOPE) {
            Ok(a) => a,
            Err(e) => return grades.into_iter().map(|g| (g, Err(e.clone()))).collect(),
        };
        let mut out = Vec::new();
        let mut silent: Option<Failed> = None;
        for g in grades {
            if start.elapsed() > TURN && silent.is_none() {
                break;
            }
            let went = silent.clone().map_or_else(|| self.send(&g, &auth), Err);
            silent = went.as_ref().err().filter(|e| e.silent).cloned();
            out.push((g, went));
        }
        out
    }

    /// Everyone the LMS lists at `url`.
    fn members(&self, url: &str) -> Result<Vec<Member>, Failed> {
        const WHAT: &str = "the LMS's class list";
        let auth = self.let_in(NAMES_SCOPE)?;
        let start = Instant::now();
        let mut out = Vec::new();
        let mut next = Some(url.to_owned());
        for _ in 0..MAX_PAGES {
            let Some(at) = next else { return Ok(out) };
            if start.elapsed() > TURN {
                return Err(failed(format!("{WHAT} took too long")));
            }
            let req = self.agent.get(&at).header("authorization", &auth).header("accept", "application/vnd.ims.lti-nrps.v2.membershipcontainer+json");
            let mut res = answered(req.call(), WHAT)?;
            // The token goes only where the launch said.
            next = next_page(res.headers()).filter(|n| origin(n).is_some() && origin(n) == origin(url));
            out.extend(members_of(&json_of(&mut res, WHAT)?));
            if out.len() > MAX_MEMBERS {
                break;
            }
        }
        if next.is_none() && out.len() <= MAX_MEMBERS { Ok(out) } else { Err(failed(format!("{WHAT} is too long to show"))) }
    }
}

/// Where a column of the gradebook takes scores. It may have a query of its own.
fn scores_url(column: &str) -> String {
    match column.split_once('?') {
        Some((path, query)) => format!("{}/scores?{query}", path.trim_end_matches('/')),
        None => format!("{}/scores", column.trim_end_matches('/')),
    }
}

/// A grade as an LMS takes it. A course that scores nothing is only finished.
fn score(g: &DueGrade) -> Value {
    let at = chrono::DateTime::from_timestamp_millis(g.changed_at).unwrap_or_default();
    let mut v = json!({
        "userId": g.learner,
        "activityProgress": "Completed",
        "gradingProgress": "FullyGraded",
        "timestamp": at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    });
    if let Some(n) = g.score {
        v["scoreGiven"] = json!(n);
        v["scoreMaximum"] = json!(100);
    }
    v
}

#[derive(Debug, PartialEq)]
struct Member {
    id: String,
    name: Option<String>,
    teaches: bool,
}

/// The people on one page of a class list who are still in the class.
fn members_of(page: &Value) -> Vec<Member> {
    let text = |m: &Value, name: &str| {
        let s: String = m.get(name)?.as_str()?.chars().filter(|c| !c.is_control()).take(200).collect();
        Some(s.trim().to_owned()).filter(|s| !s.is_empty())
    };
    let one = |m: &Value| {
        let id = m.get("user_id")?.as_str().filter(|i| !i.is_empty() && i.len() <= 255)?.to_owned();
        if m.get("status").and_then(Value::as_str).is_some_and(|s| s != "Active") {
            return None;
        }
        let roles = m.get("roles").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        let parts = || Some([text(m, "given_name"), text(m, "family_name")].into_iter().flatten().collect::<Vec<_>>().join(" ")).filter(|n| !n.is_empty());
        Some(Member { id, name: text(m, "name").or_else(parts), teaches: scormcraft_lti::teaches(roles.iter().filter_map(Value::as_str)) })
    };
    page.get("members").and_then(Value::as_array).into_iter().flatten().filter_map(one).collect()
}

/// The `next` address in a `Link` header.
fn next_page(headers: &ureq::http::HeaderMap) -> Option<String> {
    let all = headers.get_all("link").iter().filter_map(|v| v.to_str().ok());
    // An address may hold a comma, so links are told apart by their brackets.
    all.flat_map(|v| v.split('<').skip(1)).find_map(|link| {
        let (url, rest) = link.split_once('>')?;
        let next = rest.split([';', ',']).any(|p| p.trim().strip_prefix("rel=").is_some_and(|r| r.trim_matches('"').split(' ').any(|r| r.eq_ignore_ascii_case("next"))));
        next.then(|| url.to_owned())
    })
}

fn origin(url: &str) -> Option<(String, String)> {
    let uri = url.parse::<ureq::http::Uri>().ok()?;
    Some((uri.scheme_str()?.to_owned(), uri.authority()?.as_str().to_ascii_lowercase()))
}

// --- This server's keys ------------------------------------------------------

impl AppState {
    /// The key requests to one LMS are signed with, made when first needed.
    /// Each has its own: who it says we are is typed in by the organisation
    /// that connected it, and no other LMS may believe that.
    pub(crate) async fn signing_key(&self, platform: &Id) -> Result<Arc<SigningKey>, ApiError> {
        let internal = |e: String| ApiError::Internal(e);
        let mut kept = self.db.lti_key(platform).await?;
        if kept.is_none() {
            let _gate = self.lti_key_gate.lock().await;
            kept = self.db.lti_key(platform).await?;
            if kept.is_none() {
                // An address with no LMS behind it costs no key.
                self.db.lti_platform(platform).await?;
                let made = tokio::task::spawn_blocking(|| SigningKey::generate().and_then(|k| k.to_pkcs8())).await;
                kept = Some(self.db.keep_lti_key(platform, &made.map_err(|e| internal(e.to_string()))?.map_err(|e| internal(e.to_string()))?).await?);
            }
        }
        SigningKey::from_pkcs8(&kept.unwrap_or_default()).map(Arc::new).map_err(|e| internal(e.to_string()))
    }

    /// Send the grades whose time has come; how many arrived.
    pub async fn send_grades(&self) -> Result<usize, StoreError> {
        let mut by_lms: HashMap<Id, Vec<DueGrade>> = HashMap::new();
        for g in self.db.due_lti_grades(now(), BATCH).await? {
            by_lms.entry(g.platform_id.clone()).or_default().push(g);
        }
        let mut turns = tokio::task::JoinSet::new();
        for (id, grades) in by_lms {
            let lms = match self.db.lti_platform(&id).await {
                Ok(p) => Lms::of(self, &p.id, p.settings).await.map_err(|e| StoreError::Corrupt(format!("{e:?}")))?,
                // Disconnected just now, and its grades with it.
                Err(StoreError::NotFound) => continue,
                Err(e) => return Err(e),
            };
            turns.spawn_blocking(move || lms.send_all(grades));
        }
        let mut arrived = 0;
        while let Some(done) = turns.join_next().await {
            for (g, went) in done.unwrap_or_default() {
                match went {
                    Ok(()) => {
                        self.db.lti_grade_sent(&g).await?;
                        arrived += 1;
                    }
                    Err(e) => {
                        tracing::warn!(platform = %g.platform_id, attempts = g.attempts + 1, "a grade didn't reach its LMS: {}", e.why);
                        let next = WAITS.get(g.attempts as usize).map(|m| now() + chrono::Duration::minutes(*m));
                        self.db.lti_grade_failed(&g, &e.why, next).await?;
                    }
                }
            }
        }
        Ok(arrived)
    }

    /// Send grades as learners finish, and again later those that didn't
    /// arrive, on the current runtime.
    pub fn spawn_grades(&self) {
        let state = self.clone();
        tokio::spawn(async move {
            loop {
                match state.send_grades().await {
                    // There may be more.
                    Ok(n) if n > 0 => continue,
                    Ok(_) => {}
                    Err(e) => tracing::warn!("grades couldn't be sent: {e}"),
                }
                let _ = tokio::time::timeout(LOOK, state.grades_due.notified()).await;
            }
        });
    }
}

// --- Classes ---------------------------------------------------------------

fn class_info(c: LtiClass) -> LtiClassInfo {
    LtiClassInfo {
        id: c.id,
        course_id: c.course_id,
        course_title: c.course_title,
        title: c.title,
        gradebook: c.services.gradebook.is_some(),
        class_list: c.services.class_list.is_some(),
        started: c.started,
        finished: c.finished,
    }
}

/// The classes an LMS has sent learners from.
pub async fn classes(State(s): State<AppState>, authed: Authed, Path((tenant, platform)): Path<(Id, Id)>) -> ApiResult<Json<Vec<LtiClassInfo>>> {
    authed.require(&s, &tenant, Permission::ManageMembers).await?;
    Ok(Json(s.db.lti_classes(&tenant, &platform).await?.into_iter().map(class_info).collect()))
}

/// Who is in a class and how far they are. When the LMS doesn't give its
/// list, those who have opened the course.
pub async fn learners(State(s): State<AppState>, authed: Authed, Path((tenant, platform, class)): Path<(Id, Id, Id)>) -> ApiResult<Json<LtiClassLearners>> {
    authed.require(&s, &tenant, Permission::ManageMembers).await?;
    let class = s.db.lti_class(&tenant, &class).await?;
    if class.platform_id != platform {
        return Err(ApiError::NotFound);
    }
    let known = s.db.lti_learners(&class.id).await?;
    let settings = s.db.lti_platform(&platform).await?.settings;
    let listed = match class.services.class_list.clone() {
        None => Err("the LMS doesn't share this class's list".to_owned()),
        Some(_) if settings.token_url.is_empty() => Err("the LMS's access token URL isn't filled in".to_owned()),
        Some(url) => {
            let lms = Lms::of(&s, &platform, settings).await?;
            let read = tokio::task::spawn_blocking(move || lms.members(&url)).await.map_err(|e| ApiError::Internal(e.to_string()))?;
            read.map_err(|e| e.why)
        }
    };
    let (members, list_error) = match listed {
        Ok(m) => (Some(m), None),
        Err(e) => (None, Some(e)),
    };
    Ok(Json(LtiClassLearners { class: class_info(class), learners: together(known, members), list_error }))
}

/// The LMS's list and what is known here, as one. Teachers aren't in it.
fn together(known: Vec<LtiLearner>, members: Option<Vec<Member>>) -> Vec<LtiLearnerInfo> {
    let listed = members.is_some();
    let mut rest: HashMap<String, Member> = members.into_iter().flatten().map(|m| (m.id.clone(), m)).collect();
    let mut out: Vec<LtiLearnerInfo> = Vec::new();
    for k in known {
        let member = rest.remove(&k.learner);
        if k.instructor {
            continue;
        }
        out.push(LtiLearnerInfo {
            enrolled: listed.then_some(member.is_some()),
            name: member.and_then(|m| m.name).or(k.name),
            id: k.learner,
            started: true,
            finished: k.finished,
            passed: k.passed,
            score: k.score,
            grade: k.grade.map(|g| match g {
                GradeState::Sent => LtiGradeInfo::Sent,
                GradeState::Waiting(error) => LtiGradeInfo::Waiting { error },
                GradeState::Failed(error) => LtiGradeInfo::Failed { error },
            }),
        });
    }
    out.extend(rest.into_values().filter(|m| !m.teaches).map(|m| LtiLearnerInfo {
        id: m.id,
        name: m.name,
        enrolled: Some(true),
        started: false,
        finished: false,
        passed: None,
        score: None,
        grade: None,
    }));
    out.sort_by_cached_key(|l| (l.name.is_none(), l.name.as_ref().map(|n| n.to_lowercase()), l.id.clone()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grade_is_sent_to_its_column() {
        assert_eq!(scores_url("https://l.example/li/1"), "https://l.example/li/1/scores");
        assert_eq!(scores_url("https://l.example/li/1/lineitem?type_id=3"), "https://l.example/li/1/lineitem/scores?type_id=3");
        let id = Id::new();
        let g = DueGrade { link_id: id.clone(), platform_id: id, learner: "u".into(), gradebook: String::new(), score: Some(62.5), changed_at: 1_700_000_000_123, attempts: 0 };
        let v = score(&g);
        assert_eq!((&v["scoreGiven"], &v["scoreMaximum"], &v["timestamp"]), (&json!(62.5), &json!(100), &json!("2023-11-14T22:13:20.123Z")));
        let v = score(&DueGrade { score: None, ..g });
        assert!(v.get("scoreGiven").is_none() && v.get("scoreMaximum").is_none());
        assert_eq!((&v["activityProgress"], &v["gradingProgress"]), (&json!("Completed"), &json!("FullyGraded")));
    }

    #[test]
    fn the_next_page_of_a_class_list() {
        let next = |v: &str| {
            let mut h = ureq::http::HeaderMap::new();
            h.insert("link", v.parse().unwrap());
            next_page(&h)
        };
        assert_eq!(next("<https://l.example/m?p=2>; rel=\"next\"").as_deref(), Some("https://l.example/m?p=2"));
        assert_eq!(next("<https://l.example/m?a=1,2>; rel=\"first\", <https://l.example/m?p=3>;rel=next").as_deref(), Some("https://l.example/m?p=3"));
        assert_eq!(next("<https://l.example/m>; rel=\"differences\""), None);
        assert_eq!(origin("https://L.example/a"), origin("https://l.example/b?c"));
        assert_ne!(origin("https://l.example/a"), origin("http://l.example/a"));
        assert_ne!(origin("https://l.example/a"), origin("https://l.example.evil/a"));
        assert_eq!(origin("/m?p=2"), None);
    }

    #[test]
    fn a_class_is_its_list_and_who_came() {
        let page = json!({ "members": [
            { "user_id": "new", "given_name": "Bea", "family_name": "Lee", "roles": ["Learner"], "email": "bea@example.com" },
            { "user_id": "ada", "name": "Ada L", "roles": ["Learner"], "status": "Active" },
            { "user_id": "gone", "name": "Gus", "status": "Inactive" },
            { "user_id": "tess", "name": "Tess", "roles": ["http://purl.imsglobal.org/vocab/lis/v2/membership#Instructor"] },
            { "name": "No id" }, 7,
        ] });
        let members = members_of(&page);
        assert_eq!(members.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["new", "ada", "tess"]);
        let known = |id: &str, instructor| LtiLearner { learner: id.into(), name: None, instructor, finished: true, passed: None, score: Some(50.0), grade: Some(GradeState::Sent) };
        let all = || vec![known("ada", false), known("left", false), known("head", true)];
        let brief = |v: Vec<LtiLearnerInfo>| v.into_iter().map(|l| (l.id, l.name, l.enrolled, l.started)).collect::<Vec<_>>();
        assert_eq!(
            brief(together(all(), Some(members))),
            [
                ("ada".into(), Some("Ada L".into()), Some(true), true),
                ("new".into(), Some("Bea Lee".into()), Some(true), false),
                ("left".into(), None, Some(false), true)
            ]
        );
        assert_eq!(brief(together(all(), None)).len(), 2);
        assert!(brief(together(all(), None)).iter().all(|l| l.2.is_none()));
    }
}
