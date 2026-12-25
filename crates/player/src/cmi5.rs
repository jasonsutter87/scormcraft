//! cmi5: xAPI with rules an LMS can rely on. What a cmi5 launch looks like,
//! and which statements may be sent, when, and with what in them.
//!
//! Pure, like [`crate::xapi`], whose statements these are. The rules are
//! those of the cmi5 specification ("Quartz"); section numbers below are its.
//!
//! - The launch names a `fetch` address that gives out the `Authorization`
//!   token, once (8.2). The course's settings for this launch are in the
//!   `LMS.LaunchData` state document (10): the context every statement
//!   starts from, whether anything counts, the score to pass and where to go
//!   on leaving.
//! - `initialized`, `completed`, `passed`, `failed` and `terminated` are
//!   *cmi5 defined*: marked with the cmi5 category, and held to the rules.
//!   Everything else (`experienced`, `answered`…) is *allowed*: it carries
//!   the context without that mark (7.1.3).
//! - `completed` and `passed` go once per enrolment, not per launch, so what
//!   was sent is kept beside the learner's place ([`Record`]).
//! - A launch says `passed` or `failed`, never both (9.3). A learner may fail
//!   and then pass on another try, so `failed` waits until they leave.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::xapi::{encode, query_pairs, safe_address, Launch, Now, Outcome, Verb};

/// The LMS's settings for a launch.
pub const LAUNCH_DATA: &str = "LMS.LaunchData";
/// What has been sent for this enrolment.
pub const RECORD: &str = "scormcraft-cmi5";
/// The learner's preferences, an agent profile document.
pub const PREFERENCES: &str = "cmi5LearnerPreferences";

const CMI5: &str = "https://w3id.org/xapi/cmi5/context/categories/cmi5";
const MOVE_ON: &str = "https://w3id.org/xapi/cmi5/context/categories/moveon";
const MASTERY: &str = "https://w3id.org/xapi/cmi5/context/extensions/masteryscore";

/// A cmi5 launch, before its token is fetched.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub fetch: String,
    /// Everything but `auth`, which is empty until [`Request::signed_in`].
    pub launch: Launch,
}

/// The cmi5 launch in `query`, or `None` when it isn't one: only cmi5 has
/// `fetch`. `Some(Err)` is one that can't be used: something is missing, or
/// it would send credentials in the clear.
pub fn parse_launch(query: &str) -> Option<Result<Request, Refused>> {
    let pairs = query_pairs(query)?;
    let get = |name: &str| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()).filter(|v| !v.is_empty());
    let fetch = get("fetch")?;
    let read = || {
        // The actor is sent back exactly as it came: it is the LMS's (9.2).
        let actor = get("actor").and_then(|a| serde_json::from_str::<Value>(&a).ok()).filter(Value::is_object)?;
        let mut endpoint = get("endpoint")?;
        if !endpoint.ends_with('/') {
            endpoint.push('/');
        }
        let launch = Launch { endpoint, auth: String::new(), actor, activity_id: get("activityId")?, registration: Some(get("registration")?) };
        (safe_address(&fetch) && safe_address(&launch.endpoint)).then(|| Request { fetch: fetch.clone(), launch })
    };
    Some(read().ok_or(Refused))
}

/// The launch can't be used: the learner has to open the course again from
/// the LMS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused;

impl Request {
    /// The launch, with the token from the `fetch` address's answer.
    pub fn signed_in(self, answer: &str) -> Result<Launch, Refused> {
        let answer: Value = serde_json::from_str(answer).map_err(|_| Refused)?;
        let token = answer.get("auth-token").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).ok_or(Refused)?;
        // Some LMSes put the scheme in as well.
        let token = token.strip_prefix("Basic ").unwrap_or(token);
        Ok(Launch { auth: format!("Basic {token}"), ..self.launch })
    }
}

/// The address of a state document of this launch.
pub fn state_url(l: &Launch, id: &str) -> String {
    crate::xapi::document_url(l, id)
}

/// The address of the learner's preferences.
pub fn preferences_url(l: &Launch) -> String {
    format!("{}agents/profile?profileId={PREFERENCES}&agent={}", l.endpoint, encode(&l.actor.to_string()))
}

