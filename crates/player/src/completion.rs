//! Can a course be completed the way its rules ask? For the studio, so an
//! author hears that a rule can't be met before learners are stuck at
//! "incomplete" in the LMS. It answers as [`crate::Player`] would behave:
//! what is true at the start is found by starting one.

use std::sync::Arc;

use scormcraft_core::schema::{
    BlockKind, BranchingPath, CompletionConfig, Course, CourseCompletionRule, RuleCombinator, Slide, SlideCompletionRule, SlideKind,
    TriggerAction, VideoGuard,
};
use scormcraft_core::Id;

use crate::engine::{Input, Player};
use crate::route::{route, Outline};
use crate::vars::{compare, Variables};

/// Why a rule can never be met.
#[derive(Debug, Clone, PartialEq)]
pub enum Blocker {
    /// The course asks no scored questions.
    NoQuestions,
    /// It asks for more slides than the `slides` there are.
    TooFewSlides { slides: usize },
    /// The variable it tests is gone.
    NoVariable,
    /// Nothing ever changes the variable from a value that doesn't do.
    NeverSet,
    /// These slides can never be finished themselves.
    Stuck(Vec<Id>),
}

/// What a course's rules come to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outlook {
    /// Nothing a learner does completes it.
    Never,
    /// It is complete as soon as it opens (and has more than that to show).
    AtOnce,
    /// As far as can be told, a learner can complete it.
    Fine,
}

/// Why `rule` can never be met in `course`, if so.
pub fn blocker(course: &Course, rule: &CourseCompletionRule) -> Option<Blocker> {
    let vars = Variables::new(&course.variables);
    let outline = Outline::new(course);
    let all: Vec<&Slide> = course.slides().collect();
    let on_route: Vec<&Slide> = route(course, &outline, &vars).into_iter().filter_map(|p| all.get(p).copied()).collect();
    match rule {
        CourseCompletionRule::AllSlides => {
            let stuck: Vec<Id> = on_route.iter().filter(|s| stuck(course, s)).map(|s| s.id().clone()).collect();
            (!stuck.is_empty()).then_some(Blocker::Stuck(stuck))
        }
        // Branches can lead to questions the first route doesn't have.
        CourseCompletionRule::ScoreAtLeast { .. } => (!all.iter().any(|s| asks(course, s))).then_some(Blocker::NoQuestions),
        CourseCompletionRule::SlidesVisited { minimum } => {
            let slides = longest_route(course, &outline);
            (*minimum as usize > slides).then_some(Blocker::TooFewSlides { slides })
        }
        CourseCompletionRule::PercentViewed { .. } => None,
        CourseCompletionRule::Custom { variable_id, operator, value } => match vars.get(variable_id) {
            None => Some(Blocker::NoVariable),
            Some(v) => (!compare(v, *operator, value) && !changes(course, variable_id)).then_some(Blocker::NeverSet),
        },
    }
}

/// What the course's own rules (or the default, every slide) come to.
pub fn outlook(course: &Course) -> Outlook {
    let config = course.completion.clone().unwrap_or_default();
    let blocked = |r: &CourseCompletionRule| blocker(course, r).is_some();
    let never = config.course_rules.is_empty()
        || match config.logic_operator {
            RuleCombinator::All => config.course_rules.iter().any(blocked),
            RuleCombinator::Any => config.course_rules.iter().all(blocked),
        };
    if never {
        Outlook::Never
    } else if course.slides().nth(1).is_some() && complete_at_start(course, config) {
        Outlook::AtOnce
    } else {
        Outlook::Fine
    }
}

fn complete_at_start(course: &Course, config: CompletionConfig) -> bool {
    let mut c = course.clone();
    c.completion = Some(config);
    // The guard only puts the report off; the rule is met all the same.
    c.navigation.video_guard = VideoGuard::Off;
    let mut p = Player::new(Arc::new(c), 0);
    p.handle(Input::Start);
    p.state().completed
}

/// The most slides any path through the course has: visits off the path a
/// learner is on don't count.
fn longest_route(course: &Course, outline: &Outline) -> usize {
    let whole = if course.branching_paths.iter().any(|p| p.is_default) { 0 } else { outline.len() };
    let of = |p: &BranchingPath| -> usize {
        let scene = |id: &Id| course.scenes.iter().find(|s| &s.id == id).map_or(0, |s| s.slides.len());
        p.steps.iter().map(|s| if s.slide_id.is_some() { 1 } else { scene(&s.scene_id) }).sum()
    };
    course.branching_paths.iter().map(of).max().unwrap_or(0).max(whole)
}

/// Whether a slide asks something that is scored.
fn asks(course: &Course, slide: &Slide) -> bool {
    slide.base.freeform_interaction.is_some()
        || match &slide.kind {
            SlideKind::Quiz { .. } => true,
            SlideKind::QuizPool { pool_id } => course.question_pools.iter().any(|p| &p.id == pool_id && !p.questions.is_empty()),
            _ => false,
        }
}

/// Whether a slide's own rule can never be met.
fn stuck(course: &Course, slide: &Slide) -> bool {
    match &slide.base.completion_rule {
        Some(SlideCompletionRule::InteractionAttempted | SlideCompletionRule::ScoreAtLeast { .. }) => !asks(course, slide),
        Some(SlideCompletionRule::MediaComplete { object_id }) => !slide.all_blocks().iter().any(|b| b.id() == object_id),
        Some(SlideCompletionRule::VariableEquals { variable_id, value }) => {
            let start = course.variables.iter().find(|v| &v.id == variable_id).map(|v| &v.default_value);
            start.is_none_or(|v| v != value && !changes(course, variable_id))
        }
        _ => false,
    }
}

/// Whether anything in the course can change a variable: a trigger, a slider
/// or dial, or the quiz score.
fn changes(course: &Course, var: &Id) -> bool {
    if course.variables.iter().any(|v| &v.id == var && v.score().is_some()) {
        return true;
    }
    let sets = |s: &Slide| {
        s.base.triggers.iter().filter(|t| t.enabled).flat_map(|t| &t.actions).any(|a| matches!(a, TriggerAction::SetVariable { variable_id, .. } if variable_id == var))
            || s.all_blocks().iter().any(|b| matches!(&b.kind, BlockKind::Slider { variable_id: Some(v), .. } | BlockKind::Dial { variable_id: Some(v), .. } if v == var))
    };
    // A control can also sit in a component or on a master: a mention there
    // is enough, so as never to warn wrongly.
    let mentioned = || {
        let shared = serde_json::to_string(&(&course.components, &course.slide_masters)).unwrap_or_default();
        shared.contains(var.as_str())
    };
    course.slides().any(sets) || mentioned()
}
