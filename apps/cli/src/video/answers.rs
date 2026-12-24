//! What someone taking the course does in the video: how questions are
//! answered, and which button is pressed where the course divides.
//!
//! It is all worked out here, by the player's own grading, before anything is
//! recorded: a list of things to do on each slide and when. `clock.js` does
//! them to the real player as a learner would, so its message, its score and
//! where it goes next are what a learner sees.

use std::collections::{BTreeMap, HashMap, HashSet};

use scormcraft_core::schema::{Block, BlockKind, ButtonActionType, Course, HotspotActionType, Question, QuestionKind, QuestionPool, Slide, SlideKind, Trigger, TriggerAction, TriggerEvent};
use scormcraft_core::Id;
use scormcraft_player::grade::grade_question;
use scormcraft_player::{Answer, Player};
use serde::Serialize;

/// How the questions are answered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Answers {
    /// They aren't: each is shown, then the course goes on.
    #[default]
    Shown,
    Right,
    Wrong,
}

impl Answers {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "shown" | "none" => Some(Answers::Shown),
            "right" | "correct" => Some(Answers::Right),
            "wrong" | "incorrect" => Some(Answers::Wrong),
            _ => None,
        }
    }
}

/// What the person making the video chose.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choices {
    pub answers: Answers,
    /// By question, the choice to pick, whatever `answers` says; and by
    /// slide, the object to click once the slide has been seen. The ids come
    /// from [`decisions`].
    pub picks: HashMap<Id, Id>,
}

impl Choices {
    /// Whether any of the course's questions is answered, so there is a score.
    pub fn answers_any(&self, course: &Course) -> bool {
        self.answers != Answers::Shown || course.slides().any(|s| matches!(&s.kind, SlideKind::Quiz { question } if self.picks.contains_key(&question.base.id)))
    }
}

/// Somewhere the video can go more than one way.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    /// What [`Choices::picks`] calls it.
    pub id: Id,
    /// The slide it is on.
    pub slide: String,
    /// The question's words; `None` for a slide with several ways on.
    pub question: Option<String>,
    pub options: Vec<(Id, String)>,
}

