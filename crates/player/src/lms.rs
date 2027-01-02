//! What an LMS is told about a learner, and the resume data it keeps.
//!
//! Pure: no browser and no I/O, so the mapping is tested natively. The
//! player's web layer finds the LMS's SCORM API and passes these values to
//! it.
//!
//! # Resume data
//!
//! A [`PlayerState`] is stored in `suspend_data` as `p1.` followed by the
//! state's JSON, deflated and written as unpadded URL-safe base64. The text
//! is plain ASCII with no quotes, so no LMS has to escape it. SCORM 1.2
//! allows only 4096 characters, so when the full state doesn't fit it is
//! trimmed in stages (see [`encode_state`]) rather than cut off, because a
//! cut-off string can't be decoded at all. SCORM 2004 allows 64000.
//!
//! `p1` is the format's version. A later format gets a new prefix, and
//! [`decode_state`] refuses what it doesn't know, so a learner starts over
//! rather than resuming from a misread state. `p1_` is read as `p1.`: an LMS
//! that stores the value through PHP's `parse_str` (Tin Canny does) turns
//! the dot into an underscore.

use std::io::{Read, Write};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;

use crate::engine::PlayerState;

/// Which SCORM data model the LMS speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Api {
    /// SCORM 1.2 (`API`, `cmi.core.*`).
    Scorm12,
    /// SCORM 2004 (`API_1484_11`, `cmi.*`).
    Scorm2004,
}

impl Api {
    /// Characters `cmi.suspend_data` holds.
    pub const fn suspend_limit(self) -> usize {
        match self {
            Api::Scorm12 => 4096,
            Api::Scorm2004 => 64_000,
        }
    }
}

const PREFIX: &str = "p1.";

/// [`PREFIX`] as PHP's `parse_str` gives it back.
const PREFIX_PHP: &str = "p1_";

/// Most a stored state may inflate to. Resume data comes from the LMS, so
/// it is not trusted to be small.
const MAX_INFLATED: u64 = 4 * 1024 * 1024;

/// The state as text for `suspend_data`, within `limit` characters when it
/// can be. When the full state is too long, each stage drops more:
/// 1. what rebuilds itself: block states, classes, layer timing and
///    memory, which triggers fired, which media finished, the visible layers;
/// 2. the back-button history;
/// 3. everything but progress: where the learner is, what they visited,
///    completed and answered, their variables, quiz draws, and the score.
///
/// The last stage is returned even if it is still over the limit.
pub fn encode_state(state: &PlayerState, limit: usize) -> String {
    let mut s = state.clone();
    let mut text = pack(&s);
    for stage in 1..=3 {
        if text.len() <= limit {
            break;
        }
        match stage {
            1 => {
                s.block_states.clear();
                s.classes.clear();
                s.layers.clear();
                s.layer_ms.clear();
                s.layer_memory.clear();
                s.fired_once.clear();
                s.media_done.clear();
            }
            2 => s.history.clear(),
            _ => {
                s = PlayerState {
                    started: true,
                    position: s.position,
                    visited: s.visited,
                    completed_slides: s.completed_slides,
                    variables: s.variables,
                    answers: s.answers,
                    draws: s.draws,
                    retries: s.retries,
                    completed: s.completed,
                    passed: s.passed,
                    total_ms: s.total_ms,
                    review_return: s.review_return,
                    rng: s.rng,
                    ..Default::default()
                }
            }
        }
        text = pack(&s);
    }
    text
}

fn pack(state: &PlayerState) -> String {
    // Serializing plain data into memory can't fail.
    let json = serde_json::to_vec(state).unwrap_or_default();
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
    let _ = enc.write_all(&json);
    let packed = enc.finish().unwrap_or_default();
    format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(packed))
}

/// The state [`encode_state`] stored, or `None` for empty, foreign or
/// damaged data.
pub fn decode_state(text: &str) -> Option<PlayerState> {
    let text = text.trim();
    let body = text.strip_prefix(PREFIX).or_else(|| text.strip_prefix(PREFIX_PHP))?;
    let packed = URL_SAFE_NO_PAD.decode(body).ok()?;
    let mut json = Vec::new();
    DeflateDecoder::new(packed.as_slice()).take(MAX_INFLATED).read_to_end(&mut json).ok()?;
    serde_json::from_slice(&json).ok()
}

