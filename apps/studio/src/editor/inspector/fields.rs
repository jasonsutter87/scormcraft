//! The inspector's field widgets. Each reports every change through
//! `on_change` and the end of an edit (blur) through `on_done`, which seals
//! the undo step. Key presses stop here, so typing never reaches the
//! editor's shortcuts.

use dioxus::prelude::*;
use scormcraft_core::schema::Localized;
use scormcraft_core::Color;

#[component]
pub(crate) fn NumberField(label: String, value: f64, on_change: EventHandler<f64>, on_done: EventHandler<()>, step: Option<f64>) -> Element {
    rsx! {
        label { class: "studio-field",
            span { "{label}" }
            input {
                r#type: "number",
                step: "{step.unwrap_or(1.0)}",
                value: "{(value * 100.0).round() / 100.0}",
                oninput: move |e| if let Ok(v) = e.value().parse::<f64>() { if v.is_finite() { on_change.call(v) } },
                onblur: move |_| on_done.call(()),
                onkeydown: move |e| e.stop_propagation(),
            }
        }
    }
}

#[component]
pub(crate) fn TextField(label: String, value: String, on_change: EventHandler<String>, on_done: EventHandler<()>, multiline: Option<bool>) -> Element {
    rsx! {
        label { class: "studio-field wide",
            span { "{label}" }
            if multiline.unwrap_or(false) {
                textarea {
                    rows: "5",
                    value: "{value}",
                    oninput: move |e| on_change.call(e.value()),
                    onblur: move |_| on_done.call(()),
                    onkeydown: move |e| e.stop_propagation(),
                }
            } else {
                input {
                    r#type: "text",
                    value: "{value}",
                    oninput: move |e| on_change.call(e.value()),
                    onblur: move |_| on_done.call(()),
                    onkeydown: move |e| e.stop_propagation(),
                }
            }
        }
    }
}

/// A colour as text (any allowed CSS colour) with a picker for hex values.
#[component]
pub(super) fn ColorField(label: String, value: Option<Color>, on_change: EventHandler<Option<Color>>, on_done: EventHandler<()>) -> Element {
    let mut text = use_signal(|| value.as_ref().map(|c| c.to_string()).unwrap_or_default());
    let valid = text().is_empty() || Color::try_from(text().as_str()).is_ok();
    let hex = value.as_ref().map(|c| c.as_str()).filter(|s| s.len() == 7 && s.starts_with('#')).unwrap_or("#000000").to_owned();
    rsx! {
        label { class: "studio-field",
            span { "{label}" }
            div { class: "studio-color",
                input {
                    r#type: "color",
                    value: "{hex}",
                    "aria-label": "{label} picker",
                    oninput: move |e| {
                        text.set(e.value());
                        on_change.call(Color::try_from(e.value()).ok());
                    },
                    onchange: move |_| on_done.call(()),
                }
                input {
                    r#type: "text",
                    class: if valid { "" } else { "invalid" },
                    "aria-invalid": if valid { "false" } else { "true" },
                    placeholder: "none",
                    value: "{text}",
                    oninput: move |e| {
                        let v = e.value();
                        text.set(v.clone());
                        if v.trim().is_empty() {
                            on_change.call(None);
                        } else if let Ok(c) = Color::try_from(v.trim()) {
                            on_change.call(Some(c));
                        }
                    },
                    onblur: move |_| on_done.call(()),
                    onkeydown: move |e| e.stop_propagation(),
                }
            }
        }
    }
}

#[component]
pub(crate) fn Check(label: String, value: bool, on_change: EventHandler<bool>) -> Element {
    rsx! {
        label { class: "studio-check",
            input { r#type: "checkbox", checked: value, onchange: move |e| on_change.call(e.checked()) }
            span { "{label}" }
        }
    }
}

/// Set the text for `locale`, ignoring a locale code that isn't valid.
pub(super) fn set_text<const N: usize>(s: &mut Localized<N>, locale: &str, text: String) {
    if let Ok(k) = scormcraft_core::LocaleKey::try_from(locale) {
        s.0.insert(k, text);
    }
}
