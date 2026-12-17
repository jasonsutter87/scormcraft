//! Questions from a spreadsheet: choose a CSV file, see what was read and
//! which rows have a problem, and add the questions as slides or as a pool.

mod read;

use dioxus::prelude::*;
use scormcraft_core::schema::{Course, Question, QuestionPool, Slide};
use scormcraft_core::Id;
use scormcraft_edit::Op;

use self::read::Read;
use super::actions::after_current;
use super::dialog::{keep_key, Dialog};
use super::ui::Ui;
use super::Doc;
use crate::i18n::tr;
use crate::trf;

/// Problems listed before "and more".
const SHOWN: usize = 50;

fn quiz_slide(name: &str, kind: serde_json::Value) -> Slide {
    let mut s = serde_json::json!({ "id": Id::new().to_string(), "name": name });
    s.as_object_mut().expect("an object").extend(kind.as_object().expect("an object").clone());
    serde_json::from_value(s).expect("a quiz slide")
}

/// A slide per question, at `index` in `scene`, and the first one's id.
fn as_slides(questions: &[Question], locale: &str, scene: &Id, index: usize) -> Option<(Op, Id)> {
    let slides: Vec<Slide> = questions
        .iter()
        .map(|q| {
            let prompt = q.base.prompt.get(locale).unwrap_or_default().replace('\n', " ");
            let name: String = trf!("Question: {prompt}", prompt = prompt).chars().take(80).collect();
            quiz_slide(&name, serde_json::json!({ "type": "quiz", "question": q }))
        })
        .collect();
    let first = slides.first()?.id().clone();
    let ops = slides.into_iter().enumerate().map(|(i, slide)| Op::InsertSlide { scene: scene.clone(), index: index + i, slide }).collect();
    Some((Op::Batch { ops }, first))
}

/// A pool of the questions and the slide that draws `draw` of them.
fn as_pool(course: &Course, questions: &[Question], draw: u32, name: &str, scene: &Id, index: usize) -> Option<(Op, Id)> {
    if questions.is_empty() {
        return None;
    }
    let pool = QuestionPool { id: Id::new(), name: name.to_owned(), draw_count: draw.clamp(1, questions.len() as u32), questions: questions.to_vec(), in_order: false };
    let slide = quiz_slide(name, serde_json::json!({ "type": "quiz-pool", "poolId": pool.id }));
    let id = slide.id().clone();
    let mut pools = course.question_pools.clone();
    pools.push(pool);
    Some((Op::Batch { ops: vec![Op::SetQuestionPools { pools }, Op::InsertSlide { scene: scene.clone(), index, slide }] }, id))
}

