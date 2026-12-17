//! A question's tries, the points a wrong answer costs, and what the learner
//! is told: for a right or wrong answer, or for one answer in particular.

use dioxus::prelude::*;
use scormcraft_core::schema::{LocalizedString, Question, QuestionFeedback, QuestionKind, Slide};

use super::super::triggers::{Opt, Select};
use super::super::Doc;
use super::fields::{set_text, NumberField, TextField};
use super::slide::{patch_question, question_setter, MAX_POINTS};
use crate::i18n::tr;
use crate::trf;

/// Tries offered in the list; another number a course came with is kept.
const TRIES: [u32; 5] = [1, 2, 3, 4, 5];

pub(super) fn tries_label(n: u32) -> String {
    match n {
        0 => tr("As many as they like").to_owned(),
        1 => tr("1 try").to_owned(),
        n => trf!("{count} tries", count = n),
    }
}

/// How many tries, with `current` among the choices whatever it is.
pub(super) fn tries_options(current: Option<u32>) -> Vec<Opt> {
    let mut all: Vec<u32> = TRIES.into_iter().chain(current.filter(|n| *n > 0 && !TRIES.contains(n))).collect();
    all.sort_unstable();
    all.push(0);
    all.into_iter().map(|n| Opt::new(n, tries_label(n))).collect()
}

/// Put `text` in a feedback for `locale`; cleared in every language, the
/// feedback goes, and the player says its own words again.
fn set_feedback(slot: &mut Option<LocalizedString>, locale: &str, text: String) {
    let mut s = slot.take().unwrap_or_default();
    set_text(&mut s, locale, text);
    s.0.retain(|_, t| !t.trim().is_empty());
    *slot = (!s.0.is_empty()).then_some(s);
}

/// The feedback on one part of a question (a choice, a pair, an accepted
/// answer or a zone).
fn part_feedback(q: &mut Question, i: usize) -> Option<&mut Option<LocalizedString>> {
    match &mut q.kind {
        QuestionKind::MultipleChoice { choices, .. } => choices.get_mut(i).map(|c| &mut c.feedback),
        QuestionKind::Matching { pairs } => pairs.get_mut(i).map(|p| &mut p.feedback),
        QuestionKind::FillInBlank { accepted_answers, .. } => accepted_answers.get_mut(i).map(|a| &mut a.feedback),
        QuestionKind::DragDrop { zones, .. } => zones.get_mut(i).map(|z| &mut z.feedback),
        QuestionKind::TrueFalse { .. } | QuestionKind::Sequence { .. } => None,
    }
}

/// When each part's feedback shows, and what it says now.
fn parts(q: &Question, locale: &str) -> Vec<(String, String)> {
    let text = |s: &LocalizedString| s.get(locale).unwrap_or_default().to_owned();
    let said = |f: &Option<LocalizedString>| f.as_ref().map(text).unwrap_or_default();
    match &q.kind {
        QuestionKind::MultipleChoice { choices, .. } => {
            choices.iter().map(|c| (trf!("When they pick “{answer}”", answer = text(&c.text)), said(&c.feedback))).collect()
        }
        QuestionKind::Matching { pairs } => {
            pairs.iter().map(|p| (trf!("When “{answer}” is matched wrongly", answer = text(&p.prompt)), said(&p.feedback))).collect()
        }
        QuestionKind::FillInBlank { accepted_answers, .. } => {
            accepted_answers.iter().map(|a| (trf!("When they answer “{answer}”", answer = a.value), said(&a.feedback))).collect()
        }
        QuestionKind::DragDrop { zones, .. } => {
            zones.iter().map(|z| (trf!("When an item is wrongly put in “{answer}”", answer = text(&z.label)), said(&z.feedback))).collect()
        }
        QuestionKind::TrueFalse { .. } | QuestionKind::Sequence { .. } => vec![],
    }
}

