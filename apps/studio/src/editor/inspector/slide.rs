//! Properties shown when nothing is selected: the current slide, its
//! question if it is a quiz slide, and the course settings.

use dioxus::prelude::*;
use scormcraft_core::schema::{AcceptedAnswer, AnswerChoice, Background, DragItem, DropZone, MatchPair, Localized, NavigationMode, VideoGuard, Question, QuestionKind, Remediation, ScoringConfig, ScoringMode, SequenceStep, Slide, SlideKind};
use scormcraft_core::schema::{BackgroundLayer, BackgroundStack, Fill, GradientStop, ImageFit, LayerCommon, StackMode};
use scormcraft_core::schema::{Block, BlockA11y};
use scormcraft_core::{Color, Id, MediaSrc};
use scormcraft_edit::Op;

use super::asset_picker::AssetPicker;
use super::super::Doc;
use super::fields::{set_text, Check, ColorField, NumberField, TextField};
use crate::i18n::{mark, tr};
use crate::trf;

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
pub(super) fn patch_question(doc: Doc, slide: &Slide, field: &str, f: impl FnOnce(&mut Question)) {
    patch_slide(doc, slide, field, |x| {
        if let SlideKind::Quiz { question } = &mut x.kind {
            f(question)
        }
    })
}

/// An `on_change` handler that patches `slide`'s question with `set`.
pub(super) fn question_setter<T: 'static>(doc: Doc, slide: &Slide, field: &'static str, set: impl Fn(&mut Question, T) + 'static) -> impl FnMut(T) + 'static {
    let slide = slide.clone();
    move |v: T| patch_question(doc, &slide, field, |q| set(q, v))
}

#[component]
pub(super) fn SlidePanel(slide: Slide) -> Element {
    let doc = use_context::<Doc>();
    let done = move |_| doc.seal();
    let locale = doc.course.read().metadata.language.to_string();
    rsx! {
        h2 { class: "studio-panel-title", {tr("Slide")} }
        section { class: "studio-section",
            TextField {
                label: tr("Name"),
                value: slide.base.name.clone(),
                on_change: { let s = slide.clone(); move |v: String| if !v.trim().is_empty() { patch_slide(doc, &s, "name", |x| x.base.name = v.trim().to_owned()) } },
                on_done: done,
            }
            TextField {
                label: tr("Notes"),
                value: slide.base.notes.clone().unwrap_or_default(),
                multiline: true,
                on_change: { let s = slide.clone(); move |v: String| patch_slide(doc, &s, "notes", |x| x.base.notes = (!v.is_empty()).then_some(v)) },
                on_done: done,
            }
            ColorField {
                label: tr("Background"),
                value: slide.base.background.as_ref().and_then(|b| b.color.clone()),
                on_change: { let s = slide.clone(); move |c: Option<Color>| patch_slide(doc, &s, "background.color", |x| x.base.background.get_or_insert_with(Background::default).color = c) },
                on_done: done,
            }
            Check {
                label: tr("Show in menu"),
                value: slide.base.show_in_menu,
                on_change: { let s = slide.clone(); move |v| patch_slide(doc, &s, "showInMenu", |x| x.base.show_in_menu = v) },
            }
        }
        BackgroundLayers { slide: slide.clone() }
        if slide.base.blocks.len() >= 2 {
            FocusOrder { slide: slide.clone() }
        }
        if let SlideKind::QuizPool { pool_id } = &slide.kind {
            super::super::pools::PoolPanel { slide: slide.clone(), pool_id: pool_id.clone() }
        }
        if let SlideKind::Quiz { question } = &slide.kind {
            QuestionPanel { slide: slide.clone(), question_kind: question.kind.clone(), prompt: question.base.prompt.get(&locale).unwrap_or_default().to_owned(), points: question.base.points, locale }
        }
    }
}

/// Question points bound, as `scormcraft-core` validates it.
pub(super) const MAX_POINTS: f64 = 10_000.0;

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
            h3 { {tr("Question")} }
            TextField {
                label: tr("Prompt"),
                value: prompt,
                multiline: true,
                on_change: question_setter(doc, &slide, "question.prompt", move |q, v: String| set_text(&mut q.base.prompt, &loc, v)),
                on_done: done,
            }
            NumberField {
                label: tr("Points"),
                value: points,
                on_change: question_setter(doc, &slide, "question.points", |q, v: f64| q.base.points = v.clamp(0.0, MAX_POINTS)),
                on_done: done,
            }
            label { class: "studio-field wide",
                span { {tr("Review slide when wrong")} }
                select {
                    title: tr("A learner who answers wrong can go to this slide from the feedback, whatever the course's navigation rules, and a button takes them back to the question"),
                    onchange: question_setter(doc, &slide, "question.remediation", |q, e: FormEvent| {
                        q.base.remediation = Id::try_from(e.value()).ok().map(|slide_id| Remediation { slide_id });
                    }),
                    option { value: "", selected: remediation.is_none(), {tr("None")} }
                    for (id, name) in others {
                        option { key: "{id}", value: "{id}", selected: remediation.as_ref() == Some(&id), "{name}" }
                    }
                }
            }
            match question_kind {
                QuestionKind::MultipleChoice { choices, allow_multiple } => rsx! {
                    ChoicesEditor { slide: slide.clone(), choices, allow_multiple, locale: locale.clone() }
                },
                QuestionKind::TrueFalse { correct_answer } => rsx! {
                    Check {
                        label: tr("The answer is true"),
                        value: correct_answer,
                        on_change: question_setter(doc, &slide, "question.correctAnswer", |q, v: bool| if let QuestionKind::TrueFalse { correct_answer } = &mut q.kind { *correct_answer = v }),
                    }
                },
                QuestionKind::Matching { pairs } => rsx! {
                    PairsEditor { slide: slide.clone(), pairs, locale: locale.clone() }
                },
                QuestionKind::FillInBlank { accepted_answers, case_sensitive } => rsx! {
                    AnswersEditor { slide: slide.clone(), answers: accepted_answers, case_sensitive }
                },
                QuestionKind::DragDrop { items, zones } => rsx! {
                    DragDropEditor { slide: slide.clone(), items, zones, locale: locale.clone() }
                },
                QuestionKind::Sequence { steps } => rsx! {
                    StepsEditor { slide: slide.clone(), steps, locale: locale.clone() }
                },
            }
            if let SlideKind::Quiz { question } = slide.kind.clone() {
                super::question_settings::QuestionSettings { slide: slide.clone(), question, locale }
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

/// Multiple-choice answers bounds, as `scormcraft-core` validates them.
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
            label: tr("Allow more than one answer"),
            value: allow_multiple,
            on_change: question_setter(doc, &slide, "question.allowMultiple", |q, v: bool| if let QuestionKind::MultipleChoice { allow_multiple, .. } = &mut q.kind { *allow_multiple = v }),
        }
        ol { class: "studio-choices",
            for (i, c) in choices.iter().enumerate() {
                li { key: "{c.id}",
                    input {
                        r#type: "checkbox",
                        "aria-label": tr("Correct"),
                        checked: c.correct,
                        onchange: question_setter(doc, &slide, "question.choices.correct", move |q, e: FormEvent| if let Some(cs) = choices_of(q) { cs[i].correct = e.checked() }),
                    }
                    input {
                        r#type: "text",
                        "aria-label": trf!("Choice {n}", n = i + 1),
                        value: "{c.text.get(&locale).unwrap_or_default()}",
                        oninput: { let s = slide.clone(); let loc = locale.clone(); move |e: FormEvent| patch_question(doc, &s, &format!("question.choices.{i}.text"), |q| if let Some(cs) = choices_of(q) { set_text(&mut cs[i].text, &loc, e.value()) }) },
                        onblur: move |_| doc.seal(),
                        onkeydown: move |e| e.stop_propagation(),
                    }
                    button {
                        r#type: "button",
                        "aria-label": tr("Remove choice"),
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
                cs.push(AnswerChoice { id: Id::new(), text: Localized::single(&loc, "New choice"), correct: false, feedback: None, feedback_layer: None })
            }) },
            {tr("+ Choice")}
        }
    }
}

