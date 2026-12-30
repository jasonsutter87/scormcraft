//! A copy of the course that plays by itself, for the recorder.
//!
//! The player isn't told it is being recorded. The course is: every slide
//! moves on when it has been seen for long enough, nothing waits for a
//! learner, and the player around the slide is empty. What a learner would do,
//! if anything, is worked out by [`super::answers`].

use std::collections::HashMap;

use scormcraft_core::schema::{
    AdvanceBehavior, Block, BlockKind, Course, NavigationMode, PlayerConfig, Region, Slide, SlideKind, SlideLayer, Trigger, TriggerAction, TriggerEvent, VideoGuard, VideoProvider,
};
use scormcraft_core::{Id, MediaSrc};
use scormcraft_export::DocBlock as Said;
use scormcraft_export::{review_document, Labels, Parts};
use scormcraft_player::Player;

use super::answers::{self, Act, Choices};

/// Words a viewer reads in a second, taking it easy.
pub const WORDS_PER_SECOND: f64 = 2.5;
/// Shortest and longest a slide nobody narrates stays for reading, in ms.
const READING_MS: (f64, f64) = (4_000.0, 30_000.0);
/// Shortest a question stays.
const QUESTION_MS: f64 = 6_000.0;
/// How long a slide stays once its last object has come in.
const LOOK_MS: f64 = 1_500.0;
/// A breath between the end of the narration and the next slide.
const BREATH_MS: f64 = 800.0;

/// The course to play, and what the recorder expects of it.
pub struct Plan {
    pub course: Course,
    /// How long each slide stays, in ms.
    pub stays: HashMap<Id, f64>,
    /// Slides that take no time in the video (a score nobody earned).
    pub skip: Vec<Id>,
    /// What is done on each slide, in order.
    pub acts: HashMap<Id, Vec<Act>>,
    pub notes: Vec<String>,
}

/// The sound and video files whose length [`prepare`] wants to know.
pub fn timed_media(course: &Course) -> Vec<MediaSrc> {
    let mut out: Vec<MediaSrc> = Vec::new();
    for slide in course.slides() {
        out.extend(slide.base.audio.iter().flat_map(|a| a.src.values().cloned()));
        out.extend(slide.base.blocks.iter().flat_map(plays).map(|p| p.src.clone()));
    }
    out.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    out.dedup();
    out
}

/// A sound or video on the slide.
struct Plays<'a> {
    id: &'a Id,
    src: &'a MediaSrc,
    autoplay: bool,
    /// Someone watching would press play on it: it shows its controls.
    shown: bool,
    from_ms: f64,
}

fn plays(top: &Block) -> Vec<Plays<'_>> {
    let mut out = Vec::new();
    let from_ms = top.base.start_sec.unwrap_or(0.0) * 1000.0;
    top.walk(&mut |b| match &b.kind {
        BlockKind::Video { src, autoplay, provider: VideoProvider::SelfHosted, .. } => out.push(Plays { id: b.id(), src, autoplay: *autoplay, shown: true, from_ms }),
        BlockKind::Audio { src, autoplay, show_on_canvas, .. } => out.push(Plays { id: b.id(), src, autoplay: *autoplay, shown: *show_on_canvas == Some(true), from_ms }),
        _ => {}
    });
    out
}