#[component]
pub(super) fn QuestionSettings(slide: Slide, question: Question, locale: String) -> Element {
    let doc = use_context::<Doc>();
    let course_tries = doc.course.read().scoring.max_attempts;
    let done = move |_| doc.seal();
    let tries = question.base.max_attempts;
    let mut options = vec![Opt::new("course", trf!("Same as the course ({tries})", tries = tries_label(course_tries)))];
    options.extend(tries_options(tries));
    // Matching and drag and drop give points for the part that is right.
    let all_or_nothing = !matches!(question.kind, QuestionKind::Matching { .. } | QuestionKind::DragDrop { .. });
    let overall = question.base.feedback.clone().unwrap_or_default();
    let shown = |f: &Option<LocalizedString>| f.as_ref().and_then(|s| s.get(&locale)).unwrap_or_default().to_owned();
    let setter = |right: bool| {
        let (slide, loc) = (slide.clone(), locale.clone());
        move |v: String| {
            patch_question(doc, &slide, if right { "question.feedback.correct" } else { "question.feedback.incorrect" }, |q| {
                let mut f = q.base.feedback.take().unwrap_or_default();
                set_feedback(if right { &mut f.correct } else { &mut f.incorrect }, &loc, v);
                q.base.feedback = (*f != QuestionFeedback::default()).then_some(f);
            });
        }
    };
    let parts = parts(&question, &locale);
    rsx! {
        Select {
            label: tr("Tries"),
            wide: true,
            value: tries.map_or_else(|| "course".to_owned(), |n| n.to_string()),
            options,
            on_change: question_setter(doc, &slide, "question.maxAttempts", |q, v: String| q.base.max_attempts = v.parse().ok()),
        }
        if all_or_nothing {
            NumberField {
                label: tr("Points lost for a wrong answer"),
                value: 0.0 - question.base.incorrect_points,
                on_change: question_setter(doc, &slide, "question.incorrectPoints", |q, v: f64| q.base.incorrect_points = 0.0 - v.clamp(-MAX_POINTS, MAX_POINTS)),
                on_done: done,
            }
        }
        details { class: "question-feedback",
            summary { {tr("What learners are told")} }
            p { class: "studio-muted", {tr("Left empty, the player says it in its own words.")} }
            TextField { label: tr("After a right answer"), value: shown(&overall.correct), on_change: setter(true), on_done: done }
            TextField { label: tr("After a wrong answer"), value: shown(&overall.incorrect), on_change: setter(false), on_done: done }
            if !parts.is_empty() {
                p { class: "studio-muted", {tr("For one answer in particular, in place of the words above:")} }
                for (i , (label , value)) in parts.into_iter().enumerate() {
                    TextField {
                        key: "{i}",
                        label,
                        value,
                        on_change: {
                            let (slide, loc) = (slide.clone(), locale.clone());
                            move |v: String| {
                                patch_question(doc, &slide, &format!("question.partFeedback.{i}"), |q| {
                                    if let Some(slot) = part_feedback(q, i) {
                                        set_feedback(slot, &loc, v);
                                    }
                                });
                            }
                        },
                        on_done: done,
                    }
                }
            }
            super::feedback_layers::FeedbackLayers { slide: slide.clone(), question: question.clone() }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ID: &str = "00000001-0000-4000-8000-000000000000";

    fn question(extra: serde_json::Value) -> Question {
        let mut q = json!({ "id": ID, "prompt": { "en": "?" } });
        q.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(q).unwrap()
    }

    #[test]
    fn cleared_feedback_goes_but_other_languages_stay() {
        let mut slot = None;
        set_feedback(&mut slot, "en", "Well done".into());
        set_feedback(&mut slot, "es", "Muy bien".into());
        set_feedback(&mut slot, "en", " ".into());
        assert_eq!(slot.as_ref().unwrap().get("es"), Some("Muy bien"));
        assert_eq!(slot.as_ref().unwrap().get("en"), None);
        set_feedback(&mut slot, "es", String::new());
        assert_eq!(slot, None);
    }

    /// The editor writes where the player reads: each part's words come back
    /// as the grade's feedback for that answer.
    #[test]
    fn each_part_says_what_it_was_given() {
        let kinds = [
            json!({ "type": "multiple-choice", "choices": [{ "id": ID, "text": { "en": "A" }, "correct": true }, { "id": "00000002-0000-4000-8000-000000000000", "text": { "en": "B" } }] }),
            json!({ "type": "matching", "pairs": [{ "id": ID, "prompt": { "en": "A" }, "match": { "en": "a" } }] }),
            json!({ "type": "fill-in-blank", "acceptedAnswers": [{ "value": "A" }] }),
            json!({ "type": "drag-drop", "items": [], "zones": [{ "id": "z", "label": { "en": "A" } }] }),
        ];
        for kind in kinds {
            let mut q = question(kind);
            assert!(parts(&q, "en")[0].0.contains("“A”"));
            set_feedback(part_feedback(&mut q, 0).unwrap(), "en", "Because".into());
            assert_eq!(parts(&q, "en")[0].1, "Because");
            assert!(part_feedback(&mut q, 9).is_none());
        }
        assert!(parts(&question(json!({ "type": "true-false", "correctAnswer": true })), "en").is_empty());
    }

    #[test]
    fn an_unusual_number_of_tries_is_still_listed() {
        let values = |n| tries_options(n).into_iter().map(|o| o.value).collect::<Vec<_>>();
        assert_eq!(values(None), ["1", "2", "3", "4", "5", "0"]);
        assert_eq!(values(Some(7)), ["1", "2", "3", "4", "5", "7", "0"]);
        assert_eq!(values(Some(0)), ["1", "2", "3", "4", "5", "0"]);
    }
}