/// Question part bounds, as `scormcraft-core` validates them.
const MIN_PAIRS: usize = 2;
const MAX_PAIRS: usize = 50;
const MIN_STEPS: usize = 2;
const MAX_STEPS: usize = 50;
const MAX_ANSWERS: usize = 50;
const MAX_ITEMS: usize = 50;
const MAX_ZONES: usize = 20;

fn pairs_of(q: &mut Question) -> Option<&mut Vec<MatchPair>> {
    match &mut q.kind {
        QuestionKind::Matching { pairs } => Some(pairs),
        _ => None,
    }
}

fn answers_of(q: &mut Question) -> Option<&mut Vec<AcceptedAnswer>> {
    match &mut q.kind {
        QuestionKind::FillInBlank { accepted_answers, .. } => Some(accepted_answers),
        _ => None,
    }
}

fn drag_drop_of(q: &mut Question) -> Option<(&mut Vec<DragItem>, &mut Vec<DropZone>)> {
    match &mut q.kind {
        QuestionKind::DragDrop { items, zones } => Some((items, zones)),
        _ => None,
    }
}

fn steps_of(q: &mut Question) -> Option<&mut Vec<SequenceStep>> {
    match &mut q.kind {
        QuestionKind::Sequence { steps } => Some(steps),
        _ => None,
    }
}

/// A one-line text input for a part of a question, its own undo step per
/// field.
#[component]
fn PartText(label: String, value: String, on_input: EventHandler<String>) -> Element {
    let doc = use_context::<Doc>();
    rsx! {
        input {
            r#type: "text",
            "aria-label": "{label}",
            value: "{value}",
            oninput: move |e: FormEvent| on_input.call(e.value()),
            onblur: move |_| doc.seal(),
            onkeydown: move |e| e.stop_propagation(),
        }
    }
}

/// A matching question's pairs: each prompt and the answer it goes with. The
/// player shuffles the answers.
#[component]
fn PairsEditor(slide: Slide, pairs: Vec<MatchPair>, locale: String) -> Element {
    let doc = use_context::<Doc>();
    rsx! {
        p { class: "studio-muted", {tr("Each term on the left and the answer it goes with. Learners see the answers shuffled.")} }
        ol { class: "studio-choices studio-pairs",
            for (i, p) in pairs.iter().enumerate() {
                li { key: "{p.id}",
                    PartText {
                        label: trf!("Term {n}", n = i + 1),
                        value: p.prompt.get(&locale).unwrap_or_default().to_owned(),
                        on_input: { let s = slide.clone(); let loc = locale.clone(); move |v: String| patch_question(doc, &s, &format!("question.pairs.{i}.prompt"), |q| if let Some(ps) = pairs_of(q) { set_text(&mut ps[i].prompt, &loc, v) }) },
                    }
                    span { class: "studio-muted", "→" }
                    PartText {
                        label: trf!("Match {n}", n = i + 1),
                        value: p.matches.get(&locale).unwrap_or_default().to_owned(),
                        on_input: { let s = slide.clone(); let loc = locale.clone(); move |v: String| patch_question(doc, &s, &format!("question.pairs.{i}.match"), |q| if let Some(ps) = pairs_of(q) { set_text(&mut ps[i].matches, &loc, v) }) },
                    }
                    button {
                        r#type: "button",
                        "aria-label": trf!("Remove pair {n}", n = i + 1),
                        disabled: pairs.len() <= MIN_PAIRS,
                        onclick: question_setter(doc, &slide, "question.pairs.remove", move |q, _: MouseEvent| if let Some(ps) = pairs_of(q) { ps.remove(i); }),
                        "✕"
                    }
                }
            }
        }
        button {
            r#type: "button",
            class: "studio-button small ghost",
            disabled: pairs.len() >= MAX_PAIRS,
            onclick: { let loc = locale.clone(); question_setter(doc, &slide, "question.pairs.add", move |q, _: MouseEvent| if let Some(ps) = pairs_of(q) {
                ps.push(MatchPair { id: Id::new(), prompt: Localized::single(&loc, "New term"), matches: Localized::single(&loc, "Its match"), feedback: None })
            }) },
            {tr("+ Pair")}
        }
    }
}

