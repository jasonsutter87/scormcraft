//! The variables manager: the course's variables with their type, starting
//! value and scope, and where each is used. Variables are referred to by
//! id, so renaming never breaks a trigger; deleting a variable that is in
//! use first says what will be cleaned up, then does it as one undo step.

use dioxus::prelude::*;
use scormcraft_core::schema::{ScalarValue, Variable, VariableScope, VariableType};
use scormcraft_core::Id;
use scormcraft_edit::Op;

use super::triggers::{
    check_name, default_for, delete_ops, missing_learner_variables, missing_score_variables, new_variable, places_of, type_name, usage_of, Opt, Select, Usage, ValueField,
};
use super::a11y;
use super::ui::Ui;
use super::Doc;
use crate::i18n::tr;
use crate::trf;

/// Variables are listed at most this many (`Course` validation).
const MAX_VARIABLES: usize = 500;

fn kind_key(k: VariableType) -> &'static str {
    match k {
        VariableType::String => "string",
        VariableType::Number => "number",
        VariableType::Boolean => "boolean",
    }
}

fn kind_from_key(key: &str) -> VariableType {
    match key {
        "string" => VariableType::String,
        "boolean" => VariableType::Boolean,
        _ => VariableType::Number,
    }
}

fn kind_options() -> Vec<Opt> {
    [VariableType::Number, VariableType::String, VariableType::Boolean]
        .iter()
        .map(|k| Opt::new(kind_key(*k), capitalised(type_name(*k))))
        .collect()
}

fn capitalised(s: &str) -> String {
    let mut cs = s.chars();
    cs.next().map(|c| c.to_uppercase().chain(cs).collect()).unwrap_or_default()
}

/// Replace variable `id` with `f` applied to its current version. Edits to
/// one field of one variable merge into a single undo step.
fn patch_variable(doc: Doc, id: &Id, field: &str, f: impl FnOnce(&mut Variable)) {
    let mut variables = doc.course.peek().variables.clone();
    let Some(v) = variables.iter_mut().find(|v| &v.id == id) else { return };
    let before = v.clone();
    f(v);
    if *v != before {
        doc.edit(Op::SetVariables { variables }, Some(&format!("{id}:{field}")));
    }
}

#[component]
pub fn VariablesDialog(on_close: EventHandler<()>) -> Element {
    let doc = use_context::<Doc>();
    let mut new_kind = use_signal(|| VariableType::Number);
    let dom_id = use_hook(|| a11y::next_id("variables"));
    a11y::use_return_focus();
    use_context_provider(|| crate::editor::dialog::InDialog);
    let course = doc.course.read().clone();
    let rows: Vec<(Variable, Usage)> = course.variables.iter().map(|v| (v.clone(), usage_of(&course, &v.id))).collect();
    let full = rows.len() >= MAX_VARIABLES;

    let add = move |_| {
        let mut variables = doc.course.peek().variables.clone();
        variables.push(new_variable(&variables, new_kind()));
        doc.edit(Op::SetVariables { variables }, None);
        doc.seal();
    };

    let scores = missing_score_variables(&course.variables);
    let no_room = rows.len() + scores.len() > MAX_VARIABLES;
    let has_scores = scores.is_empty();
    let add_scores = move |_| {
        let mut variables = doc.course.peek().variables.clone();
        variables.extend(missing_score_variables(&variables));
        doc.edit(Op::SetVariables { variables }, None);
        doc.seal();
    };

    let unnamed = tr("Learner");
    let names = missing_learner_variables(&course.variables, unnamed);
    let no_names_room = rows.len() + names.len() > MAX_VARIABLES;
    let has_names = names.is_empty();
    let add_names = move |_| {
        let mut variables = doc.course.peek().variables.clone();
        variables.extend(missing_learner_variables(&variables, unnamed));
        doc.edit(Op::SetVariables { variables }, None);
        doc.seal();
    };

    rsx! {
        div { class: "dialog-backdrop",
            div {
                id: "{dom_id}",
                class: "dialog wide variables-dialog",
                role: "dialog",
                "aria-modal": "true",
                "aria-label": tr("Variables"),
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
                        on_close.call(());
                    }
                },
                div { class: "dialog-title", {tr("Variables")} }
                p { class: "studio-muted",
                    {tr("Variables remember things while the course plays: a score, whether a step is done, a name. Triggers set them and test them.")}
                }
                div { class: "variables-add",
                    Select {
                        label: tr("Type"),
                        value: kind_key(new_kind()),
                        options: kind_options(),
                        on_change: move |k: String| new_kind.set(kind_from_key(&k)),
                    }
                    button { r#type: "button", class: "studio-button", disabled: full, onclick: add, {tr("+ Add variable")} }
                    if !has_scores {
                        button {
                            r#type: "button",
                            class: "studio-button ghost",
                            disabled: no_room,
                            title: tr("The score, the pass mark and the points, kept up to date while the course plays. Triggers can test them."),
                            onclick: add_scores,
                            {tr("+ Add quiz score")}
                        }
                    }
                    if !has_names {
                        button {
                            r#type: "button",
                            class: "studio-button ghost",
                            disabled: no_names_room,
                            title: tr("The learner's name and first name, as the LMS has them. Show them in a text, or test them in a trigger."),
                            onclick: add_names,
                            {tr("+ Add learner's name")}
                        }
                    }
                }
                div { class: "variables-list",
                    if rows.is_empty() {
                        p { class: "studio-muted", {tr("No variables yet.")} }
                    }
                    for (var , usage) in rows {
                        VariableRow { key: "{var.id}", var, usage }
                    }
                }
                div { class: "dialog-actions",
                    button { r#type: "button", class: "studio-button", onclick: move |_| on_close.call(()), {tr("Done")} }
                }
            }
        }
    }
}

