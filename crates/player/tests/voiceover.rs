//! Slide voiceover and subtitles: slide length, which recording plays, and
//! which subtitle shows.

use std::sync::Arc;

use scormcraft_core::schema::Course;
use scormcraft_core::LocaleKey;
use scormcraft_player::{Effect, Input, Player};
use serde_json::{json, Value};

fn id(n: u32) -> String {
    format!("{n:08x}-0000-4000-8000-000000000000")
}

fn loc(s: &str) -> LocaleKey {
    LocaleKey::try_from(s).unwrap()
}

fn cue(n: u32, start: u32, end: u32, text: &str) -> Value {
    json!({ "id": id(n), "start": start, "end": end, "text": text })
}

fn voiced() -> Value {
    json!({
        "src": { "en": "media/en.mp3", "fr": "media/fr.mp3" },
        "durationMs": 9000,
        "captions": {
            "en": [cue(50, 0, 3000, "Hello"), cue(51, 3000, 9000, "World")],
            "fr": [cue(52, 0, 4000, "Bonjour")]
        }
    })
}

fn course(audio: Value, extra: Value) -> Arc<Course> {
    let mut c = json!({
        "id": id(1),
        "metadata": { "title": { "en": "Test" } },
        "scenes": [{ "id": id(2), "name": "Scene", "slides": [
            { "id": id(10), "name": "One", "type": "content", "audio": audio },
            { "id": id(11), "name": "Two", "type": "content" }
        ] }]
    });
    c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    let c: Course = serde_json::from_value(c).unwrap();
    scormcraft_core::Validate::check(&c).unwrap();
    Arc::new(c)
}

fn started(c: Arc<Course>) -> Player {
    let mut p = Player::new(c, 1);
    p.handle(Input::Start);
    p
}

#[test]
fn voiceover_sets_the_slide_length() {
    let c = course(voiced(), json!({}));
    assert_eq!(Player::timeline_length(&c.scenes[0].slides[0]), 9000.0);
    assert_eq!(Player::timeline_length(&c.scenes[0].slides[1]), 0.0);

    let mut p = started(c);
    p.handle(Input::Tick { ms: 8999.0 });
    assert!(!p.state().ended);
    p.handle(Input::Tick { ms: 1.0 });
    assert!(p.state().ended);
}

#[test]
fn a_longer_authored_timeline_wins() {
    let c = course(voiced(), json!({}));
    let mut v = serde_json::to_value(&*c).unwrap();
    v["scenes"][0]["slides"][0]["timeline"] = json!({ "duration": 12000 });
    let c: Course = serde_json::from_value(v).unwrap();
    assert_eq!(Player::timeline_length(&c.scenes[0].slides[0]), 12000.0);
}

#[test]
fn narration_falls_back_to_the_course_language_then_any() {
    let p = started(course(voiced(), json!({})));
    assert_eq!(p.narration_src(&loc("fr")).unwrap().as_str(), "media/fr.mp3");
    assert_eq!(p.narration_src(&loc("de")).unwrap().as_str(), "media/en.mp3");

    let only_fr = json!({ "src": { "fr": "media/fr.mp3" } });
    let p = started(course(only_fr, json!({})));
    assert_eq!(p.narration_src(&loc("de")).unwrap().as_str(), "media/fr.mp3");
}

#[test]
fn no_narration_without_audio_and_on_other_slides() {
    let mut p = started(course(voiced(), json!({})));
    assert!(p.narration_autoplay());
    p.handle(Input::Next);
    assert!(p.narration_src(&loc("en")).is_none());
    assert!(!p.narration_autoplay());
    assert!(!p.has_captions());
}

#[test]
fn autoplay_off_is_reported() {
    let mut a = voiced();
    a["autoplay"] = json!(false);
    assert!(!started(course(a, json!({}))).narration_autoplay());
}

#[test]
fn the_caption_follows_the_slide_clock() {
    let mut p = started(course(voiced(), json!({})));
    assert!(p.has_captions());
    let text = |p: &Player, l: &str| p.caption_now(&loc(l)).map(|c| c.text.clone());
    assert_eq!(text(&p, "en").as_deref(), Some("Hello"));
    p.handle(Input::Tick { ms: 3000.0 });
    assert_eq!(text(&p, "en").as_deref(), Some("World"));
    assert_eq!(text(&p, "fr").as_deref(), Some("Bonjour"));
    p.handle(Input::Tick { ms: 1500.0 });
    assert_eq!(text(&p, "fr"), None);
    // A locale with no cues uses the course language's.
    assert_eq!(text(&p, "de").as_deref(), Some("World"));
    p.handle(Input::Tick { ms: 4500.0 });
    assert_eq!(text(&p, "en"), None);
}

#[test]
fn narration_runs_until_the_slide_ends() {
    let mut p = started(course(voiced(), json!({})));
    p.handle(Input::Tick { ms: 1000.0 });
    assert!(p.narration_running());
    p.handle(Input::Tick { ms: 8000.0 });
    p.handle(Input::Tick { ms: 100.0 });
    assert!(!p.narration_running(), "ended");
}

#[test]
fn a_new_slide_restarts_the_subtitles() {
    let mut p = started(course(voiced(), json!({})));
    p.handle(Input::Tick { ms: 5000.0 });
    p.handle(Input::Next);
    p.handle(Input::Prev);
    assert_eq!(p.caption_now(&loc("en")).unwrap().text, "Hello");
}

#[test]
fn subtitles_follow_the_course_until_the_learner_chooses() {
    let mut p = started(course(voiced(), json!({})));
    assert!(p.captions_on());

    let off = json!({ "player": { "showCaptions": false } });
    let mut q = started(course(voiced(), off));
    assert!(!q.captions_on());

    q.handle(Input::SetCaptions { on: true });
    assert!(q.captions_on());
    p.handle(Input::SetCaptions { on: false });
    assert!(!p.captions_on());
    // The choice stays across slides and resume.
    p.handle(Input::Next);
    assert!(!p.captions_on());
    let saved = serde_json::to_string(p.state()).unwrap();
    let resumed = Player::resume(Arc::new(p.course().clone()), serde_json::from_str(&saved).unwrap());
    assert!(!resumed.captions_on());
}

#[test]
fn old_saved_state_decodes() {
    let s: scormcraft_player::PlayerState = serde_json::from_value(json!({ "started": true })).unwrap();
    assert_eq!(s.captions, None);
}

#[test]
fn set_captions_raises_no_effects() {
    let mut p = started(course(voiced(), json!({})));
    let fx: Vec<Effect> = p.handle(Input::SetCaptions { on: false });
    assert!(fx.is_empty(), "{fx:?}");
}

#[test]
fn subtitles_run_to_their_end_when_the_recording_has_no_length() {
    let mut audio = voiced();
    audio.as_object_mut().unwrap().remove("durationMs");
    let last = audio["captions"].as_object().unwrap().values().flat_map(|c| c.as_array().unwrap()).filter_map(|c| c["end"].as_f64()).fold(0.0, f64::max);
    assert!(last > 0.0);
    let c = course(audio, json!({}));
    assert_eq!(Player::timeline_length(&c.scenes[0].slides[0]), last);
}