/// A sequence question's steps, in the right order. The player shuffles them.
#[component]
fn StepsEditor(slide: Slide, steps: Vec<SequenceStep>, locale: String) -> Element {
    let doc = use_context::<Doc>();
    let last = steps.len().saturating_sub(1);
    rsx! {
        p { class: "studio-muted", {tr("The steps in the right order. Learners see them shuffled.")} }
        ol { class: "studio-choices",
            for (i, s) in steps.iter().enumerate() {
                li { key: "{s.id}",
                    PartText {
                        label: trf!("Step {n}", n = i + 1),
                        value: s.text.get(&locale).unwrap_or_default().to_owned(),
                        on_input: { let s = slide.clone(); let loc = locale.clone(); move |v: String| patch_question(doc, &s, &format!("question.steps.{i}"), |q| if let Some(xs) = steps_of(q) { set_text(&mut xs[i].text, &loc, v) }) },
                    }
                    button {
                        r#type: "button",
                        "aria-label": trf!("Move step {n} up", n = i + 1),
                        disabled: i == 0,
                        onclick: question_setter(doc, &slide, "question.steps.move", move |q, _: MouseEvent| if let Some(xs) = steps_of(q) { xs.swap(i, i - 1); }),
                        "↑"
                    }
                    button {
                        r#type: "button",
                        "aria-label": trf!("Move step {n} down", n = i + 1),
                        disabled: i == last,
                        onclick: question_setter(doc, &slide, "question.steps.move", move |q, _: MouseEvent| if let Some(xs) = steps_of(q) { xs.swap(i, i + 1); }),
                        "↓"
                    }
                    button {
                        r#type: "button",
                        "aria-label": trf!("Remove step {n}", n = i + 1),
                        disabled: steps.len() <= MIN_STEPS,
                        onclick: question_setter(doc, &slide, "question.steps.remove", move |q, _: MouseEvent| if let Some(xs) = steps_of(q) { xs.remove(i); }),
                        "✕"
                    }
                }
            }
        }
        button {
            r#type: "button",
            class: "studio-button small ghost",
            disabled: steps.len() >= MAX_STEPS,
            onclick: { let loc = locale.clone(); question_setter(doc, &slide, "question.steps.add", move |q, _: MouseEvent| if let Some(xs) = steps_of(q) {
                xs.push(SequenceStep { id: Id::new(), text: Localized::single(&loc, "New step") })
            }) },
            {tr("+ Step")}
        }
    }
}

/// A fill-in-the-blank question's accepted answers.
#[component]
fn AnswersEditor(slide: Slide, answers: Vec<AcceptedAnswer>, case_sensitive: bool) -> Element {
    let doc = use_context::<Doc>();
    rsx! {
        p { class: "studio-muted", {tr("Any of these answers is right. Spaces at either end don't count.")} }
        Check {
            label: tr("Capitals must match"),
            value: case_sensitive,
            on_change: question_setter(doc, &slide, "question.caseSensitive", |q, v: bool| if let QuestionKind::FillInBlank { case_sensitive, .. } = &mut q.kind { *case_sensitive = v }),
        }
        ol { class: "studio-choices",
            for (i, a) in answers.iter().enumerate() {
                li { key: "{i}",
                    PartText {
                        label: trf!("Accepted answer {n}", n = i + 1),
                        value: a.value.clone(),
                        on_input: { let s = slide.clone(); move |v: String| patch_question(doc, &s, &format!("question.acceptedAnswers.{i}"), |q| if let Some(xs) = answers_of(q) { xs[i].value = v }) },
                    }
                    button {
                        r#type: "button",
                        "aria-label": trf!("Remove answer {n}", n = i + 1),
                        disabled: answers.len() <= 1,
                        onclick: question_setter(doc, &slide, "question.acceptedAnswers.remove", move |q, _: MouseEvent| if let Some(xs) = answers_of(q) { xs.remove(i); }),
                        "✕"
                    }
                }
            }
        }
        button {
            r#type: "button",
            class: "studio-button small ghost",
            disabled: answers.len() >= MAX_ANSWERS,
            onclick: question_setter(doc, &slide, "question.acceptedAnswers.add", |q, _: MouseEvent| if let Some(xs) = answers_of(q) {
                xs.push(AcceptedAnswer { value: "another answer".into(), feedback: None })
            }),
            {tr("+ Answer")}
        }
    }
}

/// A drag-and-drop question: the zones, and the items with the zone each
/// belongs in.
#[component]
fn DragDropEditor(slide: Slide, items: Vec<DragItem>, zones: Vec<DropZone>, locale: String) -> Element {
    let doc = use_context::<Doc>();
    let zone_list: Vec<(String, String)> = zones.iter().map(|z| (z.id.clone(), z.label.get(&locale).unwrap_or(&z.id).to_owned())).collect();
    rsx! {
        h4 { class: "studio-subhead", {tr("Drop zones")} }
        ol { class: "studio-choices",
            for (i, z) in zones.iter().enumerate() {
                li { key: "{z.id}",
                    PartText {
                        label: trf!("Zone {n}", n = i + 1),
                        value: z.label.get(&locale).unwrap_or_default().to_owned(),
                        on_input: { let s = slide.clone(); let loc = locale.clone(); move |v: String| patch_question(doc, &s, &format!("question.zones.{i}"), |q| if let Some((_, zs)) = drag_drop_of(q) { set_text(&mut zs[i].label, &loc, v) }) },
                    }
                    button {
                        r#type: "button",
                        "aria-label": trf!("Remove zone {n}", n = i + 1),
                        disabled: zones.len() <= 1,
                        // Its items move to the first zone left.
                        onclick: question_setter(doc, &slide, "question.zones.remove", move |q, _: MouseEvent| if let Some((items, zs)) = drag_drop_of(q) {
                            let gone = zs.remove(i).id;
                            let first = zs[0].id.clone();
                            for item in items.iter_mut().filter(|it| it.zone == gone) {
                                item.zone = first.clone();
                            }
                        }),
                        "✕"
                    }
                }
            }
        }
        button {
            r#type: "button",
            class: "studio-button small ghost",
            disabled: zones.len() >= MAX_ZONES,
            onclick: { let loc = locale.clone(); question_setter(doc, &slide, "question.zones.add", move |q, _: MouseEvent| if let Some((_, zs)) = drag_drop_of(q) {
                let id = (1..).map(|n| format!("zone-{n}")).find(|id| zs.iter().all(|z| &z.id != id)).expect("a free id");
                zs.push(DropZone { id, label: Localized::single(&loc, "New zone"), feedback: None })
            }) },
            {tr("+ Zone")}
        }
        h4 { class: "studio-subhead", {tr("Items and where each goes")} }
        ol { class: "studio-choices",
            for (i, it) in items.iter().enumerate() {
                li { key: "{it.id}",
                    PartText {
                        label: trf!("Item {n}", n = i + 1),
                        value: it.label.get(&locale).unwrap_or_default().to_owned(),
                        on_input: { let s = slide.clone(); let loc = locale.clone(); move |v: String| patch_question(doc, &s, &format!("question.items.{i}"), |q| if let Some((its, _)) = drag_drop_of(q) { set_text(&mut its[i].label, &loc, v) }) },
                    }
                    select {
                        "aria-label": trf!("Zone for item {n}", n = i + 1),
                        onchange: question_setter(doc, &slide, "question.items.zone", move |q, e: FormEvent| if let Some((its, _)) = drag_drop_of(q) { its[i].zone = e.value() }),
                        for (id, name) in zone_list.clone() {
                            option { key: "{id}", value: "{id}", selected: it.zone == id, "{name}" }
                        }
                    }
                    button {
                        r#type: "button",
                        "aria-label": trf!("Remove item {n}", n = i + 1),
                        disabled: items.len() <= 1,
                        onclick: question_setter(doc, &slide, "question.items.remove", move |q, _: MouseEvent| if let Some((its, _)) = drag_drop_of(q) { its.remove(i); }),
                        "✕"
                    }
                }
            }
        }
        button {
            r#type: "button",
            class: "studio-button small ghost",
            disabled: items.len() >= MAX_ITEMS,
            onclick: { let loc = locale.clone(); question_setter(doc, &slide, "question.items.add", move |q, _: MouseEvent| if let Some((its, zs)) = drag_drop_of(q) {
                let zone = zs[0].id.clone();
                its.push(DragItem { id: Id::new(), label: Localized::single(&loc, "New item"), zone })
            }) },
            {tr("+ Item")}
        }
    }
}

