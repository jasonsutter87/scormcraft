//! The States section of the Format pane: the selected block's states
//! (Normal, then Hover, Down, Selected, Visited, Disabled or any custom
//! name) and, for each, which properties it overrides. A trigger switches
//! a block into a state with "Change object state".

use dioxus::prelude::*;
use scormcraft_core::schema::{Block, ObjectState};
use scormcraft_core::Color;
use scormcraft_edit::Op;
use serde_json::{json, Value};

use super::super::triggers::{Opt, Select};
use super::super::ui::Ui;
use super::super::Doc;
use crate::i18n::tr;
use crate::trf;
use super::fields::{Check, ColorField, NumberField, TextField};
use super::states_model::{
    add_state, check_new_name, fields_for_state, is_builtin, normalise_name, remove_state, rename_state, retarget_triggers,
    seed_value, set_animation, set_override, trigger_uses, FieldKind, OverrideField, ANIMATIONS, MAX_STATES, NORMAL, PRESETS,
};

/// Replace the block with `f` applied to its current version; edits to one
/// `field` of one block merge into one undo step.
fn patch(doc: Doc, block: &Block, field: &str, f: impl FnOnce(&mut Block)) {
    let Some(current) = scormcraft_edit::find_block(&doc.course.peek(), block.id()).cloned() else { return };
    let mut b = current.clone();
    f(&mut b);
    if b != current {
        doc.edit(Op::ReplaceBlock { block: b }, Some(&format!("{}:{field}", block.id())));
    }
}

/// Change a block's states together with the triggers that name them, as
/// one undo step. `new` is where triggers pointing at `old` should go
/// (`None` drops them); with no `old`, no trigger changes.
fn restructure(doc: Doc, block: &Block, old: Option<&str>, new: Option<&str>, f: impl FnOnce(&mut Block)) {
    let course = doc.course.peek().clone();
    let Some(current) = scormcraft_edit::find_block(&course, block.id()).cloned() else { return };
    let mut b = current.clone();
    f(&mut b);
    let mut ops = Vec::new();
    let holder = course.slides().find(|s| s.all_blocks().iter().any(|x| x.id() == block.id())).cloned();
    if let (Some(old), Some(slide)) = (old, holder) {
        if let Some(fixed) = retarget_triggers(&slide, block.id(), old, new) {
            ops.push(Op::ReplaceSlide { slide: fixed });
        }
    }
    ops.push(Op::ReplaceBlock { block: b });
    if doc.edit(Op::Batch { ops }, None) {
        doc.seal();
    }
}

/// The slide that contains `block`, wherever it is nested.
fn slide_of(doc: Doc, block: &Block) -> Option<scormcraft_core::schema::Slide> {
    let course = doc.course.peek();
    let found = course.slides().find(|s| s.all_blocks().iter().any(|b| b.id() == block.id())).cloned();
    found
}

#[component]
pub(super) fn StatesSection(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let mut custom = use_signal(String::new);
    let mut problem = use_signal(|| None::<String>);
    let states = block.base.states.clone();
    let full = states.len() >= MAX_STATES;

    let add = {
        let block = block.clone();
        move |raw: String| {
            let name = normalise_name(&raw);
            let current = scormcraft_edit::find_block(&doc.course.peek(), block.id()).cloned().unwrap_or_else(|| block.clone());
            match check_new_name(&current, &name) {
                Ok(()) => {
                    problem.set(None);
                    restructure(doc, &block, None, None, |b| add_state(b, &name));
                }
                Err(e) => problem.set(Some(e)),
            }
        }
    };
    let start_options: Vec<Opt> =
        std::iter::once(Opt::new(NORMAL, tr("Normal"))).chain(states.iter().filter(|s| s.name != NORMAL).map(|s| Opt::new(&s.name, s.name.clone()))).collect();

    rsx! {
        section { class: "studio-section",
            h3 { {tr("States")} }
            p { class: "studio-muted", {tr("A state changes how the object looks. Use a trigger's “Change object state” to switch to it.")} }
            Select {
                label: tr("Starts as"),
                wide: true,
                value: block.base.initial_state.clone(),
                options: start_options,
                on_change: {
                    let block = block.clone();
                    move |v: String| {
                        patch(doc, &block, "initialState", |b| b.base.initial_state = v);
                        doc.seal();
                    }
                },
            }
            div { class: "states-list",
                // Listed below when an import gave it objects of its own.
                if !states.iter().any(|s| s.name == NORMAL) {
                    details { class: "state-item",
                        summary { {tr("Normal")} span { class: "state-tag", {tr("the object as styled above")} } }
                    }
                }
                for (i , state) in states.iter().enumerate() {
                    StateItem { key: "{state.name}", block: block.clone(), state: state.clone(), index: i }
                }
            }
            div { class: "state-presets",
                for (name , label) in PRESETS {
                    if !states.iter().any(|s| s.name == name) {
                        button {
                            key: "{name}",
                            r#type: "button",
                            class: "studio-button small ghost",
                            disabled: full,
                            onclick: { let mut add = add.clone(); move |_| add(name.to_owned()) },
                            "+ " {tr(label)}
                        }
                    }
                }
            }
            div { class: "state-override",
                label { class: "studio-field",
                    span { {tr("Custom state")} }
                    input {
                        r#type: "text",
                        placeholder: tr("e.g. correct"),
                        value: "{custom}",
                        oninput: move |e| custom.set(e.value()),
                        onkeydown: {
                            let mut add = add.clone();
                            move |e| {
                                e.stop_propagation();
                                if e.key() == Key::Enter {
                                    add(custom());
                                    custom.set(String::new());
                                }
                            }
                        },
                    }
                }
                button {
                    r#type: "button",
                    class: "studio-button small",
                    disabled: full || custom().trim().is_empty(),
                    onclick: move |_| {
                        let mut add = add.clone();
                        add(custom());
                        custom.set(String::new());
                    },
                    {tr("Add")}
                }
            }
            if let Some(e) = problem() {
                p { class: "studio-error", role: "alert", "{e}" }
            }
        }
    }
}

