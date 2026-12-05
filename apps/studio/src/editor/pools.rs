//! Question pools: a slide that draws some questions at random from a pool,
//! so every attempt is different.
//!
//! Authors write questions as ordinary quiz slides, then gather them: **Quiz →
//! Question pool from slides…** moves the chosen slides' questions into a new
//! pool and leaves one draw slide where the first of them was. On the draw
//! slide, the Format pane sets how many are drawn, and a question can go
//! back to a slide of its own to be edited. Each is one undoable edit.

use dioxus::prelude::*;
use scormcraft_core::schema::{Course, Question, QuestionPool, Slide, SlideKind};
use scormcraft_core::Id;
use scormcraft_edit::Op;

use super::dialog::Dialog;
use super::ui::Ui;
use super::Doc;
use crate::i18n::tr;
use crate::trf;

/// Where a slide is: its scene's id and its index in the scene.
fn place(course: &Course, slide: &Id) -> Option<(Id, usize)> {
    course.scenes.iter().find_map(|sc| sc.slides.iter().position(|s| s.id() == slide).map(|i| (sc.id.clone(), i)))
}

/// Gather the questions of the quiz slides `ids` (in course order) into a
/// new pool drawing `draw` of them; the first slide becomes the draw slide
/// and the others go. `None` if fewer than two are quiz slides.
pub fn pool_from_slides(course: &Course, ids: &[Id], draw: u32, name: &str) -> Option<Op> {
    let quizzes: Vec<&Slide> = course.slides().filter(|s| ids.contains(s.id()) && matches!(s.kind, SlideKind::Quiz { .. })).collect();
    if quizzes.len() < 2 {
        return None;
    }
    let questions: Vec<Question> = quizzes
        .iter()
        .filter_map(|s| match &s.kind {
            SlideKind::Quiz { question } => Some(question.clone()),
            _ => None,
        })
        .collect();
    let pool = QuestionPool {
        id: Id::new(),
        name: name.trim().to_owned(),
        draw_count: draw.clamp(1, questions.len() as u32),
        questions,
    };
    let mut first = quizzes[0].clone();
    first.kind = SlideKind::QuizPool { pool_id: pool.id.clone() };
    first.base.name = pool.name.clone();
    let mut pools = course.question_pools.clone();
    pools.push(pool);
    // Questions leave their slides before the pool takes them, and undo runs
    // these backwards, so a question id is never in two places at once.
    let mut ops: Vec<Op> = quizzes[1..].iter().map(|s| Op::RemoveSlide { id: s.id().clone() }).collect();
    ops.push(Op::ReplaceSlide { slide: first });
    ops.push(Op::SetQuestionPools { pools });
    Some(Op::Batch { ops })
}

/// Take `question` out of the pool the draw slide `slide` uses and give it a
/// quiz slide of its own, just after. The last question takes the draw
/// slide's place, and the pool goes.
pub fn back_to_slide(course: &Course, slide: &Id, question: &Id) -> Option<Op> {
    let draw = course.find_slide(slide)?;
    let SlideKind::QuizPool { pool_id } = &draw.kind else { return None };
    let mut pools = course.question_pools.clone();
    let pool = pools.iter_mut().find(|p| &p.id == pool_id)?;
    let i = pool.questions.iter().position(|q| &q.base.id == question)?;
    let q = pool.questions.remove(i);
    let mut quiz = draw.clone();
    quiz.kind = SlideKind::Quiz { question: q.clone() };
    quiz.base.name = trf!("Question: {prompt}", prompt = q.base.prompt.resolve(course.metadata.language.as_str(), "en").unwrap_or(tr("Untitled")));
    quiz.base.name = quiz.base.name.chars().take(80).collect();
    if pool.questions.is_empty() {
        pools.retain(|p| &p.id != pool_id);
        // The slide is a quiz again; the pool is gone with its last question.
        return Some(Op::Batch { ops: vec![Op::SetQuestionPools { pools }, Op::ReplaceSlide { slide: quiz }] });
    }
    pool.draw_count = pool.draw_count.min(pool.questions.len() as u32);
    quiz.base.id = Id::new();
    quiz.base.blocks.clear();
    quiz.base.layers.clear();
    quiz.base.triggers.clear();
    quiz.base.timeline = None;
    let (scene, index) = place(course, slide)?;
    Some(Op::Batch { ops: vec![Op::SetQuestionPools { pools }, Op::InsertSlide { scene, index: index + 1, slide: quiz }] })
}