const NAVIGATION_MODES: [(NavigationMode, &str, &str); 3] = [
    (NavigationMode::Linear, "linear", mark("Linear: finish each slide to move on")),
    (NavigationMode::Free, "free", mark("Free: go anywhere")),
    (NavigationMode::Locked, "locked", mark("Locked: revisit only")),
];

const VIDEO_GUARDS: [(VideoGuard, &str, &str); 3] = [
    (VideoGuard::Off, "off", mark("Video guard: off")),
    (VideoGuard::Mobile, "mobile", mark("Video guard: phones and tablets only")),
    (VideoGuard::Always, "always", mark("Video guard: always")),
];

/// Passing score bound, as `scormcraft-core` validates it.
const MAX_PASSING_SCORE: f64 = 100.0;

/// Course settings, collapsed under the slide's properties.
#[component]
pub(super) fn CoursePanel() -> Element {
    // Built once opened: checking the completion rules plays the course's start.
    let mut open = use_signal(|| false);
    rsx! {
        details { class: "studio-section", ontoggle: move |_| open.toggle(),
            summary { {tr("Course settings")} }
            if open() { CourseSettings {} }
        }
    }
}

/// The course's title, navigation mode, passing score and completion rules.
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
    let guard = navigation.video_guard;
    let navigation_guard = navigation.clone();
    let passing = scoring.passing_score;
    let graded = scoring.mode == ScoringMode::Graded;
    let scoring_mode = scoring.clone();
    let scoring_tries = scoring.clone();
    rsx! {
        div { class: "studio-section",
            TextField {
                label: tr("Title"),
                value: title,
                on_change: move |v: String| {
                    let mut m = meta.clone();
                    set_text(&mut m.title, &locale, v);
                    doc.edit(Op::SetMetadata { metadata: m }, Some("course:metadata.title"));
                },
                on_done: done,
            }
            CourseLanguage {}
            label { class: "studio-field wide",
                span { {tr("Navigation")} }
                select {
                    onchange: move |e: FormEvent| {
                        let mut n = navigation.clone();
                        n.mode = NAVIGATION_MODES.iter().find(|m| m.1 == e.value()).map_or(NavigationMode::Linear, |m| m.0);
                        doc.edit(Op::SetNavigation { navigation: n }, None);
                    },
                    for (m, v, l) in NAVIGATION_MODES {
                        option { key: "{v}", value: v, selected: mode == m, {tr(l)} }
                    }
                }
            }
            label { class: "studio-field wide",
                span { {tr("Video guard")} }
                select {
                    "aria-describedby": "studio-video-guard-help",
                    onchange: move |e: FormEvent| {
                        let mut n = navigation_guard.clone();
                        n.video_guard = VIDEO_GUARDS.iter().find(|g| g.1 == e.value()).map_or(VideoGuard::Off, |g| g.0);
                        doc.edit(Op::SetNavigation { navigation: n }, None);
                    },
                    for (g, v, l) in VIDEO_GUARDS {
                        option { key: "{v}", value: v, selected: guard == g, {tr(l)} }
                    }
                }
            }
            p { id: "studio-video-guard-help", class: "studio-muted", {tr("The learner cannot go on until the whole video length has passed, even when speeding the video up to 2x.")} }
            label { class: "studio-field wide",
                span { {tr("Questions are")} }
                select {
                    title: tr("Graded questions count toward the score the LMS gets; a knowledge check is practice and never fails the course"),
                    onchange: {
                        move |e: FormEvent| {
                            let mut s = scoring_mode.clone();
                            s.mode = if e.value() == "check" { ScoringMode::KnowledgeCheck } else { ScoringMode::Graded };
                            doc.edit(Op::SetScoring { scoring: s }, None);
                        }
                    },
                    option { value: "graded", selected: graded, {tr("Graded (reported to the LMS)")} }
                    option { value: "check", selected: !graded, {tr("Knowledge check (practice)")} }
                }
            }
            super::super::triggers::Select {
                label: tr("Tries per question"),
                wide: true,
                value: scoring_tries.max_attempts.to_string(),
                options: super::question_settings::tries_options(Some(scoring_tries.max_attempts)),
                on_change: move |v: String| {
                    let Ok(max_attempts) = v.parse() else { return };
                    doc.edit(Op::SetScoring { scoring: ScoringConfig { max_attempts, ..scoring_tries.clone() } }, None);
                    doc.seal();
                },
            }
            NumberField {
                label: tr("Passing score %"),
                value: passing,
                on_change: move |v: f64| {
                    let mut s = scoring.clone();
                    s.passing_score = v.clamp(0.0, MAX_PASSING_SCORE);
                    doc.edit(Op::SetScoring { scoring: s }, Some("course:scoring.passingScore"));
                },
                on_done: done,
            }
            super::completion::CompletionRules {}
        }
    }
}

