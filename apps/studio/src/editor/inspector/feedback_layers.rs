//! Feedback that is a layer of the slide: which layer each verdict shows,
//! and a first layer to start from, in the course's colours and language.

use dioxus::prelude::*;
use scormcraft_core::schema::{AnswerChoice, Course, LocalizedString, Question, QuestionFeedback, QuestionKind, Slide, SlideKind, SlideLayer, Trigger};
use scormcraft_core::Id;
use scormcraft_i18n::{lookup_player, Lang};
use serde_json::json;

use super::super::layers::new_layer;
use super::super::triggers::{Opt, Select};
use super::super::{actions, Doc};
use super::slide::patch_question;
use crate::i18n::tr;
use crate::trf;

/// The list's entry that makes a layer.
const NEW: &str = "new";

/// What a question's feedback can be about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Verdict {
    Right,
    TryAgain,
    Wrong,
    /// Picking the choice at this place in the list.
    Choice(usize),
}

impl Verdict {
    const ALL: [Verdict; 3] = [Verdict::Right, Verdict::TryAgain, Verdict::Wrong];

    fn layer(self, q: &Question) -> Option<Id> {
        let f = q.base.feedback.as_ref();
        match self {
            Verdict::Right => f?.correct_layer.clone(),
            Verdict::TryAgain => f?.try_again_layer.clone(),
            Verdict::Wrong => f?.incorrect_layer.clone(),
            Verdict::Choice(i) => choices(q).get(i)?.feedback_layer.clone(),
        }
    }

    fn label(self, q: &Question, locale: &str) -> String {
        match self {
            Verdict::Right => tr("After a right answer, show").to_owned(),
            Verdict::TryAgain => tr("After a wrong answer with tries left, show").to_owned(),
            Verdict::Wrong => tr("After the last wrong answer, show").to_owned(),
            Verdict::Choice(i) => trf!("When they pick “{answer}”, show", answer = choice_text(q, i, locale)),
        }
    }

    fn layer_name(self, q: &Question, locale: &str) -> String {
        match self {
            Verdict::Right => tr("Correct").to_owned(),
            Verdict::TryAgain => tr("Try again").to_owned(),
            Verdict::Wrong => tr("Incorrect").to_owned(),
            Verdict::Choice(i) => {
                let verdict = if self.is_right(q) { tr("Correct") } else { tr("Incorrect") };
                format!("{verdict}: {}", choice_text(q, i, locale))
            }
        }
    }

    fn is_right(self, q: &Question) -> bool {
        match self {
            Verdict::Choice(i) => choices(q).get(i).is_some_and(|c| c.correct),
            v => v == Verdict::Right,
        }
    }

    /// What the author already wrote for this: the most particular words.
    fn written(self, q: &Question) -> Option<&LocalizedString> {
        let own = if let Verdict::Choice(i) = self { choices(q).get(i).and_then(|c| c.feedback.as_ref()) } else { None };
        own.or_else(|| q.base.feedback.as_ref().and_then(|f| if self.is_right(q) { f.correct.as_ref() } else { f.incorrect.as_ref() }))
    }

    /// Its heading, its words and its button's label, as the player says them.
    /// No words after the last try: the player's speak of the marked answer,
    /// which the layer covers.
    fn words(self, q: &Question) -> [&'static str; 3] {
        match self {
            _ if self.is_right(q) => ["Correct", "That's right.", "Continue"],
            Verdict::TryAgain => ["Not quite", "That isn't right. Take another look and try again.", "Try again"],
            _ => ["Not quite", "", "Continue"],
        }
    }
}

fn choices(q: &Question) -> &[AnswerChoice] {
    match &q.kind {
        QuestionKind::MultipleChoice { choices, .. } => choices,
        _ => &[],
    }
}

/// A choice's words, short enough for a label.
fn choice_text(q: &Question, i: usize, locale: &str) -> String {
    let text = choices(q).get(i).and_then(|c| c.text.get(locale)).unwrap_or_default().trim();
    if text.chars().count() > 40 {
        return format!("{}\u{2026}", text.chars().take(39).collect::<String>().trim_end());
    }
    text.to_owned()
}