/// Make the copy. `course` is already in one language. `lengths` is how long
/// each of [`timed_media`]'s files is, in ms, where the browser could tell.
/// `seconds` is how long a slide without narration stays, if the person said.
pub fn prepare(mut course: Course, lengths: &HashMap<MediaSrc, f64>, burn_captions: bool, seconds: Option<f64>, choices: &Choices) -> Plan {
    let scored = choices.answers_any(&course);
    let unanswered = if scored { answers::settle(&mut course) } else { Default::default() };
    let words = words(&course);
    let last = course.slides().last().map(|s| s.id().clone());
    let mut plan = Plan { stays: HashMap::new(), skip: Vec::new(), acts: HashMap::new(), notes: Vec::new(), course: course.clone() };
    if !unanswered.is_empty() {
        plan.notes.push(format!("The questions on {} slides are shown but not answered: the course draws too many questions for one video.", unanswered.len()));
    }
    course.navigation.mode = NavigationMode::Free;
    course.navigation.video_guard = VideoGuard::Off;
    course.script = None;
    let player = course.player.get_or_insert_with(PlayerConfig::default);
    player.show_captions = burn_captions;
    player.glossary_in_text = false;
    player.works_offline = false;
    let layout = course.theme.player.get_or_insert_with(Default::default);
    let empty = || Some(Region { widgets: Some(Vec::new()), ..Region::default() });
    layout.regions.top = empty();
    layout.regions.bottom = empty();
    layout.regions.left = empty();
    layout.regions.right = empty();
    layout.regions.overlay = empty();
    // Never the phone layout, however narrow the slide.
    layout.phone.breakpoint = Some(320.0);

    let mut from_the_web = 0usize;
    for scene in &mut course.scenes {
        scene.locked = false;
        for slide in &mut scene.slides {
            if !scored && matches!(slide.kind, SlideKind::Results { .. }) {
                plan.skip.push(slide.id().clone());
            }
            from_the_web += slide.all_blocks().iter().filter(|b| matches!(&b.kind, BlockKind::Embed { .. }) || matches!(&b.kind, BlockKind::Video { provider, .. } if *provider != VideoProvider::SelfHosted)).count();
            let mut stay = pace(slide, lengths, words.get(slide.id()).copied().unwrap_or(0), seconds, scored);
            let seen = slide.base.timeline.as_ref().map_or(0.0, |t| t.duration);
            let acts = (!unanswered.contains(slide.id())).then(|| answers::acts(slide, &course.question_pools, choices, seen, Some(slide.id()) == last.as_ref())).flatten();
            if let Some((acts, until)) = acts {
                // The slide goes on by itself only if what is done doesn't.
                stay = stay.max(until);
                slide.base.advance_delay_ms = (stay - seen).round() as u64;
                plan.acts.insert(slide.id().clone(), acts);
            }
            plan.stays.insert(slide.id().clone(), stay);
        }
    }
    if from_the_web > 0 {
        plan.notes.push(format!(
            "{from_the_web} object{} from the web (YouTube, Vimeo or embedded pages) {} blank in the video: nothing is fetched from the internet while it is made.",
            if from_the_web == 1 { "" } else { "s" },
            if from_the_web == 1 { "is" } else { "are" }
        ));
    }
    plan.course = course;
    plan
}

