//! The running player: owns the engine, drives its clock, routes learner
//! input to it, and carries out its effects.

use crate::i18n::tr;
use std::collections::BTreeMap;
use std::sync::Arc;

use dioxus::prelude::*;
use scormcraft_core::schema::{
    Course, FeedbackStyle, LocalizedString, PhonePanels, RegionName, SlideTransition, StageSize, SwipeDirection, TransitionType,
};
use scormcraft_core::{Id, LocaleKey};
use scormcraft_player::{Answer, Effect, Input, Player as Engine, Refusal};
use scormcraft_render::components::panorama::PanoramaWords;
use scormcraft_render::components::{BlockEvent, Captions, Env, Glossary, MorphFrom, ReducedMotion, Reflow, Stage, View};
use scormcraft_core::schema::{GlossaryEntry, Question};
use scormcraft_render::terms::TermIndex;
use scormcraft_render::css::{Assets, BaseUrl};

use crate::chrome::{activation_stays_here, Bar};
use crate::dialog::Dialog;
use crate::captions::CaptionSettings;
use crate::focus;
use crate::prefs::{self, CaptionLook, CaptionPrefs, Prefs};
use crate::icons::{self, Icon};
use crate::guard::{mobile_device, use_video_guard, GuardDialog};
use crate::lms::{self, Delivery, Lms};
use crate::look::look;
use crate::narration::{Narration, Want};
use crate::panels::{available, Popup, SideContent, SidePanel};
use crate::quiz::{unanswered, FeedbackDialog, QuizPanel};
use crate::shell::{use_shell, Exit, Shell};
use crate::skin::{key_name, press, SkinView};
use crate::transition::{self, moves_going, Incoming, Leaving, Outgoing};

pub const STYLES: &str = include_str!("player.css");

/// How often the engine's clock advances.
const TICK_MS: u32 = 50;

/// A transient message for the learner.
#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    pub text: String,
    pub style: FeedbackStyle,
}

/// The last answer checked, for the feedback dialog.
#[derive(Debug, Clone, PartialEq)]
pub struct Graded {
    pub id: Id,
    pub grade: scormcraft_player::Grade,
    pub attempts: u32,
    /// Tries still allowed, when the question has a limit.
    pub left: Option<u32>,
    /// The layer of the slide that says so, in place of the dialog.
    pub layer: Option<Id>,
}

/// Shared, reactive handle the player's child components use.
#[derive(Clone, Copy)]
pub struct Ctl {
    pub engine: Signal<Engine>,
    pub view: Signal<View>,
    pub toast: Signal<Option<Toast>>,
    /// The glossary entry the learner asked about, and what had focus then.
    term: Signal<Option<(GlossaryEntry, Option<focus::Focusable>)>>,
    pub last_grade: Signal<Option<Graded>>,
    /// How the last answer went, for screen readers, while a layer of the
    /// slide shows it.
    verdict: Signal<String>,
    /// Whether the feedback dialog for `last_grade` is up.
    pub feedback_open: Signal<bool>,
    /// The last answer checked to each of this slide's questions.
    pub grades: Signal<BTreeMap<Id, Graded>>,
    /// Counts "Try again" by question, so its answer inputs start over.
    pub retries: Signal<BTreeMap<Id, u32>>,
    /// The answers the learner has entered and not yet submitted.
    pub drafts: Signal<BTreeMap<Id, Answer>>,
    /// The answers last checked on this slide, right or wrong.
    pub(crate) checked: Signal<BTreeMap<Id, Answer>>,
    /// Playback speed of the slide clock and the media.
    pub speed: Signal<f64>,
    /// Volume, 0 to 1.
    pub volume: Signal<f64>,
    pub muted: Signal<bool>,
    pub locale: Signal<String>,
    /// How the learner wants subtitles to look.
    pub caption: Signal<CaptionPrefs>,
    /// Whether a skin's filter changes how the slide looks.
    pub(crate) screen_effect: Signal<bool>,
    /// Whether the learner's choices are kept for next time.
    remember: bool,
    /// Base URL that relative media paths resolve against.
    pub base: Signal<String>,
    /// The slide's voiceover audio.
    pub narration: Narration,
    /// The course's JavaScript that waits to be run.
    pub(crate) scripts: Signal<crate::script::Queue>,
    /// Where focus was when each open layer appeared.
    layer_focus: Signal<Vec<Option<crate::focus::Focusable>>>,
    /// The LMS the course runs in, if any.
    lms: Signal<Option<Lms>>,
    /// What became of the learner's progress, once they have left.
    pub(crate) left: Signal<Option<Delivery>>,
    /// Whether the video guard's "Please wait" dialog is up.
    pub guard_open: Signal<bool>,
    /// The live session the page is part of.
    pub(crate) live: Option<crate::live::Live>,
}

impl Ctl {
    pub fn send(self, input: Input) {
        if self.live.is_some_and(|live| live.share(self, &input)) {
            return;
        }
        // In a live session, an answer to the class's question waits for the
        // results. There is one question on the slide then.
        let answer = match &input {
            Input::Submit { id, answer } => Some((id, answer)),
            Input::SubmitSet { answers } => answers.first().map(|(id, a)| (id, a)),
            _ => None,
        };
        if let (Some(live), Some((id, answer))) = (self.live, answer) {
            let question = self.engine.peek().slide_questions().into_iter().find(|q| &q.base.id == id).cloned();
            if question.is_some_and(|q| live.hold(&q, answer)) {
                return;
            }
        }
        self.send_now(input);
    }

    /// [`Ctl::send`], with an answer that has waited long enough.
    pub(crate) fn send_now(mut self, input: Input) {
        // Each answer with its question, found before a trigger leaves the slide.
        let submitted: Vec<(Question, Answer)> = {
            let answers: Vec<(&Id, &Answer)> = match &input {
                Input::Submit { id, answer } => vec![(id, answer)],
                Input::SubmitSet { answers } => answers.iter().map(|(id, a)| (id, a)).collect(),
                _ => Vec::new(),
            };
            let engine = self.engine.peek();
            let questions = if answers.is_empty() { Vec::new() } else { engine.slide_questions() };
            answers.into_iter().filter_map(|(id, a)| Some(((*questions.iter().find(|q| &q.base.id == id)?).clone(), a.clone()))).collect()
        };
        let whole = matches!(input, Input::SubmitSet { .. });
        // Answered by a click on the slide: what follows is up to its triggers.
        let by_click = matches!(input, Input::Click { .. });
        let effects = {
            let mut engine = self.engine.write();
            // The video guard's timers run on the wall clock.
            engine.set_wall_clock(scormcraft_platform::epoch_ms());
            engine.handle(input)
        };
        // The wait is over: the dialog has nothing left to say.
        if *self.guard_open.peek() && self.engine.peek().video_guard_wait().is_none() {
            self.guard_open.set(false);
        }
        self.sync();
        for e in &effects {
            if let Effect::Graded { id, .. } = e {
                if let Some((_, answer)) = submitted.iter().find(|(q, _)| &q.base.id == id) {
                    self.checked.write().insert(id.clone(), answer.clone());
                }
            }
        }
        // What was said before the verdict ("Nothing left to submit.") is over.
        if effects.iter().any(|e| matches!(e, Effect::Graded { .. })) {
            self.toast.set(None);
        }
        // A graded answer goes to the LMS as it is given.
        if let Some(lms) = self.lms.peek().clone() {
            for e in &effects {
                if let Effect::Graded { id, grade, attempts, .. } = e {
                    if let Some((q, answer)) = submitted.iter().find(|(q, _)| &q.base.id == id) {
                        lms.answered(q, answer, grade, *attempts);
                    }
                }
            }
        }
        if effects.iter().any(|e| matches!(e, Effect::VariableChanged { .. } | Effect::BlockState { .. } | Effect::SlideEntered { .. })) && self.scripts.peek().on {
            self.scripts.write().changed();
        }
        let changed = effects.iter().any(|e| matches!(e, Effect::SlideEntered { .. } | Effect::Status { .. } | Effect::Graded { .. }));
        for e in effects {
            // "When the answer is wrong, submit" would answer for ever. One
            // question may still send the others.
            if whole && matches!(e, Effect::SubmitAnswers) {
                continue;
            }
            if by_click && matches!(e, Effect::Graded { .. }) {
                continue;
            }
            self.apply(e);
        }
        self.narrate();
        if changed {
            self.track(false);
        }
    }

    /// Tell the LMS how the learner is doing, and save their place; with
    /// `end`, finish the session too. Does nothing outside an LMS.
    fn track(self, end: bool) {
        let Some(lms) = self.lms.peek().clone() else { return };
        let Ok(engine) = self.engine.try_read() else { return };
        let state = engine.state();
        let suspend = scormcraft_player::lms::encode_state(state, lms.suspend_limit());
        let location = engine.current_slide().id().to_string();
        let progress = scormcraft_player::lms::Progress {
            completed: state.completed,
            passed: state.passed,
            // Before any answer the score would read 0, which an LMS shows as a fail.
            score: engine.score().filter(|_| engine.has_scored_answers()),
            location: &location,
            suspend_data: &suspend,
            session_ms: lms.session_ms(),
        };
        let first = state.answers.values().filter(|a| a.grade.correct && a.attempts == 1).count();
        lms.questions(state.answers.len(), first, state.retries);
        if end {
            lms.finish(&progress);
        } else {
            lms.report(&progress);
        }
    }