fn set_layer(q: &mut Question, verdict: Verdict, layer: Option<Id>) {
    if let Verdict::Choice(i) = verdict {
        if let QuestionKind::MultipleChoice { choices, .. } = &mut q.kind {
            if let Some(c) = choices.get_mut(i) {
                c.feedback_layer = layer;
            }
        }
        return;
    }
    let mut f = q.base.feedback.take().unwrap_or_default();
    match verdict {
        Verdict::Right => f.correct_layer = layer,
        Verdict::TryAgain => f.try_again_layer = layer,
        _ => f.incorrect_layer = layer,
    }
    q.base.feedback = (*f != QuestionFeedback::default()).then_some(f);
}

/// A card in the middle of the slide with a heading, the question's own
/// words for this verdict (or the player's), and a button that closes it.
fn starter(course: &Course, slide: &Slide, question: &Question, verdict: Verdict) -> (SlideLayer, Trigger) {
    let locale = course.metadata.language.as_str();
    let lang = Lang::nearest(locale).unwrap_or(Lang::En);
    let [title, body, button] = verdict.words(question).map(|w| if w.is_empty() { w } else { lookup_player(lang, w) });
    let body = verdict.written(question).and_then(|t| t.get(locale)).filter(|t| !t.trim().is_empty()).unwrap_or(body);
    let body = body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let stage = course.stage_size;
    let (w, h) = ((f64::from(stage.width) * 0.6).min(720.0).round(), (f64::from(stage.height) * 0.6).min(320.0).round());
    let (x, y) = (((f64::from(stage.width) - w) / 2.0).round(), ((f64::from(stage.height) - h) / 2.0).round());
    let (pad, close) = (32.0, Id::new());
    let text = |top: f64, height: f64, html: String, size: f64, weight: &str, color: &str| {
        json!({ "id": Id::new(), "type": "text", "content": { locale: html }, "position": { "x": x + pad, "y": y + top }, "size": { "width": w - 2.0 * pad, "height": height },
            "style": { "fontSize": size, "fontWeight": weight, "color": color } })
    };
    let blocks = json!([
        { "id": Id::new(), "type": "shape", "shape": "rectangle", "position": { "x": x, "y": y }, "size": { "width": w, "height": h }, "fill": "var(--pd-surface)", "border": { "width": 0, "radius": 12 } },
        text(pad, 48.0, format!("<p>{title}</p>"), 32.0, "700", "var(--pd-text)"),
        text(pad + 60.0, h - 2.0 * pad - 60.0 - 64.0, format!("<p>{body}</p>"), 20.0, "400", "var(--pd-text)"),
        { "id": close, "type": "button", "label": { locale: button }, "position": { "x": x + w - pad - 180.0, "y": y + h - pad - 48.0 }, "size": { "width": 180, "height": 48 } },
    ]);
    let mut layer = new_layer(slide);
    layer.name = verdict.layer_name(question, locale);
    layer.blocks = serde_json::from_value(blocks).expect("a valid layer");
    if body.is_empty() {
        layer.blocks.remove(2);
    }
    layer.prevent_base_interaction = true;
    layer.hide_other_layers = true;
    let trigger = json!({ "id": Id::with_prefix("trigger"), "event": { "type": "click", "targetId": close }, "actions": [{ "type": "hideLayer", "layerId": layer.id }] });
    (layer, serde_json::from_value(trigger).expect("a valid trigger"))
}

/// Give the slide's question a new layer for `verdict`.
fn add_starter(course: &Course, slide: &mut Slide, verdict: Verdict) -> Option<Id> {
    let SlideKind::Quiz { question } = &slide.kind else { return None };
    let (layer, trigger) = starter(course, slide, question, verdict);
    let id = layer.id.clone();
    slide.base.layers.push(layer);
    slide.base.triggers.push(trigger);
    if let SlideKind::Quiz { question } = &mut slide.kind {
        set_layer(question, verdict, Some(id.clone()));
    }
    Some(id)
}