/// The LMS's settings for this launch, from `LMS.LaunchData`.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    /// What every statement's context starts from.
    template: Value,
    /// Off when the learner is only looking around, or back: nothing they do
    /// then may count (10.2.2).
    pub counts: bool,
    /// 0 to 1.
    mastery: Option<f64>,
    /// Where to go on leaving.
    pub return_url: Option<String>,
}

impl Session {
    pub fn parse(document: &str) -> Result<Session, Refused> {
        let d: Value = serde_json::from_str(document).map_err(|_| Refused)?;
        let template = d.get("contextTemplate").filter(|t| t.is_object()).cloned().ok_or(Refused)?;
        let mode = d.get("launchMode").and_then(Value::as_str).unwrap_or("Normal");
        Ok(Session {
            template,
            counts: mode.eq_ignore_ascii_case("normal"),
            mastery: d.get("masteryScore").and_then(Value::as_f64).filter(|m| (0.0..=1.0).contains(m)),
            // Any other scheme could run a script in the course's page.
            return_url: d.get("returnURL").and_then(Value::as_str).filter(|u| safe_address(u)).map(str::to_owned),
        })
    }

    /// Whether the learner passed: by the LMS's passing score when it gives
    /// one and there is a score, else as the course says.
    fn passed(&self, now: &Now) -> Option<bool> {
        let course = now.passed?;
        Some(match (self.mastery, now.score) {
            (Some(mastery), Some(score)) => score.clamp(0.0, 100.0) / 100.0 >= mastery,
            _ => course,
        })
    }

    /// `statement`, made to follow the rules for `verb`. `about_course` is
    /// off for one about a slide or a question, which is never cmi5 defined.
    pub fn dress(&self, statement: &mut Value, verb: Verb, about_course: bool) {
        let defined = about_course && matches!(verb, Verb::Initialized | Verb::Completed | Verb::Passed | Verb::Failed | Verb::Terminated);
        let judged = matches!(verb, Verb::Passed | Verb::Failed);
        if defined {
            if let Some(result) = statement.get_mut("result").and_then(Value::as_object_mut) {
                // 9.5: each verb has its own properties, and no others.
                result.retain(|k, _| match k.as_str() {
                    "duration" => true,
                    "completion" => verb == Verb::Completed,
                    "success" | "score" => judged,
                    _ => false,
                });
                // 9.5.1: the raw score is a whole number.
                if let Some(raw) = result.get_mut("score").and_then(|s| s.get_mut("raw")) {
                    if let Some(n) = raw.as_f64() {
                        *raw = json!(n.round() as i64);
                    }
                }
                if result.is_empty() {
                    statement.as_object_mut().map(|s| s.remove("result"));
                }
            }
        }
        let mut context = self.template.clone();
        fill_in(&mut context, statement["context"].take());
        if defined {
            let mut categories = vec![json!({ "id": CMI5 })];
            // 9.6.2.2: with everything that says how the learner did.
            if judged || verb == Verb::Completed {
                categories.push(json!({ "id": MOVE_ON }));
            }
            fill_in(&mut context, json!({ "contextActivities": { "category": categories } }));
        }
        if let Some(mastery) = self.mastery.filter(|_| defined && judged) {
            fill_in(&mut context, json!({ "extensions": { MASTERY: mastery } }));
        }
        statement["context"] = context;
    }
}

/// Add what `from` has to `into`, which keeps every value of its own: the
/// LMS's context may be added to, not changed (10.2.1). Lists are joined.
fn fill_in(into: &mut Value, from: Value) {
    match (into, from) {
        (Value::Object(into), Value::Object(from)) => {
            for (k, v) in from {
                match into.get_mut(&k) {
                    Some(own) => fill_in(own, v),
                    None => {
                        into.insert(k, v);
                    }
                }
            }
        }
        (Value::Array(into), Value::Array(from)) => {
            for v in from {
                if !into.iter().any(|own| own.get("id").is_some() && own.get("id") == v.get("id")) {
                    into.push(v);
                }
            }
        }
        _ => {}
    }
}

/// What this enrolment has been told already, across launches.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub completed: bool,
    pub passed: bool,
}

impl Record {
    pub fn parse(document: &str) -> Record {
        serde_json::from_str(document).unwrap_or_default()
    }