    /// The learner's locale, else the course's language.
    pub(crate) fn locale_key(&self) -> LocaleKey {
        let fallback = self.engine.read().course().metadata.language.clone();
        LocaleKey::try_from(self.locale.read().as_str()).unwrap_or(fallback)
    }

    /// Keep the voiceover in step with the engine's clock.
    fn narrate(self) {
        let locale = self.locale_key();
        let e = self.engine.read();
        let want = Want {
            slide: e.current_slide().id().clone(),
            url: e.narration_src(&locale).map(|src| BaseUrl(self.base.read().clone()).url(src)),
            autoplay: e.narration_autoplay(),
            running: e.narration_running(),
            at_ms: e.state().slide_ms,
            rate: *self.speed.peek(),
            volume: if *self.muted.peek() { 0.0 } else { *self.volume.peek() },
        };
        drop(e);
        self.narration.sync(want);
    }

    /// Keep a choice for next time, where the player does that.
    fn keep(self, change: impl FnOnce(&mut Prefs)) {
        if self.remember {
            prefs::update(change);
        }
    }

    /// Subtitles on or off.
    pub fn set_captions(self, on: bool) {
        self.send(Input::SetCaptions { on });
        self.keep(|p| p.subtitles = Some(on));
    }

    /// A skin's filter on or off.
    pub(crate) fn set_screen_effect(mut self, on: bool) {
        self.screen_effect.set(on);
        self.keep(|p| p.screen_effect = Some(on));
    }

    /// How subtitles look.
    pub fn set_caption_look(mut self, caption: CaptionPrefs) {
        self.caption.set(caption);
        self.keep(|p| p.caption = caption);
    }

    pub fn set_speed(mut self, speed: f64) {
        self.speed.set(speed);
        self.keep(|p| p.speed = Some(speed));
        self.levels();
    }

    pub fn set_volume(mut self, volume: f64) {
        self.volume.set(volume.clamp(0.0, 1.0));
        self.keep(|p| p.volume = Some(volume));
        self.muted.set(false);
        self.levels();
    }

    pub fn set_muted(mut self, muted: bool) {
        self.muted.set(muted);
        self.levels();
    }

    /// Carry the speed and volume to the narration and to the media on the slide.
    fn levels(self) {
        self.narrate();
        let volume = if *self.muted.peek() { 0.0 } else { *self.volume.peek() };
        media_levels(volume, *self.speed.peek());
    }

    /// Submit the answers entered on this slide, from one button outside the
    /// questions. Questions already answered right are left alone, and so are
    /// answers that were checked and not changed since: trying again with the
    /// same one would only cost an attempt.
    pub fn submit_all(self) {
        let questions: Vec<_> = self.engine.read().slide_questions().into_iter().cloned().collect();
        let mut answers = Vec::new();
        let mut open = false;
        for q in questions {
            let id = q.base.id.clone();
            if self.engine.read().state().answers.get(&id).is_some_and(|r| r.grade.correct) {
                continue;
            }
            let answer = self.drafts.peek().get(&id).cloned().or_else(|| unanswered(&q.kind));
            match answer {
                Some(answer) if self.checked.peek().get(&id) == Some(&answer) => {}
                Some(answer) => answers.push((id, answer)),
                None => open = true,
            }
        }
        let ids: Vec<Id> = answers.iter().map(|(id, _)| id.clone()).collect();
        let sent = !ids.is_empty();
        let slide = self.engine.peek().current_slide().id().clone();
        if sent {
            self.send(Input::SubmitSet { answers });
        }
        if open && self.engine.peek().current_slide().id() == &slide {
            self.info(rejected_text(true));
        }
        let wrong = ids.iter().find_map(|id| self.grades.peek().get(id).filter(|g| !g.grade.correct).cloned());
        // One message for all of them: the first that needs another look.
        if let Some(wrong) = wrong {
            self.tell(wrong);
        }
        if !sent && !open {
            self.info(tr("Nothing left to submit."));
        }
    }

    /// Say how an answer went: in the feedback dialog, or, when the slide has
    /// a layer for it (which the engine shows), in words for screen readers.
    fn tell(mut self, g: Graded) {
        let said = if g.layer.is_some() { crate::quiz::verdict(&g) } else { String::new() };
        self.verdict.set(said);
        self.feedback_open.set(g.layer.is_none());
        self.last_grade.set(Some(g));
    }

    /// Clear a question for another try.
    pub fn try_again(self, id: &Id) {
        // The whole team tries again.
        if let Some(live) = self.live.filter(|l| l.in_team()) {
            return live.again(self, id);
        }
        self.clear(id);
        // Its inputs start afresh, so what had focus is gone. After the
        // dialog or layer that asked has given focus back.
        let sel = ["input", "button", "select", "textarea"].map(|tag| format!("[data-question=\"{id}\"] {tag}")).join(", ");
        spawn(async move {
            scormcraft_platform::sleep(50).await;
            focus::focus_selector(&sel);
        });
    }

    /// Forget what was entered for a question, and how it went.
    pub(crate) fn clear(mut self, id: &Id) {
        self.drafts.write().remove(id);
        self.checked.write().remove(id);
        *self.retries.write().entry(id.clone()).or_default() += 1;
        self.grades.write().remove(id);
    }

    /// On to the next slide, when this one's work is done.
    pub fn move_on(self) {
        let engine = self.engine.read();
        let answers = &engine.state().answers;
        let left = engine.slide_questions().iter().any(|q| !answers.contains_key(&q.base.id));
        let done = !left && engine.slide_complete(engine.current_slide());
        drop(engine);
        if done {
            self.send(Input::Next);
        }
    }

    /// Whether the course is running inside an LMS.
    pub fn in_lms(&self) -> bool {
        self.lms.peek().is_some()
    }

    /// The learner chose to leave: end the LMS session, and try to close
    /// the window (a browser only allows it for a window a script opened).
    /// False when they have to stay, and are told why.
    pub fn leave(self) -> bool {
        if self.cut_off() {
            self.info(tr("You're offline, so your progress can't be sent yet. Keep this window open until you're back online."));
            return false;
        }
        self.track(true);
        self.narration.stop();
        if self.in_lms() {
            self.settle();
        } else {
            close_window();
            // Still here: the browser keeps a window it didn't open by script.
            self.info(tr("You can close this window now."));
        }
        true
    }

    /// After the learner has left: see what became of their progress, say
    /// so, and close the window once it has all arrived. Called until then.
    pub(crate) fn settle(mut self) {
        let Some(now) = self.lms.peek().as_ref().filter(|l| l.finished()).map(Lms::delivery) else { return };
        if *self.left.peek() == Some(now) {
            return;
        }
        // Between two tries it is still waiting.
        if now == Delivery::Sending && self.left.peek().is_some() {
            return;
        }
        self.left.set(Some(now));
        self.info(left_text(now));
        if now == Delivery::Saved {
            match self.lms.peek().as_ref().and_then(Lms::return_url) {
                Some(url) => go_to(&url),
                None => close_window(),
            }
        }
    }

    /// Whether the LMS can't be reached. Ending the session then would lose
    /// what it hasn't been told.
    fn cut_off(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        return self.in_lms() && !crate::offline::online();
        #[cfg(not(target_arch = "wasm32"))]
        false
    }

    /// How what the LMS was last told stands; a course on its own saves nothing.
    fn delivery(&self) -> Delivery {
        self.lms.peek().as_ref().map_or(Delivery::Saved, Lms::delivery)
    }

