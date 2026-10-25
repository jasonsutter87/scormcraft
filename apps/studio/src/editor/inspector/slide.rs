//! Properties shown when nothing is selected: the current slide, its
//! question if it is a quiz slide, and the course settings.

use dioxus::prelude::*;
use podium_core::schema::{AnswerChoice, Background, Localized, NavigationMode, Question, QuestionKind, Remediation, ScoringMode, Slide, SlideKind};
use podium_core::{Color, Id};
use podium_edit::Op;

use super::super::Doc;
use super::fields::{set_text, Check, ColorField, NumberField, TextField};

/// Replace the slide with `f` applied to its current version. `field` names
/// the property edited, by its course-JSON name; consecutive edits to the
/// same slide and field merge into one undo step.
fn patch_slide(doc: Doc, slide: &Slide, field: &str, f: impl FnOnce(&mut Slide)) {
    let Some(current) = doc.course.peek().find_slide(slide.id()).cloned() else { return };
    let mut s = current.clone();
    f(&mut s);
    if s != current {
        doc.edit(Op::ReplaceSlide { slide: s }, Some(&format!("{}:{field}", slide.id())));
    }
}

/// Patch the question of a quiz slide.
fn patch_question(doc: Doc, slide: &Slide, field: &str, f: impl FnOnce(&mut Question)) {
    patch_slide(doc, slide, field, |x| {
        if let SlideKind::Quiz { question } = &mut x.kind {
            f(question)
        }
    })
}

/// An `on_change` handler that patches `slide`'s question with `set`.
fn question_setter<T: 'static>(doc: Doc, slide: &Slide, field: &'static str, set: impl Fn(&mut Question, T) + 'static) -> impl FnMut(T) + 'static {
    let slide = slide.clone();
    move |v: T| patch_question(doc, &slide, field, |q| set(q, v))
}

#[component]
pub(super) fn SlidePanel(slide: Slide) -> Element {
    let doc = use_context::<Doc>();
    let done = move |_| doc.seal();
    let locale = doc.course.read().metadata.language.to_string();
    rsx! {
        h2 { class: "studio-panel-title", "Slide" }
        section { class: "studio-section",
            TextField {
                label: "Name",
                value: slide.base.name.clone(),
                on_change: { let s = slide.clone(); move |v: String| if !v.trim().is_empty() { patch_slide(doc, &s, "name", |x| x.base.name = v.trim().to_owned()) } },
                on_done: done,
            }
            TextField {
                label: "Notes",
                value: slide.base.notes.clone().unwrap_or_default(),
                multiline: true,
                on_change: { let s = slide.clone(); move |v: String| patch_slide(doc, &s, "notes", |x| x.base.notes = (!v.is_empty()).then_some(v)) },
                on_done: done,
            }
            ColorField {
                label: "Background",
                value: slide.base.background.as_ref().and_then(|b| b.color.clone()),
                on_change: { let s = slide.clone(); move |c: Option<Color>| patch_slide(doc, &s, "background.color", |x| x.base.background.get_or_insert_with(Background::default).color = c) },
                on_done: done,
            }
            Check {
                label: "Show in menu",
                value: slide.base.show_in_menu,
                on_change: { let s = slide.clone(); move |v| patch_slide(doc, &s, "showInMenu", |x| x.base.show_in_menu = v) },
            }
        }
        if let SlideKind::QuizPool { pool_id } = &slide.kind {
            super::super::pools::PoolPanel { slide: slide.clone(), pool_id: pool_id.clone() }
        }
        if let SlideKind::Quiz { question } = &slide.kind {
            QuestionPanel { slide: slide.clone(), question_kind: question.kind.clone(), prompt: question.base.prompt.get(&locale).unwrap_or_default().to_owned(), points: question.base.points, locale }
        }
    }
}

/// Question points bound, as `podium-core` validates it.
const MAX_POINTS: f64 = 10_000.0;