    /// The course statements `now` calls for, remembered as sent. `leaving`
    /// is the last time this launch asks: only then is a fail final.
    pub fn next(&mut self, session: &Session, now: &Now, leaving: bool) -> Vec<(Verb, Outcome)> {
        let mut out = Vec::new();
        if !session.counts {
            return out;
        }
        if now.completed && !self.completed {
            self.completed = true;
            out.push((Verb::Completed, Outcome { completion: Some(true), session_ms: Some(now.session_ms), ..Outcome::default() }));
        }
        if self.passed {
            return out;
        }
        let judged = |verb, success| (verb, Outcome { score: now.score, success: Some(success), session_ms: Some(now.session_ms), ..Outcome::default() });
        match session.passed(now) {
            Some(true) => {
                self.passed = true;
                out.push(judged(Verb::Passed, true));
            }
            Some(false) if leaving => out.push(judged(Verb::Failed, false)),
            _ => {}
        }
        out
    }
}

/// What the learner told the LMS they like.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Preferences {
    /// Language tags, the best first.
    pub languages: Vec<String>,
    /// Sound on or off at the start, if they said.
    pub audio: Option<bool>,
}

impl Preferences {
    pub fn parse(document: &str) -> Preferences {
        let d: Value = serde_json::from_str(document).unwrap_or_default();
        let text = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or_default().trim().to_owned();
        Preferences {
            languages: text("languagePreference").split(',').map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect(),
            audio: match text("audioPreference").to_ascii_lowercase().as_str() {
                "on" => Some(true),
                "off" => Some(false),
                _ => None,
            },
        }
    }