    /// Whether a report to the LMS is on its way.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn busy(&self) -> bool {
        self.lms.peek().as_ref().is_some_and(Lms::busy)
    }

    /// The connection dropped or came back. `kept`: every file of the course
    /// is in this browser.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn connection_changed(self, online: bool, kept: bool) {
        // They have left, and there is nothing to wait for.
        if self.lms.peek().as_ref().is_some_and(|l| l.finished() && !l.unsent()) {
            return;
        }
        if online {
            self.info(tr("You're back online."));
            self.send_again();
            return;
        }
        self.info(match (self.in_lms(), kept) {
            (true, true) => tr("You're offline, but you can carry on. Keep this window open: your progress will be sent when you're back online."),
            (true, false) => tr("You're offline, so parts of the course may not load. Keep this window open: your progress will be sent when you're back online."),
            (false, true) => tr("You're offline, but you can carry on."),
            (false, false) => tr("You're offline, so parts of the course may not load."),
        });
    }

    /// Whether the LMS is still to be told something.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn unsent(&self) -> bool {
        self.lms.peek().as_ref().is_some_and(Lms::unsent)
    }

    /// Tell the LMS again where the learner stands, and what it missed.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn send_again(self) {
        let sent = self.lms.peek().as_ref().is_some_and(Lms::send_again);
        if !sent {
            self.track(false);
        }
    }

    /// The learner chose to hear the narration.
    pub fn play_narration(self) {
        let at_ms = self.engine.read().state().slide_ms;
        self.narration.play_now(at_ms);
    }

    fn sync(mut self) {
        let e = self.engine.read();
        let s = e.state();
        let next = View {
            slide_ms: s.slide_ms,
            layer_ms: s.layer_ms.clone(),
            states: e.block_states(),
            classes: s.classes.clone(),
            layers: s.layers.clone(),
            values: e.text_values(),
            timed: false,
            path_ms: s.path_ms,
            path_runs: s.path_runs.clone(),
        };
        drop(e);
        if *self.view.peek() != next {
            self.view.set(next);
        }
    }

    pub fn text(&self, s: &LocalizedString) -> String {
        let e = self.engine.read();
        let fallback = e.course().metadata.language.as_str().to_owned();
        s.resolve(&self.locale.read(), &fallback).unwrap_or_default().to_owned()
    }

    /// A script went wrong. The author sees it in the preview; for a learner
    /// it means nothing, and it goes to the browser's console.
    pub(crate) fn script_problem(mut self, problem: &str) {
        let problem: String = problem.chars().take(300).collect();
        script_log(&problem);
        if !self.remember {
            self.toast.set(Some(Toast { text: trf!("JavaScript: {problem}", problem = problem), style: FeedbackStyle::Error }));
        }
    }

    fn apply(mut self, effect: Effect) {
        match effect {
            Effect::SlideEntered { .. } => {
                self.last_grade.set(None);
                self.verdict.set(String::new());
                self.grades.write().clear();
                self.feedback_open.set(false);
                self.drafts.write().clear();
                self.checked.write().clear();
                self.toast.set(None);
                self.term.set(None);
                if self.scripts.peek().on {
                    let code = self.engine.peek().current_slide().base.script.clone();
                    self.scripts.write().push("Slide", code.as_deref().unwrap_or_default());
                }
                // The new slide's media start at the learner's speed and volume.
                let (volume, speed) = (if *self.muted.peek() { 0.0 } else { *self.volume.peek() }, *self.speed.peek());
                spawn(async move {
                    scormcraft_platform::sleep(100).await;
                    media_levels(volume, speed);
                });
            }
            Effect::LayerShown { layer_id } => {
                // Focus goes into a layer that opens as a dialog, and back
                // to where it was when the layer closes.
                let before = focus::active();
                self.layer_focus.write().push(before);
                let sel = format!("[data-layer=\"{layer_id}\"]");
                spawn(async move {
                    scormcraft_platform::sleep(0).await;
                    focus::focus_selector(&sel);
                });
            }
            Effect::LayerHidden { .. } => {
                let back = self.layer_focus.write().pop().flatten();
                focus::focus_later(back);
            }
            Effect::PlayMedia { block_id } => media(&block_id, true),
            Effect::PauseMedia { block_id } => media(&block_id, false),
            Effect::PlayAudio { src } => play_audio(&self.base.read(), &src, 1.0),
            Effect::OpenUrl { .. } | Effect::ExitCourse if self.live.is_some_and(|l| l.by_others()) => {}
            Effect::OpenUrl { url, new_tab } => open_url(&url, new_tab),
            Effect::Feedback { message, style } => {
                let text = self.text(&message);
                self.toast.set(Some(Toast { text, style }));
            }
            Effect::Graded { id, grade, attempts, attempts_left, layer } => {
                let graded = Graded { id, grade, attempts, left: attempts_left, layer };
                self.grades.write().insert(graded.id.clone(), graded.clone());
                self.tell(graded);
            }
            Effect::FeedbackClosed { id, retry, covered } => {
                self.verdict.set(String::new());
                if retry {
                    self.try_again(&id);
                } else if !covered {
                    self.move_on();
                }
            }
            Effect::AnswerRejected { incomplete, .. } => self.info(rejected_text(incomplete)),
            Effect::Refused { reason: Refusal::VideoGuard } => self.guard_open.set(true),
            Effect::Refused { reason } => {
                if let Some(text) = refusal_text(reason) {
                    self.info(text);
                }
            }
            Effect::Status { completed, passed, score } => {
                tracing_status(completed, passed, score);
            }
            Effect::SubmitAnswers => self.submit_all(),
            Effect::ExitCourse => {
                self.leave();
            }
            Effect::RunJavaScript { code } => self.scripts.write().push("Trigger", &code),
            Effect::ScriptProblem { message } => self.script_problem(&message),
            Effect::TriggerLimit { slide_id } => {
                trigger_limit_log(&slide_id);
                self.info(tr("Something on this slide kept repeating, so it was stopped."));
            }
            _ => {}
        }
    }

    /// Put the definition away, and focus back where it was.
    fn close_term(mut self) {
        let open = self.term.write().take();
        if let Some((_, back)) = open {
            focus::focus_later(back);
        }
    }

    /// Show an informational toast.
    fn info(mut self, text: &str) {
        self.toast.set(Some(Toast { text: text.into(), style: FeedbackStyle::Info }));
    }
}

fn rejected_text(incomplete: bool) -> &'static str {
    if incomplete { tr("Please answer before submitting.") } else { tr("That answer can't be accepted.") }
}

/// What the learner is told when the engine refuses. The rest (at the start
/// or end, back not allowed, an unknown trigger target) pass silently.
fn refusal_text(reason: Refusal) -> Option<&'static str> {
    Some(match reason {
        Refusal::SlideIncomplete => tr("Finish this slide to continue."),
        Refusal::Led => tr("Your trainer changes the slides."),
        Refusal::Locked => tr("Navigation is locked for now."),
        Refusal::NotVisited | Refusal::SceneLocked => tr("That part of the course isn't available yet."),
        Refusal::NoAttemptsLeft => tr("No attempts left for this question."),
        _ => return None,
    })
}

// Media is driven through web-sys rather than `document::eval`: eval needs
// `'unsafe-eval'` in a page's Content-Security-Policy, and the studio's
// policy doesn't allow it.

pub(crate) fn play_audio(base: &str, src: &scormcraft_core::MediaSrc, volume: f64) {
    let url = BaseUrl(base.to_owned()).url(src);
    #[cfg(not(target_arch = "wasm32"))]
    crate::native::play_audio(&url, volume);
    #[cfg(target_arch = "wasm32")]
    if let Ok(audio) = web_sys::HtmlAudioElement::new_with_src(&url) {
        audio.set_volume(volume);
        // A refusal (autoplay policy) rejects the promise; nothing to do.
        let _ = audio.play();
    }
}

/// Opened without an opener or referrer, so the page can't reach back into
/// the player.
fn open_url(url: &str, new_tab: bool) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = new_tab;
        crate::native::open_url(url);
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(w) = web_sys::window() {
        let target = if new_tab { "_blank" } else { "_self" };
        let _ = w.open_with_url_and_target_and_features(url, target, "noopener,noreferrer");
    }
}

/// Play or pause the media element inside a block. Ids are validated
/// UUIDs, so they are safe in a selector.
#[cfg(not(target_arch = "wasm32"))]
fn media(block: &Id, play: bool) {
    crate::native::media(block.as_str(), play);
}

/// Play or pause the media element inside a block. Ids are validated
/// UUIDs, so they are safe in a selector.
#[cfg(target_arch = "wasm32")]
fn media(block: &Id, play: bool) {
    use web_sys::wasm_bindgen::JsCast;
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    let selector = format!("[data-id=\"{block}\"] video, [data-id=\"{block}\"] audio");
    let Ok(Some(el)) = doc.query_selector(&selector) else { return };
    let Ok(m) = el.dyn_into::<web_sys::HtmlMediaElement>() else { return };
    if play {
        let _ = m.play();
    } else {
        let _ = m.pause();
    }
}

/// Set the volume and speed of the video and audio blocks on the slide.
#[cfg(not(target_arch = "wasm32"))]
fn media_levels(volume: f64, speed: f64) {
    crate::native::media_levels(volume, speed);
}

/// Set the volume and speed of the video and audio blocks on the slide.
#[cfg(target_arch = "wasm32")]
fn media_levels(volume: f64, speed: f64) {
    use web_sys::wasm_bindgen::JsCast;
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    let Ok(list) = doc.query_selector_all(".scormcraft-stage video, .scormcraft-stage audio") else { return };
    for i in 0..list.length() {
        if let Some(m) = list.item(i).and_then(|n| n.dyn_into::<web_sys::HtmlMediaElement>().ok()) {
            m.set_volume(volume);
            m.set_playback_rate(speed);
        }
    }
}

fn trigger_limit_log(slide_id: &scormcraft_core::Id) {
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("scormcraft: trigger chain stopped after {} actions on slide {slide_id}", scormcraft_player::engine::MAX_CHAIN_ACTIONS);
    #[cfg(target_arch = "wasm32")]
    web_sys::console::warn_1(&format!("scormcraft: trigger chain stopped after {} actions on slide {slide_id}", scormcraft_player::engine::MAX_CHAIN_ACTIONS).into());
}

fn script_log(problem: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("scormcraft: JavaScript: {problem}");
    #[cfg(target_arch = "wasm32")]
    web_sys::console::warn_1(&format!("scormcraft: JavaScript: {problem}").into());
}

fn tracing_status(completed: bool, passed: Option<bool>, score: Option<f64>) {
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("scormcraft: completed={completed} passed={passed:?} score={score:?}");
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&format!("scormcraft: completed={completed} passed={passed:?} score={score:?}").into());
}

fn now_ms() -> f64 {
    scormcraft_platform::now_ms()
}