/// The course's language: what the player's own words (Next, Submit,
/// Correct…) are shown in, and what the course says it is to the LMS.
/// Changing it moves the course's text to the new language, in one undoable
/// step; nothing is translated.
#[component]
fn CourseLanguage() -> Element {
    use crate::i18n::Lang;
    let doc = use_context::<Doc>();
    let current = doc.course.read().metadata.language.to_string();
    let known = scormcraft_player_ui::lang_for(&current);
    // A language the player has no words for yet still shows, as itself.
    let other = Lang::nearest(&current).is_none();
    rsx! {
        label { class: "studio-field wide",
            span { {tr("Language")} }
            select {
                title: tr("The language learners use. The player's buttons and messages follow it; your own text isn't translated."),
                onchange: move |e: FormEvent| {
                    let Some(l) = Lang::from_tag(&e.value()) else { return };
                    let Ok(key) = scormcraft_core::LocaleKey::try_from(l.tag()) else { return };
                    let moved = doc.course.read().with_language(key);
                    if let Some(c) = moved {
                        doc.edit(Op::ReplaceCourse { course: Box::new(c) }, None);
                    }
                },
                if other {
                    option { value: "{current}", selected: true, {trf!("Other ({code})", code = current)} }
                }
                for l in Lang::ALL {
                    option { key: "{l.tag()}", value: l.tag(), lang: l.tag(), selected: !other && l == known, {l.name()} }
                }
            }
        }
    }
}


/// The slide's top-level blocks in focus order: those with an explicit
/// `focus_order` first (ascending), then the rest in document order — the same
/// order the player tabs and reads them in (`render::components`).
fn blocks_in_focus_order(blocks: &[Block]) -> Vec<Id> {
    let mut v: Vec<&Block> = blocks.iter().collect();
    v.sort_by_key(|b| b.base.a11y.as_ref().and_then(|a| a.focus_order).unwrap_or(u32::MAX));
    v.into_iter().map(|b| b.id().clone()).collect()
}

/// Make `order` the explicit focus order: each block gets its position in it.
fn apply_focus_order(blocks: &mut [Block], order: &[Id]) {
    for b in blocks.iter_mut() {
        if let Some(pos) = order.iter().position(|id| id == b.id()) {
            b.base.a11y.get_or_insert_with(BlockA11y::default).focus_order = Some(pos as u32);
        }
    }
}

/// Drop every block's explicit focus order, back to document order.
fn clear_focus_order(blocks: &mut [Block]) {
    for b in blocks.iter_mut() {
        if let Some(a) = b.base.a11y.as_mut() {
            a.focus_order = None;
        }
    }
}

/// Whether any block carries an explicit focus order.
fn any_focus_order(blocks: &[Block]) -> bool {
    blocks.iter().any(|b| b.base.a11y.as_ref().is_some_and(|a| a.focus_order.is_some()))
}

fn block_label(b: &Block) -> String {
    match b.base.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => n.to_owned(),
        None => b.kind.type_name().to_owned(),
    }
}

/// A per-slide focus-order editor: list the slide's objects in the order a
/// keyboard and a screen reader move through them, and reorder them. Setting
/// an order here writes `focus_order` on each block, which the player honours.
#[component]
fn FocusOrder(slide: Slide) -> Element {
    let doc = use_context::<Doc>();
    let order = blocks_in_focus_order(&slide.base.blocks);
    let named: Vec<(Id, String)> = order
        .iter()
        .map(|id| (id.clone(), slide.base.blocks.iter().find(|b| b.id() == id).map(block_label).unwrap_or_default()))
        .collect();
    let last = named.len().saturating_sub(1);
    let customised = any_focus_order(&slide.base.blocks);
    rsx! {
        details { class: "studio-section",
            summary { {tr("Focus order")} }
            p { class: "studio-muted", {tr("The order the keyboard and screen readers move through this slide's objects.")} }
            ol { class: "studio-choices",
                for (i, (id, label)) in named.iter().enumerate() {
                    li { key: "{id}",
                        span { "{label}" }
                        button {
                            r#type: "button",
                            "aria-label": trf!("Move {name} earlier", name = label.clone()),
                            disabled: i == 0,
                            onclick: { let s = slide.clone(); let order = order.clone(); move |_: MouseEvent| {
                                let mut next = order.clone();
                                next.swap(i, i - 1);
                                patch_slide(doc, &s, "focusOrder", move |x| apply_focus_order(&mut x.base.blocks, &next));
                            } },
                            "↑"
                        }
                        button {
                            r#type: "button",
                            "aria-label": trf!("Move {name} later", name = label.clone()),
                            disabled: i == last,
                            onclick: { let s = slide.clone(); let order = order.clone(); move |_: MouseEvent| {
                                let mut next = order.clone();
                                next.swap(i, i + 1);
                                patch_slide(doc, &s, "focusOrder", move |x| apply_focus_order(&mut x.base.blocks, &next));
                            } },
                            "↓"
                        }
                    }
                }
            }
            if customised {
                button {
                    r#type: "button",
                    class: "studio-button small ghost",
                    onclick: { let s = slide.clone(); move |_: MouseEvent| { patch_slide(doc, &s, "focusOrder.clear", |x| clear_focus_order(&mut x.base.blocks)); doc.seal(); } },
                    {tr("Reset to default order")}
                }
            }
        }
    }
}

/// Background-layer cap, as `scormcraft-core` validates it (MAX_BG_LAYERS).
const MAX_LAYERS: usize = 10;

const LAYER_FITS: [(ImageFit, &str, &str); 4] = [
    (ImageFit::Cover, "cover", mark("Cover")),
    (ImageFit::Contain, "contain", mark("Contain")),
    (ImageFit::Fill, "fill", mark("Stretch")),
    (ImageFit::Tile, "tile", mark("Tile")),
];

/// The pattern presets the player draws (`scormcraft_render::patterns`), and
/// their names.
const PATTERNS: [(&str, &str); 5] =
    [("dots", mark("Dots")), ("grid", mark("Grid")), ("lines", mark("Lines")), ("diagonal", mark("Diagonal stripes")), ("checks", mark("Checks"))];
/// The decoration presets the player draws, and their names.
const DECORATIONS: [(&str, &str); 5] = [
    ("corner", mark("Corner circle")),
    ("rings", mark("Rings")),
    ("wedge", mark("Corner wedge")),
    ("band", mark("Side band")),
    ("glow", mark("Glow from the top")),
];

