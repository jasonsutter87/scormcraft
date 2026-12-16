//! The Triggers pane: the open slide's triggers as sentences, grouped by
//! the object they belong to, with what an author needs on each: switch it
//! off, edit, duplicate, delete, and change the order they run in.

use dioxus::prelude::*;
use scormcraft_core::schema::{Slide, Trigger};
use scormcraft_core::Id;
use scormcraft_edit::Op;

use super::lookup::Lookup;
use super::model::{
    blank_trigger, broken_triggers, group_triggers, with_duplicate, with_enabled, with_moved, without_broken,
    without_trigger, Group, Owner, Preset, PRESETS,
};
use super::sentence::{kind_label, Phrase, Seg, Sentence};
use super::TriggerDraft;
use crate::editor::icons::Icon;
use crate::editor::ribbon::{MenuItem, Popover};
use crate::editor::ui::Ui;
use crate::editor::Doc;
use crate::i18n::tr;
use crate::trf;

/// Apply `change` to the current version of slide `id` as one undo step.
/// A refusal (a full slide) is reported like any other edit error.
fn edit_slide(doc: Doc, id: &Id, change: impl FnOnce(&Slide) -> Result<Option<Slide>, String>) {
    let Some(current) = doc.course.peek().find_slide(id).cloned() else { return };
    match change(&current) {
        Ok(Some(next)) if next != current => {
            if doc.edit(Op::ReplaceSlide { slide: next }, None) {
                doc.seal();
            }
        }
        Ok(_) => {}
        Err(e) => {
            let mut err = doc.last_error;
            err.set(Some(e));
        }
    }
}

/// The one selected block, if exactly one is.
fn single(selection: &[Id]) -> Option<Id> {
    match selection {
        [one] => Some(one.clone()),
        _ => None,
    }
}

