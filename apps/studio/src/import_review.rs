//! The end of an import: what needs a decision, and what the importer noted.
//! The course is already saved as the original has it, so closing this
//! changes nothing; the same choices stay in File > Info.

use dioxus::prelude::*;
use scormcraft_a11y::color_problems;
use scormcraft_api::ImportResponse;
use scormcraft_core::Id;

use crate::editor::color_fixes::{apply_choices, Choice, ColorFixes};
use crate::editor::Dialog;
use crate::i18n::tr;
use crate::{api, trf, Route};

/// Whether an import has something for the author to settle. A SCORMCraft
/// course is taken as its author left it.
pub fn needs_review(r: &ImportResponse) -> bool {
    r.format != "scormcraft" && !color_problems(&r.course.course).is_empty()
}

#[component]
pub fn ImportReview(tenant: Id, file: String, import: ImportResponse, on_close: EventHandler<Option<String>>) -> Element {
    let nav = navigator();
    let problems = use_hook(|| color_problems(&import.course.course));
    let choices = use_signal(|| vec![Choice::Keep; problems.len()]);
    let mut saving = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let chosen = choices.read().iter().filter(|c| **c != Choice::Keep).count();
    let id = import.course.id.clone();
    let open_id = id.clone();

    let apply = {
        let (problems, import) = (problems.clone(), import.clone());
        move |_| {
            let (tenant, id, problems, import) = (tenant.clone(), id.clone(), problems.clone(), import.clone());
            async move {
                if saving() {
                    return;
                }
                saving.set(true);
                error.set(None);
                let (course, changed) = apply_choices(&import.course.course, &problems, &choices.peek().clone());
                match api::save_course(&tenant, &id, import.course.revision, &course, None).await {
                    Ok(_) => on_close.call(Some(trf!("Changed the colour of {count} text(s).", count = changed))),
                    Err(e) => {
                        saving.set(false);
                        error.set(Some(trf!("Couldn't save the changes: {reason}", reason = e.describe())));
                    }
                }
            }
        }
    };

    rsx! {
        Dialog { title: trf!("Imported {file}: check these colours", file = file), wide: true, on_close: move |_| on_close.call(None),
            p { {tr("Some text came across in a colour that is hard to read on what is behind it. Nothing has been changed. Keep the original, or pick a fix for each.")} }
            ColorFixes { problems, choices }
            p { class: "studio-muted", {tr("Text over pictures and gradients can't be checked. You can come back to this list in File > Info.")} }
            if !import.notes.is_empty() {
                details { class: "import-notes",
                    summary { {trf!("Import notes ({count})", count = import.notes.len())} }
                    ul {
                        for (i, n) in import.notes.iter().enumerate() {
                            li { key: "{i}", "{n}" }
                        }
                    }
                }
            }
            if let Some(e) = error() {
                p { class: "studio-error", role: "alert", "{e}" }
            }
            div { class: "dialog-actions",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| { nav.push(Route::Editor { id: open_id.to_string() }); }, {tr("Open the course as it is")} }
                if chosen == 0 {
                    button { r#type: "button", class: "studio-button", onclick: move |_| on_close.call(None), {tr("Keep everything")} }
                } else {
                    button { r#type: "button", class: "studio-button", disabled: saving(), onclick: apply,
                        if saving() { {tr("Saving…")} } else { {trf!("Apply {count} fix(es)", count = chosen)} }
                    }
                }
            }
        }
    }
}
