//! What an xAPI Learning Record Store is told about a learner.
//!
//! Pure: no browser and no I/O, so it is tested natively. The player's web
//! layer sends these statements and state documents over HTTP.
//!
//! # Launch
//!
//! An LMS starts an xAPI ("Tin Can") package with the LRS in the query
//! string, as the Tin Can launch guidelines describe: `endpoint`, `auth` (a
//! ready-made `Authorization` header value), `actor` (the learner, as JSON),
//! `activity_id` and, if the LMS keeps one, `registration`.
//!
//! LMSes differ. Some leave out `activity_id`, meaning the one the package's
//! `tincan.xml` declares; some send the actor in Tin Can's older form, with
//! each field in an array (`{"name":["Ada"],"mbox":["mailto:…"]}`), which an
//! xAPI 1.0 LRS refuses. Both are read as they were meant.
//!
//! # What is sent
//!
//! - `initialized` when the course opens, and `terminated` when it closes.
//! - `experienced` for each slide the learner reaches, with the course as
//!   its parent.
//! - `completed` once the course is complete, and `passed` or `failed` with
//!   the score once it has a result. Each is sent once per launch.
//!
//! Where the learner was is kept with the State API under [`STATE_ID`], in
//! the same resume format SCORM uses (see [`crate::lms`]).

use serde_json::{json, Value};

/// The xAPI version spoken, for the `X-Experience-API-Version` header.
pub const VERSION: &str = "1.0.3";

/// The state document that holds where the learner was.
pub const STATE_ID: &str = "podium-resume";

/// How large a resume state may be, in characters. The State API has no
/// limit of its own, so this is SCORM 2004's, which the state is already
/// trimmed to fit.
pub const STATE_LIMIT: usize = 64_000;

/// The activity type of the whole course, and of a slide in it.
const COURSE_TYPE: &str = "http://adlnet.gov/expapi/activities/course";
const SLIDE_TYPE: &str = "http://adlnet.gov/expapi/activities/lesson";

/// Where to report, from the launch URL.
#[derive(Debug, Clone, PartialEq)]
pub struct Launch {
    /// The LRS's base URL, ending in `/`.
    pub endpoint: String,
    /// The `Authorization` header value.
    pub auth: String,
    /// The learner, an xAPI Agent.
    pub actor: Value,
    /// The course's activity id.
    pub activity_id: String,
    pub registration: Option<String>,
}

/// The launch parameters in `query` (a URL's `?…` part), or `None` when the
/// page wasn't launched for xAPI. The endpoint must be `https://`, or plain
/// `http://` on this machine for testing: credentials never go over the
/// network in the clear. `package_activity` is the activity id the package
/// declares, for a launch that names none.
pub fn parse_launch(query: &str, package_activity: Option<&str>) -> Option<Launch> {
    let mut endpoint = None;
    let mut auth = None;
    let mut actor = None;
    let mut activity_id = None;
    let mut registration = None;
    for pair in query.trim_start_matches('?').split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let value = decode(value)?;
        match key {
            "endpoint" => endpoint = Some(value),
            "auth" => auth = Some(value),
            "actor" => actor = serde_json::from_str::<Value>(&value).ok(),
            "activity_id" => activity_id = Some(value),
            "registration" => registration = Some(value).filter(|r| !r.is_empty()),
            _ => {}
        }
    }
    let mut endpoint = endpoint?;
    let local = ["http://localhost", "http://127.0.0.1", "http://[::1]"]
        .iter()
        .any(|p| endpoint.strip_prefix(p).is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '/'])));
    if !(endpoint.starts_with("https://") || local) {
        return None;
    }
    if !endpoint.ends_with('/') {
        endpoint.push('/');
    }
    // `+` reads as a space, but a token (Base64) has no spaces: one there
    // was a `+` the LMS didn't encode.
    let auth = auth?;
    let auth = match auth.split_once(' ') {
        Some((scheme, token)) => format!("{scheme} {}", token.replace(' ', "+")),
        None => auth,
    };
    let actor = actor.filter(Value::is_object).and_then(agent)?;
    let activity_id = activity_id.filter(|a| !a.is_empty()).or_else(|| package_activity.map(str::to_owned))?;
    Some(Launch { endpoint, auth, actor, activity_id, registration })
}