/// What the learner has achieved, as the player knows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress<'a> {
    pub completed: bool,
    /// `None` until the course has a pass/fail result.
    pub passed: Option<bool>,
    /// 0 to 100, if anything is assessed.
    pub score: Option<f64>,
    /// The current slide's id.
    pub location: &'a str,
    /// From [`encode_state`].
    pub suspend_data: &'a str,
    /// How long this launch has run.
    pub session_ms: f64,
}

impl Progress<'_> {
    /// This progress, raised to what the LMS had already recorded, so a
    /// report never takes back a completion or a pass. (A course that
    /// restarts, because its resume data was lost, would otherwise report
    /// "incomplete" over a finished attempt.)
    pub fn at_least(mut self, before: Standing) -> Self {
        self.completed |= before.completed;
        self.passed = match (self.passed, before.passed) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (now, before) => now.or(before),
        };
        self
    }
}

/// The status an LMS had recorded for the learner when the course opened.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Standing {
    pub completed: bool,
    pub passed: Option<bool>,
}

impl Standing {
    /// From the LMS's status elements, as `read` gives them.
    pub fn read(api: Api, read: impl Fn(&'static str) -> Option<String>) -> Standing {
        let value = |element| read(element).map(|v| v.trim().to_ascii_lowercase()).unwrap_or_default();
        let passed = |v: &str| match v {
            "passed" => Some(true),
            "failed" => Some(false),
            _ => None,
        };
        match api {
            Api::Scorm12 => {
                let status = value("cmi.core.lesson_status");
                let passed = passed(&status);
                Standing { completed: passed.is_some() || status == "completed", passed }
            }
            Api::Scorm2004 => Standing {
                completed: value("cmi.completion_status") == "completed",
                passed: passed(&value("cmi.success_status")),
            },
        }
    }
}

/// The CMI elements to set for `progress`, in order. All are write-only or
/// settable in both data models.
pub fn cmi_values(api: Api, p: &Progress) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    match api {
        Api::Scorm12 => {
            // 1.2 has one status for completion and success; passing or
            // failing wins over completing.
            let status = match (p.completed, p.passed) {
                (_, Some(true)) => "passed",
                (_, Some(false)) => "failed",
                (true, None) => "completed",
                (false, None) => "incomplete",
            };
            // Some LMSs count only "completed" as done (Tin Canny does), so
            // a pass is preceded by it; the pass is what stays. A fail is
            // not: such an LMS would take the "completed" as credit.
            if p.passed == Some(true) {
                out.push(("cmi.core.lesson_status", "completed".into()));
            }
            out.push(("cmi.core.lesson_status", status.into()));
            if let Some(score) = p.score {
                out.push(("cmi.core.score.raw", number(score)));
                out.push(("cmi.core.score.min", "0".into()));
                out.push(("cmi.core.score.max", "100".into()));
            }
            out.push(("cmi.core.lesson_location", p.location.into()));
            out.push(("cmi.suspend_data", p.suspend_data.into()));
            out.push(("cmi.core.session_time", session_time(api, p.session_ms)));
            out.push(("cmi.core.exit", if p.completed { "" } else { "suspend" }.into()));
        }
        Api::Scorm2004 => {
            out.push(("cmi.completion_status", if p.completed { "completed" } else { "incomplete" }.into()));
            let success = match p.passed {
                Some(true) => "passed",
                Some(false) => "failed",
                None => "unknown",
            };
            out.push(("cmi.success_status", success.into()));
            if let Some(score) = p.score {
                out.push(("cmi.score.raw", number(score)));
                out.push(("cmi.score.min", "0".into()));
                out.push(("cmi.score.max", "100".into()));
                out.push(("cmi.score.scaled", number_to(score / 100.0, 4)));
            }
            out.push(("cmi.location", p.location.into()));
            out.push(("cmi.suspend_data", p.suspend_data.into()));
            out.push(("cmi.session_time", session_time(api, p.session_ms)));
            // Even when all is done: anything else ends the attempt, and the
            // next launch would be a new one, whose "incomplete" takes the
            // place of what the learner had achieved.
            out.push(("cmi.exit", "suspend".into()));
        }
    }
    out
}

