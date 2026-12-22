//! A document for reviewers, in the Mac app: every slide as a picture with
//! its text, notes, narration script, alt text and triggers in words, and the
//! quiz questions with their answers, as a PDF handout or a Word file that
//! opens with Track Changes on.
//!
//! The pictures are drawn by a browser (Chrome, Edge, Brave or Chromium) on
//! this computer. A Word file is made without pictures, and says so, when
//! there is none; a PDF can't be.

use dioxus::prelude::*;
use scormcraft_cli::review_doc::{Format, Parts};

use super::Doc;
use crate::desktop::server;
use crate::i18n::{mark, tr};
use crate::trf;

/// The parts of the document, in the order of `Parts::NAMES`: what to call
/// each, and what it holds.
const PARTS: [(&str, &str); 8] = [
    (mark("Slide pictures"), mark("A picture of each slide as a learner sees it.")),
    (mark("Slide text"), mark("The words on each slide.")),
    (mark("Notes"), mark("The slide notes.")),
    (mark("Narration script"), mark("What the voice says.")),
    (mark("Alt text"), mark("What each picture shows, in words.")),
    (mark("Triggers"), mark("What happens when learners click, point and so on, in words.")),
    (mark("Layers"), mark("Each layer of a slide, as a picture with its text.")),
    (mark("Quiz questions"), mark("Each question with its answers and feedback.")),
];

#[component]
pub fn ReviewDocumentCard() -> Element {
    let doc = use_context::<Doc>();
    let mut format = use_signal(|| Format::Pdf);
    let mut on = use_signal(|| [true; 8]);
    let locales: Vec<String> = doc.course.read().metadata.supported_locales.iter().map(|l| l.to_string()).collect();
    let mut language = use_signal(|| doc.course.peek().metadata.language.to_string());
    let mut busy = use_signal(|| false);
    let mut message = use_signal(|| None::<(bool, String)>);
    let any = on().iter().any(|x| *x);

    let make = move |_| {
        if busy() || !on().iter().any(|x| *x) {
            return;
        }
        busy.set(true);
        message.set(None);
        spawn(async move {
            let chosen: Vec<&str> = Parts::NAMES.iter().zip(on()).filter(|(_, on)| *on).map(|(n, _)| *n).collect();
            let result = match Parts::parse(&chosen.join(",")) {
                Ok(parts) => run(doc, parts, language(), format()).await,
                Err(e) => (false, e),
            };
            message.set(Some(result));
            busy.set(false);
        });
    };

    rsx! {
        div { class: "backstage-card",
            h2 { {tr("Review document")} }
            p { {tr("Make a document for reviewers and subject experts to read and mark up: each slide with its text, notes, narration script and more, and the quiz questions with their answers. The Word file opens with Track Changes on.")} }
            fieldset { class: "backstage-formats",
                legend { {tr("Format")} }
                label {
                    input { r#type: "radio", name: "review-document-format", checked: format() == Format::Pdf, onchange: move |_| format.set(Format::Pdf) }
                    span { strong { "PDF" } small { {tr("A handout to read or print. Needs Chrome, Edge, Brave or Chromium on this computer.")} } }
                }
                label {
                    input { r#type: "radio", name: "review-document-format", checked: format() == Format::Docx, onchange: move |_| format.set(Format::Docx) }
                    span { strong { "Word (.docx)" } small { {tr("For reviewers who mark it up with tracked changes and comments.")} } }
                }
            }
            fieldset { class: "backstage-formats",
                legend { {tr("Include")} }
                for (i, (label, hint)) in PARTS.into_iter().enumerate() {
                    label { key: "{i}",
                        input { r#type: "checkbox", checked: on()[i], onchange: move |e| on.with_mut(|a| a[i] = e.checked()) }
                        span { strong { {tr(label)} } small { {tr(hint)} } }
                    }
                }
            }
            if locales.len() > 1 {
                label { class: "backstage-note",
                    {tr("Language")} " "
                    select { value: "{language}", onchange: move |e| language.set(e.value()),
                        for l in locales.clone() {
                            option { key: "{l}", value: "{l}", selected: language() == l, "{l}" }
                        }
                    }
                }
            }
            p { class: "backstage-note", {tr("Unsaved changes are saved first, so the document is always the course as shown here. Drawing the slides can take a minute.")} }
            button { r#type: "button", class: "studio-button", disabled: busy() || !any, "aria-busy": busy(), onclick: make,
                if busy() { {tr("Making the document…")} } else { {tr("Make the document")} }
            }
            if let Some((ok, text)) = message() {
                p { class: if ok { "backstage-result" } else { "backstage-result bad" }, role: "status", "{text}" }
            }
        }
    }
}

async fn run(doc: Doc, parts: Parts, language: String, format: Format) -> (bool, String) {
    if let Err(e) = super::backstage::save_first(doc, tr("the document")).await {
        return (false, e);
    }
    let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
    let own = doc.course.peek().metadata.language.to_string();
    let language = (language != own).then_some(language);
    let (name, made) = match server::review_document(tenant, course, parts, language, format).await {
        Ok(m) => m,
        Err(e) => return (false, trf!("Not made: {error}", error = e)),
    };
    if !crate::page::save_file(&name, format.mime(), made.bytes).await {
        return (false, tr("Not saved.").into());
    }
    let mut said = trf!("Saved {name}.", name = name);
    for w in made.warnings {
        said.push(' ');
        said.push_str(&w);
    }
    (true, said)
}
