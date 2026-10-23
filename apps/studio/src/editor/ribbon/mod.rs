//! The ribbon: a quick access toolbar and tab strip, then the active tab's
//! groups of buttons, in the classic Office arrangement. A contextual Format
//! tab appears while blocks are selected.

mod animations;
mod design;
mod format;
mod home;
mod insert;
mod slideshow;
mod transitions;
mod view;

use dioxus::prelude::*;
use podium_core::schema::BlockKind;

use super::icons::Icon;
use super::ui::{Tab, Ui};
use super::{actions, Doc};

#[component]
pub fn Ribbon() -> Element {
    let ui = use_context::<Ui>();
    let doc = use_context::<Doc>();
    let has_selection = !doc.selection.read().is_empty();
    // The contextual tab shows Home once its selection goes away.
    let current = match (ui.tab)() {
        Tab::Format if !has_selection => Tab::Home,
        t => t,
    };
    let format_label = format_tab_label(doc);

    rsx! {
        div { class: "ribbon",
            div { class: "ribbon-strip", role: "tablist", "aria-label": "Ribbon",
                QuickAccess {}
                for t in Tab::STRIP {
                    button {
                        key: "{t.label()}",
                        r#type: "button",
                        role: "tab",
                        class: if t == Tab::File { "ribbon-tab file" } else if current == t { "ribbon-tab active" } else { "ribbon-tab" },
                        "aria-selected": if current == t { "true" } else { "false" },
                        onclick: move |_| ui.open_tab(t),
                        "{t.label()}"
                    }
                }
                if has_selection {
                    button {
                        r#type: "button",
                        role: "tab",
                        class: if current == Tab::Format { "ribbon-tab contextual active" } else { "ribbon-tab contextual" },
                        "aria-selected": if current == Tab::Format { "true" } else { "false" },
                        onclick: move |_| ui.open_tab(Tab::Format),
                        "{format_label}"
                    }
                }
            }
            div { class: "ribbon-body", role: "tabpanel",
                match current {
                    Tab::Home | Tab::File => rsx! { home::HomeTab {} },
                    Tab::Insert => rsx! { insert::InsertTab {} },
                    Tab::Design => rsx! { design::DesignTab {} },
                    Tab::Transitions => rsx! { transitions::TransitionsTab {} },
                    Tab::Animations => rsx! { animations::AnimationsTab {} },
                    Tab::SlideShow => rsx! { slideshow::SlideShowTab {} },
                    Tab::View => rsx! { view::ViewTab {} },
                    Tab::Format => rsx! { format::FormatTab {} },
                }
            }
        }
    }
}

/// "Shape Format", "Picture Format" or "Text Format", from what is selected.
fn format_tab_label(doc: Doc) -> &'static str {
    let blocks = actions::selected_blocks(doc);
    match blocks.first().map(|b| &b.kind) {
        Some(BlockKind::Image { .. }) => "Picture Format",
        Some(BlockKind::Video { .. } | BlockKind::Audio { .. }) => "Media Format",
        Some(BlockKind::Text { .. }) => "Text Format",
        _ => "Shape Format",
    }
}

/// Save, Undo and Redo, always one click away, left of the tabs.
#[component]
fn QuickAccess() -> Element {
    let doc = use_context::<Doc>();
    let h = doc.history.read();
    let (can_undo, can_redo) = (h.can_undo(), h.can_redo());
    drop(h);
    rsx! {
        div { class: "ribbon-qat", role: "toolbar", "aria-label": "Quick access",
            button { r#type: "button", title: "Save (⌘S)", "aria-label": "Save", onclick: move |_| { spawn(doc.save_now()); }, Icon { name: "save" } }
            button { r#type: "button", title: "Undo (⌘Z)", "aria-label": "Undo", disabled: !can_undo, onclick: move |_| doc.undo(), Icon { name: "undo" } }
            button { r#type: "button", title: "Redo (⇧⌘Z)", "aria-label": "Redo", disabled: !can_redo, onclick: move |_| doc.redo(), Icon { name: "redo" } }
        }
    }
}

// ---------------------------------------------------------------------------
// Building blocks for the tabs
// ---------------------------------------------------------------------------

/// A labelled group of controls, separated from its neighbours by a rule.
#[component]
pub fn Group(label: String, children: Element) -> Element {
    rsx! {
        div { class: "ribbon-group", role: "group", "aria-label": "{label}",
            div { class: "ribbon-group-items", {children} }
            div { class: "ribbon-group-label", "{label}" }
        }
    }
}

/// A column of small controls, three to a column as in Office.
#[component]
pub fn Stack(children: Element) -> Element {
    rsx! { div { class: "ribbon-stack", {children} } }
}

/// A row of small controls inside a stack.
#[component]
pub fn Row(children: Element) -> Element {
    rsx! { div { class: "ribbon-row", {children} } }
}

/// A large button: 32px icon over a label.
#[component]
pub fn Big(icon: String, label: String, onclick: EventHandler<()>, disabled: Option<bool>, active: Option<bool>, title: Option<String>) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: if active.unwrap_or(false) { "ribbon-big active" } else { "ribbon-big" },
            "aria-pressed": active.map(|a| if a { "true" } else { "false" }),
            title: title.unwrap_or_default(),
            disabled: disabled.unwrap_or(false),
            onclick: move |_| onclick.call(()),
            Icon { name: icon, size: 32 }
            span { "{label}" }
        }
    }
}