/// The engine input for something the learner did to a block.
fn block_input(e: BlockEvent) -> Input {
    match e {
        BlockEvent::Click(block_id) => Input::Click { block_id },
        BlockEvent::Hover(block_id) => Input::Hover { block_id },
        BlockEvent::Leave(block_id) => Input::Leave { block_id },
        BlockEvent::Down(block_id) => Input::PointerDown { block_id },
        BlockEvent::Up(block_id) => Input::PointerUp { block_id },
        BlockEvent::MediaEnded(block_id) => Input::MediaEnded { block_id },
        BlockEvent::CloseLayer(layer_id) => Input::CloseLayer { layer_id },
        BlockEvent::Drop { source, target } => Input::DragDrop { source_id: source, target_id: target },
        BlockEvent::Input { variable, value } => Input::SetVariable { variable_id: variable, value },
    }
}

/// Arrow keys navigate (the right one goes on, except in a language written
/// right to left, where the left one does); characters and Enter go to
/// keyPress triggers.
fn key_input(key: Key, rtl: bool) -> Option<Input> {
    match key {
        Key::ArrowRight if !rtl => Some(Input::Next),
        Key::ArrowLeft if !rtl => Some(Input::Prev),
        Key::ArrowLeft => Some(Input::Next),
        Key::ArrowRight => Some(Input::Prev),
        Key::Character(c) => Some(Input::KeyPress { key: c }),
        Key::Enter => Some(Input::KeyPress { key: "Enter".into() }),
        _ => None,
    }
}

/// Longest tick sent to the engine, so a backgrounded tab doesn't jump the
/// timeline forward when it wakes.
const MAX_TICK_MS: f64 = 1000.0;

/// Start the engine once (jumping to `start_at` if given), then advance its
/// clock every [`TICK_MS`].
fn use_engine_clock(ctl: Ctl, start_at: Option<Id>) {
    use_hook(move || {
        ctl.send(Input::Start);
        if let Some(slide_id) = start_at {
            ctl.send(Input::GoToSlide { slide_id });
        }
        // A resumed engine has already started, so says nothing above.
        ctl.track(false);
    });
    use_future(move || async move {
        let mut last = now_ms();
        loop {
            scormcraft_platform::sleep(TICK_MS).await;
            let t = now_ms();
            ctl.send(Input::Tick { ms: (t - last).min(MAX_TICK_MS) * *ctl.speed.peek() });
            last = t;
        }
    });
}

/// Shortest swipe, in px, and longest, in ms.
const SWIPE_PX: f64 = 60.0;
const SWIPE_MS: f64 = 700.0;

/// The swipe a pointer movement of `dx`, `dy` px over `ms` made, if any: a
/// quick, mostly straight stroke. Vertical ones only when `vertical`.
fn swipe(dx: f64, dy: f64, ms: f64, vertical: bool) -> Option<SwipeDirection> {
    if ms > SWIPE_MS {
        return None;
    }
    if dx.abs() >= SWIPE_PX && dx.abs() > 1.5 * dy.abs() {
        return Some(if dx < 0.0 { SwipeDirection::Left } else { SwipeDirection::Right });
    }
    if vertical && dy.abs() >= SWIPE_PX && dy.abs() > 1.5 * dx.abs() {
        return Some(if dy < 0.0 { SwipeDirection::Up } else { SwipeDirection::Down });
    }
    None
}

#[cfg(test)]
mod change_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn going_back_undoes_a_transition_that_says_so() {
        let id = |n: u8| format!("0000000{n}-0000-4000-8000-000000000000");
        let slide = |n: u8, kind: &str, back: bool| json!({ "id": id(n), "name": "S", "type": "content", "transition": { "type": kind, "reverseOnBack": back } });
        let course: Course = serde_json::from_value(json!({
            "id": id(9), "metadata": { "title": { "en": "T" }, "language": "en" },
            "scenes": [{ "id": id(8), "name": "S", "slides": [slide(1, "fade", false), slide(2, "push", true), slide(3, "zoom", false)] }]
        }))
        .unwrap();
        let go = |a: u8, b: u8| {
            let (t, back) = transition_between(&course, &Id::try_from(id(a)).unwrap(), &Id::try_from(id(b)).unwrap());
            (t.unwrap().kind, back)
        };
        assert_eq!(go(1, 2), (TransitionType::Push, false));
        assert_eq!(go(2, 1), (TransitionType::Push, true));
        assert_eq!(go(3, 2), (TransitionType::Push, false), "zoom doesn't ask to be undone");
        assert_eq!(go(3, 1), (TransitionType::Fade, false));
    }
}

#[cfg(test)]
mod swipe_tests {
    use super::*;

    #[test]
    fn a_quick_straight_stroke_is_a_swipe() {
        assert_eq!(swipe(-120.0, 10.0, 200.0, true), Some(SwipeDirection::Left));
        assert_eq!(swipe(0.0, 90.0, 200.0, true), Some(SwipeDirection::Down));
        assert_eq!(swipe(0.0, 90.0, 200.0, false), None, "a page that scrolls keeps vertical strokes");
        assert_eq!(swipe(-120.0, 100.0, 200.0, true), None, "diagonal");
        assert_eq!(swipe(-120.0, 0.0, 900.0, true), None, "slow");
        assert_eq!(swipe(-30.0, 0.0, 100.0, true), None, "short");
    }

    #[test]
    fn arrow_keys_turn_around_in_a_right_to_left_course() {
        assert!(matches!(key_input(Key::ArrowRight, false), Some(Input::Next)));
        assert!(matches!(key_input(Key::ArrowLeft, false), Some(Input::Prev)));
        assert!(matches!(key_input(Key::ArrowLeft, true), Some(Input::Next)));
        assert!(matches!(key_input(Key::ArrowRight, true), Some(Input::Prev)));
    }
}

/// Whether the learner's system asks for reduced motion.
fn prefers_reduced_motion() -> bool {
    asks_for("(prefers-reduced-motion: reduce)")
}

/// Whether the learner's system matches a media query.
fn asks_for(#[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))] query: &str) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    return false;
    #[cfg(target_arch = "wasm32")]
    web_sys::window()
        .and_then(|w| w.match_media(query).ok().flatten())
        .is_some_and(|m| m.matches())
}

/// The player's handle, for a component that provides it: the engine `start`
/// makes, at rest.
pub(crate) fn use_ctl(start: impl FnOnce() -> Engine, base: String, language: String, liked: &Prefs, remember: bool, session: Option<Lms>) -> Ctl {
    let engine = use_signal(start);
    let view = use_signal(View::default);
    let locale = use_signal(|| language);
    let base = use_signal(|| base);
    let narration = use_hook(Narration::new);
    let live = use_hook(|| try_consume_context::<Option<crate::live::Live>>().flatten());
    let scripts = use_signal(|| {
        let engine = engine.peek();
        let mut q = crate::script::Queue::new(scormcraft_player::script::has_scripts(engine.course()));
        q.push("Course", engine.course().script.as_deref().unwrap_or_default());
        // A resumed course is on its slide already, and doesn't say it opens.
        if engine.state().started {
            q.push("Slide", engine.current_slide().base.script.as_deref().unwrap_or_default());
        }
        q
    });
    Ctl {
        live,
        engine,
        view,
        toast: use_signal(|| None),
        term: use_signal(|| None),
        last_grade: use_signal(|| None),
        verdict: use_signal(String::new),
        feedback_open: use_signal(|| false),
        grades: use_signal(BTreeMap::new),
        retries: use_signal(BTreeMap::new),
        drafts: use_signal(BTreeMap::new),
        checked: use_signal(BTreeMap::new),
        speed: use_signal(|| liked.speed.unwrap_or(1.0)),
        volume: use_signal(|| liked.volume.unwrap_or(1.0)),
        muted: use_signal(|| false),
        locale,
        caption: use_signal(|| liked.caption),
        screen_effect: use_signal(|| liked.screen_effect.unwrap_or(true)),
        remember,
        base,
        narration,
        layer_focus: use_signal(Vec::new),
        scripts,
        lms: use_signal(|| session),
        left: use_signal(|| None),
        guard_open: use_signal(|| false),
    }
}

/// The languages the learner can take the course in, and a way to change.
#[derive(Clone, Copy)]
pub(crate) struct Languages {
    /// Its own first. Fewer than two, and there is nothing to pick.
    pub all: Signal<Vec<LocaleKey>>,
    pub now: Signal<LocaleKey>,
    /// Where the learner was when they changed it, for the player that starts
    /// over in the new language.
    carried: Signal<Option<Carried>>,
    /// The player on the page, for what happens when the page closes: that
    /// outlasts the player that was there first.
    live: Signal<Option<Ctl>>,
}

/// What the next player takes over from the one it replaces.
#[derive(Clone)]
struct Carried {
    state: scormcraft_player::PlayerState,
    session: Option<Lms>,
    speed: f64,
    volume: f64,
    muted: bool,
    caption: CaptionPrefs,
    screen_effect: bool,
}

impl Languages {
    /// Go on in `to`: the same place, with every answer and the score as they
    /// were. A narrated slide starts over, as its recordings differ in length.
    pub fn change(mut self, ctl: Ctl, to: LocaleKey) {
        if *self.now.peek() == to {
            return;
        }
        // Saved first, should the page close while the player starts over.
        ctl.track(false);
        ctl.keep(|p| p.language = Some(to.to_string()));
        self.carried.set(Some(Carried {
            state: ctl.engine.peek().state().clone(),
            session: ctl.lms.peek().clone(),
            speed: *ctl.speed.peek(),
            volume: *ctl.volume.peek(),
            muted: *ctl.muted.peek(),
            caption: *ctl.caption.peek(),
            screen_effect: *ctl.screen_effect.peek(),
        }));
        self.live.set(None);
        self.now.set(to);
    }
}