#[component]
fn QuestionPanel(slide: Slide, question_kind: QuestionKind, prompt: String, points: f64, locale: String) -> Element {
    let doc = use_context::<Doc>();
    let done = move |_| doc.seal();
    let loc = locale.clone();
    let remediation = match &slide.kind {
        SlideKind::Quiz { question } => question.base.remediation.as_ref().map(|r| r.slide_id.clone()),
        _ => None,
    };
    let others: Vec<(Id, String)> =
        doc.course.read().slides().filter(|s| s.id() != slide.id()).map(|s| (s.id().clone(), s.base.name.clone())).collect();
    rsx! {
        section { class: "studio-section",
            h3 { "Question" }
            TextField {
                label: "Prompt",
                value: prompt,
                multiline: true,
                on_change: question_setter(doc, &slide, "question.prompt", move |q, v: String| set_text(&mut q.base.prompt, &loc, v)),
                on_done: done,
            }
            NumberField {
                label: "Points",
                value: points,
                on_change: question_setter(doc, &slide, "question.points", |q, v: f64| q.base.points = v.clamp(0.0, MAX_POINTS)),
                on_done: done,
            }
            label { class: "studio-field wide",
                span { "Review slide when wrong" }
                select {
                    title: "A learner who answers wrong can go to this slide from the feedback; the course's navigation rules don't stop it",
                    onchange: question_setter(doc, &slide, "question.remediation", |q, e: FormEvent| {
                        q.base.remediation = Id::try_from(e.value()).ok().map(|slide_id| Remediation { slide_id });
                    }),
                    option { value: "", selected: remediation.is_none(), "None" }
                    for (id, name) in others {
                        option { key: "{id}", value: "{id}", selected: remediation.as_ref() == Some(&id), "{name}" }
                    }
                }
            }
            match question_kind {
                QuestionKind::MultipleChoice { choices, allow_multiple } => rsx! {
                    ChoicesEditor { slide: slide.clone(), choices, allow_multiple, locale }
                },
                QuestionKind::TrueFalse { correct_answer } => rsx! {
                    Check {
                        label: "The answer is true",
                        value: correct_answer,
                        on_change: question_setter(doc, &slide, "question.correctAnswer", |q, v: bool| if let QuestionKind::TrueFalse { correct_answer } = &mut q.kind { *correct_answer = v }),
                    }
                },
                _ => rsx! { p { class: "studio-muted", "Editing this question type is coming soon." } },
            }
        }
    }
}

fn choices_of(q: &mut Question) -> Option<&mut Vec<AnswerChoice>> {
    match &mut q.kind {
        QuestionKind::MultipleChoice { choices, .. } => Some(choices),
        _ => None,
    }
}

/// Multiple-choice answers bounds, as `podium-core` validates them.
const MIN_CHOICES: usize = 2;
const MAX_CHOICES: usize = 50;

/// A multiple-choice question's answers: mark correct ones, edit, add and
/// remove them.
///
/// Toggling "correct", adding and removing each share one undo key across
/// all choices, so consecutive clicks of one kind undo together; only text
/// edits are keyed per choice.
#[component]
fn ChoicesEditor(slide: Slide, choices: Vec<AnswerChoice>, allow_multiple: bool, locale: String) -> Element {
    let doc = use_context::<Doc>();
    rsx! {
        Check {
            label: "Allow more than one answer",
            value: allow_multiple,
            on_change: question_setter(doc, &slide, "question.allowMultiple", |q, v: bool| if let QuestionKind::MultipleChoice { allow_multiple, .. } = &mut q.kind { *allow_multiple = v }),
        }
        ol { class: "studio-choices",
            for (i, c) in choices.iter().enumerate() {
                li { key: "{c.id}",
                    input {
                        r#type: "checkbox",
                        "aria-label": "Correct",
                        checked: c.correct,
                        onchange: question_setter(doc, &slide, "question.choices.correct", move |q, e: FormEvent| if let Some(cs) = choices_of(q) { cs[i].correct = e.checked() }),
                    }
                    input {
                        r#type: "text",
                        "aria-label": "Choice {i + 1}",
                        value: "{c.text.get(&locale).unwrap_or_default()}",
                        oninput: { let s = slide.clone(); let loc = locale.clone(); move |e: FormEvent| patch_question(doc, &s, &format!("question.choices.{i}.text"), |q| if let Some(cs) = choices_of(q) { set_text(&mut cs[i].text, &loc, e.value()) }) },
                        onblur: move |_| doc.seal(),
                        onkeydown: move |e| e.stop_propagation(),
                    }
                    button {
                        r#type: "button",
                        "aria-label": "Remove choice",
                        disabled: choices.len() <= MIN_CHOICES,
                        onclick: question_setter(doc, &slide, "question.choices.remove", move |q, _: MouseEvent| if let Some(cs) = choices_of(q) { cs.remove(i); }),
                        "✕"
                    }
                }
            }
        }
        button {
            r#type: "button",
            class: "studio-button small ghost",
            disabled: choices.len() >= MAX_CHOICES,
            onclick: { let loc = locale.clone(); question_setter(doc, &slide, "question.choices.add", move |q, _: MouseEvent| if let Some(cs) = choices_of(q) {
                cs.push(AnswerChoice { id: Id::new(), text: Localized::single(&loc, "New choice"), correct: false, feedback: None })
            }) },
            "+ Choice"
        }
    }
}

