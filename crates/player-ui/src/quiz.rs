//! Question UI for quiz and quiz-pool slides. Matching and drag-drop use
//! selects, which work by keyboard and screen reader.

use crate::i18n::{mark, tr};
use std::collections::BTreeMap;

use dioxus::prelude::*;
use scormcraft_core::schema::{AnswerChoice, DecorationPosition, DragItem, DropZone, MatchPair, Question, QuestionDecoration, QuestionKind, SequenceStep, SkinAction, Widget};
use scormcraft_core::Id;
use scormcraft_player::{Answer, Input};
use scormcraft_render::css::Assets as _;

use crate::app::{Ctl, Graded};
use crate::dialog::Dialog;
use crate::icons::{self, Icon};
use crate::board::{Board, Place, Placed, Tile};
use crate::shell::Shell;

/// The slide's questions, in a panel over it. With `all` false, questions
/// placed on the slide itself (see [`PlacedQuestions`]) are left out.
#[component]
pub fn QuizPanel(all: bool) -> Element {
    let ctl = use_context::<Ctl>();
    let questions: Vec<Question> =
        ctl.engine.read().slide_questions().into_iter().filter(|q| all || q.base.placement.is_none()).cloned().collect();
    let retries = ctl.retries.read().clone();
    let epoch = |q: &Question| retries.get(&q.base.id).copied().unwrap_or(0);
    let base = scormcraft_render::css::BaseUrl(ctl.base.read().clone());
    let style = crate::look::question_look(ctl.engine.read().course(), &base);
    let art = ctl.engine.read().course().theme.question_chrome.as_ref().and_then(|q| q.decoration.clone());
    // A feedback layer has the slide to itself.
    let waits = ctl.engine.read().feedback_layer().is_some();
    rsx! {
        // Keys typed here belong to the question: arrows move between choices
        // and text is an answer, not a key press or a slide change.
        section { class: "scormcraft-quiz", "data-waits": if waits && !all { "true" }, "inert": waits.then_some("true"), style, "aria-label": tr("Questions"), onkeydown: move |e| e.stop_propagation(),
            div { class: "scormcraft-quiz-body",
                if let Some(d) = art {
                    img { class: "scormcraft-quiz-art", "data-at": art_place(d.position), style: art_style(&d), src: base.url(&d.src), alt: "", draggable: "false" }
                }
                for q in questions {
                    div { key: "{q.base.id}-{epoch(&q)}", class: "scormcraft-asked", "data-question": "{q.base.id}", "inert": ctl.live.is_some_and(|l| l.closed(&q.base.id)).then_some("true"), QuestionView { question: q.clone() } }
                }
            }
        }
    }
}

/// Where the theme's picture sits in the question panel, for the stylesheet.
fn art_place(p: DecorationPosition) -> &'static str {
    match p {
        DecorationPosition::TopRight => "top-right",
        DecorationPosition::BottomLeft => "bottom-left",
        DecorationPosition::Watermark => "watermark",
    }
}

/// The picture is behind the words, so one with no opacity given is faint.
fn art_style(d: &QuestionDecoration) -> String {
    let (opacity, width) = if d.position == DecorationPosition::Watermark { (0.08, 60.0) } else { (0.35, 30.0) };
    format!("opacity:{};width:{}%;", d.opacity.unwrap_or(opacity), d.width_pct.unwrap_or(width))
}

/// Questions asked on the slide itself, each choice in the box its
/// placement gives it, over the slide at its authored size. The slide's own
/// blocks show the prompt and the Submit button.
#[component]
pub fn PlacedQuestions() -> Element {
    let ctl = use_context::<Ctl>();
    let questions: Vec<Question> = ctl.engine.read().slide_questions().into_iter().filter(|q| q.base.placement.is_some()).cloned().collect();
    let retries = ctl.retries.read().clone();
    let epoch = |q: &Question| retries.get(&q.base.id).copied().unwrap_or(0);
    rsx! {
        for q in questions {
            PlacedQuestion { key: "{q.base.id}-{epoch(&q)}", question: q.clone() }
        }
    }
}