/// A small button: 16px icon, optionally with a label beside it.
#[component]
pub fn Small(icon: String, label: Option<String>, onclick: EventHandler<()>, disabled: Option<bool>, active: Option<bool>, title: Option<String>) -> Element {
    let aria = label.clone().or(title.clone()).unwrap_or_default();
    let tip = title.clone().or(label.clone()).unwrap_or_default();
    rsx! {
        button {
            r#type: "button",
            class: if active.unwrap_or(false) { "ribbon-small active" } else { "ribbon-small" },
            "aria-pressed": active.map(|a| if a { "true" } else { "false" }),
            "aria-label": "{aria}",
            title: "{tip}",
            disabled: disabled.unwrap_or(false),
            onclick: move |_| onclick.call(()),
            Icon { name: icon }
            if let Some(l) = label { span { "{l}" } }
        }
    }
}

/// A large button that opens a file picker and hands over the chosen file.
#[component]
pub fn BigUpload(icon: String, label: String, accept: String, on_pick: EventHandler<FormEvent>) -> Element {
    rsx! {
        label { class: "ribbon-big studio-file", title: "{label}",
            Icon { name: icon, size: 32 }
            span { "{label}" }
            input { r#type: "file", accept: "{accept}", onchange: move |e| on_pick.call(e) }
        }
    }
}

/// A compact labelled number box. Typing merges into one undo step; leaving
/// the box ends it.
#[component]
pub fn NumberBox(label: String, value: f64, on_change: EventHandler<f64>, step: Option<f64>, disabled: Option<bool>, unit: Option<String>) -> Element {
    let doc = use_context::<Doc>();
    rsx! {
        label { class: "ribbon-number",
            span { "{label}" }
            input {
                r#type: "number",
                step: "{step.unwrap_or(1.0)}",
                disabled: disabled.unwrap_or(false),
                value: "{(value * 100.0).round() / 100.0}",
                oninput: move |e| if let Ok(v) = e.value().parse::<f64>() { if v.is_finite() { on_change.call(v) } },
                onblur: move |_| doc.seal(),
                onkeydown: move |e| e.stop_propagation(),
            }
            if let Some(u) = unit { span { class: "ribbon-unit", "{u}" } }
        }
    }
}

/// A colour swatch button over a native colour picker.
#[component]
pub fn ColorPick(icon: String, label: String, value: String, on_pick: EventHandler<String>, disabled: Option<bool>) -> Element {
    let doc = use_context::<Doc>();
    let hex = if value.len() == 7 && value.starts_with('#') { value.clone() } else { "#000000".into() };
    rsx! {
        label { class: if disabled.unwrap_or(false) { "ribbon-small ribbon-color disabled" } else { "ribbon-small ribbon-color" }, title: "{label}",
            Icon { name: icon }
            span { class: "ribbon-swatch", style: "background:{hex};" }
            input {
                r#type: "color",
                "aria-label": "{label}",
                disabled: disabled.unwrap_or(false),
                value: "{hex}",
                oninput: move |e| on_pick.call(e.value()),
                onchange: move |_| doc.seal(),
            }
        }
    }
}

/// A hint shown in place of controls that need a selection.
#[component]
pub fn Hint(text: String) -> Element {
    rsx! { div { class: "ribbon-hint", "{text}" } }
}
