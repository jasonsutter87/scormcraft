//! A modal dialog shell and the form rows the property dialogs share (slide
//! properties, layer properties). Rows report every change as it happens;
//! the dialogs apply each as its own undoable edit, so there is no OK step.

use dioxus::prelude::*;

use super::a11y;
use super::icons::Icon;
use crate::i18n::tr;

/// Provided by a dialog that closes on Escape to the fields inside it.
#[derive(Debug, Clone, Copy)]
pub struct InDialog;

/// Keep a key typed in a field from the editor's shortcuts, except Escape in
/// a dialog: that is the dialog's, whatever has focus.
pub fn keep_key(e: KeyboardEvent) {
    if e.key() != Key::Escape || try_consume_context::<InDialog>().is_none() {
        e.stop_propagation();
    }
}

/// A centred modal over the editor. Escape or the close button dismiss it.
/// Keys typed inside never reach the editor's shortcuts. It takes focus when
/// it opens (unless `field_first`: something inside takes it instead), keeps
/// Tab inside, and hands focus back to what opened it.
#[component]
pub fn Dialog(title: String, on_close: EventHandler<()>, #[props(default)] wide: bool, #[props(default)] field_first: bool, children: Element) -> Element {
    let dom_id = use_hook(|| a11y::next_id("dialog"));
    a11y::use_return_focus();
    use_context_provider(|| InDialog);
    rsx! {
        div { class: "dialog-backdrop", onclick: move |_| on_close.call(()),
            div {
                id: "{dom_id}",
                class: if wide { "dialog props-dialog wide" } else { "dialog props-dialog" },
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "{title}",
                tabindex: "-1",
                onmounted: {
                    let dom_id = dom_id.clone();
                    move |e| {
                        a11y::trap_focus(&dom_id);
                        if !field_first {
                            spawn(async move { let _ = e.set_focus(true).await; });
                        }
                    }
                },
                onclick: move |e| e.stop_propagation(),
                onkeydown: move |e| {
                    e.stop_propagation();
                    if e.key() == Key::Escape {
                        on_close.call(());
                    }
                },
                div { class: "props-head",
                    span { class: "dialog-title", "{title}" }
                    button { r#type: "button", class: "tool", title: tr("Close"), "aria-label": tr("Close"), onclick: move |_| on_close.call(()),
                        Icon { name: "close", size: 18 }
                    }
                }
                div { class: "props-body", {children} }
            }
        }
    }
}

/// A titled group of rows.
#[component]
pub fn Section(title: String, children: Element) -> Element {
    rsx! {
        section { class: "props-section",
            h3 { "{title}" }
            {children}
        }
    }
}

/// A checkbox with an optional explanation underneath.
#[component]
pub fn Toggle(label: String, value: bool, on_change: EventHandler<bool>, hint: Option<String>, disabled: Option<bool>) -> Element {
    rsx! {
        label { class: "props-toggle",
            input {
                r#type: "checkbox",
                checked: value,
                disabled: disabled.unwrap_or(false),
                onchange: move |e| on_change.call(e.checked()),
            }
            span {
                span { "{label}" }
                if let Some(h) = hint { small { "{h}" } }
            }
        }
    }
}

/// A drop-down of `(value, label)` options.
#[component]
pub fn Choice(label: String, value: String, options: Vec<(String, String)>, on_change: EventHandler<String>, disabled: Option<bool>) -> Element {
    rsx! {
        label { class: "props-row",
            span { "{label}" }
            select {
                disabled: disabled.unwrap_or(false),
                onchange: move |e| on_change.call(e.value()),
                for (v, l) in options {
                    option { key: "{v}", value: "{v}", selected: v == value, "{l}" }
                }
            }
        }
    }
}

/// A number with an optional unit. Typing merges into one undo step until
/// the box is left (`on_done`).
#[component]
pub fn Number(
    label: String,
    value: f64,
    on_change: EventHandler<f64>,
    on_done: EventHandler<()>,
    unit: Option<String>,
    step: Option<f64>,
    disabled: Option<bool>,
) -> Element {
    rsx! {
        label { class: "props-row",
            span { "{label}" }
            span { class: "props-number",
                input {
                    r#type: "number",
                    step: "{step.unwrap_or(1.0)}",
                    disabled: disabled.unwrap_or(false),
                    value: "{(value * 100.0).round() / 100.0}",
                    oninput: move |e| if let Ok(v) = e.value().parse::<f64>() { if v.is_finite() { on_change.call(v) } },
                    onblur: move |_| on_done.call(()),
                }
                if let Some(u) = unit { em { "{u}" } }
            }
        }
    }
}

/// A single-line text field.
#[component]
pub fn Text(label: String, value: String, on_change: EventHandler<String>, on_done: EventHandler<()>) -> Element {
    rsx! {
        label { class: "props-row",
            span { "{label}" }
            input {
                r#type: "text",
                value: "{value}",
                oninput: move |e| on_change.call(e.value()),
                onblur: move |_| on_done.call(()),
            }
        }
    }
}