/// Play `course`. `start_at` opens a particular slide first; whether the
/// learner may jump there follows the course's navigation rules.
///
/// With `lms`, the player looks for the LMS it may be running in, reports
/// to it and resumes the learner where it last saw them (see [`lms`]).
///
/// The chrome follows the course's `theme.player` (see `docs/player.md`).
///
/// `showing`, if given, is kept set to the slide on screen, for a page
/// around the player that needs it (the review page attaches comments to it).
#[component]
pub fn Player(
    course: Arc<Course>,
    base: String,
    start_at: Option<Id>,
    #[props(default)] lms: bool,
    /// An xAPI launch, from [`crate::xapi_start`]. Wins over `lms`.
    #[props(default)] xapi: Option<crate::XapiStart>,
    /// The server keeps the learner's place, from [`crate::hosted_start`].
    /// Wins over both.
    #[props(default)] hosted: Option<crate::HostedStart>,
    /// A live session this page is part of.
    #[props(default)] live: Option<crate::LiveStart>,
    #[props(default)] showing: Option<Signal<Option<Id>>>,
    /// Keep the learner's volume, speed and subtitle choices on this device.
    /// Off in an author's preview, which shows the course as designed.
    #[props(default)] remember: bool,
) -> Element {
    crate::live::use_session(live);
    let all = use_signal(|| course.languages());
    let asked = use_hook(|| {
        let offered: Vec<String> = all.peek().iter().map(|l| l.to_string()).collect();
        xapi.as_ref().and_then(|x| x.language(&offered)).map(str::to_owned)
    });
    let now = use_signal(|| {
        // The one they picked last time, if this course has it, and a bar
        // for the picker to change it back.
        let layout = course.theme.player.clone().unwrap_or_default().resolve();
        let barred = !layout.top.widgets.is_empty() || !layout.bottom.widgets.is_empty();
        let liked = if remember && barred { prefs::load().language } else { None };
        // Else the one they asked their LMS for.
        liked.or(asked).and_then(|l| all.peek().iter().find(|a| a.as_str() == l).cloned()).unwrap_or_else(|| course.metadata.language.clone())
    });
    let carried = use_signal(|| None::<Carried>);
    let on_page = use_signal(|| None::<Ctl>);
    use_context_provider(|| Languages { all, now, carried, live: on_page });
    let tracked = lms || xapi.is_some() || hosted.is_some();
    use_hook(move || {
        if tracked {
            lms::on_exit(move || {
                if let Some(ctl) = on_page.try_peek().ok().and_then(|l| *l) {
                    ctl.track(true);
                }
            });
        }
    });
    let whole = course.clone();
    // Cut down to that language, with the course's own where there is no
    // translation. A course in one language is played as it is.
    let shown = use_memo(move || {
        let to = now();
        if to == whole.metadata.language { whole.clone() } else { whole.for_language(&to).map(Arc::new).unwrap_or_else(|| whole.clone()) }
    });
    let key = now().to_string();
    rsx! {
        for key in [key] {
            PlayerIn { key: "{key}", course: shown(), base: base.clone(), start_at: start_at.clone(), lms, xapi: xapi.clone(), hosted: hosted.clone(), showing, remember }
        }
    }
}