/// Change the pool a draw slide uses with `f`.
pub fn edit_pool(course: &Course, pool: &Id, f: impl FnOnce(&mut QuestionPool)) -> Option<Op> {
    let mut pools = course.question_pools.clone();
    f(pools.iter_mut().find(|p| &p.id == pool)?);
    Some(Op::SetQuestionPools { pools })
}

/// The dialog that gathers quiz slides into a pool.
#[component]
pub fn PoolDialog() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let mut chosen = use_signal(Vec::<Id>::new);
    let mut draw = use_signal(|| 1u32);
    let mut name = use_signal(|| tr("Question pool").to_owned());
    let course = doc.course.read().clone();
    let locale = course.metadata.language.to_string();
    let quizzes: Vec<(Id, String)> = course
        .slides()
        .filter_map(|s| match &s.kind {
            SlideKind::Quiz { question } => {
                Some((s.id().clone(), format!("{} — {}", s.base.name, question.base.prompt.get(&locale).unwrap_or_default())))
            }
            _ => None,
        })
        .collect();
    let picked = chosen.read().len();
    let close = move |_| ui.pool_dialog.set(false);
    rsx! {
        Dialog { title: tr("Question pool from slides"), on_close: close,
            if quizzes.len() < 2 {
                p { class: "studio-muted", {tr("A pool needs at least two quiz slides. Add questions from Quiz in the toolbar first.")} }
            } else {
                p { class: "studio-muted", {tr("The chosen questions move into a pool, and one slide in their place shows a random draw of them each attempt.")} }
                ul { class: "pool-pick",
                    for (id, label) in quizzes {
                        li { key: "{id}",
                            label { class: "review-check",
                                input {
                                    r#type: "checkbox",
                                    checked: chosen.read().contains(&id),
                                    onchange: {
                                        let id = id.clone();
                                        move |e: FormEvent| {
                                            let mut c = chosen.write();
                                            c.retain(|x| x != &id);
                                            if e.checked() {
                                                c.push(id.clone());
                                            }
                                        }
                                    },
                                }
                                "{label}"
                            }
                        }
                    }
                }
                div { class: "studio-grid",
                    label { class: "studio-field", {tr("Pool name")}
                        input { r#type: "text", value: "{name}", oninput: move |e| name.set(e.value()), onkeydown: move |e: KeyboardEvent| e.stop_propagation() }
                    }
                    label { class: "studio-field", {tr("Questions drawn each attempt")}
                        input { r#type: "number", min: "1", max: "{picked.max(1)}", value: "{draw}",
                            oninput: move |e| draw.set(e.value().parse::<u32>().unwrap_or(1).max(1)),
                            onkeydown: move |e: KeyboardEvent| e.stop_propagation() }
                    }
                }
                div { class: "dialog-actions",
                    button { r#type: "button", class: "studio-button ghost", onclick: move |_| ui.pool_dialog.set(false), {tr("Cancel")} }
                    button {
                        r#type: "button",
                        class: "studio-button",
                        disabled: picked < 2,
                        onclick: move |_| {
                            let op = pool_from_slides(&doc.course.peek(), &chosen.peek(), *draw.peek(), &name.peek());
                            if let Some(op) = op {
                                if doc.edit(op, None) {
                                    doc.seal();
                                    ui.pool_dialog.set(false);
                                }
                            }
                        },
                        {trf!("Make the pool ({count} questions)", count = picked)}
                    }
                }
            }
        }
    }
}

/// The Format pane's section for a draw slide: its pool's name, how many
/// are drawn, and its questions.
#[component]
pub fn PoolPanel(slide: Slide, pool_id: Id) -> Element {
    let doc = use_context::<Doc>();
    let course = doc.course.read().clone();
    let locale = course.metadata.language.to_string();
    let Some(pool) = course.question_pools.iter().find(|p| p.id == pool_id).cloned() else {
        return rsx! { p { class: "studio-error", {tr("This slide draws from a pool the course doesn't have.")} } };
    };
    let total = pool.questions.len() as u32;
    let (pid, pid2) = (pool_id.clone(), pool_id.clone());
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Question pool")} }
            super::inspector::fields::TextField {
                label: tr("Pool name"),
                value: pool.name.clone(),
                on_change: move |v: String| {
                    let op = edit_pool(&doc.course.peek(), &pid, |p| p.name = v.trim().to_owned());
                    if let Some(op) = op { doc.edit(op, Some("pool:name")); }
                },
                on_done: move |_| doc.seal(),
            }
            super::inspector::fields::NumberField {
                label: trf!("Drawn each attempt (of {total})", total = total),
                value: f64::from(pool.draw_count),
                on_change: move |v: f64| {
                    let n = (v.round() as u32).clamp(1, total.max(1));
                    let op = edit_pool(&doc.course.peek(), &pid2, |p| p.draw_count = n);
                    if let Some(op) = op { doc.edit(op, Some("pool:drawCount")); }
                },
                on_done: move |_| doc.seal(),
            }
            ol { class: "pool-questions",
                for q in pool.questions {
                    li { key: "{q.base.id}",
                        span { "{q.base.prompt.get(&locale).unwrap_or_default()}" }
                        button {
                            r#type: "button",
                            class: "review-link-button",
                            title: tr("Give this question its own quiz slide again, to edit it"),
                            onclick: {
                                let (slide, question) = (slide.id().clone(), q.base.id.clone());
                                move |_| {
                                    let op = back_to_slide(&doc.course.peek(), &slide, &question);
                                    if let Some(op) = op {
                                        doc.edit(op, None);
                                        doc.seal();
                                    }
                                }
                            },
                            {tr("Back to a slide")}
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
    use scormcraft_core::Validate;
    use serde_json::json;

    fn course() -> Course {
        let id = |n: u32| format!("{n:08x}-0000-4000-8000-000000000000");
        let quiz = |n: u32| json!({ "id": id(n), "name": format!("Q{n}"), "type": "quiz", "question": {
            "id": id(n + 100), "type": "true-false", "prompt": { "en": format!("Question {n}?") }, "correctAnswer": true } });
        serde_json::from_value(json!({
            "id": id(1), "metadata": { "title": { "en": "T" } },
            "scenes": [{ "id": id(2), "name": "S", "slides": [
                { "id": id(3), "name": "Intro", "type": "content" }, quiz(10), quiz(11), quiz(12)
            ]}]
        }))
        .unwrap()
    }

    fn iid(n: u32) -> Id {
        Id::try_from(format!("{n:08x}-0000-4000-8000-000000000000")).unwrap()
    }

    #[test]
    fn quiz_slides_become_one_draw_slide_and_back() {
        let mut c = course();
        let before = c.clone();
        let op = pool_from_slides(&c, &[iid(11), iid(10), iid(12)], 2, "Safety questions").unwrap();
        let undo = scormcraft_edit::apply(&mut c, op).unwrap();
        assert!(c.check().is_ok(), "{:?}", c.check().err());
        assert_eq!(c.slides().count(), 2, "intro and the draw slide");
        let pool = &c.question_pools[0];
        assert_eq!((pool.draw_count, pool.questions.len(), pool.name.as_str()), (2, 3, "Safety questions"));
        // In course order, whatever order they were picked in.
        assert_eq!(pool.questions[0].base.id, iid(110));

        let op = back_to_slide(&c, &iid(10), &iid(111)).unwrap();
        scormcraft_edit::apply(&mut c, op).unwrap();
        assert!(c.check().is_ok());
        assert_eq!(c.slides().count(), 3);
        assert_eq!(c.question_pools[0].questions.len(), 2);

        // One undo puts the slides back as they were.
        let mut c2 = before.clone();
        let op = pool_from_slides(&c2, &[iid(10), iid(11)], 5, "P").unwrap();
        let undo2 = scormcraft_edit::apply(&mut c2, op).unwrap();
        assert_eq!(c2.question_pools[0].draw_count, 2, "can't draw more than there are");
        scormcraft_edit::apply(&mut c2, undo2).unwrap();
        assert_eq!(c2, before);
        let _ = undo;
    }

    #[test]
    fn the_last_question_back_turns_the_draw_slide_into_a_quiz() {
        let mut c = course();
        let op = pool_from_slides(&c, &[iid(10), iid(11)], 1, "P").unwrap();
        scormcraft_edit::apply(&mut c, op).unwrap();
        let op = back_to_slide(&c, &iid(10), &iid(110)).unwrap();
        scormcraft_edit::apply(&mut c, op).unwrap();
        let op = back_to_slide(&c, &iid(10), &iid(111)).unwrap();
        scormcraft_edit::apply(&mut c, op).unwrap();
        assert!(c.question_pools.is_empty());
        assert!(c.check().is_ok(), "{:?}", c.check().err());
        assert_eq!(c.slides().filter(|s| matches!(s.kind, SlideKind::Quiz { .. })).count(), 3);
    }
}