/// Make `slide` move on by itself; returns how long it stays, in ms.
fn pace(slide: &mut Slide, lengths: &HashMap<MediaSrc, f64>, words: usize, seconds: Option<f64>, scored: bool) -> f64 {
    let by_itself = slide.base.advance_behavior == AdvanceBehavior::Auto || slide.base.timeline.as_ref().is_some_and(|t| t.auto_advance);
    let question = matches!(slide.kind, SlideKind::Quiz { .. } | SlideKind::QuizPool { .. });
    let score = matches!(slide.kind, SlideKind::Results { .. });
    let results = score && !scored;

    // What would stop the slide, or leave it.
    let allowed = |a: &TriggerAction, alone: bool| {
        !(alone && matches!(a, TriggerAction::SubmitResults)) && !matches!(
            a,
            TriggerAction::PauseTimeline
                | TriggerAction::RestartTimeline
                | TriggerAction::LockNavigation { .. }
                | TriggerAction::OpenUrl { .. }
                | TriggerAction::ExitCourse
                | TriggerAction::OpenLightbox { .. }
                | TriggerAction::RestartCourse
                // It takes its own time: no two recordings would be alike.
                | TriggerAction::RunJavaScript { .. }
        )
    };
    let base = &mut slide.base;
    base.script = None;
    for t in &mut base.triggers {
        let alone = happens_alone(&t.event);
        t.actions.retain(|a| allowed(a, alone));
    }
    base.triggers.retain(|t| !t.actions.is_empty());
    for l in &mut base.layers {
        l.pause_base_timeline = false;
    }
    if let Some(t) = &mut base.timeline {
        t.looping = false;
        t.cue_points.iter_mut().for_each(|c| c.pause_timeline = false);
    }

    // The narration, whether or not the learner had to ask for it.
    let mut narration = 0.0f64;
    if let Some(a) = &mut base.audio {
        a.autoplay = true;
        narration = a.src.values().filter_map(|s| lengths.get(s)).copied().fold(a.length_ms(), f64::max);
    }
    let visual = Player::timeline_length(slide);
    let mut length = visual.max(narration);
    if !by_itself && narration <= 0.0 && !results {
        let reading = (words as f64 / WORDS_PER_SECOND * 1000.0 + 2_000.0).clamp(READING_MS.0, READING_MS.1);
        let reading = if question || score { reading.max(QUESTION_MS) } else { reading };
        length = match seconds {
            Some(s) => length.max(s * 1000.0),
            None => length.max(reading).max(if visual > 0.0 { visual + LOOK_MS } else { 0.0 }),
        };
    }

    // Video and sound: what starts by itself plays through; what a learner
    // would press play on takes its turn after the narration.
    let mut started = Vec::new();
    let mut turn = narration;
    for p in slide.base.blocks.iter().flat_map(plays) {
        let lasts = lengths.get(p.src).copied().unwrap_or(0.0);
        let triggered = slide.base.triggers.iter().any(|t| happens_alone(&t.event) && t.actions.iter().any(|a| matches!(a, TriggerAction::PlayMedia { object_id } if object_id == p.id)));
        if p.autoplay {
            length = length.max(p.from_ms + lasts);
            turn = turn.max(p.from_ms + lasts);
        } else if p.shown && !triggered && lasts > 0.0 {
            let at = turn.max(p.from_ms);
            started.push((at, p.id.clone()));
            turn = at + lasts;
            length = length.max(turn);
        }
    }

    // Layers that come up by themselves are seen through to their end.
    let mut after_end = 0.0f64;
    for l in &slide.base.layers {
        let lasts = Player::layer_length(l);
        if l.visible {
            length = length.max(lasts);
        }
        for at in shown_at(slide, l) {
            match at {
                Some(at) => length = length.max(at + lasts.max(if by_itself { 0.0 } else { LOOK_MS })),
                None => after_end = after_end.max(lasts.max(LOOK_MS)),
            }
        }
    }

    if results {
        length = 0.0;
        started.clear();
        slide.base.audio = None;
        slide.base.triggers.clear();
        after_end = 0.0;
    }
    let base = &mut slide.base;
    for (at, object_id) in started {
        base.triggers.push(Trigger {
            id: Id::new(),
            name: None,
            // Just after the start: the slide's clock has to cross it.
            event: TriggerEvent::TimelineReach { cue_point_id: None, time: Some(at.max(1.0)), layer_id: None },
            conditions: Vec::new(),
            state_conditions: Vec::new(),
            actions: vec![TriggerAction::PlayMedia { object_id }],
            once: false,
            enabled: true,
        });
    }
    base.timeline.get_or_insert_with(Default::default).duration = length;
    base.advance_behavior = AdvanceBehavior::Auto;
    let mut delay = if by_itself { base.advance_delay_ms as f64 } else if narration > 0.0 { BREATH_MS } else { 0.0 };
    if results {
        delay = 0.0;
    }
    delay = delay.max(after_end);
    base.advance_delay_ms = delay.round() as u64;
    length + delay
}

/// Whether an event comes about with nobody at the controls.
fn happens_alone(e: &TriggerEvent) -> bool {
    matches!(e, TriggerEvent::SlideStart | TriggerEvent::TimelineReach { .. } | TriggerEvent::TimelineEnd | TriggerEvent::LayerStart { .. })
}