    /// The first of `offered` the learner asked for: the same tag, or the
    /// same language from elsewhere (`fr-CA` for `fr`).
    pub fn pick<'a>(&self, offered: &'a [String]) -> Option<&'a str> {
        let base = |t: &str| t.split('-').next().unwrap_or_default().to_ascii_lowercase();
        self.languages.iter().find_map(|want| {
            offered.iter().find(|o| o.eq_ignore_ascii_case(want)).or_else(|| offered.iter().find(|o| base(o) == base(want))).map(String::as_str)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xapi::{statement, Object};

    const QUERY: &str = "?endpoint=https%3A%2F%2Flrs.example.com%2FxAPI&fetch=https%3A%2F%2Flms.example.com%2Ftoken%3Fk%3D1&actor=%7B%22objectType%22%3A%22Agent%22%2C%22account%22%3A%7B%22homePage%22%3A%22https%3A%2F%2Flms.example.com%22%2C%22name%22%3A%2242%22%7D%7D&registration=760e3480-ba55-4991-94b0-01820dbd23a2&activityId=https%3A%2F%2Flms.example.com%2Fau%2F1";

    fn launch() -> Launch {
        parse_launch(QUERY).unwrap().unwrap().signed_in(r#"{"auth-token":"dG9rZW4="}"#).unwrap()
    }

    fn session(more: Value) -> Session {
        let mut d = json!({
            "contextTemplate": {
                "contextActivities": { "grouping": [{ "id": "urn:scormcraft:course:1/au" }] },
                "extensions": { "https://w3id.org/xapi/cmi5/context/extensions/sessionid": "s-1" },
            },
            "launchMode": "Normal",
            "moveOn": "CompletedAndPassed",
        });
        d.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        Session::parse(&d.to_string()).unwrap()
    }

    fn now(completed: bool, passed: Option<bool>, score: Option<f64>) -> Now<'static> {
        Now { slide_id: "s1", slide_title: "One", completed, passed, score, session_ms: 5000.0 }
    }

    fn verbs(list: &[(Verb, Outcome)]) -> Vec<Verb> {
        list.iter().map(|(v, _)| *v).collect()
    }

    fn dressed(s: &Session, verb: Verb, outcome: &Outcome) -> Value {
        let object = Object::Course { title: "Safety" };
        let mut out = statement(&launch(), verb, &object, outcome, "id", "2026-12-23T00:00:00.000Z", "en");
        s.dress(&mut out, verb, true);
        out
    }

    fn categories(s: &Value) -> Vec<&str> {
        s["context"]["contextActivities"]["category"].as_array().map(|c| c.iter().filter_map(|a| a["id"].as_str()).collect()).unwrap_or_default()
    }

    #[test]
    fn reads_a_launch_and_signs_in() {
        let l = launch();
        assert_eq!(l.endpoint, "https://lrs.example.com/xAPI/");
        assert_eq!(l.auth, "Basic dG9rZW4=");
        assert_eq!(l.activity_id, "https://lms.example.com/au/1");
        assert_eq!(l.actor["account"]["name"], "42");
        assert!(state_url(&l, LAUNCH_DATA).contains("stateId=LMS.LaunchData&activityId=https%3A%2F%2Flms.example.com%2Fau%2F1&agent="));
        assert!(state_url(&l, LAUNCH_DATA).ends_with("&registration=760e3480-ba55-4991-94b0-01820dbd23a2"));
    }

    #[test]
    fn an_xapi_launch_is_not_cmi5_and_a_broken_one_is_refused() {
        assert_eq!(parse_launch("?endpoint=https%3A%2F%2Fa&auth=b&actor=%7B%7D"), None);
        assert_eq!(parse_launch(""), None);
        assert_eq!(parse_launch(&QUERY.replace("registration", "x")), Some(Err(Refused)));
        // Credentials never go in the clear.
        assert_eq!(parse_launch(&QUERY.replace("fetch=https", "fetch=http")), Some(Err(Refused)));
        assert_eq!(parse_launch(&QUERY.replace("endpoint=https", "endpoint=http")), Some(Err(Refused)));
        // A token already given out.
        let again = parse_launch(QUERY).unwrap().unwrap().signed_in(r#"{"error-code":"1","error-text":"used"}"#);
        assert_eq!(again, Err(Refused));
    }

    #[test]
    fn defined_statements_have_what_the_rules_ask_and_no_more() {
        let s = session(json!({ "masteryScore": 0.8 }));
        let all = Outcome { score: Some(91.6), success: Some(true), completion: Some(true), session_ms: Some(5000.0), ..Outcome::default() };
        let keys = |v: &Value| v["result"].as_object().map(|r| r.keys().cloned().collect::<Vec<_>>()).unwrap_or_default();

        let first = dressed(&s, Verb::Initialized, &Outcome::default());
        assert_eq!(categories(&first), [CMI5]);
        assert!(first.get("result").is_none());
        assert_eq!(first["object"]["id"], "https://lms.example.com/au/1");
        assert_eq!(first["context"]["registration"], "760e3480-ba55-4991-94b0-01820dbd23a2");
        assert_eq!(first["context"]["extensions"]["https://w3id.org/xapi/cmi5/context/extensions/sessionid"], "s-1");
        assert_eq!(first["context"]["contextActivities"]["grouping"][0]["id"], "urn:scormcraft:course:1/au");

        let completed = dressed(&s, Verb::Completed, &all);
        assert_eq!((keys(&completed), categories(&completed)), (vec!["completion".into(), "duration".into()], vec![CMI5, MOVE_ON]));
        assert!(completed["context"]["extensions"].get(MASTERY).is_none());

        let passed = dressed(&s, Verb::Passed, &all);
        assert_eq!((keys(&passed), categories(&passed)), (vec!["duration".into(), "score".into(), "success".into()], vec![CMI5, MOVE_ON]));
        assert_eq!(passed["context"]["extensions"][MASTERY], 0.8);
        assert_eq!((&passed["result"]["score"]["raw"], &passed["result"]["score"]["scaled"]), (&json!(92), &json!(0.9159999999999999)));

        let last = dressed(&s, Verb::Terminated, &all);
        assert_eq!((keys(&last), categories(&last)), (vec!["duration".into()], vec![CMI5]));
    }

    #[test]
    fn other_statements_carry_the_context_without_the_mark() {
        let s = session(json!({}));
        let object = Object::Slide { id: "s1", title: "One" };
        let mut out = statement(&launch(), Verb::Experienced, &object, &Outcome::default(), "id", "t", "en");
        s.dress(&mut out, Verb::Experienced, false);
        assert_eq!(categories(&out), Vec::<&str>::new());
        assert_eq!(out["context"]["contextActivities"]["grouping"][0]["id"], "urn:scormcraft:course:1/au");
        assert_eq!(out["context"]["contextActivities"]["parent"][0]["id"], "https://lms.example.com/au/1");
        assert_eq!(out["context"]["language"], "en");
    }

    #[test]
    fn the_lms_context_is_added_to_and_never_changed() {
        let mut own = json!({ "language": "fr", "contextActivities": { "category": [{ "id": CMI5, "x": 1 }] } });
        fill_in(&mut own, json!({ "language": "en", "platform": "p", "contextActivities": { "category": [{ "id": CMI5 }, { "id": MOVE_ON }] } }));
        assert_eq!(own, json!({ "language": "fr", "platform": "p", "contextActivities": { "category": [{ "id": CMI5, "x": 1 }, { "id": MOVE_ON }] } }));
    }

    #[test]
    fn completed_and_passed_go_once_per_enrolment() {
        let s = session(json!({}));
        let mut r = Record::default();
        assert_eq!(verbs(&r.next(&s, &now(false, None, None), false)), []);
        assert_eq!(verbs(&r.next(&s, &now(true, Some(true), Some(90.0)), false)), [Verb::Completed, Verb::Passed]);
        assert_eq!(verbs(&r.next(&s, &now(true, Some(true), Some(90.0)), true)), []);
        // The next launch reads the record back, and a worse try can't undo a pass.
        let mut later = Record::parse(&serde_json::to_string(&r).unwrap());
        assert_eq!(verbs(&later.next(&s, &now(true, Some(false), Some(10.0)), true)), []);
        assert_eq!(Record::parse("not json"), Record::default());
    }

    #[test]
    fn a_fail_waits_until_the_learner_leaves_as_they_may_still_pass() {
        let s = session(json!({}));
        let mut r = Record::default();
        assert_eq!(verbs(&r.next(&s, &now(false, Some(false), Some(40.0)), false)), []);
        assert_eq!(verbs(&r.clone().next(&s, &now(false, Some(false), Some(40.0)), true)), [Verb::Failed]);
        assert_eq!(verbs(&r.next(&s, &now(true, Some(true), Some(80.0)), true)), [Verb::Completed, Verb::Passed]);
    }

    #[test]
    fn the_lms_passing_score_wins_over_the_course() {
        let mut r = Record::default();
        let strict = session(json!({ "masteryScore": 0.9 }));
        assert_eq!(verbs(&r.next(&strict, &now(false, Some(true), Some(85.0)), true)), [Verb::Failed]);
        let easy = session(json!({ "masteryScore": 0.5 }));
        assert_eq!(verbs(&r.next(&easy, &now(false, Some(false), Some(50.0)), true)), [Verb::Passed]);
        // Nothing judged yet is neither.
        assert_eq!(verbs(&Record::default().next(&easy, &now(false, None, Some(90.0)), true)), []);
    }

    #[test]
    fn looking_around_or_back_counts_for_nothing() {
        for mode in ["Browse", "Review"] {
            let s = session(json!({ "launchMode": mode }));
            assert!(!s.counts);
            assert_eq!(verbs(&Record::default().next(&s, &now(true, Some(true), Some(100.0)), true)), []);
        }
    }

    #[test]
    fn only_a_web_address_is_returned_to() {
        assert_eq!(session(json!({ "returnURL": "https://lms.example.com/back" })).return_url.as_deref(), Some("https://lms.example.com/back"));
        assert_eq!(session(json!({ "returnURL": "javascript:alert(1)" })).return_url, None);
        for no in ["http://lms.example.com/back", "http://localhost:1@evil.example/", "http://localhost.evil.example/"] {
            assert_eq!(session(json!({ "returnURL": no })).return_url, None, "{no}");
        }
        assert!(session(json!({ "returnURL": "http://localhost:8080/back" })).return_url.is_some());
        assert_eq!(Session::parse("{}"), Err(Refused));
    }

    #[test]
    fn preferences_choose_a_language_and_sound() {
        let p = Preferences::parse(r#"{"languagePreference":"pt-PT, fr-FR,en","audioPreference":"off"}"#);
        assert_eq!(p.audio, Some(false));
        let offered = ["en".to_owned(), "fr".into()];
        assert_eq!(p.pick(&offered), Some("fr"));
        assert_eq!(Preferences::parse("").pick(&offered), None);
    }
}
