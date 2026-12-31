//! The player state machine.
//!
//! [`Player::handle`] takes one [`Input`] and returns the [`Effect`]s the
//! caller must carry out. All state lives in [`PlayerState`], which
//! serialises for resume (SCORM suspend data, xAPI state).
//!
//! Rules this engine defines:
//! - **Forward gating.** Next requires the current slide's completion rule
//!   in linear and locked courses, or when the slide sets `allowSkip: false`.
//!   A slide's `allowSkip: true` always permits skipping.
//! - **Trigger navigation** (goToSlide, goToScene, next/prev actions) is the
//!   author's intent and bypasses learner gating and navigation locks.
//! - **Cascades.** Actions can raise further events (setVariable fires
//!   variableChange triggers). Cascades stop at [`MAX_CASCADE`] levels, and
//!   one input runs at most [`MAX_CHAIN_ACTIONS`] actions.
//!   After an action navigates, the rest of that event's actions are skipped.
//! - **Button and hotspot actions.** Clicking a block runs its click
//!   triggers first, then its own `action` as if it were one more trigger
//!   action (so it navigates, opens, shows like the equivalent trigger
//!   action), unless a trigger already navigated or the block is disabled.
//!   A target that can't be followed is refused as `UnknownTarget`.
//! - **Pointer states.** A block with a `hover` (or `down`) state shows it
//!   while the pointer is over (or pressing) it, if it is resting in its
//!   initial state. This is not saved: it follows the pointer.
//! - **Selected and visited.** Clicking a block with a `selected` state
//!   toggles it; one with a `visited` state keeps it after the first click.
//!   This happens before the click's triggers run, so they can test it.
//! - **Layer revisit.** A layer set to `resume` comes back as it was when
//!   the learner left the slide (shown or hidden, and its blocks' states);
//!   one set to `reset` starts from its authored visibility every visit.
//! - **Video guard.** With `navigation.videoGuard` on (see [`crate::guard`]),
//!   each video on the slide gets a timer when the host first reports its
//!   length ([`Input::MediaSeen`]), counted on the clock set by
//!   [`Player::set_wall_clock`]. Until the first running one ends, Next and
//!   forward menu jumps are refused with [`Refusal::VideoGuard`], the
//!   course's completed and passed status stays where it was, and a video's
//!   end is held back (no `mediaComplete`, so no trigger or completion rule
//!   that waits on it) until its timer has run out too. A video the page
//!   sees but whose length hasn't arrived holds for as long as it loads,
//!   until the page reports it broken ([`Input::MediaBroken`]); one the page
//!   hasn't reported yet holds only for [`guard::LENGTH_GRACE_MS`]. Trigger
//!   and auto-advance jumps forward are refused the same way. Completed and
//!   passed also wait for every visited slide with a video to have had its
//!   timers run out once ([`PlayerState::guard_cleared`]); such a slide
//!   doesn't wait again on a revisit or after a reload.
//! - **Score** covers every assessable item on the route, answered or not.
//!   `course.scoring` is authoritative for pass/fail.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::cell::RefCell;
use std::sync::Arc;

use scormcraft_core::schema::{
    AnswerChoice, Block, BlockKind, CompletionConfig, Course, CourseCompletionRule, FeedbackStyle, LinkTarget, LocalizedString,
    CaptionCue, FreeformInteraction, NavDirection, NavigationMode, Question, QuestionKind, RuleCombinator, ScalarValue, ScoreVariable, ScoringMode, Slide,
    LayerRevisit, PathRun, SlideCompletionRule, SlideKind, SlideLayer, SlideRevisit, StateCondition, SwipeDirection, Timeline, TriggerAction, TriggerEvent,
    VariableScope,
};
use scormcraft_core::{Id, LocaleKey, MediaSrc};
use serde::{Deserialize, Serialize};

use crate::guard;
use crate::script::{action, Call, World, MAX_CALLS, MAX_SET_OFF};
use crate::grade::{grade_freeform, grade_question, Answer, Grade, GradeError};
use crate::learner::Learner;
use crate::interact::{builtin_action, clicked_state, shown_state, Pointer};
use crate::route::{next_position, route, Outline};
use crate::vars::Variables;

/// Maximum depth of trigger cascades.
pub const MAX_CASCADE: usize = 8;
/// Most trigger actions one input may run, however many events they raise.
/// Past it the chain is stopped and [`Effect::TriggerLimit`] is raised, so a
/// course whose triggers feed each other cannot hang the player.
pub const MAX_CHAIN_ACTIONS: usize = 1_000;

/// One input checks at most this many object-state conditions. They cost a
/// lookup each, so the limit is higher than the one for actions.
pub const MAX_CHAIN_CONDITIONS: usize = 20_000;

