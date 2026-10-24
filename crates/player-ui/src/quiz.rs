//! Question UI for quiz and quiz-pool slides. Matching and drag-drop use
//! selects, which work by keyboard and screen reader.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use podium_core::schema::{AnswerChoice, DragItem, DropZone, MatchPair, Question, QuestionKind};
use podium_core::Id;
use podium_player::{Answer, Input};

use crate::app::Ctl;

#[component]
pub fn QuizPanel() -> Element {
    let ctl = use_context::<Ctl>();
    let questions: Vec<Question> = ctl.engine.read().slide_questions().into_iter().cloned().collect();
    rsx! {
        // Keys typed here belong to the question: arrows move between choices
        // and text is an answer, not a key press or a slide change.
        section { class: "podium-quiz", "aria-label": "Questions", onkeydown: move |e| e.stop_propagation(),
            for q in questions {
                QuestionView { key: "{q.base.id}", question: q.clone() }
            }
        }
    }
}

/// The answer submitted before the learner has touched the inputs, which
/// the engine rejects as incomplete. True/false has none: submitting without
/// a pick is caught here.
fn unanswered(kind: &QuestionKind) -> Option<Answer> {
    match kind {
        QuestionKind::MultipleChoice { .. } => Some(Answer::Choices(Vec::new())),
        QuestionKind::TrueFalse { .. } => None,
        QuestionKind::FillInBlank { .. } => Some(Answer::Text(String::new())),
        QuestionKind::Matching { .. } => Some(Answer::Pairs(BTreeMap::new())),
        QuestionKind::DragDrop { .. } => Some(Answer::Placement(BTreeMap::new())),
    }
}