#[component]
fn PlacedQuestion(question: Question) -> Element {
    let ctl = use_context::<Ctl>();
    let mut drafts = ctl.drafts;
    let mut picked = use_signal(Vec::<Id>::new);
    let (QuestionKind::MultipleChoice { choices, allow_multiple }, Some(place)) = (&question.kind, &question.base.placement) else {
        return rsx! {};
    };
    let qid = question.base.id.clone();
    let reveal = ctl.grades.read().get(&qid).is_some_and(|g| !g.grade.correct && g.left == Some(0));
    let multiple = *allow_multiple;
    let kind = if multiple { "checkbox" } else { "radio" };
    let font = place.style.as_ref().map(scormcraft_render::css::font).unwrap_or_default();
    let accent = place.accent.as_ref().map(|c| format!("--scormcraft-accent:{c};")).unwrap_or_default();
    let prompt = ctl.text(&question.base.prompt);
    let waits = ctl.engine.read().feedback_layer().is_some();
    rsx! {
        fieldset { class: "scormcraft-placed-question", "data-question": "{question.base.id}", "inert": (waits || ctl.live.is_some_and(|l| l.closed(&question.base.id))).then_some("true"), style: "{accent}",
            legend { class: "scormcraft-placed-prompt", "{prompt}" }
            for (c, b) in choices.iter().zip(place.choices.iter()) {
                label {
                    key: "{c.id}",
                    class: if reveal && c.correct { "scormcraft-placed-choice right" } else { "scormcraft-placed-choice" },
                    style: "left:{b.position.x}px;top:{b.position.y}px;width:{b.size.width}px;height:{b.size.height}px;{font}",
                    input {
                        r#type: kind,
                        name: "placed-{qid}",
                        checked: picked.read().contains(&c.id),
                        onchange: {
                            let (id, qid) = (c.id.clone(), qid.clone());
                            move |_| {
                                let mut sel = picked.write();
                                if multiple {
                                    if let Some(i) = sel.iter().position(|x| x == &id) { sel.remove(i); } else { sel.push(id.clone()); }
                                } else {
                                    *sel = vec![id.clone()];
                                }
                                drafts.write().insert(qid.clone(), Answer::Choices(sel.clone()));
                            }
                        },
                    }
                    span { "{ctl.text(&c.text)}" }
                }
            }
        }
    }
}

/// The answer submitted before the learner has touched the inputs, which
/// the engine rejects as incomplete. True/false has none: submitting without
/// a pick is caught here.
pub(crate) fn unanswered(kind: &QuestionKind) -> Option<Answer> {
    match kind {
        QuestionKind::MultipleChoice { .. } | QuestionKind::Sequence { .. } => Some(Answer::Choices(Vec::new())),
        QuestionKind::TrueFalse { .. } => None,
        QuestionKind::FillInBlank { .. } => Some(Answer::Text(String::new())),
        QuestionKind::Matching { .. } => Some(Answer::Pairs(BTreeMap::new())),
        QuestionKind::DragDrop { .. } => Some(Answer::Placement(BTreeMap::new())),
    }
}

/// What the theme calls the Submit button (`theme.questionChrome.submitLabel`).
pub(crate) fn theme_submit_label(ctl: &Ctl) -> Option<String> {
    let engine = ctl.engine.peek();
    engine.course().theme.question_chrome.as_ref()?.submit_label.clone().filter(|l| !l.trim().is_empty())
}

