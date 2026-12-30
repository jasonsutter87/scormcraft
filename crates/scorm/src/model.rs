//! Builders for the SCORMCraft course pieces the converters produce.
//!
//! Courses are assembled as JSON and decoded by `scormcraft-core`, so every
//! import goes through the same parsing and validation as a hand-edited
//! file. Blocks and questions are built as typed values first, which keeps
//! their shapes checked by the compiler.

use std::collections::BTreeMap;

use scormcraft_core::schema::{
    AcceptedAnswer, AnswerChoice, Block, BlockKind, ButtonAction, ButtonActionType, FontWeight, ImageBlockFit, Localized, MatchPair,
    PlacedBox, Position, Question, QuestionBase, QuestionFeedback, QuestionKind, QuestionPlacement, SequenceStep, Size, TextAlign, TextStyle, VerticalAlign,
};
use scormcraft_core::{Id, LocaleKey, MediaSrc};
use serde_json::{json, Value};

use crate::html::{CHARS_PER_LINE, GAP, LINE_H};

pub const STAGE_W: f64 = 1280.0;
pub const STAGE_H: f64 = 720.0;
pub const MARGIN: f64 = 80.0;
pub const CONTENT_W: f64 = STAGE_W - 2.0 * MARGIN;
/// Where the title block sits and how tall it is.
pub const TITLE_Y: f64 = 48.0;
pub const TITLE_H: f64 = 90.0;
/// First y available to body content below a title.
pub const BODY_Y: f64 = 160.0;
/// Content must end above this y.
pub const BODY_END: f64 = STAGE_H - 40.0;

pub const TITLE_FONT: f64 = 40.0;
pub const BODY_FONT: f64 = 22.0;

pub fn new_id(prefix: &str) -> String {
    Id::with_prefix(prefix).to_string()
}

/// A valid locale key for `raw` (`en_US` becomes `en-US`), or `en`.
pub fn locale_or_en(raw: &str) -> String {
    let fixed = raw.trim().replace('_', "-");
    LocaleKey::try_from(fixed.as_str()).map(|_| fixed).unwrap_or_else(|_| "en".into())
}

/// A localized string with one entry. `locale` must come from [`locale_or_en`].
pub fn loc<const MAX: usize>(locale: &str, text: impl Into<String>) -> Localized<MAX> {
    let map = LocaleKey::try_from(locale).map(|k| BTreeMap::from([(k, text.into())])).unwrap_or_default();
    Localized(map)
}

/// Truncate to at most `max` characters.
pub fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

// ---------------------------------------------------------------------------
// Blocks
// ---------------------------------------------------------------------------

fn at(x: f64, y: f64, w: f64, h: f64) -> (Position, Size) {
    (Position { x, y }, Size { width: w, height: h })
}

fn text_block(locale: &str, html: &str, font: f64, bold: bool, (pos, size): (Position, Size)) -> Block {
    let kind = BlockKind::Text { content: loc(locale, html), style: Default::default() };
    let mut b = Block::new(pos, size, kind);
    if let BlockKind::Text { style, .. } = &mut b.kind {
        style.font_size = font;
        style.color = scormcraft_core::Color::hex("#333333");
        if bold {
            style.font_weight = scormcraft_core::schema::FontWeight::W700;
        }
    }
    b
}

/// A slide title: a bold paragraph, as the editor's own layouts do.
pub fn title_block(locale: &str, title: &str) -> Block {
    let html = format!("<p>{}</p>", escape(&clip(title, 300)));
    text_block(locale, &html, TITLE_FONT, true, at(MARGIN, TITLE_Y, CONTENT_W, TITLE_H))
}

/// Body text of the given height at `y`. `html` must already be sanitised.
pub fn body_block(locale: &str, html: &str, y: f64, h: f64) -> Block {
    text_block(locale, html, BODY_FONT, false, at(MARGIN, y, CONTENT_W, h))
}

/// A centred title for a slide that is only a heading.
pub fn centered(mut b: Block) -> Block {
    if let BlockKind::Text { style, .. } = &mut b.kind {
        style.text_align = TextAlign::Center;
    }
    b
}

