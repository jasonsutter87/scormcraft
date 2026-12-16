//! The trigger editor dialog: what to do, when, and under which conditions,
//! in the order a designer thinks of it. Edits stay in a copy until OK, so
//! Cancel leaves the course alone and OK is one undo step.

use dioxus::prelude::*;
use scormcraft_core::schema::Trigger;
use scormcraft_core::Id;
use scormcraft_edit::Op;

use super::action_fields::ActionFields;
use super::condition_fields::{ConditionRow, StateConditionRow};
use super::event_fields::EventFields;
use super::lookup::Lookup;
use super::model::{check_trigger, starting_condition, starting_state_condition, with_trigger};
use super::sentence::Sentence;
use crate::i18n::tr;
use super::TriggerDraft;
use crate::editor::a11y;
use crate::editor::ui::Ui;
use crate::editor::Doc;

/// A trigger can have at most this many actions (`Trigger` validation).
const MAX_ACTIONS: usize = 50;
/// And at most this many conditions of each sort.
const MAX_CONDITIONS: usize = 20;

#[component]
pub fn TriggerEditor(draft: TriggerDraft) -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let trigger = use_signal(|| draft.trigger.clone());
    let mut save_error = use_signal(|| None::<String>);
    let dom_id = use_hook(|| a11y::next_id("trigger-editor"));
    a11y::use_return_focus();
    use_context_provider(|| crate::editor::dialog::InDialog);
    let course = doc.course.read().clone();
    let Some(slide) = course.find_slide(&draft.slide) else { return rsx! {} };
    let l = Lookup::new(&course, slide);
    let problems = check_trigger(&trigger.read(), &l);
    let summary = Sentence::of(&trigger.read(), &l).to_plain();
    let (slide_id, selected) = (draft.slide.clone(), draft.selected.clone());
    let can_add_condition = !course.variables.is_empty() && trigger.read().conditions.len() < MAX_CONDITIONS;
    let can_add_state = !slide.all_blocks().is_empty() && trigger.read().state_conditions.len() < MAX_CONDITIONS;

    let save = {
        let slide_id = slide_id.clone();
        move |_| {
            let Some(current) = doc.course.peek().find_slide(&slide_id).cloned() else { return };
            let draft = trigger.peek().clone();
            match with_trigger(&current, draft) {
                Ok(next) => {
                    if doc.edit(Op::ReplaceSlide { slide: next }, None) {
                        doc.seal();
                        ui.trigger_editor.set(None);
                    }
                }
                Err(e) => save_error.set(Some(e)),
            }
        }
    };

    rsx! {
        div { class: "dialog-backdrop",
            div {
                id: "{dom_id}",
                class: "dialog wide trigger-dialog",
                role: "dialog",
                "aria-modal": "true",
                "aria-label": if draft.is_new { tr("New trigger") } else { tr("Edit trigger") },
                tabindex: "-1",
                onmounted: {
                    let dom_id = dom_id.clone();
                    move |e| {
                        a11y::trap_focus(&dom_id);
                        spawn(async move { let _ = e.set_focus(true).await; });
                    }
                },
                onkeydown: move |e| {
                    e.stop_propagation();
                    if e.key() == Key::Escape {
                        ui.trigger_editor.set(None);
                    }
                },
                div { class: "dialog-title", if draft.is_new { {tr("New trigger")} } else { {tr("Edit trigger")} } }
                div { class: "trigger-body",
                    ActionsSection { trigger, slide: slide_id.clone(), selected: selected.clone() }
                    section { class: "trigger-section",
                        h3 { {tr("When this happens")} }
                        EventFields { trigger, slide: slide_id.clone(), selected: selected.clone() }
                    }
                    ConditionsSection { trigger, slide: slide_id.clone(), selected, can_add: can_add_condition, can_add_state }
                    OptionsSection { trigger }
                }
                if !summary.is_empty() {
                    p { class: "trigger-summary studio-muted", "{summary}" }
                }
                if !problems.is_empty() {
                    ul { class: "trigger-problems", role: "alert",
                        for p in problems.iter() {
                            li { key: "{p}", "{p}" }
                        }
                    }
                }
                if let Some(e) = save_error() {
                    p { class: "studio-error", role: "alert", "{e}" }
                }
                div { class: "dialog-actions",
                    button { r#type: "button", class: "studio-button ghost", onclick: move |_| ui.trigger_editor.set(None), {tr("Cancel")} }
                    button { r#type: "button", class: "studio-button", disabled: !problems.is_empty(), onclick: save, {tr("OK")} }
                }
            }
        }
    }
}

#[component]
fn ActionsSection(trigger: Signal<Trigger>, slide: Id, selected: Option<Id>) -> Element {
    let doc = use_context::<Doc>();
    let count = trigger.read().actions.len();
    let add = {
        let (slide, selected) = (slide.clone(), selected.clone());
        move |_| {
            let course = doc.course.peek().clone();
            let Some(current) = course.find_slide(&slide) else { return };
            let l = Lookup::new(&course, current);
            let kind = super::kinds::ActionKind::NextSlide;
            trigger.write().actions.push(kind.starting(&l, selected.as_ref()));
        }
    };
    rsx! {
        section { class: "trigger-section",
            h3 { {tr("Do this")} }
            for i in 0..count {
                div { class: "action-card", key: "{i}",
                    div { class: "action-card-head",
                        span { class: "studio-muted", "{i + 1}" }
                        span { class: "studio-spacer" }
                        button {
                            r#type: "button",
                            class: "studio-icon-button",
                            title: tr("Run earlier"),
                            "aria-label": tr("Move this action up"),
                            disabled: i == 0,
                            onclick: move |_| trigger.write().actions.swap(i, i - 1),
                            "↑"
                        }
                        button {
                            r#type: "button",
                            class: "studio-icon-button",
                            title: tr("Run later"),
                            "aria-label": tr("Move this action down"),
                            disabled: i + 1 >= count,
                            onclick: move |_| trigger.write().actions.swap(i, i + 1),
                            "↓"
                        }
                        button {
                            r#type: "button",
                            class: "studio-icon-button",
                            title: tr("Remove this action"),
                            "aria-label": tr("Remove this action"),
                            disabled: count <= 1,
                            onclick: move |_| { trigger.write().actions.remove(i); },
                            "✕"
                        }
                    }
                    ActionFields { trigger, index: i, slide: slide.clone(), selected: selected.clone() }
                }
            }
            button {
                r#type: "button",
                class: "studio-button small ghost",
                disabled: count >= MAX_ACTIONS,
                onclick: add,
                {tr("+ Add another action")}
            }
        }
    }
}

#[component]
fn ConditionsSection(trigger: Signal<Trigger>, slide: Id, selected: Option<Id>, can_add: bool, can_add_state: bool) -> Element {
    let doc = use_context::<Doc>();
    let count = trigger.read().conditions.len();
    let states = trigger.read().state_conditions.len();
    let add_state = {
        let slide = slide.clone();
        move |_| {
            let course = doc.course.peek().clone();
            let Some(current) = course.find_slide(&slide) else { return };
            if let Some(c) = starting_state_condition(&Lookup::new(&course, current), selected.as_ref()) {
                trigger.write().state_conditions.push(c);
            }
        }
    };
    let add = {
        let slide = slide.clone();
        move |_| {
            let course = doc.course.peek().clone();
            let Some(current) = course.find_slide(&slide) else { return };
            if let Some(c) = starting_condition(&Lookup::new(&course, current)) {
                trigger.write().conditions.push(c);
            }
        }
    };
    rsx! {
        section { class: "trigger-section",
            h3 { {tr("Only if")} }
            if count + states == 0 {
                p { class: "studio-muted", {tr("No conditions: it always runs.")} }
            }
            for i in 0..count {
                ConditionRow { key: "{i}", trigger, index: i, slide: slide.clone() }
            }
            for i in 0..states {
                StateConditionRow { key: "state-{i}", trigger, index: i, slide: slide.clone() }
            }
            // "or" joins variable conditions only; object states always have to hold.
            if count > 0 && states > 0 {
                p { class: "studio-muted", {tr("Every object state has to hold, as well as the variable conditions.")} }
            }
            button { r#type: "button", class: "studio-button small ghost", disabled: !can_add, onclick: add, {tr("+ Add a condition")} }
            button { r#type: "button", class: "studio-button small ghost", disabled: !can_add_state, onclick: add_state, {tr("+ Add an object state")} }
            if doc.course.read().variables.is_empty() {
                p { class: "studio-muted", {tr("To test a variable, add one with Variables first.")} }
            }
        }
    }
}

#[component]
fn OptionsSection(trigger: Signal<Trigger>) -> Element {
    let (once, enabled, name) = {
        let t = trigger.read();
        (t.once, t.enabled, t.name.clone().unwrap_or_default())
    };
    rsx! {
        section { class: "trigger-section",
            label { class: "studio-check",
                input { r#type: "checkbox", checked: once, onchange: move |e| trigger.write().once = e.checked() }
                span { {tr("Run only once each time the slide is visited")} }
            }
            label { class: "studio-check",
                input { r#type: "checkbox", checked: enabled, onchange: move |e| trigger.write().enabled = e.checked() }
                span { {tr("Enabled")} }
            }
            label { class: "studio-field wide",
                span { {tr("Name (optional)")} }
                input {
                    r#type: "text",
                    value: "{name}",
                    maxlength: "255",
                    oninput: move |e| {
                        let v = e.value();
                        trigger.write().name = (!v.trim().is_empty()).then_some(v);
                    },
                    onkeydown: crate::editor::dialog::keep_key,
                }
            }
        }
    }
}