/// When `layer` is shown by itself: ms into the slide, or `None` at its end.
fn shown_at(slide: &Slide, layer: &SlideLayer) -> Vec<Option<f64>> {
    let cues = slide.base.timeline.as_ref().map(|t| t.cue_points.as_slice()).unwrap_or_default();
    slide
        .base
        .triggers
        .iter()
        .filter(|t| t.enabled && t.actions.iter().any(|a| matches!(a, TriggerAction::ShowLayer { layer_id } | TriggerAction::ToggleLayer { layer_id } if layer_id == &layer.id)))
        .filter_map(|t| match &t.event {
            TriggerEvent::SlideStart => Some(Some(0.0)),
            TriggerEvent::TimelineReach { cue_point_id: Some(c), .. } => cues.iter().find(|x| &x.id == c).map(|x| Some(x.time)),
            TriggerEvent::TimelineReach { time: Some(at), layer_id: None, .. } => Some(Some(*at)),
            TriggerEvent::TimelineEnd => Some(None),
            _ => None,
        })
        .collect()
}

/// How many words there are to read on each slide.
fn words(course: &Course) -> HashMap<Id, usize> {
    let mut parts = Parts::default();
    (parts.notes, parts.narration, parts.alt_text, parts.triggers, parts.layers) = (false, false, false, false, false);
    let doc = review_document(course, &parts, None, &Labels::default());
    let mut out: HashMap<Id, usize> = HashMap::new();
    let mut on = None;
    let count = |runs: &[scormcraft_export::Run]| runs.iter().map(|r| r.text.split_whitespace().count()).sum::<usize>();
    for b in &doc.blocks {
        let n = match b {
            Said::Picture { key, .. } => {
                on = Some(key.slide.clone());
                0
            }
            Said::Paragraph(runs) => count(runs),
            Said::List { items, .. } => items.iter().map(|i| count(i)).sum(),
            _ => 0,
        };
        if let Some(id) = &on {
            *out.entry(id.clone()).or_default() += n;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id(n: u8) -> String {
        format!("00000000-0000-4000-8000-0000000000{n:02}")
    }

    fn course(slide: serde_json::Value) -> Course {
        let mut s = json!({ "id": id(1), "name": "S", "type": "content" });
        s.as_object_mut().unwrap().extend(slide.as_object().unwrap().clone());
        let c = json!({ "id": id(9), "metadata": { "title": { "en": "T" }, "language": "en" }, "scenes": [{ "id": id(8), "name": "S", "slides": [s] }] });
        Course::from_json(&c.to_string()).unwrap()
    }

    fn block(n: u8, more: serde_json::Value) -> serde_json::Value {
        let mut b = json!({ "id": id(n), "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 100 } });
        b.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        b
    }

    fn go(slide: serde_json::Value, lengths: &[(&str, f64)], seconds: Option<f64>) -> (Slide, f64) {
        let lengths = lengths.iter().map(|(s, ms)| (MediaSrc::try_from(*s).unwrap(), *ms)).collect();
        let plan = prepare(course(slide), &lengths, false, seconds, &Choices::default());
        plan.course.check_ok();
        let s = plan.course.slides().next().unwrap().clone();
        let stay = plan.stays[s.id()];
        (s, stay)
    }

    trait CheckOk {
        fn check_ok(&self);
    }
    impl CheckOk for Course {
        fn check_ok(&self) {
            use scormcraft_core::Validate;
            self.check().unwrap();
        }
    }

    #[test]
    fn a_slide_stays_long_enough_to_read_unless_told_how_long() {
        let text = |n: usize| json!({ "blocks": [block(2, json!({ "type": "text", "content": { "en": "word ".repeat(n) } }))] });
        assert_eq!(go(text(1), &[], None).1, 4_000.0);
        assert_eq!(go(text(25), &[], None).1, 12_000.0);
        assert_eq!(go(text(1000), &[], None).1, 30_000.0);
        assert_eq!(go(text(25), &[], Some(7.0)).1, 7_000.0);
    }

    #[test]
    fn a_narrated_slide_lasts_as_long_as_its_recording() {
        let (s, stay) = go(json!({ "audio": { "src": { "en": "media/a.mp3" }, "autoplay": false } }), &[("media/a.mp3", 5_000.0)], Some(60.0));
        assert_eq!(stay, 5_800.0, "and a breath");
        assert!(s.base.audio.unwrap().autoplay);
    }

    #[test]
    fn a_slide_that_moves_on_by_itself_keeps_its_own_time() {
        let (_, stay) = go(json!({ "advanceBehavior": "auto", "advanceDelayMs": 500, "timeline": { "duration": 2000 } }), &[], None);
        assert_eq!(stay, 2_500.0);
    }

    #[test]
    fn nothing_waits_for_a_learner() {
        let (s, _) = go(
            json!({
                "timeline": { "duration": 3000, "loop": true, "cuePoints": [{ "id": id(3), "time": 1000, "pauseTimeline": true }] },
                "layers": [{ "id": id(4), "name": "L", "visible": true, "pauseBaseTimeline": true }],
                "triggers": [
                    { "id": id(5), "event": { "type": "slideStart" }, "actions": [{ "type": "pauseTimeline" }, { "type": "showLayer", "layerId": id(4) }] },
                    { "id": id(6), "event": { "type": "slideStart" }, "actions": [{ "type": "lockNavigation" }] }
                ]
            }),
            &[],
            None,
        );
        let t = s.base.timeline.unwrap();
        assert!(!t.looping && !t.cue_points[0].pause_timeline && !s.base.layers[0].pause_base_timeline);
        assert_eq!(s.base.triggers.len(), 1);
        assert_eq!(s.base.triggers[0].actions.len(), 1);
    }

    #[test]
    fn videos_take_their_turn_after_the_narration() {
        let video = |n: u8, src: &str| block(n, json!({ "type": "video", "src": src }));
        let (s, stay) = go(
            json!({ "audio": { "src": { "en": "media/a.mp3" } }, "blocks": [video(2, "media/1.mp4"), video(3, "media/2.mp4")] }),
            &[("media/a.mp3", 2_000.0), ("media/1.mp4", 3_000.0), ("media/2.mp4", 4_000.0)],
            None,
        );
        let at: Vec<f64> = s.base.triggers.iter().filter_map(|t| if let TriggerEvent::TimelineReach { time, .. } = &t.event { *time } else { None }).collect();
        assert_eq!(at, [2_000.0, 5_000.0]);
        assert_eq!(stay, 9_800.0);
    }

    #[test]
    fn a_layer_shown_at_the_end_is_seen() {
        let (_, stay) = go(
            json!({
                "timeline": { "duration": 5000 },
                "layers": [{ "id": id(4), "name": "L", "timeline": { "duration": 2500 } }],
                "triggers": [{ "id": id(5), "event": { "type": "timelineEnd" }, "actions": [{ "type": "showLayer", "layerId": id(4) }] }]
            }),
            &[],
            None,
        );
        assert_eq!(stay, 5_000.0 + LOOK_MS + 2_500.0);
    }

    #[test]
    fn a_score_nobody_earned_is_left_out() {
        let go = |choices: &Choices| prepare(course(json!({ "type": "results" })), &HashMap::new(), false, None, choices);
        let plan = go(&Choices::default());
        assert_eq!(plan.skip.len(), 1);
        assert_eq!(plan.stays.values().copied().collect::<Vec<_>>(), [0.0]);
        // One that was earned is shown.
        let plan = go(&Choices { answers: answers::Answers::Right, ..Choices::default() });
        assert!(plan.skip.is_empty());
        assert_eq!(plan.stays.values().copied().collect::<Vec<_>>(), [QUESTION_MS]);
    }
}