/// A quiet pattern to start from: light enough to read words over.
fn fresh_pattern() -> BackgroundLayer {
    BackgroundLayer::Pattern { preset: "dots".into(), color: Color::hex("#2b2b45"), scale: 1.0, rotation: 0.0, common: LayerCommon { opacity: 0.15, ..Default::default() } }
}

fn fresh_decoration() -> BackgroundLayer {
    BackgroundLayer::Decoration { preset: "corner".into(), color: Color::hex("#2b2b45"), position: None, size: None, common: LayerCommon { opacity: 0.15, ..Default::default() } }
}

/// Choose which preset the pattern or decoration layer `i` draws.
#[component]
fn PresetPicker(slide: Slide, index: usize, value: String, decoration: bool) -> Element {
    let doc = use_context::<Doc>();
    let options = if decoration { DECORATIONS } else { PATTERNS };
    let known = options.iter().any(|o| o.0 == value);
    rsx! {
        label { class: "studio-field wide",
            span { if decoration { {tr("Decoration")} } else { {tr("Pattern")} } }
            select {
                onchange: move |e: FormEvent| {
                    let Some(id) = options.iter().find(|o| o.0 == e.value()).map(|o| o.0) else { return };
                    patch_slide(doc, &slide, "backgroundStack.preset", |x| {
                        if let Some(BackgroundLayer::Pattern { preset, .. } | BackgroundLayer::Decoration { preset, .. }) = stack_of(x).layers.get_mut(index) {
                            *preset = id.to_owned();
                        }
                    });
                    doc.seal();
                },
                // One from another tool, which draws nothing here.
                if !known {
                    option { value: "{value}", selected: true, "{value}" }
                }
                for (id, name) in options {
                    option { key: "{id}", value: id, selected: id == value, {tr(name)} }
                }
            }
        }
    }
}

/// The slide's own background stack, created empty if it has none yet.
fn stack_of(s: &mut Slide) -> &mut BackgroundStack {
    s.base.background_stack.get_or_insert_with(BackgroundStack::default)
}

/// The common fields (opacity, blend, visible) shared by every layer kind.
fn layer_common(l: &mut BackgroundLayer) -> &mut LayerCommon {
    match l {
        BackgroundLayer::Color { common, .. }
        | BackgroundLayer::Gradient { common, .. }
        | BackgroundLayer::Image { common, .. }
        | BackgroundLayer::Pattern { common, .. }
        | BackgroundLayer::Decoration { common, .. } => common,
    }
}

fn common_ref(l: &BackgroundLayer) -> &LayerCommon {
    match l {
        BackgroundLayer::Color { common, .. }
        | BackgroundLayer::Gradient { common, .. }
        | BackgroundLayer::Image { common, .. }
        | BackgroundLayer::Pattern { common, .. }
        | BackgroundLayer::Decoration { common, .. } => common,
    }
}

/// A short label for a layer's kind, for the layer list.
fn layer_label(l: &BackgroundLayer) -> &'static str {
    match l {
        BackgroundLayer::Color { .. } => mark("Colour"),
        BackgroundLayer::Gradient { .. } => mark("Gradient"),
        BackgroundLayer::Image { .. } => mark("Picture"),
        BackgroundLayer::Pattern { .. } => mark("Pattern"),
        BackgroundLayer::Decoration { .. } => mark("Decoration"),
    }
}

/// A fresh two-stop linear gradient, light to dark.
fn fresh_gradient() -> Fill {
    Fill::LinearGradient {
        angle: 180.0,
        stops: vec![
            GradientStop { color: Color::hex("#ffffff"), offset: 0.0 },
            GradientStop { color: Color::hex("#2b2b45"), offset: 1.0 },
        ],
    }
}

/// Edit the gradient stops of the gradient layer at `i`, if that is what it is.
fn edit_layer_stops(x: &mut Slide, i: usize, f: impl FnOnce(&mut Vec<GradientStop>)) {
    if let Some(BackgroundLayer::Gradient { fill: Fill::LinearGradient { stops, .. } | Fill::RadialGradient { stops, .. } | Fill::ConicGradient { stops, .. }, .. }) = stack_of(x).layers.get_mut(i) {
        f(stops);
    }
}