/// Text from a course on one line, to be shown to a person: nothing in it can
/// move the cursor, set the clipboard or do anything else a terminal obeys.
pub fn one_line(text: &str) -> String {
    scormcraft_core::text::clean_text(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The decisions a learner takes in `course`, in order: which choice to pick
/// in each multiple-choice question, and which object to click on a slide
/// where more than one leads somewhere or sets something.
pub fn decisions(course: &Course) -> Vec<Decision> {
    let lang = course.metadata.language.as_str();
    let words = |t: Option<&str>| t.map(one_line).filter(|t| !t.is_empty());
    let mut out = Vec::new();
    for slide in course.slides() {
        if let SlideKind::Quiz { question } = &slide.kind {
            if let QuestionKind::MultipleChoice { choices, .. } = &question.kind {
                out.push(Decision {
                    id: question.base.id.clone(),
                    slide: one_line(&slide.base.name),
                    question: Some(words(question.base.prompt.resolve(lang, lang)).unwrap_or_default()),
                    options: choices.iter().map(|c| (c.id.clone(), words(c.text.resolve(lang, lang)).unwrap_or_else(|| "?".into()))).collect(),
                });
            }
            continue;
        }
        let mut options = Vec::new();
        let mut leads = 0;
        for top in &slide.base.blocks {
            top.walk(&mut |b| {
                let Some(to) = leads_to(course, slide, b) else { return };
                leads += 1;
                let own = match &b.kind {
                    BlockKind::Button { label, .. } => words(label.resolve(lang, lang)),
                    _ => None,
                };
                let name = own.or_else(|| words(b.base.name.as_deref())).unwrap_or_else(|| leads.to_string());
                options.push((b.id().clone(), if to.is_empty() { name } else { format!("{name} → {}", one_line(&to)) }));
            });
        }
        if options.len() > 1 {
            out.push(Decision { id: slide.id().clone(), slide: one_line(&slide.base.name), question: None, options });
        }
    }
    out
}

/// The triggers a click on `id` sets off.
fn on_click<'a>(slide: &'a Slide, id: &'a Id) -> impl Iterator<Item = &'a TriggerAction> {
    let clicked = move |t: &&Trigger| t.enabled && matches!(&t.event, TriggerEvent::Click { target_id } if target_id == id);
    slide.base.triggers.iter().filter(clicked).flat_map(|t| &t.actions)
}

/// Where a click on `b` takes the course: the slide's or scene's name, or
/// nothing when it only sets a variable. `None` when a click decides nothing.
fn leads_to(course: &Course, slide: &Slide, b: &Block) -> Option<String> {
    let named = |id: &Id| course.find_slide(id).map(|s| s.base.name.clone());
    let own = match &b.kind {
        BlockKind::Button { action: Some(a), .. } if a.kind == ButtonActionType::GoToSlide => a.target.as_deref(),
        BlockKind::Hotspot { action: Some(a), .. } if a.kind == HotspotActionType::GoToSlide => a.target.as_deref(),
        _ => None,
    };
    let mut sets = false;
    for a in on_click(slide, b.id()) {
        match a {
            TriggerAction::GoToSlide { slide_id } => return named(slide_id),
            TriggerAction::GoToScene { scene_id } => return course.scenes.iter().find(|s| &s.id == scene_id).map(|s| s.name.clone()),
            TriggerAction::SetVariable { .. } => sets = true,
            _ => {}
        }
    }
    own.and_then(|t| Id::try_from(t).ok()).and_then(|id| named(&id)).or(sets.then(String::new))
}

/// One thing to do on a slide.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Act {
    /// When, in ms since the slide came up.
    pub at: f64,
    #[serde(flatten)]
    pub what: Do,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Do {
    /// Click a question's `n`th radio button or box.
    Check { question: Id, n: usize },
    Type { question: Id, text: String },
    /// Pick up a tile, then put it in the question's `n`th place.
    Lift { question: Id, tile: String },
    Put { question: Id, n: usize },
    Submit { question: Id },
    Click { block: Id },
    /// Close the message about an answer and go on.
    GoOn,
}

/// Most the questions given to slides that draw them may add up to. Written
/// out, that is: in memory they take a few times more.
const MAX_DRAWN_BYTES: usize = 32 * 1024 * 1024;

/// Between one thing and the next, in ms.
const NEXT_MS: f64 = 450.0;
/// From the answer being whole to it being sent.
const SURE_MS: f64 = 900.0;
/// Shortest and longest the message about an answer stays.
const MESSAGE_MS: (f64, f64) = (3_000.0, 12_000.0);
/// How long a layer of the slide that says how it went stays, at least.
const LAYER_MS: f64 = 5_000.0;
/// How long after the last thing done the slide goes on by itself, if
/// nothing it did took the course further.
const GRACE_MS: f64 = 700.0;

/// Get `course` ready to be answered: every question can be tried once, so a
/// wrong answer is told and gone on from; and a slide that draws questions
/// has the first ones of its pool, in order, that no slide before it had.
///
/// Each such slide gets questions of its own, so a small course whose many
/// slides draw on one big pool could fill the memory. Past
/// [`MAX_DRAWN_BYTES`] slides are left as they are, and returned: their
/// questions are shown, not answered.
pub fn settle(course: &mut Course) -> HashSet<Id> {
    settle_within(course, MAX_DRAWN_BYTES)
}

fn settle_within(course: &mut Course, mut room: usize) -> HashSet<Id> {
    let mut left = HashSet::new();
    let mut taken: HashMap<Id, usize> = HashMap::new();
    let pools = std::mem::take(&mut course.question_pools);
    let size = |q: &Question| serde_json::to_vec(q).map_or(usize::MAX, |v| v.len());
    let sizes: HashMap<Id, Vec<usize>> = pools.iter().map(|p| (p.id.clone(), p.questions.iter().map(size).collect())).collect();
    for scene in &mut course.scenes {
        for slide in &mut scene.slides {
            match &mut slide.kind {
                SlideKind::Quiz { question } => question.base.max_attempts = Some(1),
                SlideKind::QuizPool { pool_id } => {
                    let Some(pool) = pools.iter().find(|p| &p.id == pool_id) else { continue };
                    let from = taken.entry(pool.id.clone()).or_default();
                    let n = (pool.draw_count as usize).min(pool.questions.len());
                    let bytes = sizes[&pool.id].iter().cycle().skip(*from).take(n).fold(0usize, |a, b| a.saturating_add(*b));
                    if bytes > room {
                        left.insert(slide.base.id.clone());
                        continue;
                    }
                    room -= bytes;
                    // Past the end of the pool it starts again, as copies of
                    // their own: an answer belongs to one question.
                    let again = *from + n > pool.questions.len();
                    let mut questions: Vec<Question> = pool.questions.iter().cycle().skip(*from).take(n).cloned().collect();
                    *from += n;
                    for q in &mut questions {
                        q.base.max_attempts = Some(1);
                        if again {
                            q.base.id = Id::new();
                        }
                    }
                    let own = QuestionPool { id: Id::new(), name: pool.name.clone(), questions, draw_count: n as u32, in_order: true };
                    *pool_id = own.id.clone();
                    course.question_pools.push(own);
                }
                SlideKind::Results { retry_allowed, .. } => *retry_allowed = false,
                SlideKind::Content => {}
            }
        }
    }
    if !left.is_empty() {
        // The slides above may hold these questions already, and an id is
        // used once in a course. Nothing answers these, so any id will do.
        for mut pool in pools {
            pool.questions.iter_mut().for_each(|q| q.base.id = Id::new());
            course.question_pools.push(pool);
        }
    }
    left
}

/// What is done on `slide`, which has been seen after `seen` ms, and when the
/// slide may go on by itself. `last`: no slide comes after it.
pub fn acts(slide: &Slide, pools: &[QuestionPool], choices: &Choices, seen: f64, last: bool) -> Option<(Vec<Act>, f64)> {
    let mut out = Script { at: seen, acts: Vec::new() };
    let questions: &[Question] = match &slide.kind {
        SlideKind::Quiz { question } => std::slice::from_ref(question),
        SlideKind::QuizPool { pool_id } => pools.iter().find(|p| &p.id == pool_id).map_or(&[], |p| &p.questions),
        _ => &[],
    };
    for (i, q) in questions.iter().enumerate() {
        let Some(answer) = answer(q, choices) else { continue };
        let Ok(grade) = grade_question(q, &answer) else { continue };
        // A question on the slide itself is sent by a button of the slide's.
        let send = match &q.base.placement {
            None => Do::Submit { question: q.base.id.clone() },
            Some(_) => match submit_button(slide) {
                Some(block) => Do::Click { block },
                None => continue,
            },
        };
        out.give(q, &answer);
        out.at += SURE_MS - NEXT_MS;
        out.then(send, 0.0);
        let layer = feedback_layer(q, &answer, grade.correct).and_then(|id| slide.base.layers.iter().find(|l| &l.id == id));
        match layer {
            Some(l) => {
                out.at += Player::layer_length(l).max(LAYER_MS);
                if let Some(block) = way_out(slide, &l.blocks) {
                    out.then(Do::Click { block }, NEXT_MS);
                }
            }
            None => {
                let words = grade.feedback.as_ref().and_then(|f| f.0.values().next()).map_or(8, |t| t.split_whitespace().count());
                out.at += (words as f64 / super::prepare::WORDS_PER_SECOND * 1000.0 + 1_500.0).clamp(MESSAGE_MS.0, MESSAGE_MS.1);
                // Going on from the last slide would only say there is no more.
                if !last || i + 1 < questions.len() {
                    out.then(Do::GoOn, NEXT_MS);
                }
            }
        }
    }
    if questions.is_empty() {
        if let Some(block) = choices.picks.get(slide.id()).filter(|id| slide.all_blocks().iter().any(|b| b.id() == *id)) {
            out.then(Do::Click { block: block.clone() }, 0.0);
        }
    }
    (!out.acts.is_empty()).then_some((out.acts, out.at + GRACE_MS))
}

struct Script {
    at: f64,
    acts: Vec<Act>,
}

impl Script {
    /// Do `what` now, and be ready for the next thing after `rest` ms.
    fn then(&mut self, what: Do, rest: f64) {
        self.acts.push(Act { at: self.at, what });
        self.at += rest;
    }

    /// Enter `answer`.
    fn give(&mut self, q: &Question, answer: &Answer) {
        let question = || q.base.id.clone();
        let tiles: Vec<(String, usize)> = match (&q.kind, answer) {
            (QuestionKind::MultipleChoice { choices, .. }, Answer::Choices(picked)) => {
                for (n, _) in choices.iter().enumerate().filter(|(_, c)| picked.contains(&c.id)) {
                    self.then(Do::Check { question: question(), n }, NEXT_MS);
                }
                return;
            }
            (_, Answer::TrueFalse(yes)) => return self.then(Do::Check { question: question(), n: usize::from(!yes) }, NEXT_MS),
            (_, Answer::Text(text)) => return self.then(Do::Type { question: question(), text: text.clone() }, NEXT_MS),
            (QuestionKind::Sequence { .. }, Answer::Choices(order)) => order.iter().enumerate().map(|(n, id)| (id.to_string(), n)).collect(),
            (QuestionKind::Matching { pairs }, Answer::Pairs(chosen)) => pairs.iter().enumerate().filter_map(|(n, p)| Some((chosen.get(&p.id)?.to_string(), n))).collect(),
            (QuestionKind::DragDrop { items, zones }, Answer::Placement(placed)) => {
                items.iter().filter_map(|i| Some((i.id.to_string(), zones.iter().position(|z| Some(&z.id) == placed.get(&i.id))?))).collect()
            }
            _ => Vec::new(),
        };
        for (tile, n) in tiles {
            self.then(Do::Lift { question: question(), tile }, NEXT_MS);
            self.then(Do::Put { question: question(), n }, NEXT_MS);
        }
    }
}

/// The answer to give, or `None` to leave the question alone.
fn answer(q: &Question, choices: &Choices) -> Option<Answer> {
    if let (Some(pick), QuestionKind::MultipleChoice { choices, .. }) = (choices.picks.get(&q.base.id), &q.kind) {
        if choices.iter().any(|c| &c.id == pick) {
            return Some(Answer::Choices(vec![pick.clone()]));
        }
    }
    match choices.answers {
        Answers::Shown => None,
        Answers::Right => Some(right(&q.kind)),
        // Some can't be got wrong: one zone, or two steps that say the same.
        Answers::Wrong => Some(wrong(&q.kind).filter(|a| grade_question(q, a).is_ok_and(|g| !g.correct)).unwrap_or_else(|| right(&q.kind))),
    }
}

fn right(kind: &QuestionKind) -> Answer {
    match kind {
        QuestionKind::MultipleChoice { choices, allow_multiple } => Answer::Choices(choices.iter().filter(|c| c.correct).take(if *allow_multiple { usize::MAX } else { 1 }).map(|c| c.id.clone()).collect()),
        QuestionKind::TrueFalse { correct_answer } => Answer::TrueFalse(*correct_answer),
        QuestionKind::FillInBlank { accepted_answers, .. } => Answer::Text(accepted_answers.first().map(|a| a.value.clone()).unwrap_or_default()),
        QuestionKind::Matching { pairs } => Answer::Pairs(pairs.iter().map(|p| (p.id.clone(), p.id.clone())).collect()),
        QuestionKind::DragDrop { items, .. } => Answer::Placement(items.iter().map(|i| (i.id.clone(), i.zone.clone())).collect()),
        QuestionKind::Sequence { steps } => Answer::Choices(steps.iter().map(|s| s.id.clone()).collect()),
    }
}

/// An answer a learner could give that is likely wrong.
fn wrong(kind: &QuestionKind) -> Option<Answer> {
    Some(match kind {
        QuestionKind::MultipleChoice { choices, .. } => Answer::Choices(vec![choices.iter().find(|c| !c.correct)?.id.clone()]),
        QuestionKind::TrueFalse { correct_answer } => Answer::TrueFalse(!correct_answer),
        QuestionKind::FillInBlank { .. } => Answer::Text("?".into()),
        QuestionKind::Matching { pairs } => Answer::Pairs(pairs.iter().zip(pairs.iter().cycle().skip(1)).map(|(a, b)| (a.id.clone(), b.id.clone())).collect()),
        QuestionKind::DragDrop { items, zones } => {
            let other = |zone: &str| zones.iter().find(|z| z.id != zone).map(|z| z.id.clone());
            Answer::Placement(items.iter().map(|i| Some((i.id.clone(), other(&i.zone)?))).collect::<Option<BTreeMap<_, _>>>()?)
        }
        QuestionKind::Sequence { steps } => Answer::Choices(steps.iter().cycle().skip(1).take(steps.len()).map(|s| s.id.clone()).collect()),
    })
}

/// The layer the player shows about an answer with no tries after it: the
/// picked choice's own feedback comes first, then the question's.
fn feedback_layer<'a>(q: &'a Question, answer: &Answer, correct: bool) -> Option<&'a Id> {
    if let (QuestionKind::MultipleChoice { choices, .. }, Answer::Choices(picked)) = (&q.kind, answer) {
        if let Some(own) = choices.iter().find(|c| picked.contains(&c.id) && c.correct == correct && (c.feedback.is_some() || c.feedback_layer.is_some())) {
            return own.feedback_layer.as_ref();
        }
    }
    let f = q.base.feedback.as_ref()?;
    if correct { f.correct_layer.as_ref() } else { f.incorrect_layer.as_ref() }
}