/// The elements a launch reads to resume: location and suspend data.
pub const fn resume_elements(api: Api) -> (&'static str, &'static str) {
    match api {
        Api::Scorm12 => ("cmi.core.lesson_location", "cmi.suspend_data"),
        Api::Scorm2004 => ("cmi.location", "cmi.suspend_data"),
    }
}

/// The element that holds the learner's name.
pub const fn name_element(api: Api) -> &'static str {
    match api {
        Api::Scorm12 => "cmi.core.student_name",
        Api::Scorm2004 => "cmi.learner_name",
    }
}

/// The API's calls, by name: initialize, finish, get, set, commit.
pub const fn api_calls(api: Api) -> [&'static str; 5] {
    match api {
        Api::Scorm12 => ["LMSInitialize", "LMSFinish", "LMSGetValue", "LMSSetValue", "LMSCommit"],
        Api::Scorm2004 => ["Initialize", "Terminate", "GetValue", "SetValue", "Commit"],
    }
}

/// The global the LMS provides.
pub const fn api_object(api: Api) -> &'static str {
    match api {
        Api::Scorm12 => "API",
        Api::Scorm2004 => "API_1484_11",
    }
}

fn number(n: f64) -> String {
    number_to(n, 2)
}

/// `n` to at most `places` decimals, without trailing zeros.
fn number_to(n: f64, places: usize) -> String {
    // Adding 0.0 turns -0.0 into 0.0, so nothing is ever reported as "-0".
    let s = format!("{:.places$}", n + 0.0);
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_owned() } else { s }
}