pub fn image_block(locale: &str, src: &str, alt: &str, y: f64, w: f64, h: f64) -> Option<Block> {
    let src = MediaSrc::try_from(src).ok()?;
    let kind = BlockKind::Image { src, alt: loc(locale, clip(alt, 1000)), fit: ImageBlockFit::Contain, filter: None, crop: None, panorama: None };
    Some(Block::new(Position { x: ((STAGE_W - w) / 2.0).round(), y }, Size { width: w, height: h }, kind))
}

pub enum MediaKind {
    Video,
    Audio,
}

pub fn media_block(kind: MediaKind, src: &str, y: f64, w: f64, h: f64) -> Option<Block> {
    let src = MediaSrc::try_from(src).ok()?;
    let kind = match kind {
        MediaKind::Video => BlockKind::Video { src, provider: Default::default(), autoplay: false, captions: None, chapters: Vec::new(), panorama: None },
        MediaKind::Audio => BlockKind::Audio { src, autoplay: false, voiceover: None, captions: None, show_on_canvas: Some(true) },
    };
    Some(Block::new(Position { x: ((STAGE_W - w) / 2.0).round(), y }, Size { width: w, height: h }, kind))
}

/// A full-width sandboxed HTML embed.
pub fn embed_block(html: &str, y: f64, h: f64) -> Block {
    Block::new(Position { x: 0.0, y }, Size { width: STAGE_W, height: h }, BlockKind::Embed { html: html.to_owned() })
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

// ---------------------------------------------------------------------------
// Quiz and tab slides
// ---------------------------------------------------------------------------

/// Width of a placed answer's box, and how many characters of text fit a line of it.
const ANSWER_W: f64 = 900.0;
const ANSWER_CHARS: usize = 70;
const ANSWER_GAP: f64 = 12.0;
const BUTTON_H: f64 = 48.0;
/// Tab buttons' row, and the y where a tab's content starts.
const TAB_H: f64 = 56.0;
pub const TAB_CONTENT_Y: f64 = BODY_Y + TAB_H + 2.0 * GAP;

fn lines(text: &str, per_line: usize) -> f64 {
    text.chars().count().div_ceil(per_line).max(1) as f64
}

/// A button. Colours are the importer's to set from the course theme, by `name`.
fn button(locale: &str, label: &str, name: &str, action: Option<ButtonAction>, (pos, size): (Position, Size)) -> Block {
    let style = TextStyle {
        font_family: "var(--pd-font-body)".into(),
        font_size: 18.0,
        font_weight: FontWeight::W700,
        text_align: TextAlign::Center,
        vertical_align: VerticalAlign::Center,
        color: scormcraft_core::Color::hex("#ffffff"),
        ..Default::default()
    };
    let mut b = Block::new(pos, size, BlockKind::Button { label: loc(locale, clip(label, 200)), style: Some(style), action });
    b.base.name = Some(name.into());
    b
}

fn submit_label(locale: &str) -> &'static str {
    match locale.split('-').next().unwrap_or("") {
        "it" => "Invia",
        "es" => "Enviar",
        "fr" => "Valider",
        "de" => "Absenden",
        _ => "Submit",
    }
}