/// The player, in one language.
#[component]
fn PlayerIn(course: Arc<Course>, base: String, start_at: Option<Id>, lms: bool, xapi: Option<crate::XapiStart>, hosted: Option<crate::HostedStart>, showing: Option<Signal<Option<Id>>>, remember: bool) -> Element {
    let mut languages = use_context::<Languages>();
    let carried = use_hook(|| languages.carried.write().take());
    // The player's own words follow the course's language.
    crate::i18n::set(crate::i18n::lang_for(course.metadata.language.as_str()));
    // Text under the course's minimum size is shown at it.
    let course = use_hook(move || match course.a11y {
        Some(_) => {
            let mut c = (*course).clone();
            scormcraft_a11y::enforce_minimum_text(&mut c);
            Arc::new(c)
        }
        None => course,
    });
    // Arabic, Hebrew and the like: the page runs right to left and the
    // chrome is mirrored (see `[dir="rtl"]` in player.css).
    let rtl = scormcraft_core::language::is_rtl(course.metadata.language.as_str());
    let contrast = if course.a11y.as_ref().is_some_and(|a| a.high_contrast) { "more" } else { "normal" };
    let shared = use_hook(|| try_consume_context::<Option<crate::live::Live>>().flatten()).and_then(|l| l.seed);
    let seed = shared.unwrap_or((scormcraft_platform::random() * u32::MAX as f64) as u64);
    // An xAPI launch read its saved place before the player started; a
    // SCORM LMS is asked now.
    let silent = xapi.as_ref().is_some_and(crate::XapiStart::silent);
    let (session, resume) = use_hook(|| match (&carried, xapi) {
        // The session goes on: only the words changed.
        (Some(c), _) => (c.session.clone(), lms::Resume { state: Some(c.state.clone()), ..Default::default() }),
        (None, _) if hosted.is_some() => {
            let (session, resume) = hosted.map(Lms::from_hosted).unzip();
            (session, resume.unwrap_or_default())
        }
        (None, Some(start)) => {
            let (session, resume) = Lms::from_xapi(start, course.clone());
            (Some(session), resume)
        }
        (None, None) => {
            let session = if lms { Lms::connect() } else { None };
            let resume = session.as_ref().map(Lms::resume).unwrap_or_default();
            (session, resume)
        }
    });
    let layout = course.theme.player.clone().unwrap_or_default().resolve();
    let liked = use_hook(|| if remember { prefs::load().for_layout(&layout) } else { Prefs::default() });
    let start = || {
        let mut engine = match resume.state.clone() {
            Some(saved) => Engine::resume(course.clone(), saved),
            None => Engine::new(course.clone(), seed),
        };
        engine.set_mobile_device(mobile_device());
        engine.set_learner(session.as_ref().and_then(Lms::learner));
        if let Some(on) = liked.subtitles {
            engine.handle(Input::SetCaptions { on });
        }
        engine
    };
    let ctl = use_ctl(start, base.clone(), course.metadata.language.to_string(), &liked, remember, session.clone());
    let Ctl { engine, view, narration, locale, .. } = ctl;
    let taken_over = carried.is_some();
    let plain_first = contrast == "more" || asks_for("(prefers-contrast: more)");
    use_hook(move || {
        if let Some(c) = carried {
            let (mut speed, mut volume, mut muted) = (ctl.speed, ctl.volume, ctl.muted);
            speed.set(c.speed);
            volume.set(c.volume);
            muted.set(c.muted);
            let mut caption = ctl.caption;
            caption.set(c.caption);
            let mut effect = ctl.screen_effect;
            effect.set(c.screen_effect);
        } else if silent {
            let mut muted = ctl.muted;
            muted.set(true);
        }
        // Someone who needs more contrast gets the slide as it is, until they
        // say otherwise.
        if !taken_over && liked.screen_effect.is_none() && plain_first {
            let mut effect = ctl.screen_effect;
            effect.set(false);
        }
        if ctl.lms.peek().is_some() {
            languages.live.set(Some(ctl));
        }
    });
    use_drop(move || narration.stop());
    let look = look(&course, &layout);
    let shell = use_shell(layout);

    let emit = Callback::new(move |e: BlockEvent| ctl.send(block_input(e)));
    let course_signal = use_signal(|| course.clone());
    use_context_provider(|| Env {
        course: course_signal,
        assets: BaseUrl(base.clone()),
        locale: locale(),
        view,
        emit,
        editing: false,
    });
    use_context_provider(|| ctl);
    // The glossary's words are marked in slide text, unless the author said not to.
    let words = use_memo(move || {
        let course = course_signal.read();
        let config = course.player.as_ref().filter(|p| p.glossary_in_text);
        TermIndex::new(config.map(|p| p.glossary.as_slice()).unwrap_or_default())
    });
    let mut term = ctl.term;
    let show = use_callback(move |i: usize| {
        let entry = course_signal.peek().player.as_ref().and_then(|p| p.glossary.get(i).cloned());
        term.set(entry.map(|e| (e, focus::active())));
    });
    use_context_provider(|| Glossary { index: words, show });
    use_context_provider(|| PanoramaWords {
        group: tr("360° view").into(),
        left: tr("Look left").into(),
        right: tr("Look right").into(),
        up: tr("Look up").into(),
        down: tr("Look down").into(),
        closer: tr("Closer").into(),
        wider: tr("Wider").into(),
        start: tr("Back to the start").into(),
    });
    // Reduced motion, from the course or the learner's system setting.
    let reduced = course.a11y.as_ref().is_some_and(|a| a.reduced_motion) || prefers_reduced_motion();
    use_context_provider(|| ReducedMotion(reduced));
    // Back to the slide the LMS has, if the saved position no longer is it.
    let restore = resume.location.and_then(|l| Id::try_from(l).ok()).filter(|l| l != engine.read().current_slide().id());
    // A change of language stays on the slide the learner is on.
    use_engine_clock(ctl, if taken_over { None } else { start_at.or(restore) });
    use_hook(move || {
        let narrated = taken_over && ctl.engine.peek().narration_src(&ctl.locale_key()).is_some();
        if narrated {
            ctl.send(Input::Replay);
        }
    });
    use_video_guard(ctl);
    crate::live::use_live(ctl);
    #[cfg(target_arch = "wasm32")]
    crate::offline::use_connection(ctl);
    use_effect(move || {
        let Some(mut showing) = showing else { return };
        let id = engine.read().current_slide().id().clone();
        if showing.peek().as_ref() != Some(&id) {
            showing.set(Some(id));
        }
    });

    let slide_id = engine.read().current_slide().id().clone();
    let transition = slide_transition(&course, &slide_id);
    let has_quiz = !engine.read().slide_questions().is_empty();
    let layout = shell.layout();
    let phone = *shell.phone.read();
    let modal = shell.modal() || *ctl.feedback_open.read() || *ctl.guard_open.read();

    // On a phone the controls move to the bottom bar, the title stays on top.
    let (top, bottom) = if phone && layout.phone_bottom_bar {
        let (moved, kept): (Vec<_>, Vec<_>) = layout.top.widgets.iter().cloned().partition(|w| w.is_control());
        (kept, moved.into_iter().chain(layout.bottom.widgets.iter().cloned()).collect())
    } else {
        (layout.top.widgets.clone(), layout.bottom.widgets.clone())
    };
    // The language picker goes in the first bar there is.
    let pick = languages.all.read().len() > 1;
    let (pick_top, pick_bottom) = (pick && !top.is_empty(), pick && top.is_empty() && !bottom.is_empty());
    let breakpoint = layout.breakpoint;
    let drawer = *shell.drawer.read();
    let sheet = layout.phone_panels == PhonePanels::Sheet;
    let popup = *shell.popup.read();
    let exit = *shell.exit.read();
    let caption = *ctl.caption.read();
    let mut shell_phone = shell.phone;
    let mut shell_roomy = shell.roomy;
    let shell_layout = shell.layout;
    let skin = shell.skin();
    let skin_keys = skin.clone();

    // A trigger that ends an LMS session leaves the course as well: nothing
    // done after it would count.
    if exit == Exit::Left || ctl.left.read().is_some() {
        return rsx! {
            div { class: "scormcraft-player", style: "{look.style}", "data-scheme": look.scheme, "data-density": look.density,
                ExitedView {}
            }
        };
    }

    // The slide, and what lies over it.
    let slide = rsx! {
        ReturnToQuestion {}
        div { class: "scormcraft-stagearea",
            if ctl.engine.read().state().lightbox.is_some() {
                button {
                    r#type: "button",
                    class: "scormcraft-button scormcraft-lightbox-close",
                    onclick: move |_| ctl.send(Input::CloseLightbox),
                    {tr("Close")}
                }
            }
            DefinitionCard {}
            Viewport { stage: course.stage_size, slide_id: slide_id.clone(), transition, phone, has_quiz }
        }
    };
    let scripts = ctl.scripts.peek().on;
    rsx! {
        div {
            id: ROOT_ID,
            class: "scormcraft-player",
            dir: rtl.then_some("rtl"),
            lang: (rtl || languages.all.read().len() > 1).then(|| course.metadata.language.to_string()),
            style: "{look.style}",
            "data-scheme": look.scheme,
            "data-density": look.density,
            "data-contrast": contrast,
            "data-phone": "{phone}",
            // The subtitles a browser draws over a video follow these too.
            "data-caption-size": caption.size.slug(),
            "data-caption-look": caption.look.slug(),
            // Not a tab stop (it has no ring to show), but it can hold focus so
            // the arrow keys work from the start and after a panel closes.
            tabindex: "-1",
            autofocus: true,
            // `autofocus` only counts when the page loads; a player mounted
            // later (the studio's slide show) takes focus itself.
            onmounted: move |e| {
                spawn(async move {
                    let _ = e.set_focus(true).await;
                });
            },
            onresize: move |e| {
                if let Ok(size) = e.get_border_box_size() {
                    let narrow = size.width < breakpoint;
                    if *shell_phone.peek() != narrow {
                        shell_phone.set(narrow);
                    }
                    let room = shell_layout.peek().skin.as_ref().is_none_or(|s| s.fits(size.width, size.height));
                    if *shell_roomy.peek() != room {
                        shell_roomy.set(room);
                    }
                }
            },
            onkeydown: move |e| {
                // Escape closes the lightbox, else the layer on top if it is a
                // dialog or shows how a question went.
                // Escape the player used goes no further: a page around it
                // (the studio's slide show) would close on it too.
                if e.key() == Key::Escape && ctl.term.read().is_some() {
                    e.stop_propagation();
                    ctl.close_term();
                } else if e.key() == Key::Escape && ctl.engine.read().state().lightbox.is_some() {
                    e.stop_propagation();
                    ctl.send(Input::CloseLightbox);
                } else if e.key() == Key::Escape {
                    let top = {
                        let eng = ctl.engine.read();
                        let slide = eng.current_slide();
                        eng.state().layers.iter().rev().find(|id| slide.base.layers.iter().any(|l| &l.id == *id && l.is_dialog) || eng.feedback_layer() == Some(*id)).cloned()
                    };
                    if let Some(layer_id) = top {
                        e.stop_propagation();
                        ctl.send(Input::CloseLayer { layer_id });
                    }
                } else if let Some((skin, action)) = skin_keys.as_ref().filter(|_| !modal).and_then(|s| Some((s, s.key(&key_name(&e)?)?))) {
                    // The page would scroll, or reload, for some of them.
                    e.prevent_default();
                    if !e.is_auto_repeating() {
                        press(ctl, shell, skin, action);
                    }
                } else if let Some(input) = key_input(e.key(), rtl) {
                    ctl.send(input)
                }
            },
            crate::live::LiveBar {}
            if scripts {
                crate::script::Scripts {}
            }
            // Behind a dialog nothing can be reached.
            div { class: "scormcraft-chrome", "inert": modal.then_some("true"),
                if let Some(skin) = skin {
                    SkinView { skin, languages: pick, {slide} }
                } else {
                    Bar { region: RegionName::Top, widgets: top, languages: pick_top }
                    div { class: "scormcraft-body",
                        if !phone {
                            SidePanel { region: RegionName::Left }
                        }
                        main { class: "scormcraft-main",
                            {slide}
                            if phone {
                                CaptionsBelow {}
                            }
                            Bar { region: RegionName::Bottom, widgets: bottom, languages: pick_bottom }
                        }
                        if !phone {
                            SidePanel { region: RegionName::Right }
                        }
                        Bar { region: RegionName::Overlay, widgets: layout.overlay.widgets.clone() }
                    }
                }
            }
            ToastView {}
            div { class: "scormcraft-said", role: "status", "{ctl.verdict}" }
            if phone {
                if let Some(region) = drawer {
                    DrawerView { region, sheet }
                }
            }
            if let Some(panel) = popup {
                Popup { panel }
            }
            if *shell.captions.read() {
                CaptionSettings {}
            }
            if exit == Exit::Asking {
                ExitDialog {}
            }
            if *ctl.feedback_open.read() {
                FeedbackDialog {}
            }
            if *ctl.guard_open.read() {
                GuardDialog {}
            }
        }
    }
}

/// The player itself, which takes focus when what had it goes away.
pub(crate) const ROOT_ID: &str = "scormcraft-player";

/// While the learner reviews a wrong answer: the way back to the question.
/// Its own line over the slide, so every player layout has it.
#[component]
fn ReturnToQuestion() -> Element {
    let ctl = use_context::<Ctl>();
    let shown = {
        let engine = ctl.engine.read();
        engine.state().review_return.is_some() && engine.state().lightbox.is_none()
    };
    if !shown {
        return rsx! {};
    }
    rsx! {
        div { class: "scormcraft-review-return",
            button {
                r#type: "button",
                class: "scormcraft-button",
                // An arrow key pressed on it changes slides as anywhere; Enter and Space are its own.
                onkeydown: activation_stays_here,
                onclick: move |_| {
                    ctl.send(Input::ReturnFromReview);
                    // The button goes; the arrow keys must still work.
                    focus::focus_id_later(ROOT_ID);
                },
                Icon { path: icons::PREV, size: 18, stroke: 2.2 }
                span { {tr("Back to the question")} }
            }
        }
    }
}

/// A side region on a phone: a drawer from the left, or a sheet from below.
#[component]
fn DrawerView(region: RegionName, sheet: bool) -> Element {
    let ctl = use_context::<Ctl>();
    let mut shell = use_context::<Shell>();
    let layout = shell.layout();
    // A region with nothing to show has no drawer.
    if available(&ctl, &layout.region(region).widgets).is_empty() {
        return rsx! {};
    }
    let class = if sheet { "scormcraft-drawer sheet" } else { "scormcraft-drawer" };
    rsx! {
        div { class: "scormcraft-scrim", onclick: move |_| shell.drawer.set(None) }
        Dialog { label: tr("Course panels"), class, on_close: move |_| shell.drawer.set(None),
            SideContent { region, phone: true }
        }
    }
}