/// One question: its prompt, the inputs for its type, Submit, and the grade.
/// The inputs report the answer so far; Submit sends it.
#[component]
fn QuestionView(question: Question) -> Element {
    let ctl = use_context::<Ctl>();
    let shell = use_context::<Shell>();
    let qid = question.base.id.clone();
    let mut drafts = ctl.drafts;
    let record = ctl.engine.read().state().answers.get(&qid).cloned();
    // After the last try, the right answer is shown.
    let reveal = ctl.grades.read().get(&qid).is_some_and(|g| !g.grade.correct && g.left == Some(0));
    // With other questions beside it, each says how it went.
    let verdict = ctl.grades.read().get(&qid).map(|g| g.grade.correct).filter(|_| ctl.engine.read().slide_questions().len() > 1);
    let prompt = ctl.text(&question.base.prompt);
    let name = format!("q-{qid}");
    let on_answer = {
        let qid = qid.clone();
        move |a: Answer| {
            drafts.write().insert(qid.clone(), a);
        }
    };
    let submit_label = theme_submit_label(&ctl).unwrap_or_else(|| tr("Submit").into());
    // A Submit button elsewhere in the chrome takes this one's place.
    let outside = match shell.skin() {
        Some(skin) => skin.has(SkinAction::Submit),
        None => shell.layout().regions().iter().any(|(_, r)| r.widgets.iter().any(|w| matches!(w, Widget::Submit { .. }))),
    };

    let body = match &question.kind {
        QuestionKind::MultipleChoice { choices, allow_multiple } => {
            rsx! { ChoiceInputs { name, choices: choices.clone(), multiple: *allow_multiple, reveal, on_answer } }
        }
        QuestionKind::TrueFalse { correct_answer } => rsx! { TrueFalseInputs { name, reveal: reveal.then_some(*correct_answer), on_answer } },
        QuestionKind::FillInBlank { accepted_answers, .. } => rsx! {
            TextInput { right: reveal.then(|| accepted_answers.first().map(|a| a.value.clone())).flatten(), on_answer }
        },
        QuestionKind::Matching { pairs } => rsx! { MatchingInputs { id: qid.to_string(), pairs: pairs.clone(), reveal, on_answer } },
        QuestionKind::DragDrop { items, zones } => {
            rsx! { PlacementInputs { id: qid.to_string(), items: items.clone(), zones: zones.clone(), reveal, on_answer } }
        }
        QuestionKind::Sequence { steps } => rsx! { SequenceInputs { id: qid.to_string(), steps: steps.clone(), reveal, on_answer } },
    };

    let kind = question.kind.clone();
    let submit = move |_| {
        // Let go of the drafts first: a trigger on the answer can leave the
        // slide, which clears them.
        let draft = drafts.peek().get(&qid).cloned();
        match draft.or_else(|| unanswered(&kind)) {
            Some(answer) => ctl.send(Input::Submit { id: qid.clone(), answer }),
            None => {
                let mut toast = ctl.toast;
                toast.set(Some(crate::app::Toast {
                    text: tr("Please answer before submitting.").into(),
                    style: scormcraft_core::schema::FeedbackStyle::Info,
                }));
            }
        }
    };

    rsx! {
        fieldset { class: "scormcraft-question",
            legend { "{prompt}" }
            {body}
            div { class: "scormcraft-question-footer",
                if !outside {
                    button { r#type: "button", class: "scormcraft-button", onclick: submit, "{submit_label}" }
                }
                if let Some(correct) = verdict {
                    span { class: if correct { "scormcraft-verdict good" } else { "scormcraft-verdict" },
                        Icon { path: if correct { icons::CHECK } else { icons::ALERT }, size: 18, stroke: 2.6 }
                        if correct { {tr("Correct")} } else { {tr("Not quite")} }
                    }
                }
                if let Some(r) = record {
                    span { class: "scormcraft-attempts", {trf!("Attempt {n}", n = r.attempts)} }
                }
            }
        }
    }
}

/// Radio buttons, or checkboxes when more than one answer is allowed.
#[component]
fn ChoiceInputs(name: String, choices: Vec<AnswerChoice>, multiple: bool, reveal: bool, on_answer: EventHandler<Answer>) -> Element {
    let ctl = use_context::<Ctl>();
    let mut picked = use_signal(Vec::<Id>::new);
    let kind = if multiple { "checkbox" } else { "radio" };
    rsx! {
        for c in choices.iter() {
            label { key: "{c.id}", class: if reveal && c.correct { "scormcraft-choice right" } else { "scormcraft-choice" },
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
fn TrueFalseInputs(name: String, reveal: Option<bool>, on_answer: EventHandler<Answer>) -> Element {
    let mut picked = use_signal(|| None::<bool>);
    rsx! {
        for (label, value) in [(mark("True"), true), (mark("False"), false)] {
            label { key: "{label}", class: if reveal == Some(value) { "scormcraft-choice right" } else { "scormcraft-choice" },
                input {
                    r#type: "radio",
                    name: "{name}",
                    checked: picked() == Some(value),
                    onchange: move |_| {
                        picked.set(Some(value));
                        on_answer.call(Answer::TrueFalse(value));
                    },
                }
                span { {tr(label)} }
            }
        }
    }
}

#[component]
fn TextInput(right: Option<String>, on_answer: EventHandler<Answer>) -> Element {
    let mut text = use_signal(String::new);
    rsx! {
        input {
            class: "scormcraft-text",
            r#type: "text",
            "aria-label": tr("Your answer"),
            value: "{text}",
            oninput: move |e| {
                text.set(e.value());
                on_answer.call(Answer::Text(e.value()));
            },
        }
        if let Some(r) = right {
            p { class: "scormcraft-right-answer", {trf!("Right answer: {answer}", answer = r)} }
        }
    }
}

/// A matching question: each answer is a tile, each term a slot for one.
#[component]
fn MatchingInputs(id: String, pairs: Vec<MatchPair>, reveal: bool, on_answer: EventHandler<Answer>) -> Element {
    let ctl = use_context::<Ctl>();
    let tiles: Vec<Tile> = shuffled(&pairs, |p| &p.id).into_iter().map(|p| Tile { key: p.id.to_string(), label: ctl.text(&p.matches) }).collect();
    let places: Vec<Place> = pairs
        .iter()
        .map(|p| Place { key: p.id.to_string(), label: ctl.text(&p.prompt), right: reveal.then(|| ctl.text(&p.matches)) })
        .collect();
    rsx! {
        Board {
            id,
            tiles,
            places,
            single: true,
            on_change: move |placed: Placed| {
                let pairs = placed.iter().filter_map(|(tile, term)| Some((Id::try_from(term.as_str()).ok()?, Id::try_from(tile.as_str()).ok()?)));
                on_answer.call(Answer::Pairs(pairs.collect()));
            },
        }
    }
}

/// A sequence question: each step is a tile, each position a slot for one.
#[component]
fn SequenceInputs(id: String, steps: Vec<SequenceStep>, reveal: bool, on_answer: EventHandler<Answer>) -> Element {
    let ctl = use_context::<Ctl>();
    let tiles: Vec<Tile> = shuffled(&steps, |s| &s.id).into_iter().map(|s| Tile { key: s.id.to_string(), label: ctl.text(&s.text) }).collect();
    let places: Vec<Place> = steps
        .iter()
        .enumerate()
        .map(|(i, s)| Place { key: i.to_string(), label: trf!("Step {n}", n = i + 1), right: reveal.then(|| ctl.text(&s.text)) })
        .collect();
    rsx! {
        div { class: "scormcraft-sequence",
            Board {
                id,
                tiles,
                places,
                single: true,
                on_change: move |placed: Placed| on_answer.call(Answer::Choices(in_order(&placed))),
            }
        }
    }
}

/// The steps placed so far, by position.
fn in_order(placed: &Placed) -> Vec<Id> {
    let mut at: Vec<(usize, Id)> = placed.iter().filter_map(|(step, n)| Some((n.parse().ok()?, Id::try_from(step.as_str()).ok()?))).collect();
    at.sort_by_key(|(n, _)| *n);
    at.into_iter().map(|(_, id)| id).collect()
}

/// The pairs or steps in an order that doesn't give the answers away, and that is the
/// same each time the question shows: by a hash of their ids.
fn shuffled<T>(parts: &[T], id: impl Fn(&T) -> &Id) -> Vec<&T> {
    let hash = |p: &T| id(p).as_str().bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    let mut out: Vec<&T> = parts.iter().collect();
    out.sort_by_key(|p| hash(p));
    // Chance put them in the right order: any other will do.
    if out.iter().zip(parts).all(|(a, b)| id(a) == id(b)) && !out.is_empty() {
        out.rotate_left(1);
    }
    out
}

/// A drag-and-drop question: each item is a tile, each zone takes any
/// number of them.
#[component]
fn PlacementInputs(id: String, items: Vec<DragItem>, zones: Vec<DropZone>, reveal: bool, on_answer: EventHandler<Answer>) -> Element {
    let ctl = use_context::<Ctl>();
    let tiles: Vec<Tile> = items.iter().map(|i| Tile { key: i.id.to_string(), label: ctl.text(&i.label) }).collect();
    let belongs = |z: &DropZone| items.iter().filter(|i| i.zone == z.id).map(|i| ctl.text(&i.label)).collect::<Vec<_>>().join(", ");
    let places: Vec<Place> = zones
        .iter()
        .map(|z| Place { key: z.id.clone(), label: ctl.text(&z.label), right: reveal.then(|| belongs(z)).map(|r| if r.is_empty() { "–".to_owned() } else { r }) })
        .collect();
    rsx! {
        Board {
            id,
            tiles,
            places,
            single: false,
            on_change: move |placed: Placed| {
                on_answer.call(Answer::Placement(placed.into_iter().filter_map(|(item, zone)| Some((Id::try_from(item).ok()?, zone))).collect()));
            },
        }
    }
}

fn tries_left(g: &Graded) -> Option<String> {
    g.left.map(|n| if n == 1 { tr("1 try left").to_owned() } else { trf!("{count} tries left", count = n) })
}

/// How an answer went, in a few words: "Not quite. 1 try left".
pub(crate) fn verdict(g: &Graded) -> String {
    let title = if g.grade.correct { tr("Correct") } else { tr("Not quite") };
    match tries_left(g).filter(|_| !g.grade.correct && g.left != Some(0)) {
        Some(tries) => format!("{title}. {tries}"),
        None => title.to_owned(),
    }
}

/// The verdict on an answer, over the page: correct or not quite, what the
/// author said about it, and the way on.
#[component]
pub fn FeedbackDialog() -> Element {
    let ctl = use_context::<Ctl>();
    let Some(g) = ctl.last_grade.read().clone() else { return rsx! {} };
    let correct = g.grade.correct;
    // A wrong answer with tries left can be tried again.
    let retry = !correct && g.left != Some(0);
    // A wrong answer can also be reviewed, when the author set a slide for it.
    let review = if correct { None } else { ctl.engine.peek().remediation(&g.id).cloned() };
    let title = if correct { tr("Correct") } else { tr("Not quite") };
    let body = match &g.grade.feedback {
        Some(f) => ctl.text(f),
        None if correct => tr("That's right.").to_owned(),
        None if retry => tr("That isn't right. Take another look and try again.").to_owned(),
        None => tr("That isn't right. The correct answer is now marked.").to_owned(),
    };
    let tries = tries_left(&g);
    let close = move || {
        let mut open = ctl.feedback_open;
        open.set(false);
    };
    rsx! {
        div { class: "scormcraft-scrim" }
        Dialog {
            label: title,
            class: if correct { "scormcraft-feedback-dialog correct" } else { "scormcraft-feedback-dialog incorrect" },
            role: "alertdialog",
            on_close: move |_| close(),
            div { class: "scormcraft-feedback-bar" }
            div { class: "scormcraft-feedback-body",
                div { class: "scormcraft-feedback-title",
                    span { class: "scormcraft-badge-icon", "aria-hidden": "true",
                        Icon { path: if correct { icons::CHECK } else { icons::ALERT }, size: 24, stroke: 2.6 }
                    }
                    h2 { "{title}" }
                }
                p { class: "scormcraft-feedback-text", "{body}" }
                if let Some(t) = tries.filter(|_| retry) {
                    p { class: "scormcraft-attempts", "{t}" }
                }
                div { class: "scormcraft-modal-actions",
                    if review.is_some() {
                        button {
                            r#type: "button",
                            class: "scormcraft-button secondary",
                            onclick: {
                                let id = g.id.clone();
                                move |_| {
                                    close();
                                    ctl.send(Input::Remediate { question_id: id.clone() });
                                    crate::focus::focus_id_later(crate::app::ROOT_ID);
                                }
                            },
                            {tr("Review the topic")}
                        }
                    }
                    if retry {
                        button {
                            r#type: "button",
                            class: "scormcraft-button",
                            onclick: {
                                let id = g.id.clone();
                                move |_| {
                                    ctl.try_again(&id);
                                    close();
                                }
                            },
                            {tr("Try again")}
                        }
                    } else {
                        button {
                            r#type: "button",
                            class: "scormcraft-button",
                            onclick: move |_| {
                                close();
                                ctl.move_on();
                            },
                            {tr("Continue")}
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_answers_are_shuffled_the_same_way_each_time() {
        let pair = |n: usize| -> MatchPair {
            serde_json::from_value(serde_json::json!({ "id": format!("{n:08x}-0000-4000-8000-000000000000"), "prompt": { "en": "a" }, "match": { "en": "b" } })).unwrap()
        };
        for len in 2..12 {
            let pairs: Vec<MatchPair> = (0..len).map(pair).collect();
            let order = |p: &[MatchPair]| shuffled(p, |p| &p.id).into_iter().map(|p| p.id.clone()).collect::<Vec<_>>();
            let once = order(&pairs);
            assert_eq!(once, order(&pairs));
            assert_ne!(once, pairs.iter().map(|p| p.id.clone()).collect::<Vec<_>>(), "{len} answers in the order of the prompts");
            assert_eq!(once.iter().collect::<std::collections::BTreeSet<_>>().len(), len);
        }
        assert!(shuffled(&[], |p: &MatchPair| &p.id).is_empty());
    }

    #[test]
    fn steps_are_read_by_position_past_the_ninth() {
        let id = |n: usize| format!("{n:08x}-0000-4000-8000-000000000000");
        let placed: Placed = (0..12).map(|n| (id(11 - n), n.to_string())).collect();
        let want: Vec<String> = (0..12).map(|n| id(11 - n)).collect();
        assert_eq!(in_order(&placed).iter().map(|i| i.to_string()).collect::<Vec<_>>(), want);
    }
}