/// A multiple-choice quiz slide that asks its question on the slide: the
/// title (if any) and the prompt as text blocks, each answer in a box under
/// them, and a Submit button. `None` when it would not fit the stage.
pub fn placed_quiz_slide(locale: &str, name: &str, title: Option<&str>, prompt: &str, answers: &[String], question: &Question) -> Option<Value> {
    let mut blocks = Vec::new();
    let mut y = TITLE_Y;
    if let Some(t) = title {
        blocks.push(title_block(locale, t));
        y = BODY_Y;
    }
    let h = lines(prompt, CHARS_PER_LINE) * LINE_H + GAP;
    blocks.push(body_block(locale, &format!("<p>{}</p>", escape(&clip(prompt, 4000))), y, h));
    y += h + GAP;
    let mut boxes = Vec::new();
    for a in answers {
        let h = (lines(a, ANSWER_CHARS) * LINE_H + 16.0).max(BUTTON_H);
        boxes.push(PlacedBox { position: Position { x: MARGIN, y }, size: Size { width: ANSWER_W, height: h } });
        y += h + ANSWER_GAP;
    }
    y += GAP - ANSWER_GAP;
    if y + BUTTON_H > BODY_END {
        return None;
    }
    let action = ButtonAction { kind: ButtonActionType::Submit, target: None };
    blocks.push(button(locale, submit_label(locale), "submit", Some(action), at(MARGIN, y, 180.0, BUTTON_H)));
    let style = TextStyle { font_family: "var(--pd-font-body)".into(), font_size: BODY_FONT, color: scormcraft_core::Color::hex("#333333"), ..Default::default() };
    let mut q = question.clone();
    q.base.placement = Some(Box::new(QuestionPlacement { choices: boxes, style: Some(style), accent: None }));
    let mut slide = quiz_slide(name, &q);
    slide["blocks"] = json!(blocks);
    Some(slide)
}

/// One tab: the button's label and the blocks its layer shows.
pub struct Tab {
    pub label: String,
    pub blocks: Vec<Block>,
}

/// A slide with a row of buttons, one per tab, and a layer per tab that a
/// click on its button shows (hiding the others); the first is shown at the
/// start. Each layer repeats the whole row of buttons with its own highlighted.
/// `None` when a label does not fit its button.
pub fn tabs_slide(locale: &str, name: &str, title: &str, tabs: Vec<Tab>) -> Option<Value> {
    let n = tabs.len() as f64;
    let w = ((CONTENT_W - (n - 1.0) * GAP) / n).floor();
    if tabs.iter().any(|t| t.label.chars().count() > 2 * ((w - 16.0) / 10.0) as usize) {
        return None;
    }
    let mut blocks = vec![title_block(locale, title)];
    let place = |i: usize| at(MARGIN + i as f64 * (w + GAP), BODY_Y, w, TAB_H);
    let labels: Vec<String> = tabs.iter().map(|t| t.label.clone()).collect();
    let layer_ids: Vec<String> = labels.iter().map(|_| new_id("layer")).collect();
    let (mut layers, mut triggers) = (Vec::new(), Vec::new());
    let mut click = |target: &Block, layer_id: &str| {
        triggers.push(json!({
            "id": new_id("trigger"),
            "event": { "type": "click", "targetId": target.id() },
            "actions": [{ "type": "showLayer", "layerId": layer_id }],
        }));
    };
    for (i, label) in labels.iter().enumerate() {
        let btn = button(locale, label, "tab", None, place(i));
        click(&btn, &layer_ids[i]);
        blocks.push(btn);
    }
    // A layer covers the slide and takes the clicks, so it carries the whole row
    // itself (its own button highlighted); triggers live on the slide.
    for (i, tab) in tabs.into_iter().enumerate() {
        let mut shown = Vec::new();
        for (j, label) in labels.iter().enumerate() {
            let btn = button(locale, label, if j == i { "tab-active" } else { "tab" }, None, place(j));
            if j != i {
                click(&btn, &layer_ids[j]);
            }
            shown.push(btn);
        }
        shown.extend(tab.blocks);
        layers.push(json!({ "id": layer_ids[i], "name": slide_name(&tab.label), "blocks": shown, "visible": i == 0, "hideOtherLayers": true }));
    }
    let mut slide = content_slide(name, &blocks, None);
    slide["layers"] = json!(layers);
    slide["triggers"] = json!(triggers);
    Some(slide)
}

// ---------------------------------------------------------------------------
// Slides, scenes, course
// ---------------------------------------------------------------------------

pub fn content_slide(name: &str, blocks: &[Block], notes: Option<String>) -> Value {
    let mut s = json!({ "id": new_id("slide"), "name": slide_name(name), "type": "content", "blocks": blocks });
    if let Some(n) = notes.filter(|n| !n.is_empty()) {
        s["notes"] = json!(clip(&n, 5000));
    }
    s
}