/// "Leave the course?"
#[component]
fn ExitDialog() -> Element {
    let ctl = use_context::<Ctl>();
    let mut shell = use_context::<Shell>();
    // It may arrive, or fail to, while the learner reads this.
    let mut now = use_signal(|| ctl.delivery());
    use_future(move || async move {
        while ctl.in_lms() {
            scormcraft_platform::sleep(500).await;
            let latest = ctl.delivery();
            if *now.peek() != latest {
                now.set(latest);
            }
        }
    });
    rsx! {
        div { class: "scormcraft-scrim", onclick: move |_| shell.exit.set(Exit::Closed) }
        Dialog { label: tr("Leave the course?"), class: "scormcraft-modal", on_close: move |_| shell.exit.set(Exit::Closed),
            h2 { {tr("Leave the course?")} }
            p {
                if ctl.cut_off() {
                    {tr("You're offline, so your progress can't be sent yet. Keep this window open until you're back online.")}
                } else if *now.read() != Delivery::Saved {
                    {left_text(*now.read())}
                } else {
                    {tr("Your progress is saved. Next time you'll pick up right where you left off.")}
                }
            }
            div { class: "scormcraft-modal-actions",
                button { r#type: "button", class: "scormcraft-button secondary", onclick: move |_| shell.exit.set(Exit::Closed), {tr("Stay")} }
                button {
                    r#type: "button",
                    class: "scormcraft-button",
                    onclick: move |_| {
                        shell.exit.set(if ctl.leave() { Exit::Left } else { Exit::Closed });
                    },
                    {tr("Exit course")}
                }
            }
        }
    }
}

/// What a learner who has left is told about their progress.
fn left_text(now: Delivery) -> &'static str {
    match now {
        Delivery::Sending => tr("Your progress is being saved. Keep this window open for a moment."),
        Delivery::Saved => tr("Your progress is saved. You can close this window now."),
        Delivery::Waiting => tr("Your progress hasn't reached the LMS yet. Keep this window open: it is sent again until it arrives."),
        Delivery::Lost => tr("The LMS didn't accept some of your progress. Tell the person who gave you this course."),
    }
}

/// Take this window, or the LMS's frame, to `url`.
fn go_to(url: &str) {
    if let Some(w) = web_sys::window() {
        let _ = w.location().set_href(url);
    }
}

/// Close the window, which a browser only does for one a script opened.
fn close_window() {
    #[cfg(target_arch = "wasm32")]
    if let Some(w) = web_sys::window() {
        let _ = w.close();
    }
}

/// What shows once the learner has left.
#[component]
fn ExitedView() -> Element {
    let ctl = use_context::<Ctl>();
    let mut shell = use_context::<Shell>();
    rsx! {
        div { class: "scormcraft-message", role: "status",
            div { class: "scormcraft-exited",
                h1 { {tr("You have left the course")} }
                p { {ctl.left.read().map_or_else(|| tr("Your progress is saved. You can close this window."), left_text)} }
                // An LMS session ends for good; a course on its own can go on.
                if !ctl.in_lms() {
                    button { r#type: "button", class: "scormcraft-button", onclick: move |_| shell.exit.set(Exit::Closed), {tr("Return to the course")} }
                }
            }
        }
    }
}

/// The subtitle under the slide, on a phone, where it can't cover the slide.
#[component]
fn CaptionsBelow() -> Element {
    let ctl = use_context::<Ctl>();
    let locale = ctl.locale_key();
    let e = ctl.engine.read();
    if !e.has_captions() || !e.captions_on() {
        return rsx! {};
    }
    let text = e.caption_now(&locale).map(|c| c.text.clone()).unwrap_or_default();
    let style = ctl.caption.read().over(course_captions(&e));
    let fill = (style.background_opacity * 100.0).round();
    // The course's own colours are for over the slide; below it, only the learner's.
    // Always set: a style that leaves a colour out would keep the last one.
    let colors = match ctl.caption.read().look {
        CaptionLook::Course => "color:#fff;background:rgba(15,20,30,.88);".to_owned(),
        _ => format!("color:{};background:color-mix(in srgb, {} {fill}%, transparent);", style.color, style.background_color),
    };
    let size = (16.0 * ctl.caption.read().size.factor()).round();
    rsx! { div { class: "scormcraft-captions-below", style: "font-size:{size}px;{colors}", "aria-live": "polite", "aria-atomic": "true", "{text}" } }
}

/// A slide's transition, or its scene's when it has none.
fn slide_transition(course: &Course, slide: &Id) -> Option<SlideTransition> {
    course.scenes.iter().find_map(|scene| {
        let s = scene.slides.iter().find(|s| s.id() == slide)?;
        s.base.transition.clone().or_else(|| scene.transition.clone())
    })
}

/// How the slide on screen came in: the slide leaving, until the transition
/// has played, and the transition itself.
#[derive(Debug, Clone, Default, PartialEq)]
struct Change {
    /// `None` when nothing leaves: the first slide, no transition, or
    /// reduced motion.
    leaving: Option<Leaving>,
    transition: Option<SlideTransition>,
    /// The transition runs in reverse (the learner went back).
    back: bool,
}

impl Change {
    fn enter(&self) -> &'static str {
        self.transition.as_ref().map(|t| moves_going(t.kind, self.back).enter).unwrap_or("")
    }

    fn duration_ms(&self) -> f64 {
        self.transition.as_ref().map(|t| t.duration).unwrap_or(0.0)
    }
}

/// The transition that goes from slide `from` to `to`, and whether it runs in
/// reverse: going back from a slide whose transition says so undoes it,
/// otherwise the slide coming in has its own.
fn transition_between(course: &Course, from: &Id, to: &Id) -> (Option<SlideTransition>, bool) {
    let place = |id: &Id| course.slides().position(|s| s.id() == id);
    if place(to) < place(from) {
        if let Some(t) = slide_transition(course, from).filter(|t| t.reverse_on_back) {
            return (Some(t), true);
        }
    }
    (slide_transition(course, to), false)
}

/// The [`Change`] to `slide_id`; `first` is the transition of the slide the
/// course opens on.
fn use_change(ctl: &Ctl, slide_id: &Id, first: Option<&SlideTransition>) -> Change {
    let env = use_context::<Env>();
    let reduced = try_consume_context::<ReducedMotion>().is_some_and(|r| r.0);
    // The view as it last was, to draw the old slide as it looked.
    let last_view = use_hook(|| std::rc::Rc::new(std::cell::RefCell::new(View::default())));
    let seen = last_view.clone();
    use_effect(move || *seen.borrow_mut() = env.view.read().clone());
    // The slide on screen, and how it got there.
    let shown = use_hook(|| std::rc::Rc::new(std::cell::RefCell::new((slide_id.clone(), Change { transition: first.cloned(), ..Default::default() }))));
    // Bumped when a transition has played, to draw the slide alone again.
    let mut played = use_signal(|| 0u32);
    let _ = played();
    let mut now = shown.borrow_mut();
    if &now.0 != slide_id {
        let (transition, back) = transition_between(ctl.engine.peek().course(), &now.0, slide_id);
        let leaving = transition.as_ref().filter(|t| !reduced && t.kind != TransitionType::None && t.duration > 0.0).map(|t| Leaving {
            slide_id: now.0.clone(),
            view: last_view.borrow().clone(),
            kind: t.kind,
            duration_ms: t.duration,
            back,
        });
        if let Some(l) = &leaving {
            let (shown, id) = (shown.clone(), l.slide_id.clone());
            scormcraft_platform::after(l.duration_ms as u32 + 50, move || {
                let mut s = shown.borrow_mut();
                if s.1.leaving.as_ref().is_some_and(|l| l.slide_id == id) {
                    s.1.leaving = None;
                    drop(s);
                    // The viewport may be gone by now.
                    if let Ok(mut n) = played.try_write() {
                        *n += 1;
                    }
                }
            });
        }
        *now = (slide_id.clone(), Change { leaving, transition, back });
    }
    now.1.clone()
}

/// For a Morph transition, where the incoming slide's shared blocks were.
fn morph_from(ctl: &Ctl, leaving: Option<&Leaving>, slide_id: &Id) -> Option<MorphFrom> {
    let l = leaving.filter(|l| l.kind == TransitionType::Morph)?;
    let engine = ctl.engine.peek();
    let course = engine.course();
    let old = course.slides().find(|s| s.id() == &l.slide_id)?;
    let new = course.slides().find(|s| s.id() == slide_id)?;
    Some(MorphFrom { blocks: transition::morph(old, new), duration_ms: l.duration_ms })
}

/// How wide a slide is laid out on a phone held upright, in stage pixels.
/// The page is scaled from this to the screen's width, so text designed for
/// the stage stays readable.
pub const PHONE_WIDTH: f64 = 480.0;

/// Below this, a measured size is a layout still settling, not a screen.
const MIN_PHONE_SIDE: f64 = 200.0;