/// Stacked background layers for the slide: colour, gradient, picture, pattern
/// and decoration layers painted back to front, which the player already
/// renders (`render::components`). Reorder, show or hide, set opacity, and add
/// or remove layers.
#[component]
fn BackgroundLayers(slide: Slide) -> Element {
    let doc = use_context::<Doc>();
    let done = move |_| doc.seal();
    let stack = slide.base.background_stack.clone().unwrap_or_default();
    let layers = stack.layers.clone();
    let last = layers.len().saturating_sub(1);
    let over = stack.mode == StackMode::Over;
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Background layers")} }
            p { class: "studio-muted", {tr("Extra paint over the slide's background, bottom layer first.")} }
            if !layers.is_empty() {
                Check {
                    label: tr("Paint over the theme background"),
                    value: over,
                    on_change: { let s = slide.clone(); move |v: bool| patch_slide(doc, &s, "backgroundStack.mode", move |x| stack_of(x).mode = if v { StackMode::Over } else { StackMode::Replace }) },
                }
            }
            ol { class: "studio-choices",
                for (i, layer) in layers.iter().enumerate() {
                    li { key: "{i}",
                        div { class: "studio-field",
                            strong { {tr(layer_label(layer))} }
                            Check {
                                label: tr("Show"),
                                value: common_ref(layer).visible,
                                on_change: { let s = slide.clone(); move |v: bool| patch_slide(doc, &s, "backgroundStack.visible", move |x| if let Some(l) = stack_of(x).layers.get_mut(i) { layer_common(l).visible = v }) },
                            }
                            button {
                                r#type: "button",
                                "aria-label": trf!("Move layer {n} up", n = i + 1),
                                disabled: i == 0,
                                onclick: { let s = slide.clone(); move |_: MouseEvent| patch_slide(doc, &s, "backgroundStack.move", move |x| stack_of(x).layers.swap(i, i - 1)) },
                                "↑"
                            }
                            button {
                                r#type: "button",
                                "aria-label": trf!("Move layer {n} down", n = i + 1),
                                disabled: i == last,
                                onclick: { let s = slide.clone(); move |_: MouseEvent| patch_slide(doc, &s, "backgroundStack.move", move |x| stack_of(x).layers.swap(i, i + 1)) },
                                "↓"
                            }
                            button {
                                r#type: "button",
                                "aria-label": trf!("Remove layer {n}", n = i + 1),
                                onclick: { let s = slide.clone(); move |_: MouseEvent| patch_slide(doc, &s, "backgroundStack.remove", move |x| {
                                    let empty = if let Some(st) = x.base.background_stack.as_mut() {
                                        if i < st.layers.len() { st.layers.remove(i); }
                                        st.layers.is_empty()
                                    } else { false };
                                    if empty { x.base.background_stack = None; }
                                }) },
                                "✕"
                            }
                        }
                        {match layer {
                            BackgroundLayer::Color { value, .. } => rsx! {
                                ColorField {
                                    label: tr("Colour"),
                                    value: Some(value.clone()),
                                    on_change: { let s = slide.clone(); move |c: Option<Color>| if let Some(c) = c { patch_slide(doc, &s, "backgroundStack.colour", move |x| if let Some(BackgroundLayer::Color { value, .. }) = stack_of(x).layers.get_mut(i) { *value = c }) } },
                                    on_done: done,
                                }
                            },
                            BackgroundLayer::Gradient { fill, .. } => {
                                let (start, end, angle, linear) = match fill {
                                    Fill::LinearGradient { angle, stops } => (stops.first().map(|s| s.color.clone()), stops.last().map(|s| s.color.clone()), *angle, true),
                                    Fill::RadialGradient { stops, .. } | Fill::ConicGradient { stops, .. } => (stops.first().map(|s| s.color.clone()), stops.last().map(|s| s.color.clone()), 0.0, false),
                                    Fill::Solid { color } => (Some(color.clone()), Some(color.clone()), 0.0, false),
                                    Fill::Image { .. } => (None, None, 0.0, false),
                                };
                                rsx! {
                                    ColorField {
                                        label: tr("Start colour"),
                                        value: start,
                                        on_change: { let s = slide.clone(); move |c: Option<Color>| if let Some(c) = c { patch_slide(doc, &s, "backgroundStack.start", move |x| edit_layer_stops(x, i, |st| if let Some(f) = st.first_mut() { f.color = c })) } },
                                        on_done: done,
                                    }
                                    ColorField {
                                        label: tr("End colour"),
                                        value: end,
                                        on_change: { let s = slide.clone(); move |c: Option<Color>| if let Some(c) = c { patch_slide(doc, &s, "backgroundStack.end", move |x| edit_layer_stops(x, i, |st| if let Some(f) = st.last_mut() { f.color = c })) } },
                                        on_done: done,
                                    }
                                    if linear {
                                        NumberField {
                                            label: tr("Angle (°)"),
                                            value: angle,
                                            step: Some(5.0),
                                            on_change: { let s = slide.clone(); move |v: f64| patch_slide(doc, &s, "backgroundStack.angle", move |x| if let Some(BackgroundLayer::Gradient { fill: Fill::LinearGradient { angle, .. }, .. }) = stack_of(x).layers.get_mut(i) { *angle = v.rem_euclid(360.0) }) },
                                            on_done: done,
                                        }
                                    }
                                }
                            },
                            BackgroundLayer::Image { src, fit, .. } => rsx! {
                                AssetPicker {
                                    value: src.clone(),
                                    accept: "image/*",
                                    on_pick: { let s = slide.clone(); move |p: MediaSrc| patch_slide(doc, &s, "backgroundStack.src", move |x| if let Some(BackgroundLayer::Image { src, .. }) = stack_of(x).layers.get_mut(i) { *src = p.to_string() }) },
                                }
                                label { class: "studio-field wide",
                                    span { {tr("Fit")} }
                                    select {
                                        onchange: { let s = slide.clone(); move |e: FormEvent| patch_slide(doc, &s, "backgroundStack.fit", move |x| if let Some(BackgroundLayer::Image { fit, .. }) = stack_of(x).layers.get_mut(i) { *fit = LAYER_FITS.iter().find(|f| f.1 == e.value()).map_or(ImageFit::Cover, |f| f.0) }) },
                                        for (f, v, l) in LAYER_FITS {
                                            option { key: "{v}", value: v, selected: *fit == f, {tr(l)} }
                                        }
                                    }
                                }
                            },
                            BackgroundLayer::Pattern { preset, color, scale, rotation, .. } => rsx! {
                                PresetPicker { slide: slide.clone(), index: i, value: preset.clone(), decoration: false }
                                ColorField {
                                    label: tr("Colour"),
                                    value: Some(color.clone()),
                                    on_change: { let s = slide.clone(); move |c: Option<Color>| if let Some(c) = c { patch_slide(doc, &s, "backgroundStack.patternColour", move |x| if let Some(BackgroundLayer::Pattern { color, .. }) = stack_of(x).layers.get_mut(i) { *color = c }) } },
                                    on_done: done,
                                }
                                NumberField {
                                    label: tr("Scale"),
                                    value: *scale,
                                    step: Some(0.1),
                                    on_change: { let s = slide.clone(); move |v: f64| patch_slide(doc, &s, "backgroundStack.patternScale", move |x| if let Some(BackgroundLayer::Pattern { scale, .. }) = stack_of(x).layers.get_mut(i) { *scale = v.clamp(0.1, 10.0) }) },
                                    on_done: done,
                                }
                                NumberField {
                                    label: tr("Angle (°)"),
                                    value: *rotation,
                                    step: Some(5.0),
                                    on_change: { let s = slide.clone(); move |v: f64| patch_slide(doc, &s, "backgroundStack.patternAngle", move |x| if let Some(BackgroundLayer::Pattern { rotation, .. }) = stack_of(x).layers.get_mut(i) { *rotation = v.rem_euclid(360.0) }) },
                                    on_done: done,
                                }
                            },
                            BackgroundLayer::Decoration { preset, color, .. } => rsx! {
                                PresetPicker { slide: slide.clone(), index: i, value: preset.clone(), decoration: true }
                                ColorField {
                                    label: tr("Colour"),
                                    value: Some(color.clone()),
                                    on_change: { let s = slide.clone(); move |c: Option<Color>| if let Some(c) = c { patch_slide(doc, &s, "backgroundStack.decorationColour", move |x| if let Some(BackgroundLayer::Decoration { color, .. }) = stack_of(x).layers.get_mut(i) { *color = c }) } },
                                    on_done: done,
                                }
                            },
                        }}
                        NumberField {
                            label: tr("Opacity"),
                            value: common_ref(layer).opacity,
                            step: Some(0.05),
                            on_change: { let s = slide.clone(); move |v: f64| patch_slide(doc, &s, "backgroundStack.opacity", move |x| if let Some(l) = stack_of(x).layers.get_mut(i) { layer_common(l).opacity = v.clamp(0.0, 1.0) }) },
                            on_done: done,
                        }
                    }
                }
            }
            div { class: "studio-field",
                button {
                    r#type: "button",
                    class: "studio-button small ghost",
                    disabled: layers.len() >= MAX_LAYERS,
                    onclick: { let s = slide.clone(); move |_: MouseEvent| patch_slide(doc, &s, "backgroundStack.add", |x| { let st = stack_of(x); if st.layers.len() < MAX_LAYERS { st.layers.push(BackgroundLayer::Color { value: Color::hex("#2b2b45"), common: LayerCommon::default() }) } }) },
                    {tr("+ Colour")}
                }
                button {
                    r#type: "button",
                    class: "studio-button small ghost",
                    disabled: layers.len() >= MAX_LAYERS,
                    onclick: { let s = slide.clone(); move |_: MouseEvent| patch_slide(doc, &s, "backgroundStack.add", |x| { let st = stack_of(x); if st.layers.len() < MAX_LAYERS { st.layers.push(BackgroundLayer::Gradient { fill: fresh_gradient(), common: LayerCommon::default() }) } }) },
                    {tr("+ Gradient")}
                }
                button {
                    r#type: "button",
                    class: "studio-button small ghost",
                    disabled: layers.len() >= MAX_LAYERS,
                    onclick: { let s = slide.clone(); move |_: MouseEvent| patch_slide(doc, &s, "backgroundStack.add", |x| { let st = stack_of(x); if st.layers.len() < MAX_LAYERS { st.layers.push(BackgroundLayer::Image { src: String::new(), fit: ImageFit::Cover, position: "center".into(), scale: 1.0, common: LayerCommon::default() }) } }) },
                    {tr("+ Picture")}
                }
                button {
                    r#type: "button",
                    class: "studio-button small ghost",
                    disabled: layers.len() >= MAX_LAYERS,
                    onclick: { let s = slide.clone(); move |_: MouseEvent| patch_slide(doc, &s, "backgroundStack.add", |x| { let st = stack_of(x); if st.layers.len() < MAX_LAYERS { st.layers.push(fresh_pattern()) } }) },
                    {tr("+ Pattern")}
                }
                button {
                    r#type: "button",
                    class: "studio-button small ghost",
                    disabled: layers.len() >= MAX_LAYERS,
                    onclick: { let s = slide.clone(); move |_: MouseEvent| patch_slide(doc, &s, "backgroundStack.add", |x| { let st = stack_of(x); if st.layers.len() < MAX_LAYERS { st.layers.push(fresh_decoration()) } }) },
                    {tr("+ Decoration")}
                }
            }
        }
    }
}