pub fn quiz_slide(name: &str, question: &Question) -> Value {
    json!({ "id": new_id("slide"), "name": slide_name(name), "type": "quiz", "question": question })
}

#[allow(dead_code)] // for quiz pools; QTI tests are not drawn from a pool yet
pub fn pool_slide(name: &str, pool_id: &str) -> Value {
    json!({ "id": new_id("slide"), "name": slide_name(name), "type": "quiz-pool", "poolId": pool_id })
}

pub fn slide_name(name: &str) -> String {
    let n = clip(name.trim(), 255);
    if n.is_empty() {
        "Untitled slide".into()
    } else {
        n
    }
}

pub fn scene(name: &str, slides: Vec<Value>) -> Value {
    json!({ "id": new_id("scene"), "name": slide_name(name), "slides": slides })
}

#[allow(dead_code)] // for quiz pools; QTI tests are not drawn from a pool yet
pub fn pool(name: &str, questions: Vec<Question>) -> (String, Value) {
    let id = Id::new().to_string();
    let draw = questions.len();
    (id.clone(), json!({ "id": id, "name": slide_name(name), "questions": questions, "drawCount": draw }))
}

/// Everything a finished conversion hands to [`course`].
pub struct Draft {
    pub title: String,
    pub description: Option<String>,
    pub locale: String,
    pub scenes: Vec<Value>,
    pub pools: Vec<Value>,
    /// Pass threshold, 0..=100.
    pub pass_percent: Option<f64>,
    pub has_quiz: bool,
}

pub fn course(d: Draft) -> Value {
    let title = if d.title.trim().is_empty() { "Imported SCORM course".to_owned() } else { clip(d.title.trim(), 1000) };
    let mut c = json!({
        "id": Id::new().to_string(),
        "metadata": {
            "title": { (d.locale.clone()): title },
            "language": d.locale,
            "supportedLocales": [d.locale],
        },
        "scenes": d.scenes,
        "questionPools": d.pools,
    });
    if let Some(desc) = d.description.filter(|t| !t.trim().is_empty()) {
        c["metadata"]["description"] = json!({ (d.locale.clone()): clip(desc.trim(), 5000) });
    }
    if let Some(p) = d.pass_percent {
        c["scoring"] = json!({ "passingScore": p.clamp(0.0, 100.0) });
        if d.has_quiz {
            c["completion"] = json!({
                "courseRules": [{ "type": "allSlides" }, { "type": "scoreAtLeast", "minimum": p.clamp(0.0, 100.0) }],
                "logicOperator": "all",
            });
        }
    }
    c
}

// ---------------------------------------------------------------------------
// Questions
// ---------------------------------------------------------------------------

/// Settings shared by every question built here.
pub struct Stem<'a> {
    pub locale: &'a str,
    pub prompt: &'a str,
    pub correct_feedback: Option<String>,
    pub incorrect_feedback: Option<String>,
}

fn base(s: &Stem) -> QuestionBase {
    let feedback = (s.correct_feedback.is_some() || s.incorrect_feedback.is_some()).then(|| QuestionFeedback {
        correct: s.correct_feedback.as_deref().map(|t| loc(s.locale, clip(t, 5000))),
        incorrect: s.incorrect_feedback.as_deref().map(|t| loc(s.locale, clip(t, 5000))),
        ..Default::default()
    });
    QuestionBase {
        id: Id::new(),
        prompt: loc(s.locale, clip(s.prompt, 10_000)),
        points: 10.0,
        max_attempts: None,
        incorrect_points: 0.0,
        feedback: feedback.map(Box::new),
        remediation: None,
        placement: None,
    }
}

/// A choice: text, whether it is correct, optional feedback.
pub struct Choice {
    pub text: String,
    pub correct: bool,
    pub feedback: Option<String>,
}