/// The slide, scaled to fit the space it is given. Each new slide plays
/// its transition as it mounts.
///
/// On a phone held upright, a flow slide is reflowed instead: laid out
/// [`PHONE_WIDTH`] wide, stacked like a web page and scrolled (decision
/// 0004). Other slides keep the stage's shape.
///
/// The question and results panels float over the slide, except on a
/// reflowed page, where they follow it.
#[component]
fn Viewport(stage: StageSize, slide_id: Id, transition: Option<SlideTransition>, phone: bool, has_quiz: bool) -> Element {
    let ctl = use_context::<Ctl>();
    // Peeked, not read: the slide is the `slide_id` prop, and reading the
    // engine would re-render this on every clock tick.
    let engine = ctl.engine.peek();
    let slide = engine.course().slides().find(|s| s.id() == &slide_id);
    let results = slide.is_some_and(|s| matches!(s.kind, scormcraft_core::schema::SlideKind::Results { .. }));
    let reflows = slide.is_some_and(scormcraft_render::flow::reflows);
    // Questions placed on the slide are asked there, not in the panel.
    let panel = has_quiz && engine.slide_questions().iter().any(|q| q.base.placement.is_none());
    drop(engine);
    let mut scale = use_signal(|| 1.0f64);
    // Where a pointer went down, for telling a swipe: client px and ms.
    let mut swipe_from = use_signal(|| None::<(f64, f64, f64)>);
    let swipe_down = move |e: PointerEvent| {
        let p = e.client_coordinates();
        swipe_from.set(Some((p.x, p.y, scormcraft_platform::epoch_ms())));
    };
    // A page that scrolls takes vertical drags for itself.
    let vertical = !(phone && reflows);
    let swipe_up = move |e: PointerEvent| {
        let Some((x, y, t)) = swipe_from.take() else { return };
        let p = e.client_coordinates();
        if let Some(direction) = swipe(p.x - x, p.y - y, scormcraft_platform::epoch_ms() - t, vertical) {
            ctl.send(Input::Swipe { direction });
        }
    };
    // The slide leaving is kept on screen while the transition plays.
    let change = use_change(&ctl, &slide_id, transition.as_ref());
    let leaving = change.leaving.clone();
    // The space the slide is given, in px.
    let mut area = use_signal(|| (0.0f64, 0.0f64));
    let (w, h) = area();
    if phone && reflows && h > w && w >= MIN_PHONE_SIDE {
        let scale = w / PHONE_WIDTH;
        // A page with a panel after it is only as tall as its content, so the
        // panel isn't a screen away.
        let min_height = if has_quiz || results { 0.0 } else { h / scale };
        return rsx! {
            div {
                class: "scormcraft-viewport reflow",
                // Which slide is on show, for a review copy's comment layer.
                "data-slide-id": "{slide_id}",
                onpointerdown: swipe_down,
                onpointerup: swipe_up,
                onresize: move |e| {
                    if let Ok(size) = e.get_content_box_size() {
                        area.set((size.width, size.height));
                    }
                },
                // In a list so a new key mounts a new page: a lone keyed child
                // would keep the old one, and its old size.
                for key in [format!("{slide_id}-{}-{}", min_height.round(), (scale * 1000.0).round())] {
                    PhonePage { key: "{key}", slide_id: slide_id.clone(), enter: change.enter(), duration_ms: change.duration_ms(), scale, min_height }
                }
                if has_quiz {
                    QuizPanel { key: "{slide_id}", all: true }
                }
                ResultsPanel {}
            }
        };
    }
    rsx! {
        div {
            class: "scormcraft-viewport",
            "data-slide-id": "{slide_id}",
            onpointerdown: swipe_down,
            onpointerup: swipe_up,
            onresize: move |e| {
                if let Ok(size) = e.get_content_box_size() {
                    area.set((size.width, size.height));
                    let s = (size.width / stage.width as f64).min(size.height / stage.height as f64);
                    scale.set(s.max(0.1));
                }
            },
            div {
                class: "scormcraft-scaler",
                style: "width:{stage.width as f64 * scale()}px;height:{stage.height as f64 * scale()}px;",
                div {
                    style: "position:relative;transform:scale({scale()});transform-origin:0 0;width:{stage.width}px;height:{stage.height}px;overflow:hidden;",
                    // In lists so a new key mounts a new slide, which plays its
                    // transition: a lone keyed child would keep the old one.
                    for l in leaving.clone() {
                        Outgoing { key: "leaving-{l.slide_id}", leaving: l }
                    }
                    for id in [slide_id.clone()] {
                        Incoming {
                            key: "{id}",
                            slide_id: id.clone(),
                            class: change.enter(),
                            duration_ms: change.duration_ms(),
                            morph: morph_from(&ctl, leaving.as_ref(), &id),
                        }
                    }
                    if !phone {
                        SubtitleOverlay {}
                    }
                }
            }
        }
        if panel {
            QuizPanel { key: "{slide_id}", all: false }
        }
        ResultsPanel {}
    }
}

/// A reflowed slide: laid out [`PHONE_WIDTH`] wide and at least
/// `min_height` tall, scaled by `scale` to the screen. Mounted afresh for
/// each slide and size, which is when its [`Reflow`] is provided.
#[component]
fn PhonePage(slide_id: Id, enter: &'static str, duration_ms: f64, scale: f64, min_height: f64) -> Element {
    use_context_provider(|| Reflow { width: PHONE_WIDTH, min_height });
    // The page's height before scaling, which grows with the slide.
    let mut page = use_signal(|| min_height);
    rsx! {
        div {
            class: "scormcraft-scaler",
            style: "width:{PHONE_WIDTH * scale}px;height:{page() * scale}px;",
            div {
                style: "position:relative;transform:scale({scale});transform-origin:0 0;width:{PHONE_WIDTH}px;",
                onresize: move |e| {
                    if let Ok(size) = e.get_border_box_size() {
                        page.set(size.height.max(min_height));
                    }
                },
                div {
                    key: "{slide_id}",
                    class: enter,
                    style: "animation-duration:{duration_ms}ms;",
                    Stage { slide_id: slide_id.clone() }
                }
            }
        }
    }
}

/// How the author wants subtitles to look.
pub(crate) fn course_captions(e: &Engine) -> scormcraft_core::schema::CaptionStyle {
    e.course().player.as_ref().map(|p| p.caption_style.clone()).unwrap_or_default()
}

/// The subtitle at the slide clock, when the learner has them on.
#[component]
fn SubtitleOverlay() -> Element {
    let ctl = use_context::<Ctl>();
    let locale = ctl.locale_key();
    let e = ctl.engine.read();
    if !e.has_captions() {
        return rsx! {};
    }
    let text = if e.captions_on() { e.caption_now(&locale).map(|c| c.text.clone()) } else { None };
    let style = ctl.caption.read().over(course_captions(&e));
    drop(e);
    rsx! { Captions { text, style } }
}

/// What a glossary word on the slide means, once the learner asks.
#[component]
fn DefinitionCard() -> Element {
    let ctl = use_context::<Ctl>();
    let Some((entry, _)) = ctl.term.read().clone() else { return rsx! {} };
    rsx! {
        div { class: "scormcraft-definition", role: "status", onkeydown: activation_stays_here,
            div {
                strong { "{entry.term}" }
                p { "{entry.definition}" }
            }
            button { r#type: "button", class: "scormcraft-round plain", "aria-label": tr("Dismiss"), onclick: move |_| ctl.close_term(),
                crate::icons::Icon { path: crate::icons::CLOSE }
            }
        }
    }
}

#[component]
fn ToastView() -> Element {
    let mut ctl = use_context::<Ctl>();
    let Some(t) = ctl.toast.read().clone() else { return rsx! {} };
    let kind = match t.style {
        FeedbackStyle::Success => "success",
        FeedbackStyle::Error => "error",
        FeedbackStyle::Info => "info",
    };
    rsx! {
        div { class: "scormcraft-toast scormcraft-toast-{kind}", role: "status", onkeydown: activation_stays_here,
            span { "{t.text}" }
            button { r#type: "button", "aria-label": tr("Dismiss"), onclick: move |_| ctl.toast.set(None), "×" }
        }
    }
}

#[component]
pub(crate) fn ResultsPanel() -> Element {
    let ctl = use_context::<Ctl>();
    let engine = ctl.engine.read();
    let scormcraft_core::schema::SlideKind::Results { show_score, show_pass_fail, retry_allowed, max_retries, .. } =
        engine.current_slide().kind.clone()
    else {
        return rsx! {};
    };
    let score = engine.score();
    let passed = engine.state().passed;
    let retries_left = max_retries.saturating_sub(engine.state().retries);
    drop(engine);
    // A results slide that draws its own score has nothing to add.
    if !show_score && !show_pass_fail && !(retry_allowed && retries_left > 0 && passed != Some(true)) {
        return rsx! {};
    }
    rsx! {
        div { class: "scormcraft-results", role: "region", "aria-label": tr("Results"), onkeydown: activation_stays_here,
            if show_score {
                if let Some(s) = score {
                    div { class: "scormcraft-score", "{s.round()}%" }
                } else {
                    div { class: "scormcraft-score", {tr("No scored questions")} }
                }
            }
            if show_pass_fail {
                match passed {
                    Some(true) => rsx! { div { class: "scormcraft-pass", {tr("Passed")} } },
                    Some(false) => rsx! { div { class: "scormcraft-fail", {tr("Not passed")} } },
                    None => rsx! {},
                }
            }
            if retry_allowed && retries_left > 0 && passed != Some(true) {
                button { r#type: "button", class: "scormcraft-button", onclick: move |_| ctl.send(Input::Retry),
                    {trf!("Retry ({count} left)", count = retries_left)}
                }
            }
        }
    }
}