/// The object on the slide that sends its answers.
fn submit_button(slide: &Slide) -> Option<Id> {
    slide
        .all_blocks()
        .into_iter()
        .find(|b| {
            matches!(&b.kind, BlockKind::Button { action: Some(a), .. } if a.kind == ButtonActionType::Submit) || on_click(slide, b.id()).any(|a| matches!(a, TriggerAction::SubmitResults))
        })
        .map(|b| b.id().clone())
}

/// The object on a feedback layer that closes it or goes on.
fn way_out(slide: &Slide, blocks: &[Block]) -> Option<Id> {
    let mut found = None;
    for top in blocks {
        top.walk(&mut |b| {
            let own = matches!(&b.kind, BlockKind::Button { action: Some(a), .. } if matches!(a.kind, ButtonActionType::GoToSlide | ButtonActionType::NextSlide));
            let goes = |a: &TriggerAction| matches!(a, TriggerAction::GoToSlide { .. } | TriggerAction::GoToScene { .. } | TriggerAction::NextSlide | TriggerAction::HideLayer { .. });
            if found.is_none() && (own || on_click(slide, b.id()).any(goes)) {
                found = Some(b.id().clone());
            }
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn id(n: u8) -> String {
        format!("00000000-0000-4000-8000-0000000000{n:02}")
    }

    fn question(more: Value) -> Question {
        let mut q = json!({ "id": id(50), "prompt": { "en": "Q?" } });
        q.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        serde_json::from_value(q).unwrap()
    }

    fn every_type() -> Vec<Question> {
        let t = |s: &str| json!({ "en": s });
        vec![
            question(json!({ "type": "multiple-choice", "choices": [{ "id": id(1), "text": t("a") }, { "id": id(2), "text": t("b"), "correct": true }] })),
            question(json!({ "type": "multiple-choice", "allowMultiple": true, "choices": [{ "id": id(1), "text": t("a"), "correct": true }, { "id": id(2), "text": t("b"), "correct": true }, { "id": id(3), "text": t("c") }] })),
            question(json!({ "type": "true-false", "correctAnswer": false })),
            question(json!({ "type": "fill-in-blank", "acceptedAnswers": [{ "value": "Paris" }] })),
            question(json!({ "type": "matching", "pairs": [{ "id": id(1), "prompt": t("a"), "match": t("1") }, { "id": id(2), "prompt": t("b"), "match": t("2") }] })),
            question(json!({ "type": "sequence", "steps": [{ "id": id(1), "text": t("a") }, { "id": id(2), "text": t("b") }, { "id": id(3), "text": t("c") }] })),
            question(json!({ "type": "drag-drop", "items": [{ "id": id(1), "label": t("a"), "zone": "x" }, { "id": id(2), "label": t("b"), "zone": "y" }], "zones": [{ "id": "x", "label": t("X") }, { "id": "y", "label": t("Y") }] })),
        ]
    }

    #[test]
    fn every_type_of_question_is_answered_right_and_wrong() {
        for q in every_type() {
            for (answers, correct) in [(Answers::Right, true), (Answers::Wrong, false)] {
                let a = answer(&q, &Choices { answers, ..Choices::default() }).unwrap();
                assert_eq!(grade_question(&q, &a).unwrap().correct, correct, "{:?}", q.kind);
            }
            assert_eq!(answer(&q, &Choices::default()), None);
        }
    }

    #[test]
    fn one_that_cant_be_got_wrong_is_got_right() {
        let q = question(json!({ "type": "drag-drop", "items": [{ "id": id(1), "label": { "en": "a" }, "zone": "x" }], "zones": [{ "id": "x", "label": { "en": "X" } }] }));
        let a = answer(&q, &Choices { answers: Answers::Wrong, ..Choices::default() }).unwrap();
        assert!(grade_question(&q, &a).unwrap().correct);
    }

    #[test]
    fn a_picked_choice_wins_over_the_rest() {
        let q = &every_type()[0];
        let picks = HashMap::from([(q.base.id.clone(), Id::try_from(id(1)).unwrap())]);
        let a = answer(q, &Choices { answers: Answers::Right, picks }).unwrap();
        assert_eq!(a, Answer::Choices(vec![Id::try_from(id(1)).unwrap()]));
    }

    fn course(slides: Value, more: Value) -> Course {
        let mut c = json!({ "id": id(90), "metadata": { "title": { "en": "T" }, "language": "en" }, "scenes": [{ "id": id(91), "name": "S", "slides": slides }] });
        c.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        Course::from_json(&c.to_string()).unwrap()
    }

    fn button(n: u8, label: &str, to: u8) -> Value {
        json!({ "id": id(n), "type": "button", "label": { "en": label }, "action": { "type": "goToSlide", "target": id(to) }, "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 40 } })
    }

    #[test]
    fn a_slide_with_several_ways_on_is_a_decision_and_one_with_one_isnt() {
        let c = course(
            json!([
                { "id": id(1), "name": "Fork", "type": "content", "blocks": [button(10, "Call", 2), button(11, "Email", 3)] },
                { "id": id(2), "name": "Phone", "type": "content", "blocks": [button(12, "On", 3)] },
                { "id": id(3), "name": "Mail", "type": "content" }
            ]),
            json!({}),
        );
        let d = decisions(&c);
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].id.as_str(), d[0].slide.as_str(), &d[0].question), (id(1).as_str(), "Fork", &None));
        assert_eq!(d[0].options.iter().map(|o| o.1.as_str()).collect::<Vec<_>>(), ["Call → Phone", "Email → Mail"]);
        let choices = Choices { picks: HashMap::from([(d[0].id.clone(), d[0].options[1].0.clone())]), ..Choices::default() };
        let (acts, until) = acts(c.slides().next().unwrap(), &[], &choices, 4_000.0, false).unwrap();
        assert_eq!(acts, [Act { at: 4_000.0, what: Do::Click { block: Id::try_from(id(11)).unwrap() } }]);
        assert_eq!(until, 4_700.0);
        assert!(!choices.answers_any(&c));
    }

    #[test]
    fn slides_that_draw_from_one_pool_ask_different_questions() {
        let tf = |n: u8| json!({ "id": id(n), "prompt": { "en": "Q" }, "type": "true-false", "correctAnswer": true });
        let pool = |n: u8| json!({ "id": id(n), "name": "P", "type": "quiz-pool", "poolId": id(60) });
        let mut c = course(json!([pool(1), pool(2)]), json!({ "questionPools": [{ "id": id(60), "name": "P", "questions": [tf(51), tf(52), tf(53)], "drawCount": 2 }] }));
        assert!(settle(&mut c).is_empty());
        let asked: Vec<Vec<Id>> = c.question_pools.iter().map(|p| p.questions.iter().map(|q| q.base.id.clone()).collect()).collect();
        assert_eq!(asked[0].iter().map(Id::as_str).collect::<Vec<_>>(), [id(51), id(52)]);
        // One is left, so the second slide's are copies.
        assert_eq!(asked[1].len(), 2);
        assert!(asked[1].iter().all(|q| !asked[0].contains(q)));
        Course::from_json(&serde_json::to_string(&c).unwrap()).unwrap();
        let right = Choices { answers: Answers::Right, ..Choices::default() };
        let (acts, _) = acts(c.slides().next().unwrap(), &c.question_pools, &right, 0.0, true).unwrap();
        let what: Vec<&str> = acts.iter().map(|a| match a.what { Do::Check { .. } => "check", Do::Submit { .. } => "submit", Do::GoOn => "on", _ => "?" }).collect();
        assert_eq!(what, ["check", "submit", "on", "check", "submit"], "on from the first, not from the end of the course");
        assert!(acts.windows(2).all(|w| w[0].at < w[1].at));
    }

    #[test]
    fn many_slides_drawing_on_one_pool_dont_fill_the_memory() {
        let tf = |n: u8| json!({ "id": id(n), "prompt": { "en": "Q".repeat(500) }, "type": "true-false", "correctAnswer": true });
        let pool = |n: u8| json!({ "id": id(n), "name": "P", "type": "quiz-pool", "poolId": id(60) });
        let mut c = course(json!([pool(1), pool(2), pool(3)]), json!({ "questionPools": [{ "id": id(60), "name": "P", "questions": [tf(51), tf(52)], "drawCount": 2 }] }));
        let left = settle_within(&mut c, 2_500);
        assert_eq!(left, HashSet::from([Id::try_from(id(2)).unwrap(), Id::try_from(id(3)).unwrap()]));
        assert_eq!(c.question_pools.len(), 2, "the first slide's own, and the one the others still draw from");
        Course::from_json(&serde_json::to_string(&c).unwrap()).unwrap();
    }

    #[test]
    fn what_can_be_chosen_is_listed_as_plain_text() {
        let esc = "\u{1b}]52;c;aGk=\u{7}\u{1b}[2J";
        let c = course(
            json!([{ "id": id(1), "name": format!("One{esc}\nTwo"), "type": "quiz",
                "question": { "id": id(50), "prompt": { "en": format!("Q{esc}?") }, "type": "multiple-choice",
                    "choices": [{ "id": id(51), "text": { "en": format!("A{esc}") }, "correct": true }, { "id": id(52), "text": { "en": "B" }, "correct": false }] } }]),
            json!({}),
        );
        let d = decisions(&c).remove(0);
        let all = format!("{}{}{}", d.slide, d.question.unwrap(), d.options[0].1);
        assert!(!all.chars().any(char::is_control), "{all:?}");
        assert!(d.slide.starts_with("One") && d.slide.ends_with(" Two"));
    }

    #[test]
    fn a_feedback_layer_is_closed_by_its_own_button() {
        let c = course(
            json!([{ "id": id(1), "name": "Q", "type": "quiz",
                "question": { "id": id(50), "prompt": { "en": "Q?" }, "type": "true-false", "correctAnswer": true, "feedback": { "correctLayer": id(70) } },
                "layers": [{ "id": id(70), "name": "Yes", "blocks": [button(71, "Continue", 1)] }] }]),
            json!({}),
        );
        let right = Choices { answers: Answers::Right, ..Choices::default() };
        let (acts, _) = acts(c.slides().next().unwrap(), &[], &right, 1_000.0, false).unwrap();
        assert_eq!(acts.last().unwrap().what, Do::Click { block: Id::try_from(id(71)).unwrap() });
        assert!(acts[2].at - acts[1].at >= LAYER_MS);
    }
}