/// A session length: `HHHH:MM:SS.SS` for 1.2, an ISO 8601 duration for 2004.
pub fn session_time(api: Api, ms: f64) -> String {
    let cs = (ms.max(0.0) / 10.0).round() as u64;
    let (h, m, s, c) = (cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100);
    match api {
        Api::Scorm12 => format!("{h:04}:{m:02}:{s:02}.{c:02}"),
        Api::Scorm2004 => format!("PT{h}H{m}M{s}.{c:02}S"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scormcraft_core::Id;

    fn id(n: u128) -> Id {
        Id::try_from(uuid_str(n)).unwrap()
    }

    fn uuid_str(n: u128) -> String {
        // Spread the bits so the ids look random and don't compress well.
        let x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835) ^ (n << 64);
        let h = format!("{x:032x}");
        format!("{}-{}-4{}-a{}-{}", &h[..8], &h[8..12], &h[13..16], &h[17..20], &h[20..32])
    }

    fn state(slides: usize) -> PlayerState {
        let mut s = PlayerState { started: true, position: slides / 2, rng: u64::MAX - 12345, total_ms: 91_234.5, ..Default::default() };
        for n in 0..slides as u128 {
            s.visited.insert(id(n));
            s.completed_slides.insert(id(n));
            s.history.push(n as usize);
            s.block_states.insert(id(1000 + n), "hover".into());
            s.fired_once.insert(id(2000 + n));
        }
        s
    }

    #[test]
    fn state_round_trips_exactly() {
        let s = state(10);
        let text = encode_state(&s, Api::Scorm12.suspend_limit());
        assert!(text.starts_with("p1."));
        assert!(text.is_ascii() && !text.contains(['"', '\\']));
        // Not trimmed, and the full-range rng survives (JavaScript could not hold it as a number).
        assert_eq!(decode_state(&text), Some(s));
    }

    #[test]
    fn big_state_is_trimmed_to_fit_1_2_but_keeps_progress() {
        let s = state(120);
        let full = encode_state(&s, usize::MAX);
        assert!(full.len() > 4096);
        let text = encode_state(&s, Api::Scorm12.suspend_limit());
        assert!(text.len() <= 4096, "{}", text.len());
        let got = decode_state(&text).unwrap();
        assert_eq!(got.position, s.position);
        assert_eq!(got.visited, s.visited);
        assert_eq!(got.completed_slides, s.completed_slides);
        assert_eq!(got.rng, s.rng);
        assert!(got.block_states.is_empty() && got.history.is_empty());
        // 2004 has room for all of it.
        assert_eq!(decode_state(&encode_state(&s, Api::Scorm2004.suspend_limit())), Some(s));
    }

    #[test]
    fn foreign_or_damaged_data_is_refused() {
        for bad in ["", "{}", "p2.AAAA", "p1.", "p1.!!!", "p1.AAAA", "p1_", "p1-AAAA", "P1.AAAA"] {
            assert_eq!(decode_state(bad), None, "{bad}");
        }
    }

    #[test]
    fn state_comes_back_through_php_parse_str() {
        // Tin Canny stores suspend data with PHP's parse_str, which turns `.` into `_`.
        let s = state(10);
        let text = encode_state(&s, Api::Scorm12.suspend_limit());
        let php = text.replacen('.', "_", 1);
        assert!(php.starts_with("p1_"));
        assert_eq!(decode_state(&php), Some(s));
    }

    #[test]
    fn inflated_size_is_capped() {
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
        enc.write_all(&vec![b' '; (MAX_INFLATED as usize) * 2]).unwrap();
        let text = format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(enc.finish().unwrap()));
        assert_eq!(decode_state(&text), None);
    }

    fn progress(completed: bool, passed: Option<bool>, score: Option<f64>) -> Progress<'static> {
        Progress { completed, passed, score, location: "slide-1", suspend_data: "p1.abc", session_ms: 65_430.0 }
    }

    fn get<'a>(v: &'a [(&'static str, String)], k: &str) -> Option<&'a str> {
        v.iter().find(|(key, _)| *key == k).map(|(_, v)| v.as_str())
    }

    #[test]
    fn scorm_12_values() {
        let v = cmi_values(Api::Scorm12, &progress(false, None, None));
        assert_eq!(get(&v, "cmi.core.lesson_status"), Some("incomplete"));
        assert_eq!(get(&v, "cmi.core.score.raw"), None);
        assert_eq!(get(&v, "cmi.core.exit"), Some("suspend"));
        assert_eq!(get(&v, "cmi.core.lesson_location"), Some("slide-1"));
        assert_eq!(get(&v, "cmi.suspend_data"), Some("p1.abc"));
        assert_eq!(get(&v, "cmi.core.session_time"), Some("0000:01:05.43"));

        let v = cmi_values(Api::Scorm12, &progress(true, None, None));
        assert_eq!(get(&v, "cmi.core.lesson_status"), Some("completed"));
        assert_eq!(get(&v, "cmi.core.exit"), Some(""));

        let v = cmi_values(Api::Scorm12, &progress(true, Some(true), Some(86.666)));
        let statuses: Vec<_> = v.iter().filter(|(k, _)| *k == "cmi.core.lesson_status").map(|(_, v)| v.as_str()).collect();
        assert_eq!(statuses, ["completed", "passed"], "completed first, for LMSs that only count that");
        assert_eq!(get(&v, "cmi.core.score.raw"), Some("86.67"));
        assert_eq!((get(&v, "cmi.core.score.min"), get(&v, "cmi.core.score.max")), (Some("0"), Some("100")));

        let v = cmi_values(Api::Scorm12, &progress(true, Some(false), Some(40.0)));
        let statuses: Vec<_> = v.iter().filter(|(k, _)| *k == "cmi.core.lesson_status").map(|(_, v)| v.as_str()).collect();
        assert_eq!(statuses, ["failed"], "a fail is never also reported as completed");
        assert_eq!(get(&v, "cmi.core.score.raw"), Some("40"));
    }

    #[test]
    fn scorm_2004_values() {
        let v = cmi_values(Api::Scorm2004, &progress(false, None, Some(50.0)));
        assert_eq!(get(&v, "cmi.completion_status"), Some("incomplete"));
        assert_eq!(get(&v, "cmi.success_status"), Some("unknown"));
        assert_eq!(get(&v, "cmi.score.scaled"), Some("0.5"));
        assert_eq!(get(&v, "cmi.exit"), Some("suspend"));
        assert_eq!(get(&v, "cmi.session_time"), Some("PT0H1M5.43S"));

        let v = cmi_values(Api::Scorm2004, &progress(true, Some(true), Some(86.666)));
        assert_eq!(get(&v, "cmi.completion_status"), Some("completed"));
        assert_eq!(get(&v, "cmi.success_status"), Some("passed"));
        assert_eq!(get(&v, "cmi.score.raw"), Some("86.67"));
        assert_eq!(get(&v, "cmi.score.scaled"), Some("0.8667"));
        assert_eq!(get(&v, "cmi.exit"), Some("suspend"));

        let v = cmi_values(Api::Scorm2004, &progress(true, Some(false), Some(0.0)));
        assert_eq!(get(&v, "cmi.success_status"), Some("failed"));
        assert_eq!(get(&v, "cmi.score.scaled"), Some("0"));
        let v = cmi_values(Api::Scorm12, &progress(false, None, Some(-0.0)));
        assert_eq!(get(&v, "cmi.core.score.raw"), Some("0"), "never -0");
    }

    #[test]
    fn a_report_never_lowers_what_the_lms_recorded() {
        let read = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &'static str| pairs.iter().find(|(e, _)| *e == k).map(|(_, v)| (*v).to_owned())
        };
        let passed12 = Standing::read(Api::Scorm12, read(&[("cmi.core.lesson_status", "passed")]));
        assert_eq!(passed12, Standing { completed: true, passed: Some(true) });
        assert_eq!(Standing::read(Api::Scorm12, read(&[("cmi.core.lesson_status", "not attempted")])), Standing::default());
        assert_eq!(Standing::read(Api::Scorm12, read(&[])), Standing::default());
        let done04 = Standing::read(Api::Scorm2004, read(&[("cmi.completion_status", "completed"), ("cmi.success_status", "passed")]));
        assert_eq!(done04, passed12);
        let failed04 = Standing::read(Api::Scorm2004, read(&[("cmi.completion_status", "incomplete"), ("cmi.success_status", "failed")]));
        assert_eq!(failed04, Standing { completed: false, passed: Some(false) });

        // A restarted course says incomplete and unknown: what was recorded stays.
        let fresh = progress(false, None, None).at_least(passed12);
        assert_eq!((fresh.completed, fresh.passed), (true, Some(true)));
        let v = cmi_values(Api::Scorm2004, &fresh);
        assert_eq!((get(&v, "cmi.completion_status"), get(&v, "cmi.success_status")), (Some("completed"), Some("passed")));
        // A later fail doesn't take back a pass; a later pass replaces a fail.
        assert_eq!(progress(true, Some(false), None).at_least(passed12).passed, Some(true));
        assert_eq!(progress(true, Some(true), None).at_least(failed04).passed, Some(true));
        assert_eq!(progress(false, None, None).at_least(failed04).passed, Some(false));
        // Nothing recorded: the progress is reported as it is.
        assert_eq!(progress(false, None, None).at_least(Standing::default()), progress(false, None, None));
    }

    #[test]
    fn session_time_formats() {
        assert_eq!(session_time(Api::Scorm12, 0.0), "0000:00:00.00");
        assert_eq!(session_time(Api::Scorm12, 3_723_450.0), "0001:02:03.45");
        assert_eq!(session_time(Api::Scorm2004, 3_723_450.0), "PT1H2M3.45S");
        assert_eq!(session_time(Api::Scorm2004, -5.0), "PT0H0M0.00S");
        assert_eq!(session_time(Api::Scorm2004, f64::NAN), "PT0H0M0.00S");
    }

    #[test]
    fn api_names() {
        assert_eq!(api_object(Api::Scorm12), "API");
        assert_eq!(api_object(Api::Scorm2004), "API_1484_11");
        assert_eq!(api_calls(Api::Scorm12)[0], "LMSInitialize");
        assert_eq!(api_calls(Api::Scorm2004)[1], "Terminate");
        assert_eq!(resume_elements(Api::Scorm12).0, "cmi.core.lesson_location");
    }
}
