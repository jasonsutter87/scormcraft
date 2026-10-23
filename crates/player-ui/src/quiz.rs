//! Question UI for quiz and quiz-pool slides. Matching and drag-drop use
//! selects, which work by keyboard and screen reader.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use podium_core::schema::{Question, QuestionKind};
use podium_core::Id;
use podium_player::{Answer, Input};

use crate::app::Ctl;

#[component]
pub fn QuizPanel() -> Element {
    let ctl = use_context::<Ctl>();
    let questions: Vec<Question> = ctl.engine.read().slide_questions().into_iter().cloned().collect();
    rsx! {
        section { class: "podium-quiz", "aria-label": "Questions",
            for q in questions {
                QuestionView { key: "{q.base.id}", question: q.clone() }
            }
        }
    }
}

#[component]
fn QuestionView(question: Question) -> Element {
    let ctl = use_context::<Ctl>();
    let qid = question.base.id.clone();
    let mut choices = use_signal(Vec::<Id>::new);
    let mut text = use_signal(String::new);
    let mut tf = use_signal(|| None::<bool>);
    let mut pairs = use_signal(BTreeMap::<Id, Id>::new);
    let mut placed = use_signal(BTreeMap::<Id, String>::new);

    let record = ctl.engine.read().state().answers.get(&qid).cloned();
    let grade = ctl.last_grade.read().as_ref().filter(|(id, _)| id == &qid).map(|(_, g)| g.clone());
    let prompt = ctl.text(&question.base.prompt);
    let name = format!("q-{qid}");

    let body = match &question.kind {
        QuestionKind::MultipleChoice { choices: opts, allow_multiple } => {
            let kind = if *allow_multiple { "checkbox" } else { "radio" };
            let multiple = *allow_multiple;
            rsx! {
                for c in opts.iter() {
                    label { key: "{c.id}", class: "podium-choice",
                        input {
                            r#type: kind,
                            name: "{name}",
                            checked: choices.read().contains(&c.id),
                            onchange: {
                                let id = c.id.clone();
                                move |_| {
                                    let mut sel = choices.write();
                                    if multiple {
                                        if let Some(i) = sel.iter().position(|x| x == &id) { sel.remove(i); } else { sel.push(id.clone()); }
                                    } else {
                                        *sel = vec![id.clone()];
                                    }
                                }
                            },
                        }
                        span { "{ctl.text(&c.text)}" }
                    }
                }
            }
        }
        QuestionKind::TrueFalse { .. } => rsx! {
            for (label, value) in [("True", true), ("False", false)] {
                label { key: "{label}", class: "podium-choice",
                    input { r#type: "radio", name: "{name}", checked: tf() == Some(value), onchange: move |_| tf.set(Some(value)) }
                    span { "{label}" }
                }
            }
        },
        QuestionKind::FillInBlank { .. } => rsx! {
            input {
                class: "podium-text",
                r#type: "text",
                "aria-label": "Your answer",
                value: "{text}",
                oninput: move |e| text.set(e.value()),
            }
        },
        QuestionKind::Matching { pairs: list } => {
            // Offer the matches in a different order than the prompts.
            let mut options: Vec<_> = list.iter().map(|p| (p.id.clone(), ctl.text(&p.matches))).collect();
            options.reverse();
            rsx! {
                for p in list.iter() {
                    label { key: "{p.id}", class: "podium-match",
                        span { "{ctl.text(&p.prompt)}" }
                        select {
                            onchange: {
                                let id = p.id.clone();
                                move |e: Event<FormData>| {
                                    // Back to "Choose…" clears the pick instead of keeping the old one.
                                    match Id::try_from(e.value()) {
                                        Ok(v) => { pairs.write().insert(id.clone(), v); }
                                        Err(_) => { pairs.write().remove(&id); }
                                    }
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
        QuestionKind::DragDrop { items, zones } => rsx! {
            for item in items.iter() {
                label { key: "{item.id}", class: "podium-match",
                    span { "{ctl.text(&item.label)}" }
                    select {
                        onchange: {
                            let id = item.id.clone();
                            move |e: Event<FormData>| {
                                let zone = e.value();
                                // "Choose…" has an empty value: that is unplaced, not a wrong zone.
                                if zone.is_empty() { placed.write().remove(&id); } else { placed.write().insert(id.clone(), zone); }
                            }
                        },
                        option { value: "", "Choose…" }
                        for z in zones.iter() {
                            option { key: "{z.id}", value: "{z.id}", "{ctl.text(&z.label)}" }
                        }
                    }
                }
            }
        },
    };

    let kind = question.kind.clone();
    let submit = move |_| {
        let answer = match &kind {
            QuestionKind::MultipleChoice { .. } => Answer::Choices(choices()),
            QuestionKind::TrueFalse { .. } => match tf() {
                Some(b) => Answer::TrueFalse(b),
                None => {
                    let mut toast = ctl.toast;
                    toast.set(Some(crate::app::Toast {
                        text: "Please answer before submitting.".into(),
                        style: podium_core::schema::FeedbackStyle::Info,
                    }));
                    return;
                }
            },
            QuestionKind::FillInBlank { .. } => Answer::Text(text()),
            QuestionKind::Matching { .. } => Answer::Pairs(pairs()),
            QuestionKind::DragDrop { .. } => Answer::Placement(placed()),
        };
        ctl.send(Input::Submit { id: qid.clone(), answer });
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