#[component]
fn VariableRow(var: Variable, usage: Usage) -> Element {
    let doc = use_context::<Doc>();
    let mut text = use_signal(|| var.name.clone());
    let mut confirming = use_signal(|| false);
    // The list of slides that use it, shown from "Used in …".
    let mut showing = use_signal(|| false);
    let mut ui = use_context::<Ui>();
    let id = var.id.clone();
    let locked = var.system;
    // The course names its own (`Quiz.ScorePercent`).
    let error = if locked { None } else { check_name(&doc.course.read().variables, &text(), Some(&id)).err() };
    let used = !usage.is_unused();

    let rename = {
        let id = id.clone();
        move |e: FormEvent| {
            let name = e.value();
            text.set(name.clone());
            if check_name(&doc.course.peek().variables, &name, Some(&id)).is_ok() {
                patch_variable(doc, &id, "name", |v| v.name = name);
            }
        }
    };
    let leave = {
        let (id, name) = (id.clone(), var.name.clone());
        move |_| {
            doc.seal();
            // An invalid name was never applied: show the real one again.
            if check_name(&doc.course.peek().variables, &text.peek(), Some(&id)).is_err() {
                text.set(doc.course.peek().variables.iter().find(|v| v.id == id).map_or(name.clone(), |v| v.name.clone()));
            }
        }
    };
    let delete = {
        let id = id.clone();
        move |_| {
            let ops = delete_ops(&doc.course.peek(), &id);
            if doc.edit(Op::Batch { ops }, None) {
                doc.seal();
            }
        }
    };

    rsx! {
        div { class: if error.is_some() { "variable-row invalid" } else { "variable-row" },
            label { class: "studio-field",
                span { {tr("Name")} }
                input {
                    r#type: "text",
                    value: "{text}",
                    readonly: locked,
                    "aria-invalid": if error.is_some() { "true" } else { "false" },
                    class: if error.is_some() { "invalid" } else { "" },
                    oninput: rename,
                    onblur: leave,
                    onkeydown: crate::editor::dialog::keep_key,
                }
            }
            if !locked {
                Select {
                    label: tr("Type"),
                    value: kind_key(var.kind),
                    options: kind_options(),
                    on_change: {
                        let id = id.clone();
                        move |k: String| {
                            let kind = kind_from_key(&k);
                            patch_variable(doc, &id, "type", |v| {
                                v.kind = kind;
                                v.default_value = default_for(kind);
                            });
                            doc.seal();
                        }
                    },
                }
                ValueField {
                    label: tr("Starts as"),
                    kind: var.kind,
                    value: var.default_value.clone(),
                    on_change: {
                        let id = id.clone();
                        move |value: ScalarValue| patch_variable(doc, &id, "default", |v| v.default_value = value)
                    },
                }
                Select {
                    label: tr("Scope"),
                    value: if var.scope == VariableScope::Slide { "slide" } else { "course" },
                    options: vec![Opt::new("course", tr("Whole course")), Opt::new("slide", tr("One slide"))],
                    on_change: {
                        let id = id.clone();
                        move |s: String| {
                            patch_variable(doc, &id, "scope", |v| v.scope = if s == "slide" { VariableScope::Slide } else { VariableScope::Course });
                            doc.seal();
                        }
                    },
                }
            }
            if var.learner().is_some() {
                ValueField {
                    label: tr("When there is no name"),
                    kind: var.kind,
                    value: var.default_value.clone(),
                    on_change: {
                        let id = id.clone();
                        move |value: ScalarValue| patch_variable(doc, &id, "default", |v| v.default_value = value)
                    },
                }
            }
            div { class: "variable-use",
                if locked {
                    span { class: "trigger-badge", if var.learner().is_some() { {tr("System: set by the LMS")} } else { {tr("System: set by the course")} } }
                }
                if used {
                    button {
                        r#type: "button",
                        class: "variable-uses",
                        "aria-expanded": if showing() { "true" } else { "false" },
                        title: tr("Show where this variable is used"),
                        onclick: move |_| showing.toggle(),
                        {trf!("Used in {uses} ", uses = usage.describe())}
                        span { "aria-hidden": "true", if showing() { "▴" } else { "▾" } }
                    }
                } else if !locked {
                    span { class: "studio-muted", {tr("Not used")} }
                }
                if !locked || var.is_managed() {
                    button {
                        r#type: "button",
                        class: "studio-icon-button",
                        title: tr("Delete this variable"),
                        "aria-label": trf!("Delete {name}", name = var.name),
                        onclick: {
                            let delete = delete.clone();
                            move |e| if used { confirming.set(true) } else { delete(e) }
                        },
                        "✕"
                    }
                }
            }
            if var.learner().is_some() {
                p { class: "studio-muted variable-note", {trf!("Type %{name}% in a text to show it. It comes from the LMS; elsewhere, and in the preview, the words above show.", name = var.name)} }
            }
            if showing() && used {
                ul { class: "variable-places", "aria-label": trf!("Where {name} is used", name = var.name),
                    for (slide, label, here) in places_of(&doc.course.read(), &id) {
                        li { key: "{slide}",
                            span { strong { "{label}" } " · {here.describe()}" }
                            button {
                                r#type: "button",
                                class: "studio-button ghost small",
                                "aria-label": trf!("Go to {label}", label = label),
                                onclick: move |_| {
                                    let mut current = doc.slide;
                                    current.set(slide.clone());
                                    // Uses in triggers are read in the Triggers pane.
                                    if here.triggers > 0 {
                                        ui.show(crate::editor::dock::PanelId::Triggers);
                                    }
                                    ui.variables_dialog.set(false);
                                },
                                {tr("Go to slide")}
                            }
                        }
                    }
                }
            }
            if let Some(e) = error.as_ref() {
                p { class: "studio-error variable-error", role: "alert", "{e}" }
            }
            if confirming() {
                div { class: "variable-confirm", role: "alert",
                    span {
                        {trf!("“{name}” is used in {uses}. Deleting it removes those conditions and actions, and any trigger left with nothing to do. You can undo this.", name = var.name, uses = usage.describe())}
                    }
                    button { r#type: "button", class: "studio-button small danger", onclick: delete, {tr("Delete anyway")} }
                    button { r#type: "button", class: "studio-button small ghost", onclick: move |_| confirming.set(false), {tr("Keep")} }
                }
            }
        }
    }
}