/// An xAPI Agent from a launch's actor, which may be in Tin Can's older form:
/// every field an array, and an `account` with `accountServiceHomePage` and
/// `accountName`. `None` when it identifies no one.
fn agent(actor: Value) -> Option<Value> {
    let first = |v: &Value| match v {
        Value::Array(a) => a.first().cloned(),
        other => Some(other.clone()),
    };
    let field = |k: &str| actor.get(k).and_then(first).filter(|v| !v.is_null());
    let mut out = serde_json::Map::new();
    out.insert("objectType".into(), json!("Agent"));
    if let Some(name) = field("name").filter(Value::is_string) {
        out.insert("name".into(), name);
    }
    for k in ["mbox", "mbox_sha1sum", "openid"] {
        if let Some(v) = field(k).filter(Value::is_string) {
            out.insert(k.into(), v);
            return Some(Value::Object(out));
        }
    }
    let account = field("account").filter(Value::is_object)?;
    let pick = |a: &str, b: &str| account.get(a).or_else(|| account.get(b)).and_then(first).filter(Value::is_string);
    let (home, name) = (pick("homePage", "accountServiceHomePage")?, pick("name", "accountName")?);
    out.insert("account".into(), json!({ "homePage": home, "name": name }));
    Some(Value::Object(out))
}

/// Query-string decoding (`%XX`, and `+` for a space, as browsers encode
/// forms); `None` for a malformed escape or text that isn't UTF-8.
fn decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Percent-encoding for a query parameter's value.
pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The URL of the learner's resume state.
pub fn state_url(l: &Launch) -> String {
    let mut url = format!(
        "{}activities/state?stateId={}&activityId={}&agent={}",
        l.endpoint,
        STATE_ID,
        encode(&l.activity_id),
        encode(&l.actor.to_string())
    );
    if let Some(r) = &l.registration {
        url.push_str(&format!("&registration={}", encode(r)));
    }
    url
}

/// The URL statements are sent to.
pub fn statements_url(l: &Launch) -> String {
    format!("{}statements", l.endpoint)
}

/// What a statement is about: the course, or one slide of it.
#[derive(Debug, Clone, PartialEq)]
pub enum Object<'a> {
    Course { title: &'a str },
    Slide { id: &'a str, title: &'a str },
}

/// The xAPI verbs Podium uses, from the ADL vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    Initialized,
    Experienced,
    Completed,
    Passed,
    Failed,
    Terminated,
}

impl Verb {
    fn word(self) -> &'static str {
        match self {
            Verb::Initialized => "initialized",
            Verb::Experienced => "experienced",
            Verb::Completed => "completed",
            Verb::Passed => "passed",
            Verb::Failed => "failed",
            Verb::Terminated => "terminated",
        }
    }
}

/// What the learner did, for one statement.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outcome {
    /// 0 to 100.
    pub score: Option<f64>,
    pub success: Option<bool>,
    pub completion: Option<bool>,
    /// How long this launch has run.
    pub session_ms: Option<f64>,
}

/// One statement, ready to send. `id` is a fresh UUID and `timestamp` an
/// ISO 8601 time, both supplied by the caller so this stays pure.
pub fn statement(l: &Launch, verb: Verb, object: &Object, outcome: &Outcome, id: &str, timestamp: &str, lang: &str) -> Value {
    let course = json!({
        "objectType": "Activity",
        "id": l.activity_id,
        "definition": { "type": COURSE_TYPE },
    });
    let object = match object {
        Object::Course { title } => json!({
            "objectType": "Activity",
            "id": l.activity_id,
            "definition": { "type": COURSE_TYPE, "name": { lang: title } },
        }),
        Object::Slide { id, title } => json!({
            "objectType": "Activity",
            "id": format!("{}/slides/{}", l.activity_id, encode(id)),
            "definition": { "type": SLIDE_TYPE, "name": { lang: title } },
        }),
    };
    let mut s = json!({
        "id": id,
        "actor": l.actor,
        "verb": {
            "id": format!("http://adlnet.gov/expapi/verbs/{}", verb.word()),
            "display": { "en-US": verb.word() },
        },
        "object": object,
        "timestamp": timestamp,
        "context": { "contextActivities": { "grouping": [course] } },
    });
    if let Some(r) = &l.registration {
        s["context"]["registration"] = r.as_str().into();
    }
    let mut result = serde_json::Map::new();
    if let Some(score) = outcome.score {
        let score = score.clamp(0.0, 100.0);
        result.insert("score".into(), json!({ "scaled": score / 100.0, "raw": score, "min": 0, "max": 100 }));
    }
    if let Some(success) = outcome.success {
        result.insert("success".into(), success.into());
    }
    if let Some(completion) = outcome.completion {
        result.insert("completion".into(), completion.into());
    }
    if let Some(ms) = outcome.session_ms {
        result.insert("duration".into(), duration(ms).into());
    }
    if !result.is_empty() {
        s["result"] = Value::Object(result);
    }
    s
}