// ---------------------------------------------------------------------------
// Inputs and effects
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Input {
    Start,
    Next,
    Prev,
    /// The learner picked a slide from the menu or seekbar.
    GoToSlide { slide_id: Id },
    Click { block_id: Id },
    /// The pointer moved onto a block.
    Hover { block_id: Id },
    /// The pointer left a block.
    Leave { block_id: Id },
    /// The pointer was pressed on a block.
    PointerDown { block_id: Id },
    /// The pointer was released (anywhere).
    PointerUp { block_id: Id },
    MediaEnded { block_id: Id },
    /// A video is on screen and its length is known (seconds). Starts its
    /// guard timer the first time; later reports change nothing.
    MediaSeen { block_id: Id, duration_sec: f64 },
    /// A video can't play (an error, no source): the guard stops holding for it.
    MediaBroken { block_id: Id },
    DragDrop { source_id: Id, target_id: Id },
    KeyPress { key: String },
    Swipe { direction: SwipeDirection },
    /// Time passed, in milliseconds.
    Tick { ms: f64 },
    /// Answer a question (by question id) or the slide's freeform
    /// interaction (by slide id).
    Submit { id: Id, answer: Answer },
    /// Answer several of the slide's questions at once. All of them are
    /// graded before any trigger runs, so one that leaves the slide on the
    /// first right answer doesn't lose the rest.
    SubmitSet { answers: Vec<(Id, Answer)> },
    /// A control bound to a variable (slider, dial) changed.
    SetVariable { variable_id: Id, value: ScalarValue },
    /// Retake the assessment from the results slide.
    Retry,
    /// Go to the remediation slide of a question the learner last answered
    /// wrong. The author chose the route, so the course's navigation rules
    /// don't stop it, as with a trigger's jump.
    Remediate { question_id: Id },
    /// Go where the trainer of a live session is. No rule of the course stops
    /// it, and nothing on the slide it leaves can take it elsewhere.
    Follow { slide_id: Id },
    /// Begin the slide as if it had never been seen, for a team that does it
    /// together. What was answered on it stands.
    Afresh { slide_id: Id },
    /// Go back from that review to the slide the question is on.
    ReturnFromReview,
    /// The learner turned subtitles on or off.
    SetCaptions { on: bool },
    /// The learner paused the slide's timeline.
    Pause,
    /// The learner resumed it.
    Resume,
    /// The learner replayed the slide from its start.
    Replay,
    /// The learner closed a layer with the player's own close control.
    CloseLayer { layer_id: Id },
    /// The learner closed the lightbox.
    CloseLightbox,
    /// The learner jumped to a time on the slide's timeline, in ms (a
    /// transcript line, the seekbar).
    Seek { ms: f64 },
    /// What the course's JavaScript asks for, which it was run for on `slide_id`.
    /// Nothing happens when the learner has left that slide, but for variables.
    Script { slide_id: Id, calls: Vec<Call> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Refusal {
    /// The current slide's completion rule isn't met yet.
    SlideIncomplete,
    /// A trigger locked navigation in this direction.
    Locked,
    /// The video guard: a video on this slide hasn't run its length yet.
    /// [`Player::video_guard_wait`] says how long is left.
    VideoGuard,
    /// The course or slide doesn't allow going back.
    BackNotAllowed,
    /// In a locked course, only visited slides can be revisited.
    NotVisited,
    /// The trainer of a live session changes the slides (see [`Player::set_led`]).
    Led,
    /// The scene is locked until the previous scene is complete.
    SceneLocked,
    AtStart,
    AtEnd,
    NoAttemptsLeft,
    RetryNotAllowed,
    UnknownTarget,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Effect {
    SlideEntered { slide_id: Id, revisit: bool },
    SlideExited { slide_id: Id },
    LayerShown { layer_id: Id },
    LayerHidden { layer_id: Id },
    BlockState { block_id: Id, state: String },
    AddClass { block_id: Id, class_name: String },
    PlayMedia { block_id: Id },
    PauseMedia { block_id: Id },
    PlayAudio { src: MediaSrc },
    OpenUrl { url: String, new_tab: bool },
    Feedback { message: LocalizedString, style: FeedbackStyle },
    VariableChanged { variable_id: Id, value: ScalarValue },
    NavLockChanged { forward: bool, back: bool },
    TimelinePaused,
    TimelineResumed,
    TimelineRestarted,
    /// `layer` is the layer of the slide that says how it went, if the author
    /// made one; without it the host shows its own message.
    Graded { id: Id, grade: Grade, attempts: u32, attempts_left: Option<u32>, layer: Option<Id> },
    /// The learner closed a question's feedback layer. The host goes on as it
    /// does when its own message closes: another try, or the next slide
    /// (unless `covered`, when the course showed something else instead).
    FeedbackClosed { id: Id, retry: bool, covered: bool },
    /// The answer couldn't be graded (nothing selected, wrong shape).
    AnswerRejected { id: Id, incomplete: bool },
    /// Course status changed. `score` is 0..=100, if anything is assessed.
    Status { completed: bool, passed: Option<bool>, score: Option<f64> },
    Refused { reason: Refusal },
    /// A Submit on a question slide: the host submits the answers entered
    /// so far, which only it holds (as [`Input::Submit`]s).
    SubmitAnswers,
    /// An Exit course action: the host ends the session (see
    /// [`TriggerAction::ExitCourse`]).
    ExitCourse,
    /// One input ran [`MAX_CHAIN_ACTIONS`] trigger actions and the chain was
    /// stopped. The slide is the one whose triggers were running.
    TriggerLimit { slide_id: Id },
    /// The host runs this in the sandbox of the course's scripts.
    RunJavaScript { code: String },
    /// A script asked for something that can't be done.
    ScriptProblem { message: String },
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NavLock {
    pub forward: bool,
    pub back: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnswerRecord {
    pub attempts: u32,
    pub grade: Grade,
}

/// Everything needed to resume a learner where they left off.
///
/// This is the resume format (SCORM suspend data, xAPI state), which an LMS
/// keeps for as long as an enrolment lasts, across republished versions of
/// the course. No surface persists it yet, so it can still change; before
/// the first export ships, note that:
/// - `position` and `history` are flat indices in document order, so a
///   learner resuming after slides were inserted or reordered lands on a
///   different slide. Everything else is keyed by id.
/// - `rng` is a full `u64`. JavaScript (an LMS wrapper, an xAPI tool) holds
///   numbers above 2^53 inexactly, so a round trip through it changes
///   later draws.
/// - There is no version field. Every field defaults, so older saves decode,
///   but a change of meaning can't be detected.
/// - The JSON grows with every id visited or answered; SCORM 1.2 allows
///   4096 characters of suspend data.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlayerState {
    pub started: bool,
    /// Flat slide position (document order).
    pub position: usize,
    pub history: Vec<usize>,
    pub visited: BTreeSet<Id>,
    pub completed_slides: BTreeSet<Id>,
    pub variables: Variables,
    pub answers: BTreeMap<Id, AnswerRecord>,
    pub block_states: BTreeMap<Id, String>,
    pub classes: BTreeMap<Id, BTreeSet<String>>,
    /// Visible layers on the current slide, in the order shown.
    pub layers: Vec<Id>,
    pub nav_lock: NavLock,
    /// Questions drawn for each quiz-pool slide.
    pub draws: BTreeMap<Id, Vec<Id>>,
    pub retries: u32,
    pub completed: bool,
    pub passed: Option<bool>,
    pub total_ms: f64,
    // Current slide's timeline and interaction state.
    /// Time spent on the slide, whatever the timeline is doing.
    pub dwell_ms: f64,
    /// Timeline position.
    pub slide_ms: f64,
    pub paused: bool,
    pub ended: bool,
    pub since_end_ms: f64,
    /// The learner's subtitle choice; `None` follows the course's
    /// `showCaptions`. Kept across slides.
    pub captions: Option<bool>,
    pub layer_ms: BTreeMap<Id, f64>,
    /// Whether each `resume` layer was shown when the learner last left its
    /// slide, for when they come back.
    pub layer_memory: BTreeMap<Id, bool>,
    pub fired_once: BTreeSet<Id>,
    pub media_done: BTreeSet<Id>,
    /// The clock of triggered motion paths, in ms. It runs only while a path
    /// is moving, so it is left where it was once they have all finished.
    pub path_ms: f64,
    /// Runs of motion paths started by a `moveAlongPath` action, by path id.
    pub path_runs: BTreeMap<Id, PathRun>,
    /// Set while a slide shows in a lightbox: where the learner was on the
    /// slide the lightbox opened over, to go back to when it closes.
    pub lightbox: Option<Suspended>,
    /// Slides whose videos' guard timers have all run out: they don't wait
    /// again, and the course's completed status waits for every visited slide
    /// with a video to be here. Left out of the JSON while empty (each id is
    /// 36 characters of a 4096-character SCORM 1.2 suspend data).
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub guard_cleared: BTreeSet<Id>,
    /// The slide to go back to while the learner reviews a wrong answer;
    /// cleared once they are on it again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_return: Option<Id>,
    pub rng: u64,
}

/// A slide left for a lightbox: its place and how its timeline and layers
/// stood. Object states and variables are not here; they carry on.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Suspended {
    pub position: usize,
    pub layers: Vec<Id>,
    pub layer_ms: BTreeMap<Id, f64>,
    pub dwell_ms: f64,
    pub slide_ms: f64,
    pub paused: bool,
    pub ended: bool,
    pub since_end_ms: f64,
    pub media_done: BTreeSet<Id>,
    pub fired_once: BTreeSet<Id>,
    pub path_ms: f64,
    pub path_runs: BTreeMap<Id, PathRun>,
    pub nav_lock: NavLock,
}

// ---------------------------------------------------------------------------
// Player
// ---------------------------------------------------------------------------

pub struct Player {
    course: Arc<Course>,
    /// Who the LMS says is learning. Asked for at each launch, so not saved.
    learner: Option<Learner>,
    outline: Outline,
    state: PlayerState,
    /// Blocks the pointer is on. Follows the pointer, so it isn't saved.
    pointer: BTreeMap<Id, Pointer>,
    /// Trigger actions run since the current input began.
    chain_actions: usize,
    /// When scripts began to set off others, and how many since.
    set_off: (f64, u32),
    /// State conditions checked by the current input.
    chain_conditions: usize,
    /// The chain limit was hit during the current input.
    chain_stopped: bool,
    /// An answer or a branch may have changed the score since the score
    /// variables were last worked out.
    score_stale: bool,
    /// Where each question pool is, and each of its questions in it.
    pools: HashMap<Id, (usize, HashMap<Id, usize>)>,
    /// The score, worked out once for the route it was worked out on. Cleared
    /// when an answer or a draw changes; every tick asks for it.
    scored: RefCell<Option<Scored>>,
    /// The video guard's timers, and the videos that ended before theirs did.
    /// Not saved: a resumed slide's videos time again.
    timers: guard::Timers,
    held_ended: BTreeSet<Id>,
    /// The clock the host last set, in ms (see [`Player::set_wall_clock`]).
    wall_ms: f64,
    /// Until then a video whose length isn't known yet still holds the learner.
    guard_armed_until: f64,
    /// A resumed player starts its grace when the host first sets the clock.
    arm_on_clock: bool,
    /// The refusal of an auto-advance held by the guard was told for this visit.
    auto_refused: bool,
    /// Slides with a video block, for the guard's course-wide hold.
    video_slides: BTreeSet<Id>,
    /// The guard's timers and grace of the slide a lightbox opened over.
    away_guard: Option<(guard::Timers, BTreeSet<Id>, f64)>,
    mobile: bool,
    /// In a live session: the trainer changes the slides, or this is the trainer.
    led: bool,
    in_team: bool,
    leads: bool,
    /// The feedback layer the learner is reading. Not saved: a resumed
    /// player shows the layer, and closing it only closes it.
    feedback: Option<OpenFeedback>,
}

/// A question's feedback layer while it shows.
#[derive(Debug, Clone)]
struct OpenFeedback {
    slide: Id,
    layer: Id,
    question: Id,
    retry: bool,
}

/// The first picked choice with feedback of its own.
fn own_feedback<'a>(q: &'a Question, answer: &Answer, correct: bool) -> Option<&'a AnswerChoice> {
    match (&q.kind, answer) {
        (QuestionKind::MultipleChoice { choices, .. }, Answer::Choices(picked)) => {
            // One that says what the verdict does:
            // a right one on its own can still be the wrong answer.
            choices.iter().find(|c| picked.contains(&c.id) && c.correct == correct && (c.feedback.is_some() || c.feedback_layer.is_some()))
        }
        _ => None,
    }
}

/// How one answer went, for choosing the feedback to show.
struct Verdict {
    question: Id,
    correct: bool,
    retry: bool,
    layer: Option<Id>,
}

/// What the questions on a route add up to.
#[derive(Debug, Clone)]
struct Scored {
    route: Vec<usize>,
    possible: f64,
    earned: f64,
    /// Any of them has been answered.
    answered: bool,
}

/// A pending trigger event plus the cascade depth it was raised at.
type Queue = VecDeque<(TriggerEvent, usize)>;

impl Player {
    /// A fresh player. `seed` drives quiz-pool draws, so equal seeds give
    /// equal draws.
    pub fn new(course: Arc<Course>, seed: u64) -> Self {
        let outline = Outline::new(&course);
        let state = PlayerState { variables: Variables::new(&course.variables), rng: seed | 1, ..Default::default() };
        let video_slides = course
            .scenes
            .iter()
            .flat_map(|s| &s.slides)
            .filter(|s| s.all_blocks().iter().any(|b| matches!(b.kind, BlockKind::Video { .. })))
            .map(|s| s.id().clone())
            .collect();
        // The first of two with one id wins, as everywhere else.
        let mut pools = HashMap::new();
        for (i, pool) in course.question_pools.iter().enumerate() {
            pools.entry(pool.id.clone()).or_insert_with(|| {
                let mut at = HashMap::new();
                for (j, q) in pool.questions.iter().enumerate() {
                    at.entry(q.base.id.clone()).or_insert(j);
                }
                (i, at)
            });
        }
        let mut p = Self {
            course,
            pools,
            scored: RefCell::new(None),
            outline,
            state,
            pointer: BTreeMap::new(),
            chain_actions: 0,
            set_off: (0.0, 0),
            chain_conditions: 0,
            chain_stopped: false,
            score_stale: false,
            timers: Default::default(),
            held_ended: BTreeSet::new(),
            wall_ms: 0.0,
            guard_armed_until: 0.0,
            arm_on_clock: false,
            auto_refused: false,
            video_slides,
            away_guard: None,
            mobile: false,
            led: false,
            in_team: false,
            leads: false,
            feedback: None,
            learner: None,
        };
        p.draw_pools();
        p.update_score_variables();
        p
    }

    /// Resume from saved state. Saved values that no longer fit the course
    /// (a deleted slide or variable) are dropped.
    pub fn resume(course: Arc<Course>, saved: PlayerState) -> Self {
        let mut p = Self::new(course, saved.rng);
        let vars = saved.variables.clone();
        let fresh_draws = std::mem::take(&mut p.state.draws);
        p.state = PlayerState { variables: p.state.variables.clone(), ..saved };
        p.state.variables.restore(vars);
        // Pool slides added since the save have no draw yet; keep saved draws
        // for the rest so a learner's questions don't change on resume.
        for (slide, drawn) in fresh_draws {
            p.state.draws.entry(slide).or_insert(drawn);
        }
        p.scored.take();
        // xorshift never leaves 0, so a missing or zeroed seed must not stick.
        p.state.rng |= 1;
        if p.state.position >= p.outline.len() {
            p.state.position = 0;
        }
        p.state.history.retain(|&h| h < p.outline.len());
        if p.state.review_return.as_ref().is_some_and(|id| p.outline.position(id).is_none()) {
            p.state.review_return = None;
        }
        // A lightbox saved over a slide the course no longer has has nowhere to go back to.
        if p.state
            .lightbox
            .as_ref()
            .is_some_and(|away| away.position >= p.outline.len())
        {
            p.state.lightbox = None;
        }
        // The page reports its videos a moment after it shows the slide it resumes on.
        p.arm_on_clock = p.state.started;
        p.update_score_variables();
        p
    }

    /// Say who is learning, before the course starts. Without a name the
    /// learner's variables keep the author's words for that.
    pub fn set_learner(&mut self, learner: Option<Learner>) {
        self.learner = learner;
        self.name_learner();
    }

    fn name_learner(&mut self) {
        let Some(learner) = &self.learner else { return };
        for v in &self.course.variables {
            if let Some(which) = v.learner() {
                self.state.variables.set_managed(&v.id, ScalarValue::String(learner.value(which).to_owned()));
            }
        }
    }

    pub fn state(&self) -> &PlayerState {
        &self.state
    }

    /// The clock, in ms (any origin, but a wall clock: it must keep running
    /// while the page sleeps). The host sets it before each input; the video
    /// guard's timers count on it.
    pub fn set_wall_clock(&mut self, ms: f64) {
        self.wall_ms = ms;
        if std::mem::take(&mut self.arm_on_clock) {
            self.guard_armed_until = ms + guard::LENGTH_GRACE_MS;
        }
    }

    /// Whether a trainer changes the slides (a live session): nothing the
    /// learner does here, no trigger and no timeline leaves the slide, only
    /// [`Input::Follow`]. A lightbox may still open over it.
    pub fn set_led(&mut self, led: bool) {
        self.led = led;
    }

    /// Whether the learner works in a team, whose players all do the same:
    /// no trigger begins the course again, which would clear it for each.
    pub fn set_in_team(&mut self, in_team: bool) {
        self.in_team = in_team;
    }

    /// Whether someone else in the team may bring this learner to a slide:
    /// one they have been on, or could go to if they were done with this one
    /// (the others may have been quicker).
    pub fn may_come_along(&self, slide_id: &Id) -> bool {
        let Some(pos) = self.outline.position(slide_id) else { return false };
        if self.led || self.guard_refuses(pos) {
            return false;
        }
        let next = || next_position(&self.route(), &self.outline, self.state.position) == Some(pos) && !self.state.nav_lock.forward;
        self.state.visited.contains(slide_id) || ((self.course.navigation.mode == NavigationMode::Free || next()) && self.check_scene_unlocked(pos).is_ok())
    }

    /// Whether something on this slide sets a variable, as a slider does.
    pub fn sets_here(&self, variable: &Id) -> bool {
        self.current_slide().all_blocks().iter().any(|b| matches!(&b.kind, BlockKind::Slider { variable_id: Some(v), .. } | BlockKind::Dial { variable_id: Some(v), .. } if v == variable))
    }

    /// Whether this is the trainer, whom no rule of the course holds up.
    pub fn leads(&self) -> bool {
        self.leads
    }

    /// Make this the trainer's, or a learner's.
    pub fn set_leads(&mut self, leads: bool) {
        self.leads = leads;
    }

    /// The slide the learner is on: under a lightbox, the one it opened over.
    pub fn place(&self) -> &Slide {
        let under = self.state.lightbox.as_ref().map(|a| a.position).filter(|p| *p < self.outline.len());
        self.slide_at(under.unwrap_or(self.state.position))
    }

    /// Whether the learner's device is a phone or tablet, for `videoGuard: mobile`.
    pub fn set_mobile_device(&mut self, mobile: bool) {
        self.mobile = mobile;
    }

    /// Whether the course's video guard applies on this device.
    pub fn video_guard_on(&self) -> bool {
        guard::active(self.course.navigation.video_guard, self.mobile)
    }

    /// Whether `id` is a video on the current slide the guard has no timer
    /// for yet (and hasn't been told is broken), so the page should report it.
    pub fn video_untimed(&self, id: &Id) -> bool {
        self.video_guard_on()
            && !self.slide_cleared()
            && !self.timers.has(id)
            && !self.timers.is_broken(id)
            && self.video_ids().contains(id)
    }

    /// Whether the page has already said `id`'s length is on the way.
    pub fn video_pending(&self, id: &Id) -> bool {
        self.timers.is_pending(id)
    }

    fn video_ids(&self) -> Vec<Id> {
        self.current_slide().all_blocks().into_iter().filter(|b| matches!(b.kind, BlockKind::Video { .. })).map(|b| b.id().clone()).collect()
    }

    fn slide_cleared(&self) -> bool {
        self.state.guard_cleared.contains(self.current_slide().id())
    }

    /// What the guard is holding Next for: when the slide's last running
    /// video timer ends, and the videos whose length is still awaited.
    pub fn video_guard_wait(&self) -> Option<guard::Wait> {
        if !self.video_guard_on() || self.slide_cleared() {
            return None;
        }
        self.timers.wait(self.video_ids().iter(), self.wall_ms, self.guard_armed_until > self.wall_ms)
    }

    /// Whether completed and passed must wait: the current slide's videos
    /// are still holding, or a visited slide's never finished.
    fn video_guard_holds_status(&self) -> bool {
        self.video_guard_on()
            && (self.video_guard_wait().is_some()
                || self.video_slides.iter().any(|id| self.state.visited.contains(id) && !self.state.guard_cleared.contains(id)))
    }

    /// Note the current slide as done once nothing holds the learner on it.
    fn clear_guard(&mut self) {
        if self.state.started && self.video_guard_on() && !self.slide_cleared() && self.video_slides.contains(self.current_slide().id()) && self.video_guard_wait().is_none() {
            self.state.guard_cleared.insert(self.current_slide().id().clone());
        }
    }

    /// Whether going to `pos` is a step forward the guard still refuses.
    fn guard_refuses(&self, pos: usize) -> bool {
        pos > self.state.position && self.video_guard_wait().is_some()
    }

    /// A video's end, once its timer has run out: what the end means to the course.
    fn media_ended(&mut self, block_id: Id, queue: &mut Queue) {
        self.state.media_done.insert(block_id.clone());
        queue.push_back((TriggerEvent::MediaComplete { object_id: block_id }, 0));
    }

    /// Ends held back by the guard whose timers have since run out.
    fn release_held_ends(&mut self, queue: &mut Queue) {
        let ready: Vec<Id> = self.held_ended.iter().filter(|id| self.timers.remaining_ms(id, self.wall_ms) <= 0.0).cloned().collect();
        for id in ready {
            self.held_ended.remove(&id);
            self.media_ended(id, queue);
        }
    }

    pub fn course(&self) -> &Course {
        &self.course
    }

    pub fn current_slide(&self) -> &Slide {
        self.slide_at(self.state.position)
    }

    fn slide_at(&self, pos: usize) -> &Slide {
        let (s, l) = self.outline.slot(pos);
        &self.course.scenes[s].slides[l]
    }

    /// The state a block is shown in: the one a trigger or its initial state
    /// gives it, or its hover or down state while the pointer is on it.
    pub fn block_state<'a>(&'a self, block: &'a Block) -> &'a str {
        let base = self.state.block_states.get(block.id()).map(String::as_str).unwrap_or(&block.base.initial_state);
        shown_state(block, base, self.pointer.get(block.id()).copied())
    }

    /// Every block's shown state that differs from its initial state, for
    /// painting: [`PlayerState::block_states`] with the pointer's states on top.
    pub fn block_states(&self) -> BTreeMap<Id, String> {
        let mut states = self.state.block_states.clone();
        for id in self.pointer.keys() {
            if let Some(block) = self.find_block(id) {
                states.insert(id.clone(), self.block_state(block).to_owned());
            }
        }
        states
    }

    /// The groups on the current slide that hold `id`, innermost first;
    /// disabled ones are left out, as a disabled block can't be clicked.
    fn groups_around(&self, id: &Id) -> Vec<Id> {
        let mut found: Vec<(usize, Id)> = Vec::new();
        for b in self.current_slide().all_blocks() {
            if !matches!(b.kind, scormcraft_core::schema::BlockKind::Group { .. }) || b.id() == id || self.block_state(b) == "disabled" {
                continue;
            }
            let (mut size, mut holds) = (0usize, false);
            b.walk(&mut |x| {
                size += 1;
                holds |= x.id() == id;
            });
            if holds {
                found.push((size, b.id().clone()));
            }
        }
        found.sort_by_key(|(size, _)| *size);
        found.into_iter().map(|(_, g)| g).collect()
    }

    fn find_block(&self, id: &Id) -> Option<&Block> {
        self.current_slide().all_blocks().into_iter().find(|b| b.id() == id)
    }

    /// Questions the current slide asks.
    pub fn slide_questions(&self) -> Vec<&Question> {
        self.questions_on(self.current_slide())
    }

    fn questions_on<'a>(&'a self, slide: &'a Slide) -> Vec<&'a Question> {
        match &slide.kind {
            SlideKind::Quiz { question } => vec![question],
            SlideKind::QuizPool { pool_id } => {
                let Some((pool, at)) = self.pools.get(pool_id) else { return vec![] };
                let questions = &self.course.question_pools[*pool].questions;
                let drawn = self.state.draws.get(slide.id()).map(Vec::as_slice).unwrap_or_default();
                drawn.iter().filter_map(|q| at.get(q)).map(|&i| &questions[i]).collect()
            }
            _ => vec![],
        }
    }

    pub fn handle(&mut self, input: Input) -> Vec<Effect> {
        let mut fx = Vec::new();
        let mut queue: Queue = VecDeque::new();
        self.chain_actions = 0;
        self.chain_conditions = 0;
        self.chain_stopped = false;
        // Before the input, so a Next after the wait sees the unlock the end brings.
        self.release_held_ends(&mut queue);
        self.run_triggers(&mut queue, &mut fx);
        self.clear_guard();
        match input {
            Input::Start => {
                if !self.state.started {
                    self.state.started = true;
                    self.enter(self.state.position, 0, &mut fx, &mut queue);
                }
            }
            Input::Next => {
                self.close_lightbox(&mut fx);
                match self.learner_next() {
                    Ok(pos) => {
                        if !self.button_triggers(TriggerEvent::NextButton, &mut fx, &mut queue) {
                            self.go(pos, true, 0, &mut fx, &mut queue)
                        }
                    }
                    Err(r) => fx.push(Effect::Refused { reason: r }),
                }
            }
            Input::Prev => {
                self.close_lightbox(&mut fx);
                match self.learner_prev() {
                    Ok(pos) => {
                        if !self.button_triggers(TriggerEvent::PrevButton, &mut fx, &mut queue) {
                            self.state.history.pop();
                            self.go(pos, false, 0, &mut fx, &mut queue)
                        }
                    }
                    Err(r) => fx.push(Effect::Refused { reason: r }),
                }
            }
            Input::Remediate { question_id } => match self.remediation(&question_id).cloned() {
                Some(slide_id) => {
                    let pos = self.outline.position(&slide_id);
                    let question = self.current_slide().id().clone();
                    self.go_or_refuse(pos, 0, &mut fx, &mut queue);
                    // A slide chosen to review itself has nowhere to go back to.
                    if self.current_slide().id() != &question {
                        self.state.review_return = Some(question);
                    }
                }
                None => fx.push(Effect::Refused { reason: Refusal::UnknownTarget }),
            },
            Input::Follow { slide_id } => match self.outline.position(&slide_id) {
                Some(pos) => {
                    self.state.started = true;
                    self.close_lightbox(&mut fx);
                    if self.state.position != pos || !self.state.visited.contains(&slide_id) {
                        // Triggers on leaving run, but don't lead elsewhere.
                        let led = std::mem::replace(&mut self.led, true);
                        self.run_triggers(&mut VecDeque::from([(TriggerEvent::SlideEnd, 0)]), &mut fx);
                        self.led = led;
                        self.state.history.push(self.state.position);
                        fx.push(Effect::SlideExited { slide_id: self.current_slide().id().clone() });
                        self.remember_layers();
                        self.enter(pos, 0, &mut fx, &mut queue);
                    }
                }
                None => fx.push(Effect::Refused { reason: Refusal::UnknownTarget }),
            },
            Input::Afresh { slide_id } => match self.outline.position(&slide_id) {
                Some(pos) => {
                    self.state.started = true;
                    self.close_lightbox(&mut fx);
                    fx.push(Effect::SlideExited { slide_id: self.current_slide().id().clone() });
                    if self.state.position != pos {
                        self.state.history.push(self.state.position);
                        self.remember_layers();
                    }
                    let slide = self.slide_at(pos).clone();
                    for layer in &slide.base.layers {
                        self.state.layer_memory.remove(&layer.id);
                    }
                    for b in slide.all_blocks() {
                        self.state.block_states.remove(b.id());
                        self.state.classes.remove(b.id());
                    }
                    self.enter(pos, 0, &mut fx, &mut queue);
                }
                None => fx.push(Effect::Refused { reason: Refusal::UnknownTarget }),
            },
            Input::ReturnFromReview => {
                let pos = self.state.review_return.as_ref().and_then(|id| self.outline.position(id));
                match pos {
                    Some(p) if self.guard_refuses(p) => fx.push(Effect::Refused { reason: Refusal::VideoGuard }),
                    Some(p) => {
                        self.close_lightbox(&mut fx);
                        self.go(p, false, 0, &mut fx, &mut queue);
                        // Back then goes where it went before the review.
                        if self.state.position == p {
                            if let Some(k) = self.state.history.iter().rposition(|&h| h == p) {
                                self.state.history.truncate(k);
                            }
                        }
                    }
                    None => fx.push(Effect::Refused { reason: Refusal::UnknownTarget }),
                }
            }
            Input::GoToSlide { slide_id } => {
                self.close_lightbox(&mut fx);
                match self.learner_seek(&slide_id) {
                    Ok(pos) => self.go(pos, true, 0, &mut fx, &mut queue),
                    Err(r) => fx.push(Effect::Refused { reason: r }),
                }
            }
            Input::Click { block_id } => self.click(block_id, &mut fx, &mut queue),
            Input::Script { slide_id, calls } => self.script(&slide_id, &calls, &mut fx, &mut queue),
            Input::Hover { block_id } => {
                self.set_pointer(&block_id, Some(Pointer::Over), &mut fx, &mut queue);
                queue.push_back((TriggerEvent::Hover { target_id: block_id }, 0));
            }
            Input::Leave { block_id } => self.set_pointer(&block_id, None, &mut fx, &mut queue),
            Input::PointerDown { block_id } => self.set_pointer(&block_id, Some(Pointer::Down), &mut fx, &mut queue),
            Input::PointerUp { block_id } => {
                if self.pointer.get(&block_id) == Some(&Pointer::Down) {
                    self.set_pointer(&block_id, Some(Pointer::Over), &mut fx, &mut queue);
                }
            }
            Input::MediaEnded { block_id } => {
                if self.video_guard_on() && self.timers.remaining_ms(&block_id, self.wall_ms) > 0.0 {
                    self.held_ended.insert(block_id);
                } else {
                    self.media_ended(block_id, &mut queue);
                }
            }
            Input::MediaSeen { block_id, duration_sec } => {
                if self.video_untimed(&block_id) {
                    self.timers.start(&block_id, duration_sec, self.wall_ms);
                }
            }
            Input::MediaBroken { block_id } => {
                if self.video_untimed(&block_id) {
                    self.timers.mark_broken(&block_id);
                }
            }
            Input::DragDrop { source_id, target_id } => queue.push_back((TriggerEvent::DragDrop { source_id, target_id }, 0)),
            Input::KeyPress { key } => queue.push_back((TriggerEvent::KeyPress { key }, 0)),
            Input::Swipe { direction } => queue.push_back((TriggerEvent::Swipe { direction }, 0)),
            Input::Tick { ms } => self.tick(ms.max(0.0), &mut fx, &mut queue),
            Input::Submit { id, answer } => {
                let verdict = self.submit(id, answer, &mut fx, &mut queue);
                self.show_feedback(verdict.into_iter().collect(), &mut fx, &mut queue);
            }
            Input::SubmitSet { answers } => {
                let verdicts = answers.into_iter().filter_map(|(id, answer)| self.submit(id, answer, &mut fx, &mut queue)).collect();
                self.show_feedback(verdicts, &mut fx, &mut queue);
            }
            Input::SetVariable { variable_id, value } => {
                if self.state.variables.set(&variable_id, value.clone()) {
                    self.score_stale = true;
                    fx.push(Effect::VariableChanged { variable_id: variable_id.clone(), value });
                    queue.push_back((TriggerEvent::VariableChange { variable_id }, 0));
                }
            }
            Input::Retry if self.led => fx.push(Effect::Refused { reason: Refusal::Led }),
            Input::Retry => self.retry(&mut fx, &mut queue),
            Input::SetCaptions { on } => self.state.captions = Some(on),
            Input::Pause => self.set_paused(true, &mut fx),
            Input::Resume => self.set_paused(false, &mut fx),
            Input::Replay => self.restart_timeline(&mut fx),
            Input::Seek { ms } => self.seek(ms),
            Input::CloseLayer { layer_id } => self.hide_layer(&layer_id, &mut fx),
            Input::CloseLightbox => self.close_lightbox(&mut fx),
        }
        self.run_triggers(&mut queue, &mut fx);
        self.notice_closed_feedback(&mut fx);
        self.update_slide_completion();
        self.update_status(&mut fx);
        fx
    }

    // -----------------------------------------------------------------------
    // Pointer
    // -----------------------------------------------------------------------

    /// A click: the block's click triggers, then its own button or hotspot
    /// action unless a trigger already navigated.
    fn click(&mut self, block_id: Id, fx: &mut Vec<Effect>, queue: &mut Queue) {
        let (action, clicked) = match self.find_block(&block_id) {
            Some(b) if self.block_state(b) != "disabled" => {
                let base = self.state.block_states.get(b.id()).map(String::as_str).unwrap_or(&b.base.initial_state);
                (builtin_action(b), clicked_state(b, base))
            }
            _ => (None, None),
        };
        if let Some(state) = clicked {
            self.state.block_states.insert(block_id.clone(), state);
            if let Some(b) = self.find_block(&block_id) {
                let shown = self.block_state(b).to_owned();
                fx.push(Effect::BlockState { block_id: block_id.clone(), state: shown.clone() });
                queue.push_back((TriggerEvent::StateChange { target_id: block_id.clone(), state: Some(shown) }, 0));
            }
        }
        // A click on something in a group is a click on the group too (a
        // year marker made of a label and a line, clicked on its label),
        // innermost group first, as in Storyline.
        let groups = self.groups_around(&block_id);
        queue.push_back((TriggerEvent::Click { target_id: block_id.clone() }, 0));
        for g in groups {
            queue.push_back((TriggerEvent::Click { target_id: g }, 0));
        }
        let before = fx.len();
        self.answer_by_click(block_id, fx, queue);
        self.run_triggers(queue, fx);
        if fx[before..].iter().any(|e| matches!(e, Effect::SlideEntered { .. })) {
            return;
        }
        match action {
            Some(Ok(action)) => {
                self.act(&action, 0, fx, queue);
            }
            Some(Err(reason)) => fx.push(Effect::Refused { reason }),
            None => {}
        }
    }

    /// Do what a script asks, one call after the other, until it leaves the slide.
    fn script(&mut self, from: &Id, calls: &[Call], fx: &mut Vec<Effect>, queue: &mut Queue) {
        let course = Arc::clone(&self.course);
        let before = fx.len();
        for call in calls.iter().take(MAX_CALLS) {
            let slide = self.current_slide();
            if slide.id() != from && !matches!(call, Call::Set { .. }) {
                continue;
            }
            match action(call, &course, slide) {
                Ok(a) => {
                    self.act(&a, 0, fx, queue);
                    self.run_triggers(queue, fx);
                }
                Err(message) => fx.push(Effect::ScriptProblem { message }),
            }
        }
        // Each goes through the host and comes back as an input of its own, so
        // the limits on one input don't see a script that sets itself off.
        if !(0.0..=1_000.0).contains(&(self.wall_ms - self.set_off.0)) {
            self.set_off = (self.wall_ms, 0);
        }
        let mut stopped = false;
        let mut at = 0;
        let count = &mut self.set_off.1;
        fx.retain(|e| {
            at += 1;
            if at <= before || !matches!(e, Effect::RunJavaScript { .. }) {
                return true;
            }
            *count += 1;
            stopped |= *count > MAX_SET_OFF;
            *count <= MAX_SET_OFF
        });
        if stopped {
            fx.push(Effect::ScriptProblem { message: "scripts kept setting each other off, and were stopped".into() });
        }
    }

    /// The course as its scripts see it now.
    pub fn script_world(&self) -> World {
        let slide = self.current_slide();
        World {
            slide: slide.base.name.clone(),
            variables: self.course.variables.iter().filter_map(|v| Some((v.name.clone(), self.state.variables.get(&v.id)?.clone()))).collect(),
            objects: slide.all_blocks().into_iter().filter_map(|b| Some((b.base.name.clone()?, self.block_state(b).to_owned()))).collect(),
        }
    }

    /// On a slide that asks for the right hotspot, a click on one of its
    /// hotspots is the answer. Once the tries are used up clicks do nothing.
    fn answer_by_click(&mut self, block_id: Id, fx: &mut Vec<Effect>, queue: &mut Queue) {
        let slide = self.current_slide();
        if !matches!(slide.base.freeform_interaction, Some(FreeformInteraction::Hotspot { .. })) || !slide.base.blocks.iter().any(|b| b.id() == &block_id && matches!(b.kind, BlockKind::Hotspot { .. })) {
            return;
        }
        let id = slide.id().clone();
        let had = self.state.answers.get(&id);
        if had.is_some_and(|a| a.grade.correct || self.max_attempts(None).is_some_and(|most| a.attempts >= most)) {
            return;
        }
        self.submit(id, Answer::Choices(vec![block_id]), fx, queue);
    }

    /// Record where the pointer is on a block and report its new state if
    /// that changed what the block shows. Blocks not on the slide are ignored.
    fn set_pointer(&mut self, id: &Id, to: Option<Pointer>, fx: &mut Vec<Effect>, queue: &mut Queue) {
        let Some(block) = self.find_block(id) else { return };
        let before = self.block_state(block).to_owned();
        match to {
            Some(p) => self.pointer.insert(id.clone(), p),
            None => self.pointer.remove(id),
        };
        let Some(block) = self.find_block(id) else { return };
        let after = self.block_state(block);
        if after != before {
            let state = after.to_owned();
            fx.push(Effect::BlockState { block_id: id.clone(), state: state.clone() });
            queue.push_back((TriggerEvent::StateChange { target_id: id.clone(), state: Some(state) }, 0));
        }
    }

    // -----------------------------------------------------------------------
    // Navigation
    // -----------------------------------------------------------------------

    fn route(&self) -> Vec<usize> {
        route(&self.course, &self.outline, &self.state.variables)
    }

    fn forward_gated(&self, slide: &Slide) -> bool {
        match slide.base.navigation.as_ref().and_then(|n| n.allow_skip) {
            Some(skip) => !skip,
            None => self.course.navigation.mode != NavigationMode::Free,
        }
    }

    fn learner_next(&self) -> Result<usize, Refusal> {
        if self.led {
            return Err(Refusal::Led);
        }
        if self.leads {
            return next_position(&self.route(), &self.outline, self.state.position).ok_or(Refusal::AtEnd);
        }
        let slide = self.current_slide();
        if self.video_guard_wait().is_some() {
            return Err(Refusal::VideoGuard);
        }
        if self.state.nav_lock.forward {
            return Err(Refusal::Locked);
        }
        if self.forward_gated(slide) && !self.slide_complete(slide) {
            return Err(Refusal::SlideIncomplete);
        }
        let next = next_position(&self.route(), &self.outline, self.state.position).ok_or(Refusal::AtEnd)?;
        self.check_scene_unlocked(next)?;
        Ok(next)
    }

    fn learner_prev(&self) -> Result<usize, Refusal> {
        if self.led {
            return Err(Refusal::Led);
        }
        if self.leads {
            return self.state.history.last().copied().ok_or(Refusal::AtStart);
        }
        let slide = self.current_slide();
        let allowed = slide
            .base
            .navigation
            .as_ref()
            .and_then(|n| n.allow_back)
            .unwrap_or(self.course.navigation.allow_back);
        if !allowed {
            return Err(Refusal::BackNotAllowed);
        }
        if self.state.nav_lock.back {
            return Err(Refusal::Locked);
        }
        self.state.history.last().copied().ok_or(Refusal::AtStart)
    }

    fn learner_seek(&self, slide_id: &Id) -> Result<usize, Refusal> {
        let pos = self.outline.position(slide_id).ok_or(Refusal::UnknownTarget)?;
        if self.led {
            return Err(Refusal::Led);
        }
        if self.leads {
            return Ok(pos);
        }
        if self.guard_refuses(pos) {
            return Err(Refusal::VideoGuard);
        }
        if self.state.visited.contains(slide_id) {
            return Ok(pos);
        }
        match self.course.navigation.mode {
            NavigationMode::Locked => Err(Refusal::NotVisited),
            NavigationMode::Linear => {
                // Only the next slide, and only once this one is done.
                if Some(pos) != next_position(&self.route(), &self.outline, self.state.position) {
                    return Err(Refusal::NotVisited);
                }
                self.learner_next()
            }
            NavigationMode::Free => {
                self.check_scene_unlocked(pos)?;
                Ok(pos)
            }
        }
    }

    /// A locked scene opens once every slide of the previous scene is done.
    fn check_scene_unlocked(&self, pos: usize) -> Result<(), Refusal> {
        let (si, _) = self.outline.slot(pos);
        if si == 0 || !self.course.scenes[si].locked || self.outline.slot(self.state.position).0 == si {
            return Ok(());
        }
        let prev = &self.course.scenes[si - 1];
        if prev.slides.iter().all(|s| self.state.completed_slides.contains(s.id())) {
            Ok(())
        } else {
            Err(Refusal::SceneLocked)
        }
    }

    /// Leave the current slide for `pos`. Pending events for the old slide
    /// are discarded; the new slide's `SlideStart` is queued at `depth`.
    fn go(&mut self, pos: usize, push_history: bool, depth: usize, fx: &mut Vec<Effect>, queue: &mut Queue) {
        if self.led {
            fx.push(Effect::Refused { reason: Refusal::Led });
            return;
        }
        let from = self.state.position;
        let mut end: Queue = VecDeque::from([(TriggerEvent::SlideEnd, depth)]);
        self.run_triggers(&mut end, fx);
        if self.state.position != from {
            // A slideEnd trigger navigated elsewhere; that wins.
            queue.clear();
            return;
        }
        if push_history {
            self.state.history.push(from);
        }
        fx.push(Effect::SlideExited { slide_id: self.current_slide().id().clone() });
        self.remember_layers();
        queue.clear();
        self.enter(pos, depth, fx, queue);
    }

    fn enter(&mut self, pos: usize, depth: usize, fx: &mut Vec<Effect>, queue: &mut Queue) {
        self.state.position = pos;
        // The videos' timers start over with each visit, as their ends do. A
        // lightbox keeps the ones of the slide under it (its videos have other ids).
        if self.state.lightbox.is_none() {
            self.timers = Default::default();
            self.held_ended.clear();
        }
        self.guard_armed_until = self.wall_ms + guard::LENGTH_GRACE_MS;
        self.auto_refused = false;
        let slide = self.slide_at(pos).clone();
        let revisit = self.state.visited.contains(slide.id());

        let s = &mut self.state;
        if s.review_return.as_ref() == Some(slide.id()) {
            s.review_return = None;
        }
        s.layers.clear();
        s.layer_ms.clear();
        s.dwell_ms = 0.0;
        s.slide_ms = 0.0;
        s.paused = false;
        s.ended = false;
        s.since_end_ms = 0.0;
        s.media_done.clear();
        s.fired_once.clear();
        s.path_ms = 0.0;
        s.path_runs.clear();

        if s.nav_lock.forward || s.nav_lock.back {
            s.nav_lock = NavLock::default();
            fx.push(Effect::NavLockChanged { forward: false, back: false });
        }
        if revisit && effective_revisit(&slide) == SlideRevisit::Reset {
            // Blocks in a `resume` layer keep their states with the layer.
            let mut resumed: BTreeSet<Id> = BTreeSet::new();
            for layer in slide.base.layers.iter().filter(|l| l.revisit_behavior == LayerRevisit::Resume) {
                layer.blocks.iter().for_each(|b| b.walk(&mut |x| {
                    resumed.insert(x.id().clone());
                }));
            }
            for b in slide.all_blocks().into_iter().filter(|b| !resumed.contains(b.id())) {
                s.block_states.remove(b.id());
                s.classes.remove(b.id());
            }
            s.answers.remove(slide.id());
            self.scored.take();
            self.score_stale = true;
        }
        for v in self.course.variables.iter().filter(|v| v.scope == VariableScope::Slide) {
            if s.variables.set(&v.id, v.default_value.clone()) {
                fx.push(Effect::VariableChanged { variable_id: v.id.clone(), value: v.default_value.clone() });
            }
        }
        s.visited.insert(slide.id().clone());
        let mut started = Vec::new();
        for layer in &slide.base.layers {
            let visible = match (layer.revisit_behavior, s.layer_memory.get(&layer.id)) {
                (LayerRevisit::Resume, Some(&was_shown)) => was_shown,
                _ => layer.visible,
            };
            if visible {
                s.layers.push(layer.id.clone());
                started.push(layer.id.clone());
            }
        }
        fx.push(Effect::SlideEntered { slide_id: slide.id().clone(), revisit });
        queue.push_back((TriggerEvent::SlideStart, depth));
        queue.extend(started.into_iter().map(|layer_id| (TriggerEvent::LayerStart { layer_id }, depth)));
    }

    // -----------------------------------------------------------------------
    // Timeline
    // -----------------------------------------------------------------------

    /// Length of the slide timeline in ms: the authored duration, else the
    /// slide's duration, else when the last animation or timed block ends;
    /// never shorter than the slide's voiceover.
    pub fn timeline_length(slide: &Slide) -> f64 {
        let voiceover = slide.base.audio.as_ref().map_or(0.0, |a| a.length_ms());
        Self::visual_length(slide).max(voiceover)
    }

    fn visual_length(slide: &Slide) -> f64 {
        let authored = slide.base.timeline.as_ref().map(|t| t.duration).unwrap_or(0.0);
        if authored > 0.0 {
            return authored;
        }
        if let Some(d) = slide.base.duration {
            return d;
        }
        content_length(slide.base.timeline.as_ref(), slide.base.blocks.iter())
    }

    /// Length of a layer's own timeline in ms: its authored duration, else
    /// when its last animation or timed block ends.
    pub fn layer_length(layer: &SlideLayer) -> f64 {
        let authored = layer.timeline.as_ref().map(|t| t.duration).filter(|d| *d > 0.0);
        authored.unwrap_or_else(|| content_length(layer.timeline.as_ref(), layer.blocks.iter()))
    }

    fn tick(&mut self, ms: f64, fx: &mut Vec<Effect>, queue: &mut Queue) {
        if !self.state.started {
            return;
        }
        self.state.total_ms += ms;
        self.state.dwell_ms += ms;
        let slide = self.current_slide().clone();
        self.tick_layers(&slide, ms, fx, queue);
        self.tick_paths(&slide, ms, queue);

        let base_paused = self.state.paused || self.layer_pauses_base(&slide);
        if !base_paused && !self.state.ended {
            self.advance_timeline(&slide, ms, fx, queue);
        } else if self.state.ended {
            self.state.since_end_ms += ms;
        }
        self.auto_advance(&slide, fx, queue);
    }

    /// Run the clock of triggered motion paths on by `ms` while one is
    /// moving, and queue `motionComplete` for each that has arrived.
    fn tick_paths(&mut self, slide: &Slide, ms: f64, queue: &mut Queue) {
        if self.state.path_runs.values().all(|r| r.done) {
            return;
        }
        self.state.path_ms += ms;
        let now = self.state.path_ms;
        let blocks = slide.all_blocks();
        let mut arrived = Vec::new();
        for (id, run) in self.state.path_runs.iter_mut().filter(|(_, r)| !r.done) {
            let duration = blocks.iter().flat_map(|b| &b.base.motion_paths).find(|m| &m.id == id).map_or(0.0, |m| m.total_duration());
            if now >= run.start_ms + duration {
                run.done = true;
                arrived.push(id.clone());
            }
        }
        queue.extend(arrived.into_iter().map(|path_id| (TriggerEvent::MotionComplete { path_id }, 0)));
    }

    /// How far a block has moved along its triggered motion paths.
    fn path_offset(&self, block: &Block) -> (f64, f64) {
        let latest = block
            .base
            .motion_paths
            .iter()
            .filter(|m| m.on_trigger)
            .filter_map(|m| self.state.path_runs.get(&m.id).filter(|r| self.state.path_ms >= r.start_ms).map(|r| (m, r)))
            .max_by(|a, b| a.1.start_ms.total_cmp(&b.1.start_ms));
        let Some((m, run)) = latest else { return (0.0, 0.0) };
        let raw = if m.duration <= 0.0 { 1.0 } else { (self.state.path_ms - run.start_ms) / m.total_duration() };
        m.run_offset(&block.base.position, (run.base_x, run.base_y), raw)
    }

    /// Start a run of a motion path, from where its object is now.
    fn move_along(&mut self, path_id: &Id, fx: &mut Vec<Effect>) {
        let slide = self.current_slide();
        let found = slide.all_blocks().into_iter().find(|b| b.base.motion_paths.iter().any(|m| &m.id == path_id));
        let Some(block) = found else {
            fx.push(Effect::Refused { reason: Refusal::UnknownTarget });
            return;
        };
        let base = self.path_offset(block);
        let start_ms = self.state.path_ms;
        self.state.path_runs.insert(path_id.clone(), PathRun { start_ms, base_x: base.0, base_y: base.1, done: false });
    }

    /// Move the slide timeline on by `ms`: queue the cue points and timed
    /// triggers crossed, stop at a pausing cue, and loop or end at the
    /// timeline's length.
    fn advance_timeline(&mut self, slide: &Slide, ms: f64, fx: &mut Vec<Effect>, queue: &mut Queue) {
        let from = self.state.slide_ms;
        let to = self.cross_cue_points(slide, from, from + ms, fx, queue);
        for t in slide.base.triggers.iter() {
            if let TriggerEvent::TimelineReach { cue_point_id: None, time: Some(at), layer_id: None } = &t.event {
                if *at > from && *at <= to {
                    queue.push_back((t.event.clone(), 0));
                }
            }
        }
        self.state.slide_ms = to;
        let length = Self::timeline_length(slide);
        if !self.state.paused && to >= length {
            let looping = slide.base.timeline.as_ref().is_some_and(|t| t.looping);
            if looping && length > 0.0 {
                self.state.slide_ms = 0.0;
            } else {
                self.state.slide_ms = length;
                self.state.ended = true;
                queue.push_back((TriggerEvent::TimelineEnd, 0));
            }
        }
    }

    /// Queue the cue points in `(from, to]` in time order. A pausing cue
    /// pauses the timeline there; returns where the timeline stops.
    fn cross_cue_points(&mut self, slide: &Slide, from: f64, to: f64, fx: &mut Vec<Effect>, queue: &mut Queue) -> f64 {
        let cues = slide.base.timeline.as_ref().map(|t| t.cue_points.as_slice()).unwrap_or(&[]);
        let mut crossed: Vec<_> = cues.iter().filter(|c| c.time > from && c.time <= to).collect();
        crossed.sort_by(|a, b| a.time.total_cmp(&b.time));
        for cue in crossed {
            queue.push_back((TriggerEvent::TimelineReach { cue_point_id: Some(cue.id.clone()), time: None, layer_id: None }, 0));
            if cue.pause_timeline {
                self.state.paused = true;
                fx.push(Effect::TimelinePaused);
                return cue.time;
            }
        }
        to
    }

    /// Go to the next slide once the timeline has ended and the slide's
    /// advance delay has passed, if the slide advances by itself. Triggers
    /// queued this tick run first, and win if they navigate.
    fn auto_advance(&mut self, slide: &Slide, fx: &mut Vec<Effect>, queue: &mut Queue) {
        let auto = slide.base.advance_behavior == scormcraft_core::schema::AdvanceBehavior::Auto
            || slide.base.timeline.as_ref().is_some_and(|t| t.auto_advance);
        if self.state.lightbox.is_some() || self.led {
            return;
        }
        if !(auto && self.state.ended && self.state.since_end_ms >= slide.base.advance_delay_ms as f64) {
            return;
        }
        self.run_triggers(queue, fx);
        self.update_slide_completion();
        if let Some(next) = next_position(&self.route(), &self.outline, self.state.position) {
            if self.current_slide().id() != slide.id() {
                return;
            }
            if self.guard_refuses(next) {
                // Told once; the slide goes on by itself when the videos are done.
                if !std::mem::replace(&mut self.auto_refused, true) {
                    fx.push(Effect::Refused { reason: Refusal::VideoGuard });
                }
                return;
            }
            self.go(next, true, 0, fx, queue);
        }
    }

    /// On leaving a slide, note whether each `resume` layer was shown, for
    /// when the learner returns.
    fn remember_layers(&mut self) {
        let layers: Vec<(Id, bool)> = self
            .current_slide()
            .base
            .layers
            .iter()
            .filter(|l| l.revisit_behavior == LayerRevisit::Resume)
            .map(|l| (l.id.clone(), self.state.layers.contains(&l.id)))
            .collect();
        self.state.layer_memory.extend(layers);
    }

    // -----------------------------------------------------------------------
    // Voiceover and subtitles
    // -----------------------------------------------------------------------

    /// The current slide's voiceover recording for `locale`, else for the
    /// course's language, else for any locale (the first by key).
    pub fn narration_src(&self, locale: &LocaleKey) -> Option<&MediaSrc> {
        let audio = self.current_slide().base.audio.as_ref()?;
        self.locale_fallback(&audio.src, locale).map(|(_, src)| src)
    }

    /// Whether the voiceover starts by itself when the slide does.
    pub fn narration_autoplay(&self) -> bool {
        self.current_slide().base.audio.as_ref().is_some_and(|a| a.autoplay)
    }

    /// Whether the slide clock is running, so the voiceover should be
    /// playing: not paused by the learner or a trigger, a layer, or the end.
    pub fn narration_running(&self) -> bool {
        let s = &self.state;
        s.started && !s.paused && !s.ended && !self.layer_pauses_base(self.current_slide())
    }

    /// Whether the current slide has subtitles in some language.
    pub fn has_captions(&self) -> bool {
        self.current_slide().base.audio.as_ref().is_some_and(|a| a.captions.values().any(|c| !c.is_empty()))
    }

    /// Whether a video on the current slide has subtitles of its own.
    pub fn has_video_captions(&self) -> bool {
        self.current_slide().all_blocks().into_iter().any(
            |b| matches!(&b.kind, BlockKind::Video { captions: Some(c), .. } if !c.is_empty()),
        )
    }

    /// Whether subtitles show: the learner's choice, else the course's
    /// `showCaptions` (on when the course sets no player config).
    pub fn captions_on(&self) -> bool {
        self.state.captions.unwrap_or_else(|| self.course.player.as_ref().map(|p| p.show_captions).unwrap_or(true))
    }

    /// The current slide's subtitles in `locale` (same fallbacks as
    /// [`Player::narration_src`]), in time order.
    pub fn captions(&self, locale: &LocaleKey) -> &[CaptionCue] {
        let Some(audio) = self.current_slide().base.audio.as_ref() else { return &[] };
        self.locale_fallback(&audio.captions, locale).map(|(_, cues)| cues.as_slice()).unwrap_or(&[])
    }

    /// Whether the learner could jump to `slide_id` now (the menu shows
    /// the ones they can't as locked).
    pub fn can_go_to(&self, slide_id: &Id) -> bool {
        self.learner_seek(slide_id).is_ok()
    }

    /// Length of the current slide's timeline, in ms.
    pub fn slide_length_ms(&self) -> f64 {
        Self::timeline_length(self.current_slide())
    }

    /// The subtitle at the slide clock, in `locale` with the same fallbacks
    /// as [`Player::narration_src`]. Shown or not, whatever the learner's
    /// choice; see [`Player::captions_on`].
    pub fn caption_now(&self, locale: &LocaleKey) -> Option<&CaptionCue> {
        let audio = self.current_slide().base.audio.as_ref()?;
        let (key, _) = self.locale_fallback(&audio.captions, locale)?;
        audio.caption_at(key, self.state.slide_ms)
    }

    /// The entry for `locale`, else for the course's language, else the
    /// first one.
    fn locale_fallback<'a, V>(&self, map: &'a BTreeMap<LocaleKey, V>, locale: &LocaleKey) -> Option<(&'a LocaleKey, &'a V)> {
        map.get_key_value(locale)
            .or_else(|| map.get_key_value(&self.course.metadata.language))
            .or_else(|| map.iter().next())
    }

    fn layer_pauses_base(&self, slide: &Slide) -> bool {
        slide.base.layers.iter().any(|l| l.pause_base_timeline && self.state.layers.contains(&l.id))
    }

    fn tick_layers(&mut self, slide: &Slide, ms: f64, fx: &mut Vec<Effect>, queue: &mut Queue) {
        for layer in &slide.base.layers {
            if !self.state.layers.contains(&layer.id) {
                continue;
            }
            let t = self.state.layer_ms.entry(layer.id.clone()).or_insert(0.0);
            let from = *t;
            *t += ms;
            let to = *t;
            // Timed triggers on the layer's own timeline.
            for trigger in &slide.base.triggers {
                if let TriggerEvent::TimelineReach { cue_point_id: None, time: Some(at), layer_id: Some(on) } = &trigger.event {
                    if on == &layer.id && *at > from && *at <= to {
                        queue.push_back((trigger.event.clone(), 0));
                    }
                }
            }
            let length = Self::layer_length(layer);
            if layer.hide_on_timeline_end && to >= length {
                self.hide_layer(&layer.id, fx);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Triggers
    // -----------------------------------------------------------------------

    fn run_triggers(&mut self, queue: &mut Queue, fx: &mut Vec<Effect>) {
        // Held through a shared handle: the slide is not copied for each event.
        let course = Arc::clone(&self.course);
        let mut index: Option<(usize, HashMap<&Id, &Block>)> = None;
        let mut next_depth = 0;
        loop {
            if self.score_stale {
                self.score_stale = false;
                for (variable_id, value) in self.update_score_variables() {
                    fx.push(Effect::VariableChanged { variable_id: variable_id.clone(), value });
                    queue.push_back((TriggerEvent::VariableChange { variable_id }, next_depth));
                }
            }
            let Some((event, depth)) = queue.pop_front() else { break };
            next_depth = depth + 1;
            if self.chain_stopped {
                queue.clear();
                return;
            }
            if depth >= MAX_CASCADE {
                continue;
            }
            let (si, li) = self.outline.slot(self.state.position);
            let slide = &course.scenes[si].slides[li];
            // Built the first time a trigger asks about an object's state, and
            // kept while the input stays on the same slide.
            if index.as_ref().is_some_and(|(at, _)| *at != self.state.position) {
                index = None;
            }
            'triggers: for trigger in slide
                .base
                .triggers
                .iter()
                .filter(|t| t.enabled && event_matches(&t.event, &event))
            {
                if trigger.once && self.state.fired_once.contains(&trigger.id) {
                    continue;
                }
                if !self.state.variables.all_hold(&trigger.conditions) {
                    continue;
                }
                if !trigger.state_conditions.is_empty() {
                    self.chain_conditions += trigger.state_conditions.len();
                    if self.chain_conditions > MAX_CHAIN_CONDITIONS {
                        self.chain_stopped = true;
                        queue.clear();
                        fx.push(Effect::TriggerLimit { slide_id: slide.id().clone() });
                        return;
                    }
                    if index.is_none() {
                        let all = slide.all_blocks();
                        // Building the index costs a lookup per block, so it
                        // counts against the same limit as the conditions.
                        self.chain_conditions += all.len();
                        if self.chain_conditions > MAX_CHAIN_CONDITIONS {
                            self.chain_stopped = true;
                            queue.clear();
                            fx.push(Effect::TriggerLimit { slide_id: slide.id().clone() });
                            return;
                        }
                        let mut m = HashMap::with_capacity(all.len());
                        for b in all {
                            m.entry(b.id()).or_insert(b);
                        }
                        index = Some((self.state.position, m));
                    }
                    let blocks = &index.as_ref().expect("index built above").1;
                    if !self.states_hold(&trigger.state_conditions, blocks) {
                        continue;
                    }
                }
                if trigger.once {
                    self.state.fired_once.insert(trigger.id.clone());
                }
                for action in &trigger.actions {
                    self.chain_actions += 1;
                    if self.chain_actions > MAX_CHAIN_ACTIONS {
                        self.chain_stopped = true;
                        queue.clear();
                        fx.push(Effect::TriggerLimit { slide_id: slide.id().clone() });
                        return;
                    }
                    if self.act(action, depth, fx, queue) {
                        // Navigated: the old slide's remaining work is moot,
                        // and `queue` now holds the new slide's SlideStart.
                        break 'triggers;
                    }
                }
            }
        }
    }

    /// Run one action. Returns true if it navigated.
    fn act(&mut self, action: &TriggerAction, depth: usize, fx: &mut Vec<Effect>, queue: &mut Queue) -> bool {
        // Leaving for another slide from a lightbox leaves it for good: the
        // way on starts from the slide it was opened over.
        if matches!(
            action,
            TriggerAction::GoToSlide { .. }
                | TriggerAction::GoToScene { .. }
                | TriggerAction::NextSlide
                | TriggerAction::PrevSlide
                | TriggerAction::RestartCourse
        ) {
            if self.led || (self.in_team && matches!(action, TriggerAction::RestartCourse)) {
                fx.push(Effect::Refused { reason: Refusal::Led });
                return false;
            }
            self.close_lightbox(fx);
        }
        match action {
            TriggerAction::OpenLightbox { slide_id } => self.open_lightbox(slide_id, depth, fx, queue),
            TriggerAction::RestartCourse => {
                self.restart_course(depth, fx, queue);
                true
            }
            TriggerAction::GoToSlide { slide_id } => {
                let pos = self.outline.position(slide_id);
                self.go_or_refuse(pos, depth, fx, queue)
            }
            TriggerAction::GoToScene { scene_id } => {
                let pos = self.course.scenes.iter().position(|s| &s.id == scene_id).and_then(|i| self.outline.scene_start(i));
                self.go_or_refuse(pos, depth, fx, queue)
            }
            TriggerAction::NextSlide => match next_position(&self.route(), &self.outline, self.state.position) {
                Some(pos) => self.go_or_refuse(Some(pos), depth, fx, queue),
                None => {
                    fx.push(Effect::Refused { reason: Refusal::AtEnd });
                    false
                }
            },
            TriggerAction::PrevSlide => match self.state.history.pop() {
                Some(pos) => {
                    self.go(pos, false, depth + 1, fx, queue);
                    true
                }
                None => {
                    fx.push(Effect::Refused { reason: Refusal::AtStart });
                    false
                }
            },
            _ => {
                self.act_in_place(action, depth, fx, queue);
                false
            }
        }
    }

    /// Run the triggers on the player's Next or Previous button. True if one
    /// of them navigated, which takes the place of the learner's own step.
    fn button_triggers(&mut self, event: TriggerEvent, fx: &mut Vec<Effect>, queue: &mut Queue) -> bool {
        let before = fx.len();
        queue.push_back((event, 0));
        self.run_triggers(queue, fx);
        fx[before..].iter().any(|e| matches!(e, Effect::SlideEntered { .. }))
    }

    /// Whether every one of `conditions` holds: each object is in (or, when
    /// negated, is not in) the state. An object not on the slide is in none.
    fn states_hold(&self, conditions: &[StateCondition], blocks: &HashMap<&Id, &Block>) -> bool {
        conditions.iter().all(|c| {
            let is = blocks.get(&c.target_id).is_some_and(|b| self.block_state(b) == c.state);
            is != c.negate
        })
    }

    /// Show `slide_id` over the current slide until the learner closes it.
    /// The slide is played as the current one, so its timeline, layers and
    /// triggers work; the one under it is kept to come back to.
    fn open_lightbox(&mut self, slide_id: &Id, depth: usize, fx: &mut Vec<Effect>, queue: &mut Queue) -> bool {
        let pos = self.outline.position(slide_id).filter(|p| *p != self.state.position);
        let Some(pos) = pos.filter(|_| self.state.lightbox.is_none()) else {
            fx.push(Effect::Refused { reason: Refusal::UnknownTarget });
            return false;
        };
        let s = &self.state;
        let away = Suspended {
            position: s.position,
            layers: s.layers.clone(),
            layer_ms: s.layer_ms.clone(),
            dwell_ms: s.dwell_ms,
            slide_ms: s.slide_ms,
            paused: s.paused,
            ended: s.ended,
            since_end_ms: s.since_end_ms,
            media_done: s.media_done.clone(),
            fired_once: s.fired_once.clone(),
            path_ms: s.path_ms,
            path_runs: s.path_runs.clone(),
            nav_lock: s.nav_lock.clone(),
        };
        queue.clear();
        fx.push(Effect::SlideExited { slide_id: self.current_slide().id().clone() });
        self.away_guard = Some((self.timers.clone(), self.held_ended.clone(), self.guard_armed_until));
        self.state.lightbox = Some(away);
        self.enter(pos, depth + 1, fx, queue);
        true
    }

    /// Close the lightbox, if one is open, and go back to the slide under it
    /// as the learner left it.
    fn close_lightbox(&mut self, fx: &mut Vec<Effect>) {
        let Some(away) = self.state.lightbox.take() else { return };
        fx.push(Effect::SlideExited { slide_id: self.current_slide().id().clone() });
        self.remember_layers();
        let locked = self.state.nav_lock.clone();
        let s = &mut self.state;
        s.position = if away.position < self.outline.len() {
            away.position
        } else {
            0
        };
        s.layers = away.layers;
        s.layer_ms = away.layer_ms;
        s.dwell_ms = away.dwell_ms;
        s.slide_ms = away.slide_ms;
        s.paused = away.paused;
        s.ended = away.ended;
        s.since_end_ms = away.since_end_ms;
        s.media_done = away.media_done;
        s.fired_once = away.fired_once;
        s.path_ms = away.path_ms;
        s.path_runs = away.path_runs;
        s.nav_lock = away.nav_lock;
        match self.away_guard.take() {
            Some((timers, held, armed)) => (self.timers, self.held_ended, self.guard_armed_until) = (timers, held, armed),
            // Resumed with a lightbox open: nothing was kept, so time its videos afresh.
            None => self.guard_armed_until = self.wall_ms + guard::LENGTH_GRACE_MS,
        }
        let s = &mut self.state;
        if s.nav_lock != locked {
            fx.push(Effect::NavLockChanged { forward: s.nav_lock.forward, back: s.nav_lock.back });
        }
        fx.push(Effect::SlideEntered { slide_id: self.current_slide().id().clone(), revisit: true });
    }

    /// Start over at the first slide with variables, object states and
    /// layers as they began. Answers and what has been completed stand.
    fn restart_course(&mut self, depth: usize, fx: &mut Vec<Effect>, queue: &mut Queue) {
        self.state.variables = Variables::new(&self.course.variables);
        self.update_score_variables();
        self.name_learner();
        self.state.block_states.clear();
        self.state.classes.clear();
        self.state.layer_memory.clear();
        self.state.history.clear();
        self.state.review_return = None;
        let first = self.route().first().copied().unwrap_or(0);
        self.go(first, false, depth + 1, fx, queue);
    }

    /// Trigger navigation to `pos`, or an `UnknownTarget` refusal if there is
    /// none. Returns true if it navigated.
    fn go_or_refuse(&mut self, pos: Option<usize>, depth: usize, fx: &mut Vec<Effect>, queue: &mut Queue) -> bool {
        match pos {
            Some(p) if self.guard_refuses(p) => {
                fx.push(Effect::Refused { reason: Refusal::VideoGuard });
                false
            }
            Some(p) => {
                self.go(p, true, depth + 1, fx, queue);
                true
            }
            None => {
                fx.push(Effect::Refused { reason: Refusal::UnknownTarget });
                false
            }
        }
    }

    /// An action that stays on the slide. Most emit an effect only when they
    /// change something; media, URL, audio and feedback actions always do.
    fn act_in_place(&mut self, action: &TriggerAction, depth: usize, fx: &mut Vec<Effect>, queue: &mut Queue) {
        match action {
            TriggerAction::GoToSlide { .. }
            | TriggerAction::GoToScene { .. }
            | TriggerAction::NextSlide
            | TriggerAction::PrevSlide
            | TriggerAction::OpenLightbox { .. }
            | TriggerAction::RestartCourse => unreachable!("navigating actions are handled by act"),
            TriggerAction::ShowLayer { layer_id } => self.show_layer(layer_id, depth, fx, queue),
            TriggerAction::HideLayer { layer_id } => self.hide_layer(layer_id, fx),
            TriggerAction::ToggleLayer { layer_id } => {
                if self.state.layers.contains(layer_id) {
                    self.hide_layer(layer_id, fx)
                } else {
                    self.show_layer(layer_id, depth, fx, queue)
                }
            }
            TriggerAction::SetVariable { variable_id, value, operator } => {
                if self.state.variables.apply(variable_id, *operator, value) {
                    self.score_stale = true;
                    let v = self.state.variables.get(variable_id).cloned().expect("just set");
                    fx.push(Effect::VariableChanged { variable_id: variable_id.clone(), value: v });
                    queue.push_back((TriggerEvent::VariableChange { variable_id: variable_id.clone() }, depth + 1));
                }
            }
            TriggerAction::SubmitResults => {
                if !self.slide_questions().is_empty() {
                    fx.push(Effect::SubmitAnswers);
                }
                self.update_slide_completion();
                self.update_status(fx);
            }
            TriggerAction::ExitCourse => fx.push(Effect::ExitCourse),
            TriggerAction::RunJavaScript { code } => fx.push(Effect::RunJavaScript { code: code.clone() }),
            TriggerAction::PlayMedia { object_id } => fx.push(Effect::PlayMedia { block_id: object_id.clone() }),
            TriggerAction::PauseMedia { object_id } => fx.push(Effect::PauseMedia { block_id: object_id.clone() }),
            TriggerAction::PauseTimeline => self.set_paused(true, fx),
            TriggerAction::ResumeTimeline => self.set_paused(false, fx),
            TriggerAction::RestartTimeline => self.restart_timeline(fx),
            TriggerAction::OpenUrl { url, target } => {
                fx.push(Effect::OpenUrl { url: url.clone(), new_tab: *target == LinkTarget::Blank })
            }
            TriggerAction::PlayAudio { src } => fx.push(Effect::PlayAudio { src: src.clone() }),
            TriggerAction::ShowFeedback { message, style } => {
                fx.push(Effect::Feedback { message: message.clone(), style: *style })
            }
            TriggerAction::AddClass { target_id, class_name } => {
                if self.state.classes.entry(target_id.clone()).or_default().insert(class_name.clone()) {
                    fx.push(Effect::AddClass { block_id: target_id.clone(), class_name: class_name.clone() });
                }
            }
            TriggerAction::MoveAlongPath { path_id } => self.move_along(path_id, fx),
            TriggerAction::SetState { target_id, state } => {
                if self.state.block_states.get(target_id) != Some(state) {
                    self.state.block_states.insert(target_id.clone(), state.clone());
                    fx.push(Effect::BlockState { block_id: target_id.clone(), state: state.clone() });
                    queue.push_back((TriggerEvent::StateChange { target_id: target_id.clone(), state: Some(state.clone()) }, depth + 1));
                }
            }
            TriggerAction::LockNavigation { direction } => self.set_lock(*direction, true, fx),
            TriggerAction::UnlockNavigation { direction } => self.set_lock(*direction, false, fx),
        }
    }

    fn set_paused(&mut self, paused: bool, fx: &mut Vec<Effect>) {
        if self.state.paused != paused {
            self.state.paused = paused;
            fx.push(if paused { Effect::TimelinePaused } else { Effect::TimelineResumed });
        }
    }

    /// Jump the timeline to `ms`, within the slide. Cue points and timed
    /// triggers between are not fired; the learner chose to skip them.
    fn seek(&mut self, ms: f64) {
        let length = Self::timeline_length(self.current_slide());
        self.state.slide_ms = if ms.is_finite() { ms.clamp(0.0, length) } else { 0.0 };
        self.state.ended = false;
        self.state.since_end_ms = 0.0;
    }

    fn restart_timeline(&mut self, fx: &mut Vec<Effect>) {
        self.state.slide_ms = 0.0;
        self.state.ended = false;
        self.state.paused = false;
        self.state.since_end_ms = 0.0;
        self.state.path_ms = 0.0;
        self.state.path_runs.clear();
        fx.push(Effect::TimelineRestarted);
    }

    fn set_lock(&mut self, dir: NavDirection, on: bool, fx: &mut Vec<Effect>) {
        let before = self.state.nav_lock.clone();
        if matches!(dir, NavDirection::Next | NavDirection::Both) {
            self.state.nav_lock.forward = on;
        }
        if matches!(dir, NavDirection::Prev | NavDirection::Both) {
            self.state.nav_lock.back = on;
        }
        if self.state.nav_lock != before {
            let NavLock { forward, back } = self.state.nav_lock;
            fx.push(Effect::NavLockChanged { forward, back });
        }
    }

    /// Whether the layer hides the others when shown, or `None` when the
    /// slide has no such layer. Nothing of the layer is copied.
    fn layer_hides_others(&self, id: &Id) -> Option<bool> {
        self.current_slide().base.layers.iter().find(|l| &l.id == id).map(|l| l.hide_other_layers)
    }

    fn show_layer(&mut self, id: &Id, depth: usize, fx: &mut Vec<Effect>, queue: &mut Queue) {
        let Some(hides_others) = self.layer_hides_others(id) else {
            fx.push(Effect::Refused { reason: Refusal::UnknownTarget });
            return;
        };
        if hides_others {
            for other in self.state.layers.clone() {
                if &other != id {
                    self.hide_layer(&other, fx);
                }
            }
        }
        if !self.state.layers.contains(id) {
            self.state.layers.push(id.clone());
            self.state.layer_ms.insert(id.clone(), 0.0);
            fx.push(Effect::LayerShown { layer_id: id.clone() });
            queue.push_back((TriggerEvent::LayerStart { layer_id: id.clone() }, depth + 1));
        }
    }

    fn hide_layer(&mut self, id: &Id, fx: &mut Vec<Effect>) {
        if let Some(i) = self.state.layers.iter().position(|l| l == id) {
            self.state.layers.remove(i);
            self.state.layer_ms.remove(id);
            fx.push(Effect::LayerHidden { layer_id: id.clone() });
        }
    }

    // -----------------------------------------------------------------------
    // Answers and scoring
    // -----------------------------------------------------------------------

    fn max_attempts(&self, q: Option<&Question>) -> Option<u32> {
        let n = q.and_then(|q| q.base.max_attempts).unwrap_or(self.course.scoring.max_attempts);
        (n > 0).then_some(n)
    }

    /// Where a question sends a learner whose last answer was wrong: its
    /// remediation slide. `None` until then, or when it has none.
    pub fn remediation(&self, question_id: &Id) -> Option<&Id> {
        let record = self.state.answers.get(question_id)?;
        let q = self.course.slides().flat_map(|s| self.questions_on(s)).find(|q| &q.base.id == question_id)?;
        let target = &q.base.remediation.as_ref()?.slide_id;
        (!record.grade.correct && self.outline.position(target).is_some()).then_some(target)
    }

    /// The layer saying how an answer went, while it shows on this slide. The
    /// questions wait until it closes.
    pub fn feedback_layer(&self) -> Option<&Id> {
        self.feedback.as_ref().filter(|f| self.current_slide().id() == &f.slide && self.state.layers.contains(&f.layer)).map(|f| &f.layer)
    }

    /// One message for a set of answers: the first wrong one's, or the last
    /// right one's. When that is a layer, show it.
    fn show_feedback(&mut self, verdicts: Vec<Verdict>, fx: &mut Vec<Effect>, queue: &mut Queue) {
        let Some(v) = verdicts.iter().find(|v| !v.correct).or(verdicts.last()) else { return };
        // The message before it has been answered.
        if let Some(before) = self.feedback.take() {
            if v.layer.as_ref() != Some(&before.layer) {
                self.hide_layer(&before.layer, fx);
            }
        }
        let Some(layer) = v.layer.clone() else { return };
        self.feedback = Some(OpenFeedback { slide: self.current_slide().id().clone(), layer: layer.clone(), question: v.question.clone(), retry: v.retry });
        self.show_layer(&layer, 0, fx, queue);
    }

    /// Tell the host when the feedback layer has closed with the learner still
    /// on its slide. One whose button goes somewhere has already gone on.
    fn notice_closed_feedback(&mut self, fx: &mut Vec<Effect>) {
        let Some(f) = &self.feedback else { return };
        // Behind a lightbox it waits, as the slide does.
        if self.state.lightbox.is_some() || (self.current_slide().id() == &f.slide && self.state.layers.contains(&f.layer)) {
            return;
        }
        let Some(f) = self.feedback.take() else { return };
        if self.current_slide().id() != &f.slide || fx.iter().any(|e| matches!(e, Effect::SlideEntered { .. })) {
            return;
        }
        let closed = fx.iter().rposition(|e| matches!(e, Effect::LayerHidden { layer_id } if layer_id == &f.layer)).unwrap_or(0);
        let covered = fx.iter().skip(closed).any(|e| matches!(e, Effect::LayerShown { .. })) || self.state.layers.iter().any(|l| self.layer_hides_others(l) == Some(true));
        fx.push(Effect::FeedbackClosed { id: f.question, retry: f.retry, covered });
    }

    fn submit(&mut self, id: Id, answer: Answer, fx: &mut Vec<Effect>, queue: &mut Queue) -> Option<Verdict> {
        let slide = self.current_slide().clone();
        let question = self.questions_on(&slide).into_iter().find(|q| q.base.id == id).cloned();
        let result = match (&question, &slide.base.freeform_interaction) {
            (Some(q), _) => grade_question(q, &answer),
            (None, Some(f)) if slide.id() == &id => grade_freeform(f, &answer),
            _ => {
                fx.push(Effect::Refused { reason: Refusal::UnknownTarget });
                return None;
            }
        };
        let limit = self.max_attempts(question.as_ref());
        let attempts = self.state.answers.get(&id).map(|r| r.attempts).unwrap_or(0);
        if limit.is_some_and(|l| attempts >= l) {
            fx.push(Effect::Refused { reason: Refusal::NoAttemptsLeft });
            return None;
        }
        let grade = match result {
            Ok(g) => g,
            Err(e) => {
                fx.push(Effect::AnswerRejected { id, incomplete: e == GradeError::Incomplete });
                return None;
            }
        };
        let attempts = attempts + 1;
        self.state.answers.insert(id.clone(), AnswerRecord { attempts, grade: grade.clone() });
        self.scored.take();
        self.score_stale = true;
        let attempts_left = limit.map(|l| l - attempts);
        let correct = grade.correct;
        let retry = !correct && attempts_left != Some(0);
        let layer = match question.as_ref().and_then(|q| own_feedback(q, &answer, correct)) {
            // The answer has feedback of its own: its layer, or its words in
            // the player's message.
            Some(choice) => choice.feedback_layer.as_ref(),
            None => question
                .as_ref()
                .and_then(|q| q.base.feedback.as_ref())
                .and_then(|f| if correct { f.correct_layer.as_ref() } else if retry { f.try_again_layer.as_ref() } else { f.incorrect_layer.as_ref() }),
        };
        let layer = layer
            .filter(|l| slide.base.layers.iter().any(|x| &x.id == *l))
            .cloned();
        fx.push(Effect::Graded { id: id.clone(), grade, attempts, attempts_left, layer: layer.clone() });
        let question_id = question.map(|q| q.base.id);
        queue.push_back((
            if correct { TriggerEvent::QuizPass { question_id } } else { TriggerEvent::QuizFail { question_id } },
            0,
        ));
        Some(Verdict { question: id, correct, retry, layer })
    }

    /// Every assessable item on the route: (answer key, points possible).
    fn assessable(&self) -> Vec<(Id, f64)> {
        let mut out = Vec::new();
        for pos in self.route() {
            let slide = self.slide_at(pos);
            for q in self.questions_on(slide) {
                out.push((q.base.id.clone(), q.base.points));
            }
            if slide.base.freeform_interaction.is_some() {
                out.push((slide.id().clone(), crate::grade::FREEFORM_POINTS));
            }
        }
        out
    }

    /// What the route's questions are worth, and what was earned on them.
    fn scored(&self) -> Scored {
        let route = self.route();
        if let Some(s) = self.scored.borrow().as_ref().filter(|s| s.route == route) {
            return s.clone();
        }
        let (mut possible, mut earned, mut answered) = (0.0, 0.0, false);
        for &pos in &route {
            let slide = self.slide_at(pos);
            let freeform = slide.base.freeform_interaction.as_ref().map(|_| (slide.id(), crate::grade::FREEFORM_POINTS));
            for (key, points) in self.questions_on(slide).into_iter().map(|q| (&q.base.id, q.base.points)).chain(freeform) {
                possible += points;
                if let Some(r) = self.state.answers.get(key) {
                    earned += r.grade.earned;
                    answered = true;
                }
            }
        }
        let s = Scored { route, possible, earned, answered };
        *self.scored.borrow_mut() = Some(s.clone());
        s
    }

    /// Whether the learner has answered anything that is scored.
    pub fn has_scored_answers(&self) -> bool {
        self.scored().answered
    }

    /// What text shows for `%Name%`: every variable's value by its name, and
    /// the score under the names Storyline courses use (`Results.ScorePoints`,
    /// `Quiz1.ScorePercent`: any prefix, as `*.ScorePoints`).
    pub fn text_values(&self) -> BTreeMap<String, String> {
        fn shown(n: f64) -> String {
            if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{:.2}", n).trim_end_matches('0').trim_end_matches('.').to_owned() }
        }
        let mut out = BTreeMap::new();
        // Score variables show under the names below, rounded.
        for v in self.course.variables.iter().filter(|v| v.score().is_none()) {
            let value = match self.state.variables.get(&v.id) {
                Some(ScalarValue::Number(n)) => shown(*n),
                Some(ScalarValue::String(s)) => s.clone(),
                Some(ScalarValue::Bool(b)) => b.to_string(),
                None => continue,
            };
            out.insert(v.name.clone(), value);
        }
        for (k, v) in self.score_values() {
            let v = if k == ScoreVariable::ScorePercent { v.round() } else { v };
            out.insert(format!("*.{}", k.suffix()), shown(v));
        }
        out
    }

    /// What each score variable is worth now. The percentage isn't rounded,
    /// so a condition on it agrees with the pass mark the LMS is told about.
    fn score_values(&self) -> [(ScoreVariable, f64); 5] {
        let Scored { possible, earned, .. } = self.scored();
        let pass = self.course.scoring.passing_score;
        let percent = if possible > 0.0 { (earned / possible * 100.0).clamp(0.0, 100.0) } else { 0.0 };
        [
            (ScoreVariable::ScorePoints, earned),
            (ScoreVariable::ScorePercent, percent),
            (ScoreVariable::MaxPoints, possible),
            (ScoreVariable::PassPercent, pass),
            (ScoreVariable::PassPoints, (pass / 100.0 * possible).ceil()),
        ]
    }

    /// Bring the score variables up to date; returns the ones that changed.
    fn update_score_variables(&mut self) -> Vec<(Id, ScalarValue)> {
        if !self.state.variables.has_managed() {
            return Vec::new();
        }
        let values = self.score_values();
        let course = Arc::clone(&self.course);
        let mut changed = Vec::new();
        for v in &course.variables {
            let Some(n) = v.score().and_then(|s| values.iter().find(|(k, _)| *k == s)).map(|(_, n)| *n) else { continue };
            if self.state.variables.set_managed(&v.id, ScalarValue::Number(n)) {
                changed.push((v.id.clone(), self.state.variables.get(&v.id).cloned().expect("just set")));
            }
        }
        changed
    }

    /// Score as a percentage, if the route assesses anything.
    pub fn score(&self) -> Option<f64> {
        let Scored { possible, earned, .. } = self.scored();
        if possible <= 0.0 {
            return None;
        }
        Some((earned / possible * 100.0).clamp(0.0, 100.0))
    }

    fn retry(&mut self, fx: &mut Vec<Effect>, queue: &mut Queue) {
        let slide = self.current_slide();
        let SlideKind::Results { retry_allowed, max_retries, .. } = &slide.kind else {
            fx.push(Effect::Refused { reason: Refusal::RetryNotAllowed });
            return;
        };
        if !retry_allowed || self.state.retries >= *max_retries {
            fx.push(Effect::Refused { reason: Refusal::RetryNotAllowed });
            return;
        }
        self.state.retries += 1;
        self.state.review_return = None;
        let assessed: BTreeSet<Id> = self.assessable().into_iter().map(|(k, _)| k).collect();
        self.state.answers.retain(|k, _| !assessed.contains(k));
        self.draw_pools();
        self.score_stale = true;
        let first = self.route().into_iter().find(|&p| {
            let s = self.slide_at(p);
            matches!(s.kind, SlideKind::Quiz { .. } | SlideKind::QuizPool { .. }) || s.base.freeform_interaction.is_some()
        });
        if let Some(pos) = first {
            self.go(pos, true, 0, fx, queue);
        }
    }

    /// xorshift64* (Vigna 2016). Draws are reproducible from `rng`, so
    /// changing the generator changes which questions a seed draws.
    fn next_random(&mut self) -> u64 {
        let mut x = self.state.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state.rng = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn draw_pools(&mut self) {
        let course = self.course.clone();
        for slide in course.slides() {
            let SlideKind::QuizPool { pool_id } = &slide.kind else { continue };
            let Some(pool) = self.pools.get(pool_id).map(|(i, _)| &course.question_pools[*i]) else { continue };
            let mut drawn: Vec<usize> = (0..pool.questions.len()).collect();
            for i in (1..drawn.len()).rev() {
                let j = (self.next_random() % (i as u64 + 1)) as usize;
                drawn.swap(i, j);
            }
            drawn.truncate(pool.draw_count as usize);
            if pool.in_order {
                drawn.sort_unstable();
            }
            let ids = drawn.into_iter().map(|i| pool.questions[i].base.id.clone()).collect();
            self.state.draws.insert(slide.id().clone(), ids);
        }
        self.scored.take();
    }

    // -----------------------------------------------------------------------
    // Completion
    // -----------------------------------------------------------------------

    /// Whether a slide's completion rule is met. Only meaningful for the
    /// current slide for time and media rules.
    pub fn slide_complete(&self, slide: &Slide) -> bool {
        let answered = |k: &Id| self.state.answers.contains_key(k);
        let keys = || self.questions_on(slide).into_iter().map(|q| &q.base.id).chain(slide.base.freeform_interaction.as_ref().map(|_| slide.id()));
        match &slide.base.completion_rule {
            None | Some(SlideCompletionRule::Visited) => self.state.visited.contains(slide.id()),
            Some(SlideCompletionRule::Duration { minimum_ms }) => {
                self.state.completed_slides.contains(slide.id())
                    || (self.current_slide().id() == slide.id() && self.state.dwell_ms >= *minimum_ms as f64)
            }
            Some(SlideCompletionRule::MediaComplete { object_id }) => {
                self.state.completed_slides.contains(slide.id()) || self.state.media_done.contains(object_id)
            }
            Some(SlideCompletionRule::InteractionAttempted) => keys().any(answered),
            Some(SlideCompletionRule::AllInteractions) => keys().all(answered),
            Some(SlideCompletionRule::ScoreAtLeast { minimum }) => {
                let (earned, possible) = keys()
                    .filter_map(|k| self.state.answers.get(k))
                    .fold((0.0, 0.0), |(e, p), r| (e + r.grade.earned, p + r.grade.possible));
                possible > 0.0 && earned / possible * 100.0 >= *minimum
            }
            Some(SlideCompletionRule::VariableEquals { variable_id, value }) => {
                self.state.variables.get(variable_id) == Some(value)
            }
        }
    }

    fn update_slide_completion(&mut self) {
        if !self.state.started {
            return;
        }
        let slide = self.current_slide();
        if self.slide_complete(slide) {
            let id = slide.id().clone();
            self.state.completed_slides.insert(id);
        }
    }

    fn course_rule_holds(&self, rule: &CourseCompletionRule, route: &[usize]) -> bool {
        let visited = route.iter().filter(|&&p| self.state.visited.contains(self.slide_at(p).id())).count();
        match rule {
            CourseCompletionRule::AllSlides => {
                !route.is_empty() && route.iter().all(|&p| self.state.completed_slides.contains(self.slide_at(p).id()))
            }
            CourseCompletionRule::ScoreAtLeast { minimum } => self.score().is_some_and(|s| s >= *minimum),
            CourseCompletionRule::SlidesVisited { minimum } => visited >= *minimum as usize,
            CourseCompletionRule::PercentViewed { minimum } => {
                !route.is_empty() && visited as f64 / route.len() as f64 * 100.0 >= *minimum
            }
            CourseCompletionRule::Custom { variable_id, operator, value } => self
                .state
                .variables
                .get(variable_id)
                .is_some_and(|v| crate::vars::compare(v, *operator, value)),
        }
    }

    fn update_status(&mut self, fx: &mut Vec<Effect>) {
        // Completed and passed wait for the videos' timers; the LMS is told after.
        if !self.state.started || self.video_guard_holds_status() {
            return;
        }
        let default = CompletionConfig::default();
        let config = self.course.completion.as_ref().unwrap_or(&default);
        let route = self.route();
        let holds = |r: &CourseCompletionRule| self.course_rule_holds(r, &route);
        // No rules means nothing can complete the course; `all` over an empty
        // list would otherwise complete it the moment it starts.
        let completed = self.state.completed
            || (!config.course_rules.is_empty()
                && match config.logic_operator {
                    RuleCombinator::All => config.course_rules.iter().all(holds),
                    RuleCombinator::Any => config.course_rules.iter().any(holds),
                });
        let score = self.score();
        let passed = match (self.course.scoring.mode, score) {
            (ScoringMode::Graded, Some(s)) if completed => Some(s >= self.course.scoring.passing_score),
            _ => None,
        };
        if completed != self.state.completed || passed != self.state.passed {
            self.state.completed = completed;
            self.state.passed = passed;
            fx.push(Effect::Status { completed, passed, score });
        }
    }
}

fn effective_revisit(slide: &Slide) -> SlideRevisit {
    match slide.base.revisit_behavior {
        SlideRevisit::Auto => match slide.kind {
            SlideKind::Content => SlideRevisit::Reset,
            _ => SlideRevisit::Resume,
        },
        other => other,
    }
}

/// When the last animation or timed block finishes, in ms.
fn content_length<'a>(timeline: Option<&Timeline>, blocks: impl Iterator<Item = &'a Block>) -> f64 {
    let anim = timeline.map(|t| t.entries.iter().map(|e| e.start_time + e.total_duration()).fold(0.0, f64::max)).unwrap_or(0.0);
    let timed = blocks
        .map(|b| {
            let appears = b.base.start_sec.unwrap_or(0.0) * 1000.0;
            let window = match (b.base.start_sec, b.base.duration_sec) {
                (Some(s), Some(d)) => (s + d) * 1000.0,
                (Some(s), None) => s * 1000.0,
                _ => 0.0,
            };
            // Motion paths start when the block appears unless they say.
            let paths = b.base.motion_paths.iter().filter(|m| !m.on_trigger).map(|m| m.start_time.unwrap_or(appears) + m.total_duration()).fold(0.0, f64::max);
            window.max(paths)
        })
        .fold(0.0, f64::max);
    anim.max(timed)
}

fn event_matches(authored: &TriggerEvent, happened: &TriggerEvent) -> bool {
    use TriggerEvent::*;
    match (authored, happened) {
        (TimelineReach { cue_point_id: Some(a), .. }, TimelineReach { cue_point_id: Some(b), .. }) => a == b,
        (TimelineReach { cue_point_id: None, time: Some(a), layer_id: la }, TimelineReach { cue_point_id: None, time: Some(b), layer_id: lb }) => a == b && la == lb,
        (TimelineReach { .. }, _) | (_, TimelineReach { .. }) => false,
        (StateChange { target_id: a, state: wanted }, StateChange { target_id: b, state }) => a == b && (wanted.is_none() || wanted == state),
        (KeyPress { key: a }, KeyPress { key: b }) => a.eq_ignore_ascii_case(b),
        (QuizPass { question_id: None }, QuizPass { .. }) | (QuizFail { question_id: None }, QuizFail { .. }) => true,
        (a, b) => a == b,
    }
}

