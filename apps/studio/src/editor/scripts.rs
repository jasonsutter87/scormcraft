//! The course's JavaScript and a slide's (More > JavaScript…). It runs in a
//! sandbox: see `docs/javascript.md`.

use dioxus::prelude::*;
use scormcraft_core::limits::MAX_SCRIPT;
use scormcraft_edit::Op;

use super::dialog::{keep_key, Dialog};
use super::ui::Ui;
use super::Doc;
use crate::i18n::tr;

/// What a script can call, and what for.
const CALLS: [(&str, &str); 9] = [
    ("course.get('Name')", crate::i18n::mark("What a variable holds")),
    ("course.set('Name', 5)", crate::i18n::mark("Change a variable")),
    ("course.hide('Button'), course.show('Button')", crate::i18n::mark("Hide or show an object, by its name on this slide")),
    ("course.setState('Button', 'disabled'), course.state('Button')", crate::i18n::mark("Change or read an object's state")),
    ("course.showLayer('Hint'), course.hideLayer('Hint')", crate::i18n::mark("Show or hide a layer")),
    ("course.lockNext(), course.unlockNext()", crate::i18n::mark("Hold the learner on the slide, or let them go on")),
    ("course.goTo('Slide name'), course.next(), course.previous()", crate::i18n::mark("Go to a slide")),
    ("course.slide", crate::i18n::mark("The name of the slide")),
    ("GetPlayer().GetVar('Name'), GetPlayer().SetVar('Name', 5)", crate::i18n::mark("The same as get and set, for scripts from Storyline")),
];

/// A script as it is kept: none when there is nothing in it.
fn kept(text: String) -> Option<String> {
    (!text.trim().is_empty()).then(|| text.chars().take(MAX_SCRIPT).collect())
}

#[component]
pub fn ScriptsDialog() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let course = doc.course.read().script.clone().unwrap_or_default();
    let slide = doc.current_slide();
    let (name, own) = slide.as_ref().map(|s| (s.base.name.clone(), s.base.script.clone().unwrap_or_default())).unwrap_or_default();
    let mut close = move || {
        doc.seal();
        ui.scripts_dialog.set(false);
    };
    rsx! {
        Dialog { title: tr("JavaScript"), wide: true, on_close: move |_| close(),
            p { class: "studio-muted", {tr("For what triggers can't do. Scripts work on the course through the functions below. They run in a sandbox: they can't reach the page, the LMS or the internet, so a course from someone else is safe to open. In a trigger, use the action Run JavaScript.")} }
            label { class: "studio-field",
                span { {tr("For the whole course: runs once, when it starts")} }
                textarea { class: "script-code", rows: "10", spellcheck: "false", value: "{course}", placeholder: "function greet() {{\n  course.set('Greeting', 'Hello ' + course.get('Learner.FirstName'));\n}}",
                    oninput: move |e| { doc.edit(Op::SetScript { script: kept(e.value()) }, Some("course:script")); },
                    onkeydown: keep_key }
            }
            if slide.is_some() {
                label { class: "studio-field",
                    span { {crate::trf!("For the slide {name}: runs each time it opens", name = name)} }
                    textarea { class: "script-code", rows: "6", spellcheck: "false", value: "{own}", placeholder: "if (course.get('Score') < 80) course.hide('Certificate');",
                        oninput: move |e| super::actions::patch_slide(doc, "script", |s| s.base.script = kept(e.value())),
                        onkeydown: keep_key }
                }
            }
            details {
                summary { {tr("What scripts can call")} }
                dl { class: "script-calls",
                    for (code , what) in CALLS {
                        dt { key: "{code}", code { "{code}" } }
                        dd { {tr(what)} }
                    }
                }
            }
            div { class: "dialog-actions",
                button { r#type: "button", class: "studio-button", onclick: move |_| close(), {tr("Done")} }
            }
        }
    }
}