/// One question: its prompt, the inputs for its type, Submit, and the grade.
/// The inputs report the answer so far; Submit sends it.
#[component]
fn QuestionView(question: Question) -> Element {
    let ctl = use_context::<Ctl>();
    let qid = question.base.id.clone();
    let mut draft = use_signal(|| unanswered(&question.kind));

    let record = ctl.engine.read().state().answers.get(&qid).cloned();
    let grade = ctl.last_grade.read().as_ref().filter(|(id, _)| id == &qid).map(|(_, g)| g.clone());
    let prompt = ctl.text(&question.base.prompt);
    let name = format!("q-{qid}");
    let on_answer = move |a: Answer| draft.set(Some(a));

    let body = match &question.kind {
        QuestionKind::MultipleChoice { choices, allow_multiple } => {
            rsx! { ChoiceInputs { name, choices: choices.clone(), multiple: *allow_multiple, on_answer } }
        }
        QuestionKind::TrueFalse { .. } => rsx! { TrueFalseInputs { name, on_answer } },
        QuestionKind::FillInBlank { .. } => rsx! { TextInput { on_answer } },
        QuestionKind::Matching { pairs } => rsx! { MatchingInputs { pairs: pairs.clone(), on_answer } },
        QuestionKind::DragDrop { items, zones } => {
            rsx! { PlacementInputs { items: items.clone(), zones: zones.clone(), on_answer } }
        }
    };

    let submit = move |_| match draft() {
        Some(answer) => ctl.send(Input::Submit { id: qid.clone(), answer }),
        None => {
            let mut toast = ctl.toast;
            toast.set(Some(crate::app::Toast {
                text: "Please answer before submitting.".into(),
                style: podium_core::schema::FeedbackStyle::Info,
            }));
        }
    };

    rsx! {
        fieldset { class: "podium-question",
            legend { "{prompt}" }
            {body}
            div { class: "podium-question-footer",
                button { r#type: "button", class: "podium-button", onclick: submit, "Submit" }
                if let Some(r) = record {
                    span { class: "podium-attempts", "Attempt {r.attempts}" }
                }
            }
            if let Some(g) = grade {
                div {
                    class: if g.correct { "podium-feedback correct" } else { "podium-feedback incorrect" },
                    role: "status",
                    strong { if g.correct { "Correct" } else { "Not quite" } }
                    if let Some(f) = &g.feedback {
                        span { " {ctl.text(f)}" }
                    }
                }
            }
        }
    }
}

/// Radio buttons, or checkboxes when more than one answer is allowed.
#[component]
fn ChoiceInputs(name: String, choices: Vec<AnswerChoice>, multiple: bool, on_answer: EventHandler<Answer>) -> Element {
    let ctl = use_context::<Ctl>();
    let mut picked = use_signal(Vec::<Id>::new);
    let kind = if multiple { "checkbox" } else { "radio" };
    rsx! {
        for c in choices.iter() {
            label { key: "{c.id}", class: "podium-choice",
                input {
                    r#type: kind,
                    name: "{name}",
                    checked: picked.read().contains(&c.id),
                    onchange: {
                        let id = c.id.clone();
                        move |_| {
                            let mut sel = picked.write();
                            if multiple {
                                if let Some(i) = sel.iter().position(|x| x == &id) { sel.remove(i); } else { sel.push(id.clone()); }
                            } else {
                                *sel = vec![id.clone()];
                            }
                            on_answer.call(Answer::Choices(sel.clone()));
                        }
                    },
                }
                span { "{ctl.text(&c.text)}" }
            }
        }
    }
}

#[component]
fn TrueFalseInputs(name: String, on_answer: EventHandler<Answer>) -> Element {
    let mut picked = use_signal(|| None::<bool>);
    rsx! {
        for (label, value) in [("True", true), ("False", false)] {
            label { key: "{label}", class: "podium-choice",
                input {
                    r#type: "radio",
                    name: "{name}",
                    checked: picked() == Some(value),
                    onchange: move |_| {
                        picked.set(Some(value));
                        on_answer.call(Answer::TrueFalse(value));
                    },
                }
                span { "{label}" }
            }
        }
    }
}

#[component]
fn TextInput(on_answer: EventHandler<Answer>) -> Element {
    let mut text = use_signal(String::new);
    rsx! {
        input {
            class: "podium-text",
            r#type: "text",
            "aria-label": "Your answer",
            value: "{text}",
            oninput: move |e| {
                text.set(e.value());
                on_answer.call(Answer::Text(e.value()));
            },
        }
    }
}

/// A select per prompt, offering every match.
#[component]
fn MatchingInputs(pairs: Vec<MatchPair>, on_answer: EventHandler<Answer>) -> Element {
    let ctl = use_context::<Ctl>();
    let mut chosen = use_signal(BTreeMap::<Id, Id>::new);
    // Offer the matches in a different order than the prompts.
    let mut options: Vec<_> = pairs.iter().map(|p| (p.id.clone(), ctl.text(&p.matches))).collect();
    options.reverse();
    rsx! {
        for p in pairs.iter() {
            label { key: "{p.id}", class: "podium-match",
                span { "{ctl.text(&p.prompt)}" }
                select {
                    onchange: {
                        let id = p.id.clone();
                        move |e: Event<FormData>| {
                            let mut map = chosen.write();
                            // Back to "Choose…" clears the pick instead of keeping the old one.
                            match Id::try_from(e.value()) {
                                Ok(v) => { map.insert(id.clone(), v); }
                                Err(_) => { map.remove(&id); }
                            }
                            on_answer.call(Answer::Pairs(map.clone()));
                        }
                    },
                    option { value: "", "Choose…" }
                    for (oid, otext) in options.iter() {
                        option { key: "{oid}", value: "{oid}", "{otext}" }
                    }
                }
            }
        }
    }
}

/// A select per item, offering every drop zone.
#[component]
fn PlacementInputs(items: Vec<DragItem>, zones: Vec<DropZone>, on_answer: EventHandler<Answer>) -> Element {
    let ctl = use_context::<Ctl>();
    let mut placed = use_signal(BTreeMap::<Id, String>::new);
    rsx! {
        for item in items.iter() {
            label { key: "{item.id}", class: "podium-match",
                span { "{ctl.text(&item.label)}" }
                select {
                    onchange: {
                        let id = item.id.clone();
                        move |e: Event<FormData>| {
                            let zone = e.value();
                            let mut map = placed.write();
                            // "Choose…" has an empty value: that is unplaced, not a wrong zone.
                            if zone.is_empty() { map.remove(&id); } else { map.insert(id.clone(), zone); }
                            on_answer.call(Answer::Placement(map.clone()));
                        }
                    },
                    option { value: "", "Choose…" }
                    for z in zones.iter() {
                        option { key: "{z.id}", value: "{z.id}", "{ctl.text(&z.label)}" }
                    }
                }
            }
        }
    }
}