#[component]
fn StateItem(block: Block, state: ObjectState, index: usize) -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let locale = doc.course.read().metadata.language.to_string();
    let mut renaming = use_signal(|| state.name.clone());
    let mut rename_problem = use_signal(|| None::<String>);
    let mut confirm_remove = use_signal(|| false);
    let name = state.name.clone();
    let builtin = is_builtin(&name);
    let uses = slide_of(doc, &block).map_or(0, |s| trigger_uses(&s, block.id(), &name));
    let count = state.overrides.as_ref().map_or(0, |o| o.len());
    let shown = (ui.state_preview)().is_some_and(|(id, s)| &id == block.id() && s == name);

    let remove = {
        let (block, name) = (block.clone(), name.clone());
        move |_| restructure(doc, &block, Some(&name), None, |b| remove_state(b, &name))
    };
    let remove_now = remove.clone();
    let commit_rename = {
        let (block, name) = (block.clone(), name.clone());
        move |_| {
            let wanted = normalise_name(&renaming.peek());
            if wanted == name {
                renaming.set(name.clone());
                return;
            }
            let current = scormcraft_edit::find_block(&doc.course.peek(), block.id()).cloned().unwrap_or_else(|| block.clone());
            match check_new_name(&current, &wanted) {
                Ok(()) => {
                    rename_problem.set(None);
                    restructure(doc, &block, Some(&name), Some(&wanted), |b| rename_state(b, &name, &wanted));
                }
                Err(e) => {
                    rename_problem.set(Some(e));
                    renaming.set(name.clone());
                }
            }
        }
    };

    rsx! {
        details { class: "state-item",
            summary {
                span { "{name}" }
                span { class: "state-tag", if builtin { {tr("built in")} } else { {tr("custom")} } }
                if count > 0 {
                    span { class: "state-tag", {trf!("{count} changed", count = count)} }
                }
                span { class: "studio-spacer" }
                button {
                    r#type: "button",
                    class: if shown { "studio-button small" } else { "studio-button small ghost" },
                    title: tr("Show the object in this state on the slide"),
                    "aria-pressed": "{shown}",
                    onclick: {
                        let (id, name) = (block.id().clone(), name.clone());
                        move |e| {
                            e.prevent_default();
                            ui.state_preview.set((!shown).then(|| (id.clone(), name.clone())));
                        }
                    },
                    {tr("Preview")}
                }
                button {
                    r#type: "button",
                    class: "studio-icon-button",
                    title: tr("Remove this state"),
                    "aria-label": trf!("Remove the {name} state", name = name),
                    onclick: move |e| {
                        e.prevent_default();
                        if uses > 0 { confirm_remove.set(true) } else { remove_now(e) }
                    },
                    "✕"
                }
            }
            div { class: "state-body",
                if confirm_remove() {
                    div { class: "variable-confirm", role: "alert",
                        span { {trf!("{uses} trigger(s) on this slide switch to “{name}”. Removing the state removes those actions.", uses = uses, name = name)} }
                        button { r#type: "button", class: "studio-button small danger", onclick: remove, {tr("Remove anyway")} }
                        button { r#type: "button", class: "studio-button small ghost", onclick: move |_| confirm_remove.set(false), {tr("Keep")} }
                    }
                }
                if !builtin {
                    TextField {
                        label: tr("Name"),
                        value: renaming(),
                        on_change: move |v: String| renaming.set(v),
                        on_done: commit_rename,
                    }
                    if let Some(e) = rename_problem() {
                        p { class: "studio-error", role: "alert", "{e}" }
                    }
                }
                for f in fields_for_state(&block, &state) {
                    OverrideRow { key: "{f.key}", block: block.clone(), state: state.clone(), field: f, locale: locale.clone() }
                }
                AnimationPick { block: block.clone(), state: state.clone(), entering: true }
                AnimationPick { block: block.clone(), state: state.clone(), entering: false }
            }
        }
    }
}

/// One property a state may change: a switch, and its value when on.
#[component]
fn OverrideRow(block: Block, state: ObjectState, field: OverrideField, locale: String) -> Element {
    let doc = use_context::<Doc>();
    let current = state.overrides.as_ref().and_then(|o| o.get(field.key)).cloned();
    let on = current.is_some();
    let done = move |_| doc.seal();
    let key = format!("state.{}.{}", state.name, field.key);
    let (name, fkey) = (state.name.clone(), field.key);

    let set = {
        let (block, name) = (block.clone(), name.clone());
        move |v: Option<Value>| patch(doc, &block, &key, |b| set_override(b, &name, fkey, v))
    };
    let toggle = {
        let (block, set, locale) = (block.clone(), set.clone(), locale.clone());
        move |checked: bool| {
            set(checked.then(|| seed_value(&block, fkey, &locale)));
            doc.seal();
        }
    };

    rsx! {
        div { class: "state-override",
            Check { label: tr(field.label), value: on, on_change: toggle }
            if let Some(v) = current {
                {value_editor(field, v, set, done)}
            }
        }
    }
}

/// The control for an override's value.
fn value_editor(field: OverrideField, value: Value, set: impl Fn(Option<Value>) + Clone + 'static, done: impl Fn(()) + Clone + 'static) -> Element {
    let on_done = move |_| done(());
    match field.kind {
        FieldKind::Color => {
            let color = value.as_str().and_then(|s| Color::try_from(s).ok());
            rsx! {
                ColorField {
                    label: "",
                    value: color,
                    on_change: move |c: Option<Color>| if let Some(c) = c { set(Some(json!(c.to_string()))) },
                    on_done,
                }
            }
        }
        FieldKind::Fraction => {
            let pct = value.as_f64().unwrap_or(1.0) * 100.0;
            rsx! {
                NumberField {
                    label: "%",
                    value: pct,
                    on_change: move |v: f64| set(Some(json!((v / 100.0).clamp(0.0, 1.0)))),
                    on_done,
                }
            }
        }
        FieldKind::Number => {
            let n = value.as_f64().unwrap_or(0.0);
            let floor = if matches!(field.key, "width" | "height") { 1.0 } else { f64::MIN };
            rsx! {
                NumberField { label: "", value: n, on_change: move |v: f64| set(Some(json!(v.max(floor)))), on_done }
            }
        }
        FieldKind::Picture => {
            rsx! {
                p { class: "studio-muted", {tr("This state shows a picture from the imported course. Switch it off to keep the object as it is.")} }
            }
        }
        FieldKind::Extras => {
            rsx! {
                p { class: "studio-muted", {tr("This state draws objects from the imported course over this one. Switch it off to leave them out.")} }
            }
        }
        FieldKind::Text => {
            let text = value.as_str().unwrap_or_default().to_owned();
            rsx! {
                TextField { label: "", value: text, on_change: move |v: String| set(Some(json!(v))), on_done }
            }
        }
    }
}

#[component]
fn AnimationPick(block: Block, state: ObjectState, entering: bool) -> Element {
    let doc = use_context::<Doc>();
    let current = if entering { state.enter_animation.clone() } else { state.exit_animation.clone() };
    let mut options = vec![Opt::new("", tr("None"))];
    options.extend(ANIMATIONS.iter().map(|(k, l)| Opt::new(k, tr(l))));
    let name = state.name.clone();
    rsx! {
        Select {
            label: if entering { tr("Animation on entering") } else { tr("Animation on leaving") },
            wide: true,
            value: current.unwrap_or_default(),
            options,
            on_change: move |v: String| {
                let key = format!("state.{name}.{}", if entering { "enter" } else { "exit" });
                patch(doc, &block, &key, |b| set_animation(b, &name, entering, (!v.is_empty()).then_some(v)));
                doc.seal();
            },
        }
    }
}