pub fn multiple_choice(s: &Stem, choices: Vec<Choice>, allow_multiple: bool) -> Question {
    let choices = choices
        .into_iter()
        .map(|c| AnswerChoice {
            id: Id::with_prefix("opt"),
            text: loc(s.locale, clip(&c.text, 2000)),
            correct: c.correct,
            feedback: c.feedback.map(|f| loc(s.locale, clip(&f, 5000))),
            feedback_layer: None,
        })
        .collect();
    Question { base: base(s), kind: QuestionKind::MultipleChoice { choices, allow_multiple } }
}

pub fn true_false(s: &Stem, correct_answer: bool) -> Question {
    Question { base: base(s), kind: QuestionKind::TrueFalse { correct_answer } }
}

pub fn fill_in_blank(s: &Stem, answers: &[String], case_sensitive: bool) -> Question {
    let accepted_answers = answers.iter().map(|a| AcceptedAnswer { value: clip(a, 255), feedback: None }).collect();
    Question { base: base(s), kind: QuestionKind::FillInBlank { accepted_answers, case_sensitive } }
}

pub fn matching(s: &Stem, pairs: &[(String, String)]) -> Question {
    let pairs = pairs
        .iter()
        .map(|(p, m)| MatchPair {
            id: Id::with_prefix("pair"),
            prompt: loc(s.locale, clip(p, 2000)),
            matches: loc(s.locale, clip(m, 2000)),
            feedback: None,
        })
        .collect();
    Question { base: base(s), kind: QuestionKind::Matching { pairs } }
}

/// `steps` are in the right order.
pub fn sequence(s: &Stem, steps: &[String]) -> Question {
    let steps = steps.iter().map(|t| SequenceStep { id: Id::with_prefix("step"), text: loc(s.locale, clip(t, 2000)) }).collect();
    Question { base: base(s), kind: QuestionKind::Sequence { steps } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scormcraft_core::schema::Course;

    fn stem() -> Stem<'static> {
        Stem { locale: "en", prompt: "Pick one", correct_feedback: Some("Yes".into()), incorrect_feedback: None }
    }

    #[test]
    fn builds_a_valid_course_of_every_slide_kind() {
        let choice = |t: &str, c| Choice { text: t.into(), correct: c, feedback: None };
        let mc = multiple_choice(&stem(), vec![choice("a", true), choice("b", false)], false);
        let in_pool = multiple_choice(&stem(), vec![choice("a", true), choice("b", false)], true);
        let (pool_id, pool) = pool("Exam", vec![in_pool, true_false(&stem(), true)]);
        let blocks = [
            title_block("en", "Hello <b>"),
            body_block("en", "<p>Body</p>", BODY_Y, 200.0),
            embed_block("<p>x</p>", 400.0, 200.0),
        ];
        let scene = scene(
            "Intro",
            vec![
                content_slide("Welcome", &blocks, Some("note".into())),
                quiz_slide("Q1", &mc),
                quiz_slide("Q2", &fill_in_blank(&stem(), &["x".into()], false)),
                quiz_slide("Q3", &matching(&stem(), &[("a".into(), "1".into()), ("b".into(), "2".into())])),
                pool_slide("Exam", &pool_id),
            ],
        );
        let v = course(Draft {
            title: "T".into(),
            description: Some("D".into()),
            locale: locale_or_en("en_US"),
            scenes: vec![scene],
            pools: vec![pool],
            pass_percent: Some(80.0),
            has_quiz: true,
        });
        let c = Course::from_value(v).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(c.metadata.language.as_str(), "en-US");
        assert_eq!(c.scoring.passing_score, 80.0);
        assert!(c.completion.is_some());
    }

    #[test]
    fn locale_fallback() {
        assert_eq!(locale_or_en("fr_CA"), "fr-CA");
        assert_eq!(locale_or_en("<bad>"), "en");
        assert_eq!(locale_or_en(""), "en");
    }

    #[test]
    fn image_src_must_be_safe() {
        assert!(image_block("en", "scorm-import/1/a.png", "", 0.0, 10.0, 10.0).is_some());
        assert!(image_block("en", "javascript:alert(1)", "", 0.0, 10.0, 10.0).is_none());
    }
}