#[component]
pub fn TriggersPane() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let mut show_all = use_signal(|| false);
    let course = doc.course.read().clone();
    let selection = doc.selection.read().clone();
    let slide_id = doc.slide.read().clone();
    let Some(slide) = course.find_slide(&slide_id) else { return rsx! {} };
    let l = Lookup::new(&course, slide);
    let selected = single(&selection);
    let filtering = !show_all() && !selection.is_empty();
    let groups = group_triggers(&l);
    let broken = broken_triggers(&l).len();
    let total = slide.base.triggers.len();

    let new_trigger = {
        let (slide_id, selected) = (slide_id.clone(), selected.clone());
        move |_| {
            let course = doc.course.peek().clone();
            let Some(slide) = course.find_slide(&slide_id) else { return };
            let trigger = blank_trigger(&Lookup::new(&course, slide), selected.as_ref());
            ui.trigger_editor.set(Some(TriggerDraft { slide: slide_id.clone(), trigger, is_new: true, selected: selected.clone() }));
        }
    };
    let sweep = {
        let slide_id = slide_id.clone();
        move |_| {
            let course = doc.course.peek().clone();
            if course.find_slide(&slide_id).is_none() {
                return;
            }
            edit_slide(doc, &slide_id, |s| Ok(Some(without_broken(&Lookup::new(&course, s)))));
        }
    };

    let visible: Vec<&Group> = groups
        .iter()
        .filter(|g| !filtering || matches!(&g.owner, Owner::Block(id) if selection.contains(id)))
        .filter(|_| total > 0)
        .collect();
    let body = visible
        .iter()
        .map(|g| rsx! { GroupView { key: "{group_key(g)}", slide: slide_id.clone(), group: (*g).clone(), sentences: sentences_of(g, &l, slide) } });

    rsx! {
        aside { class: "studio-inspector triggers-pane", "aria-label": tr("Triggers"),
            crate::editor::dock::PaneTitle { panel: crate::editor::dock::PanelId::Triggers }
            div { class: "triggers-actions",
                button { r#type: "button", class: "studio-button small", onclick: new_trigger, {tr("+ New trigger")} }
                QuickAdd { slide: slide_id.clone(), selected: selected.clone() }
                button {
                    r#type: "button",
                    class: "studio-button small ghost",
                    title: tr("Create and manage the course's variables"),
                    onclick: move |_| ui.variables_dialog.set(true),
                    {tr("Variables")}
                }
                button {
                    r#type: "button",
                    class: "studio-button small ghost",
                    title: tr("Every trigger in the course: search, check and change many at once"),
                    onclick: move |_| ui.trigger_list.set(true),
                    {tr("All in course")}
                }
            }
            if filtering {
                div { class: "triggers-filter",
                    span { {tr("Showing triggers for the selected object")} }
                    button { r#type: "button", onclick: move |_| show_all.set(true), {tr("Show all")} }
                }
            } else if show_all() && !selection.is_empty() {
                div { class: "triggers-filter",
                    span { {tr("Showing every trigger on this slide")} }
                    button { r#type: "button", onclick: move |_| show_all.set(false), {tr("Selected only")} }
                }
            }
            if broken > 0 {
                div { class: "triggers-warning", role: "alert",
                    span { {trf!("{count} point at something that was deleted. The course can't be saved until they're fixed or removed.", count = broken)} }
                    button { r#type: "button", onclick: sweep, {tr("Remove")} }
                }
            }
            div { class: "triggers-scroll",
                {body}
                if total == 0 {
                    p { class: "studio-muted triggers-empty",
                        {tr("Triggers make the slide react: jump to another slide when a button is clicked, show a layer, set a variable. Start with New trigger or Quick add.")}
                    }
                } else if visible.is_empty() {
                    p { class: "studio-muted triggers-empty", {tr("The selected object has no triggers yet. New trigger starts one for it.")} }
                }
            }
        }
    }
}

fn group_key(g: &Group) -> String {
    match &g.owner {
        Owner::Slide => "slide".into(),
        Owner::Block(id) => id.to_string(),
        Owner::Missing => "missing".into(),
    }
}

/// The sentence for each trigger in `g`, in the group's order.
fn sentences_of(g: &Group, l: &Lookup, slide: &Slide) -> Vec<(Trigger, Sentence)> {
    g.items.iter().filter_map(|&i| slide.base.triggers.get(i)).map(|t| (t.clone(), Sentence::of(t, l))).collect()
}

#[component]
fn QuickAdd(slide: Id, selected: Option<Id>) -> Element {
    let doc = use_context::<Doc>();
    let ui = use_context::<Ui>();
    let course = doc.course.read().clone();
    let Some(current) = course.find_slide(&slide) else { return rsx! {} };
    let l = Lookup::new(&course, current);
    let items = PRESETS.map(|p| (p, p.build(&l, selected.as_ref())));
    rsx! {
        Popover { icon: "trigger", title: tr("Quick add a common trigger"), label: tr("Quick add"),
            for (preset , built) in items {
                MenuItem {
                    key: "{preset.label()}",
                    icon: "trigger",
                    label: tr(preset.label()),
                    hint: built.as_ref().err().map(|e| e.to_string()),
                    disabled: built.is_err(),
                    onclick: {
                        let (slide, selected) = (slide.clone(), selected.clone());
                        move |_| open_preset(doc, ui, preset, &slide, selected.clone())
                    },
                }
            }
        }
    }
}

fn open_preset(doc: Doc, mut ui: Ui, preset: Preset, slide: &Id, selected: Option<Id>) {
    let course = doc.course.peek().clone();
    let Some(current) = course.find_slide(slide) else { return };
    if let Ok(trigger) = preset.build(&Lookup::new(&course, current), selected.as_ref()) {
        ui.trigger_editor.set(Some(TriggerDraft { slide: slide.clone(), trigger, is_new: true, selected }));
    }
}

#[component]
fn GroupView(slide: Id, group: Group, sentences: Vec<(Trigger, Sentence)>) -> Element {
    let doc = use_context::<Doc>();
    let count = sentences.len();
    let block = if let Owner::Block(id) = &group.owner { Some(id.clone()) } else { None };
    rsx! {
        section { class: "trigger-group",
            div { class: "trigger-group-head",
                if let Some(id) = block {
                    button { r#type: "button", title: tr("Select this object"), onclick: move |_| doc.select(vec![id.clone()]), "{group.title}" }
                } else {
                    h3 { "{group.title}" }
                }
                span { class: "trigger-count", "{count}" }
            }
            if count == 0 {
                p { class: "studio-muted", {tr("None yet.")} }
            }
            for (n , (trigger , sentence)) in sentences.into_iter().enumerate() {
                TriggerCard {
                    key: "{trigger.id}",
                    slide: slide.clone(),
                    trigger,
                    sentence,
                    group: group.items.clone(),
                    first: n == 0,
                    last: n + 1 == count,
                }
            }
        }
    }
}

#[component]
fn TriggerCard(slide: Id, trigger: Trigger, sentence: Sentence, group: Vec<usize>, first: bool, last: bool) -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let missing = sentence.missing();
    let missing_text = missing.iter().copied().map(kind_label).collect::<Vec<_>>().join(", ");
    let selected = single(&doc.selection.read());
    let id = trigger.id.clone();

    let edit = {
        let (slide, trigger, selected) = (slide.clone(), trigger.clone(), selected.clone());
        move |_| ui.trigger_editor.set(Some(TriggerDraft { slide: slide.clone(), trigger: trigger.clone(), is_new: false, selected: selected.clone() }))
    };
    let toggle = {
        let (slide, id) = (slide.clone(), id.clone());
        move |e: FormEvent| edit_slide(doc, &slide, |s| Ok(Some(with_enabled(s, &id, e.checked()))))
    };
    let duplicate = {
        let (slide, id) = (slide.clone(), id.clone());
        move |_| edit_slide(doc, &slide, |s| with_duplicate(s, &id).map(Some))
    };
    let delete = {
        let (slide, id) = (slide.clone(), id.clone());
        move |_| edit_slide(doc, &slide, |s| Ok(Some(without_trigger(s, &id))))
    };
    let shift = |up: bool| {
        let (slide, id, group) = (slide.clone(), id.clone(), group.clone());
        move |_| edit_slide(doc, &slide, |s| Ok(with_moved(s, &group, &id, up)))
    };
    let class = match (trigger.enabled, missing.is_empty()) {
        (false, _) => "trigger-card off",
        (true, false) => "trigger-card broken",
        (true, true) => "trigger-card",
    };
    rsx! {
        div { class: "{class}",
            label { class: "trigger-switch", title: if trigger.enabled { tr("On: click to switch off") } else { tr("Off: click to switch on") },
                input { r#type: "checkbox", checked: trigger.enabled, "aria-label": tr("Enabled"), onchange: toggle }
                span { class: "trigger-switch-track" }
            }
            button { r#type: "button", class: "trigger-text", title: tr("Edit this trigger"), onclick: edit,
                if let Some(name) = trigger.name.as_ref() {
                    span { class: "trigger-name", "{name}" }
                }
                span { class: "trigger-do",
                    for (i , a) in sentence.actions.iter().enumerate() {
                        if i > 0 {
                            span { class: "trigger-then", {tr(" then ")} }
                        }
                        {phrase_view(a)}
                    }
                }
                span { class: "trigger-when", {phrase_view(&sentence.when)} }
                if !sentence.conditions.is_empty() {
                    span { class: "trigger-when", {phrase_view(&sentence.conditions)} }
                }
                span { class: "trigger-badges",
                    if trigger.once {
                        span { class: "trigger-badge", {tr("once")} }
                    }
                    if !missing.is_empty() {
                        span { class: "trigger-badge warn", title: tr("A target was deleted or never chosen. Edit the trigger to fix it."), {trf!("⚠ missing {kinds}", kinds = missing_text)} }
                    }
                }
            }
            div { class: "trigger-tools",
                ToolButton { icon: "arrow-up", title: tr("Run earlier"), disabled: first, onclick: shift(true) }
                ToolButton { icon: "arrow-down", title: tr("Run later"), disabled: last, onclick: shift(false) }
                ToolButton { icon: "duplicate", title: tr("Duplicate"), onclick: duplicate }
                ToolButton { icon: "delete", title: tr("Delete"), onclick: delete }
            }
        }
    }
}

#[component]
fn ToolButton(icon: String, title: String, onclick: EventHandler<MouseEvent>, disabled: Option<bool>) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "studio-icon-button",
            title: "{title}",
            "aria-label": "{title}",
            disabled: disabled.unwrap_or(false),
            onclick: move |e| onclick.call(e),
            Icon { name: icon, size: 15 }
        }
    }
}

/// A phrase with its names emphasised and dangling references flagged.
fn phrase_view(p: &Phrase) -> Element {
    rsx! {
        for (i , seg) in p.iter().enumerate() {
            match seg {
                Seg::Text(t) => rsx! { span { key: "{i}", "{t}" } },
                Seg::Name(n) => rsx! { em { key: "{i}", "{n}" } },
                Seg::Missing(what) => rsx! { span { key: "{i}", class: "trigger-missing", {trf!("missing {what}", what = kind_label(what))} } },
            }
        }
    }
}