/// The dialog (Insert > Quiz > Questions from a spreadsheet…).
#[component]
pub fn QuestionFileDialog() -> Element {
    let mut doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let mut file = use_signal(|| None::<(String, Read)>);
    let mut failed = use_signal(|| false);
    let mut pool = use_signal(|| false);
    let mut draw = use_signal(|| 5u32);
    let locale = doc.course.read().metadata.language.to_string();
    let pick = {
        let locale = locale.clone();
        move |e: FormEvent| {
            let locale = locale.clone();
            async move {
                let Some(chosen) = e.files().into_iter().next() else { return };
                match chosen.read_bytes().await {
                    Ok(bytes) => {
                        failed.set(false);
                        file.set(Some((chosen.name(), read::read(&read::decode(&bytes), &locale))));
                    }
                    Err(_) => failed.set(true),
                }
            }
        }
    };
    let count = file.read().as_ref().map_or(0, |(_, r)| r.questions.len());
    let add = move |_| {
        let op = {
            let course = doc.course.peek().clone();
            let file = file.peek();
            let (Some((name, r)), Some((scene, index))) = (file.as_ref(), after_current(doc)) else { return };
            if pool() {
                let name = name.rsplit_once('.').map_or(name.as_str(), |(n, _)| n).trim();
                let name: String = if name.is_empty() { tr("Question pool") } else { name }.chars().take(80).collect();
                as_pool(&course, &r.questions, draw(), &name, &scene, index)
            } else {
                as_slides(&r.questions, &locale, &scene, index)
            }
        };
        let Some((op, first)) = op else { return };
        // A course that can't take them keeps the dialog, and says why.
        if doc.edit(op, None) {
            doc.seal();
            doc.slide.set(first);
            doc.select(vec![]);
            ui.question_file.set(false);
        }
    };
    rsx! {
        Dialog { title: tr("Questions from a spreadsheet"), on_close: move |_| ui.question_file.set(false),
            p { class: "studio-muted", {tr("One question per row, saved from Excel, Numbers or Google Sheets as CSV. The example has every kind it reads: multiple choice, true or false, fill in the blank, matching and sequence.")} }
            div { class: "question-file-pick",
                label { class: "studio-button studio-file",
                    {tr("Choose a file…")}
                    input { r#type: "file", accept: ".csv,.tsv,.txt,text/csv", "aria-label": tr("Choose a file of questions"), onchange: pick }
                }
                button { r#type: "button", class: "studio-button ghost",
                    // The mark at the start is how Excel knows the file is UTF-8.
                    onclick: move |_| super::voiceover::save_text("questions.csv", "text/csv", &format!("\u{feff}{}", read::EXAMPLE)),
                    {tr("Save the example")}
                }
            }
            div { role: "status",
                if failed() {
                    p { class: "studio-error", {tr("That file couldn't be read.")} }
                }
                if let Some((name, r)) = file.read().as_ref() {
                    p { strong { "{name}" } " " {trf!("{count} question(s) found.", count = r.questions.len())} }
                    if !r.problems.is_empty() {
                        p { {trf!("{count} problem(s). These rows are left out:", count = r.problems.len())} }
                        ul { class: "question-file-problems",
                            for (i , p) in r.problems.iter().take(SHOWN).enumerate() {
                                li { key: "{i}", "{p}" }
                            }
                            if r.problems.len() > SHOWN {
                                li { "…" }
                            }
                        }
                    }
                }
            }
            if count > 0 {
                fieldset { class: "question-file-how",
                    legend { {tr("Add them as")} }
                    label { class: "review-check",
                        input { r#type: "radio", name: "question-file-how", checked: !pool(), onchange: move |_| pool.set(false) }
                        {tr("A slide for each question")}
                    }
                    label { class: "review-check",
                        input { r#type: "radio", name: "question-file-how", checked: pool(), onchange: move |_| pool.set(true) }
                        {tr("One slide that draws from them at random")}
                    }
                    if pool() {
                        label { class: "studio-field", {tr("Questions drawn each attempt")}
                            input { r#type: "number", min: "1", max: "{count}", value: "{draw().min(count as u32)}",
                                oninput: move |e| if let Ok(n) = e.value().parse::<u32>() { draw.set(n.max(1)) },
                                onkeydown: keep_key }
                        }
                    }
                }
            }
            div { class: "dialog-actions",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| ui.question_file.set(false), {tr("Cancel")} }
                button { r#type: "button", class: "studio-button", disabled: count == 0, onclick: add, {trf!("Add {count} question(s)", count = count)} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::triggers::fixture::course;
    use scormcraft_core::schema::SlideKind;
    use scormcraft_core::Validate;

    #[test]
    fn the_questions_go_in_as_slides_or_a_pool_and_undo_in_one_step() {
        let before = course();
        let questions = read::read(read::EXAMPLE, "en").questions;
        let scene = before.scenes[0].id.clone();
        let slides = before.scenes[0].slides.len();

        let mut c = before.clone();
        let (op, first) = as_slides(&questions, "en", &scene, 1).unwrap();
        let undo = scormcraft_edit::apply(&mut c, op).unwrap();
        c.check().unwrap();
        assert_eq!(c.scenes[0].slides.len(), slides + 6);
        assert_eq!(c.scenes[0].slides[1].id(), &first);
        assert!(c.scenes[0].slides[5].base.name.contains("Match each sign"));
        scormcraft_edit::apply(&mut c, undo).unwrap();
        assert_eq!(c, before);

        let (op, first) = as_pool(&c, &questions, 99, "Safety", &scene, 1).unwrap();
        let undo = scormcraft_edit::apply(&mut c, op).unwrap();
        c.check().unwrap();
        assert_eq!((c.question_pools[0].draw_count, c.scenes[0].slides.len()), (6, slides + 1));
        assert!(matches!(c.find_slide(&first).unwrap().kind, SlideKind::QuizPool { .. }));
        scormcraft_edit::apply(&mut c, undo).unwrap();
        assert_eq!(c, before);
    }
}