/// Pick between the player's message and a layer, for each verdict.
#[component]
pub(super) fn FeedbackLayers(slide: Slide, question: Question) -> Element {
    let doc = use_context::<Doc>();
    let locale = doc.course.read().metadata.language.to_string();
    let mut options = vec![Opt::new("", tr("The player's message"))];
    options.extend(slide.base.layers.iter().map(|l| Opt::new(l.id.clone(), l.name.clone())));
    options.push(Opt::new(NEW, tr("A new layer\u{2026}")));
    let mut per_answer = options.clone();
    per_answer[0] = Opt::new("", tr("Nothing of its own"));
    let of_answers = (0..choices(&question).len()).map(Verdict::Choice);
    let any = question.feedback_layers().next().is_some();
    rsx! {
        for verdict in Verdict::ALL.into_iter().chain(of_answers) {
            Select {
                key: "{verdict:?}",
                label: verdict.label(&question, &locale),
                wide: true,
                value: verdict.layer(&question).map(|l| l.to_string()).unwrap_or_default(),
                options: if matches!(verdict, Verdict::Choice(_)) { per_answer.clone() } else { options.clone() },
                on_change: {
                    let slide = slide.clone();
                    move |v: String| {
                        if v == NEW {
                            let course = doc.course.peek().clone();
                            let mut made = None;
                            actions::patch_slide(doc, "question.feedback.layer", |s| made = add_starter(&course, s, verdict));
                            doc.seal();
                            doc.edit_layer(made);
                        } else {
                            patch_question(doc, &slide, "question.feedback.layer", |q| set_layer(q, verdict, Id::try_from(v).ok()));
                            doc.seal();
                        }
                    }
                },
            }
        }
        if any {
            p { class: "studio-muted", {tr("When the learner closes the layer, the player goes on: to another try, or to the next slide. A button on it can also go somewhere itself.")} }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u32) -> String {
        format!("{n:08x}-0000-4000-8000-000000000000")
    }

    #[test]
    fn a_new_feedback_layer_is_valid_and_closes() {
        let mut course: Course = serde_json::from_value(json!({ "id": id(1), "metadata": { "title": { "es": "T" }, "language": "es", "supportedLocales": ["es"] }, "scenes": [{ "id": id(2), "name": "S", "slides": [{
            "id": id(3), "name": "Q", "type": "quiz", "question": { "id": id(4), "type": "true-false", "prompt": { "es": "?" }, "correctAnswer": true,
                "feedback": { "correct": { "es": "2 < 3" } } } }] }] }))
        .unwrap();
        let mut slide = course.slides().next().unwrap().clone();
        for v in Verdict::ALL {
            add_starter(&course, &mut slide, v).unwrap();
        }
        let SlideKind::Quiz { question } = &slide.kind else { panic!() };
        let f = question.base.feedback.as_ref().unwrap();
        assert_eq!(f.layers().count(), 3);
        let right = slide.base.layers.iter().find(|l| Some(&l.id) == f.correct_layer.as_ref()).unwrap();
        let json = serde_json::to_string(&right.blocks).unwrap();
        assert!(json.contains("2 &lt; 3") && json.contains("Continuar"), "the question's words, in the course's language: {json}");
        course.scenes[0].slides[0] = slide;
        scormcraft_core::Validate::check(&course).unwrap();

        let mut q = match &course.slides().next().unwrap().kind {
            SlideKind::Quiz { question } => question.clone(),
            _ => panic!(),
        };
        Verdict::ALL.into_iter().for_each(|v| set_layer(&mut q, v, None));
        assert!(q.base.feedback.as_ref().unwrap().correct.is_some(), "the message stays");
    }

    #[test]
    fn one_answer_can_have_a_layer_of_its_own() {
        let course: Course = serde_json::from_value(json!({ "id": id(1), "metadata": { "title": { "en": "T" } }, "scenes": [{ "id": id(2), "name": "S", "slides": [{
            "id": id(3), "name": "Q", "type": "quiz", "question": { "id": id(4), "type": "multiple-choice", "prompt": { "en": "?" },
                "choices": [{ "id": id(5), "text": { "en": "Yes" }, "correct": true }, { "id": id(6), "text": { "en": "No" }, "feedback": { "en": "Not that one" } }] } }] }] }))
        .unwrap();
        let mut slide = course.slides().next().unwrap().clone();
        let made = add_starter(&course, &mut slide, Verdict::Choice(1)).unwrap();
        let SlideKind::Quiz { question } = &mut slide.kind else { panic!() };
        assert_eq!(Verdict::Choice(1).layer(question), Some(made));
        assert_eq!(Verdict::Choice(0).layer(question), None);
        let layer = &slide.base.layers[0];
        assert_eq!(layer.name, "Incorrect: No");
        assert!(serde_json::to_string(&layer.blocks).unwrap().contains("Not that one"));
        set_layer(question, Verdict::Choice(1), None);
        assert_eq!(question.feedback_layers().count(), 0);
    }
}