const NAVIGATION_MODES: [(NavigationMode, &str, &str); 3] = [
    (NavigationMode::Linear, "linear", "Linear: finish each slide to move on"),
    (NavigationMode::Free, "free", "Free: go anywhere"),
    (NavigationMode::Locked, "locked", "Locked: revisit only"),
];

/// Passing score bound, as `podium-core` validates it.
const MAX_PASSING_SCORE: f64 = 100.0;

/// Course settings, collapsed under the slide's properties.
#[component]
pub(super) fn CoursePanel() -> Element {
    rsx! {
        details { class: "studio-section",
            summary { "Course settings" }
            CourseSettings {}
        }
    }
}

/// The course's title, navigation mode and passing score.
#[component]
pub(crate) fn CourseSettings() -> Element {
    let doc = use_context::<Doc>();
    let (meta, navigation, scoring) = {
        let course = doc.course.read();
        (course.metadata.clone(), course.navigation.clone(), course.scoring.clone())
    };
    let locale = meta.language.to_string();
    let title = meta.title.get(&locale).unwrap_or_default().to_owned();
    let done = move |_| doc.seal();
    let mode = navigation.mode;
    let passing = scoring.passing_score;
    let graded = scoring.mode == ScoringMode::Graded;
    let scoring_mode = scoring.clone();
    rsx! {
        div { class: "studio-section",
            TextField {
                label: "Title",
                value: title,
                on_change: move |v: String| {
                    let mut m = meta.clone();
                    set_text(&mut m.title, &locale, v);
                    doc.edit(Op::SetMetadata { metadata: m }, Some("course:metadata.title"));
                },
                on_done: done,
            }
            label { class: "studio-field wide",
                span { "Navigation" }
                select {
                    onchange: move |e: FormEvent| {
                        let mut n = navigation.clone();
                        n.mode = NAVIGATION_MODES.iter().find(|m| m.1 == e.value()).map_or(NavigationMode::Linear, |m| m.0);
                        doc.edit(Op::SetNavigation { navigation: n }, None);
                    },
                    for (m, v, l) in NAVIGATION_MODES {
                        option { key: "{v}", value: v, selected: mode == m, "{l}" }
                    }
                }
            }
            label { class: "studio-field wide",
                span { "Questions are" }
                select {
                    title: "Graded questions count toward the score the LMS gets; a knowledge check is practice and never fails the course",
                    onchange: {
                        move |e: FormEvent| {
                            let mut s = scoring_mode.clone();
                            s.mode = if e.value() == "check" { ScoringMode::KnowledgeCheck } else { ScoringMode::Graded };
                            doc.edit(Op::SetScoring { scoring: s }, None);
                        }
                    },
                    option { value: "graded", selected: graded, "Graded (reported to the LMS)" }
                    option { value: "check", selected: !graded, "Knowledge check (practice)" }
                }
            }
            NumberField {
                label: "Passing score %",
                value: passing,
                on_change: move |v: f64| {
                    let mut s = scoring.clone();
                    s.passing_score = v.clamp(0.0, MAX_PASSING_SCORE);
                    doc.edit(Op::SetScoring { scoring: s }, Some("course:scoring.passingScore"));
                },
                on_done: done,
            }
        }
    }
}