/// An ISO 8601 duration, to the hundredth of a second: `PT75.5S`.
pub fn duration(ms: f64) -> String {
    let hundredths = (ms.max(0.0) / 10.0).round() as u64;
    let (whole, part) = (hundredths / 100, hundredths % 100);
    if part == 0 { format!("PT{whole}S") } else { format!("PT{whole}.{part:02}S") }
}

/// What has been sent this launch, so each milestone goes once.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sent {
    pub completed: bool,
    pub result: Option<bool>,
    pub slide: Option<String>,
}

/// Where the learner stands now, for [`Sent::next`].
#[derive(Debug, Clone, PartialEq)]
pub struct Now<'a> {
    pub slide_id: &'a str,
    pub slide_title: &'a str,
    pub completed: bool,
    pub passed: Option<bool>,
    pub score: Option<f64>,
    pub session_ms: f64,
}

impl Sent {
    /// The statements `now` calls for that haven't been sent, as (verb,
    /// object, outcome), and remember them as sent.
    pub fn next<'a>(&mut self, now: &Now<'a>, course_title: &'a str) -> Vec<(Verb, Object<'a>, Outcome)> {
        let mut out = Vec::new();
        if self.slide.as_deref() != Some(now.slide_id) {
            self.slide = Some(now.slide_id.to_owned());
            out.push((Verb::Experienced, Object::Slide { id: now.slide_id, title: now.slide_title }, Outcome::default()));
        }
        if now.completed && !self.completed {
            self.completed = true;
            let outcome = Outcome { completion: Some(true), session_ms: Some(now.session_ms), ..Outcome::default() };
            out.push((Verb::Completed, Object::Course { title: course_title }, outcome));
        }
        if let Some(passed) = now.passed.filter(|p| self.result != Some(*p)) {
            self.result = Some(passed);
            let outcome = Outcome { score: now.score, success: Some(passed), completion: Some(now.completed), session_ms: Some(now.session_ms) };
            out.push((if passed { Verb::Passed } else { Verb::Failed }, Object::Course { title: course_title }, outcome));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUERY: &str = "?endpoint=https%3A%2F%2Flrs.example.com%2FxAPI&auth=Basic%20dXNlcjpwYXNz&actor=%7B%22mbox%22%3A%22mailto%3Aada%40example.com%22%2C%22name%22%3A%22Ada%22%7D&activity_id=urn%3Apodium%3Acourse%3A1&registration=760e3480-ba55-4991-94b0-01820dbd23a2&course=podium%2Fcourse.json";

    fn launch() -> Launch {
        parse_launch(QUERY, None).expect("an xAPI launch")
    }

    #[test]
    fn reads_the_tin_can_launch() {
        let l = launch();
        assert_eq!(l.endpoint, "https://lrs.example.com/xAPI/");
        assert_eq!(l.auth, "Basic dXNlcjpwYXNz");
        assert_eq!(l.actor["mbox"], "mailto:ada@example.com");
        assert_eq!(l.activity_id, "urn:podium:course:1");
        assert_eq!(l.registration.as_deref(), Some("760e3480-ba55-4991-94b0-01820dbd23a2"));
        // A space may come as `+`, as browsers encode forms.
        assert_eq!(parse_launch(&QUERY.replace("Basic%20", "Basic+"), None).unwrap().auth, "Basic dXNlcjpwYXNz");
        assert_eq!(parse_launch(&QUERY.replace("%22Ada%22", "%22Ada+Lovelace%22"), None).unwrap().actor["name"], "Ada Lovelace");
        // A `+` the LMS left unencoded inside the token is kept.
        assert_eq!(parse_launch(&QUERY.replace("dXNlcjpwYXNz", "ab+c/d=="), None).unwrap().auth, "Basic ab+c/d==");
    }

    #[test]
    fn an_older_tin_can_actor_becomes_an_xapi_agent() {
        let with = |actor: &str| parse_launch(&format!("?endpoint=https%3A%2F%2Flrs.example.com%2F&auth=Basic%20x&activity_id=a&actor={}", encode(actor)), None);
        let a = with(r#"{"name":["Ada"],"mbox":["mailto:ada@example.com"]}"#).unwrap().actor;
        assert_eq!(a, json!({ "objectType": "Agent", "name": "Ada", "mbox": "mailto:ada@example.com" }));
        let a = with(r#"{"name":["Ada"],"account":[{"accountServiceHomePage":"https://lms.example.com","accountName":"ada-7"}]}"#).unwrap().actor;
        assert_eq!(a["account"], json!({ "homePage": "https://lms.example.com", "name": "ada-7" }));
        let a = with(r#"{"account":{"homePage":"https://lms.example.com","name":"ada-7"}}"#).unwrap().actor;
        assert_eq!(a["account"]["name"], "ada-7");
        assert!(with(r#"{"name":"Nobody in particular"}"#).is_none(), "an agent needs an identifier");
    }

    #[test]
    fn refuses_a_launch_that_would_leak_credentials_or_is_incomplete() {
        assert!(parse_launch("", None).is_none(), "no xAPI launch");
        assert!(parse_launch(&QUERY.replace("https%3A", "http%3A"), None).is_none(), "credentials in the clear");
        assert!(parse_launch(&QUERY.replace("https%3A%2F%2Flrs.example.com", "http%3A%2F%2Flocalhost%3A8080"), None).is_some(), "this machine is fine");
        assert!(parse_launch(&QUERY.replace("https%3A%2F%2Flrs.example.com", "http%3A%2F%2Flocalhost.evil.com"), None).is_none());
        assert!(parse_launch(&QUERY.replace("activity_id", "other"), None).is_none());
        let from_package = parse_launch(&QUERY.replace("activity_id", "other"), Some("urn:podium:course:9")).unwrap();
        assert_eq!(from_package.activity_id, "urn:podium:course:9", "the package's own id when the LMS names none");
        assert!(parse_launch(&QUERY.replace("%7B", "%5B"), None).is_none(), "the actor must be an object");
        assert!(parse_launch("?endpoint=%ZZ", None).is_none(), "malformed");
    }

    #[test]
    fn the_state_url_names_the_learner_and_activity() {
        let url = state_url(&launch());
        assert!(url.starts_with("https://lrs.example.com/xAPI/activities/state?stateId=podium-resume&activityId=urn%3Apodium%3Acourse%3A1&agent=%7B"));
        assert!(url.ends_with("&registration=760e3480-ba55-4991-94b0-01820dbd23a2"));
        assert_eq!(statements_url(&launch()), "https://lrs.example.com/xAPI/statements");
    }

    #[test]
    fn statements_follow_the_spec() {
        let l = launch();
        let outcome = Outcome { score: Some(66.7), success: Some(false), completion: Some(true), session_ms: Some(75_500.0) };
        let s = statement(&l, Verb::Failed, &Object::Course { title: "Safety" }, &outcome, "id-1", "2026-10-25T08:00:00Z", "en");
        assert_eq!(s["verb"]["id"], "http://adlnet.gov/expapi/verbs/failed");
        assert_eq!(s["actor"]["name"], "Ada");
        assert_eq!(s["object"]["id"], "urn:podium:course:1");
        assert_eq!(s["object"]["definition"]["name"]["en"], "Safety");
        assert_eq!(s["result"]["score"]["scaled"], 0.667);
        assert_eq!(s["result"]["success"], false);
        assert_eq!(s["result"]["duration"], "PT75.50S");
        assert_eq!(s["context"]["registration"], "760e3480-ba55-4991-94b0-01820dbd23a2");
        let slide = statement(&l, Verb::Experienced, &Object::Slide { id: "s 1", title: "Intro" }, &Outcome::default(), "id-2", "t", "en");
        assert_eq!(slide["object"]["id"], "urn:podium:course:1/slides/s%201");
        assert_eq!(slide["context"]["contextActivities"]["grouping"][0]["id"], "urn:podium:course:1");
        assert!(slide.get("result").is_none());
    }

    #[test]
    fn each_milestone_is_sent_once() {
        let mut sent = Sent::default();
        let mut now = Now { slide_id: "a", slide_title: "A", completed: false, passed: None, score: None, session_ms: 1000.0 };
        let verbs = |v: Vec<(Verb, Object, Outcome)>| v.into_iter().map(|(v, ..)| v).collect::<Vec<_>>();
        assert_eq!(verbs(sent.next(&now, "C")), [Verb::Experienced]);
        assert_eq!(verbs(sent.next(&now, "C")), []);
        now.slide_id = "b";
        now.completed = true;
        now.passed = Some(false);
        assert_eq!(verbs(sent.next(&now, "C")), [Verb::Experienced, Verb::Completed, Verb::Failed]);
        assert_eq!(verbs(sent.next(&now, "C")), []);
        // A retry that passes is a new result.
        now.passed = Some(true);
        assert_eq!(verbs(sent.next(&now, "C")), [Verb::Passed]);
    }

    #[test]
    fn durations() {
        assert_eq!(duration(0.0), "PT0S");
        assert_eq!(duration(1234.0), "PT1.23S");
        assert_eq!(duration(60_000.0), "PT60S");
    }
}