#[cfg(test)]
mod bg_layers_tests {
    use super::{common_ref, fresh_decoration, fresh_gradient, fresh_pattern, layer_common, layer_label, DECORATIONS, PATTERNS};
    use scormcraft_core::schema::{BackgroundLayer, Fill, LayerCommon};
    use scormcraft_core::Color;

    #[test]
    fn common_is_reachable_and_mutable_for_a_layer() {
        let mut l = BackgroundLayer::Color { value: Color::hex("#ffffff"), common: LayerCommon::default() };
        layer_common(&mut l).opacity = 0.5;
        assert_eq!(common_ref(&l).opacity, 0.5);
        assert_eq!(layer_label(&l), "Colour");
    }

    #[test]
    fn the_presets_offered_are_the_ones_the_player_draws() {
        use scormcraft_render::patterns;
        assert_eq!(PATTERNS.map(|p| p.0), patterns::PATTERNS);
        assert_eq!(DECORATIONS.map(|d| d.0), patterns::DECORATIONS);
        let BackgroundLayer::Pattern { preset, color, .. } = fresh_pattern() else { panic!() };
        assert!(patterns::pattern(&preset, &color, 1.0, 0.0).is_some());
        let BackgroundLayer::Decoration { preset, color, .. } = fresh_decoration() else { panic!() };
        assert!(patterns::decoration(&preset, &color, None, None).is_some());
    }

    #[test]
    fn a_fresh_gradient_is_a_two_stop_linear() {
        let Fill::LinearGradient { stops, angle } = fresh_gradient() else { panic!("expected a linear gradient") };
        assert_eq!(stops.len(), 2);
        assert_eq!(angle, 180.0);
    }
}

#[cfg(test)]
mod focus_order_tests {
    use super::{any_focus_order, apply_focus_order, blocks_in_focus_order, clear_focus_order};
    use scormcraft_core::schema::Block;

    fn blk(id: &str, order: Option<u32>) -> Block {
        let mut v = serde_json::json!({ "id": id, "type": "shape", "shape": "rectangle",
            "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } });
        if let Some(o) = order {
            v["a11y"] = serde_json::json!({ "focusOrder": o });
        }
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn explicit_order_sorts_first_then_document_order() {
        let (a, b, c) = ("00000001-0000-4000-8000-00000000000a", "00000001-0000-4000-8000-00000000000b", "00000001-0000-4000-8000-00000000000c");
        let blocks = vec![blk(a, None), blk(b, Some(1)), blk(c, None)];
        let order = blocks_in_focus_order(&blocks);
        let ids: Vec<&str> = order.iter().map(|id| id.as_str()).collect();
        assert_eq!(ids, vec![b, a, c]);
    }

    #[test]
    fn applying_an_order_sets_sequential_focus_order_then_clears() {
        let (a, b) = ("00000001-0000-4000-8000-00000000000a", "00000001-0000-4000-8000-00000000000b");
        let mut blocks = vec![blk(a, None), blk(b, None)];
        assert!(!any_focus_order(&blocks));
        let order = blocks_in_focus_order(&blocks); // a, b (both unset, document order)
        let mut flipped = order.clone();
        flipped.swap(0, 1); // b, a
        apply_focus_order(&mut blocks, &flipped);
        assert_eq!(blocks[0].base.a11y.as_ref().unwrap().focus_order, Some(1)); // a is now second
        assert_eq!(blocks[1].base.a11y.as_ref().unwrap().focus_order, Some(0)); // b is now first
        assert!(any_focus_order(&blocks));
        clear_focus_order(&mut blocks);
        assert!(!any_focus_order(&blocks));
    }
}
