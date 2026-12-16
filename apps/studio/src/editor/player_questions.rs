//! The Player page's Questions card: how the panel a question is asked in
//! looks. Written to `theme.questionChrome`, so it goes with the theme.

use dioxus::prelude::*;
use scormcraft_core::schema::{DecorationPosition, Fill, QuestionChrome, QuestionDecoration};
use scormcraft_core::{Color, MediaSrc, Validate};
use scormcraft_edit::Op;

use super::inspector::{AssetPicker, ColorField};
use super::Doc;
use crate::i18n::{mark, tr};
use crate::trf;

const PLACES: [(DecorationPosition, &str, &str); 3] = [
    (DecorationPosition::TopRight, "top-right", mark("Top right")),
    (DecorationPosition::BottomLeft, "bottom-left", mark("Bottom left")),
    (DecorationPosition::Watermark, "watermark", mark("Faint, behind the question")),
];

/// The colour of a plain fill. A gradient has none to show in a colour field.
fn plain(f: &Option<Fill>) -> Option<Color> {
    match f {
        Some(Fill::Solid { color }) => Some(color.clone()),
        _ => None,
    }
}

/// Apply `change` to the theme's question styling, if the result is valid.
fn update(doc: Doc, mut message: Signal<Option<String>>, change: impl FnOnce(&mut QuestionChrome)) {
    let mut theme = doc.course.peek().theme.clone();
    let mut q = theme.question_chrome.clone().unwrap_or_default();
    change(&mut q);
    if let Err(e) = q.check() {
        message.set(Some(e.0.first().map(|i| i.message.clone()).unwrap_or_default()));
        return;
    }
    message.set(None);
    theme.question_chrome = (q != QuestionChrome::default()).then_some(q);
    if theme != doc.course.peek().theme {
        doc.edit(Op::SetTheme { theme }, Some("theme.questions"));
    }
}

#[component]
pub(super) fn QuestionsCard(message: Signal<Option<String>>) -> Element {
    let doc = use_context::<Doc>();
    // The fields keep what is typed in them: a reset starts them again.
    let mut epoch = use_signal(|| 0u32);
    let course = doc.course.read().clone();
    let q = course.theme.question_chrome.clone().unwrap_or_default();
    let base = scormcraft_render::css::BaseUrl(crate::api::media_base(&doc.tenant.read()));
    let vars: String = course.theme.colors.vars().iter().map(|(k, v)| format!("--pd-{k}:{v};")).collect();
    let sample = format!("{vars}{}", scormcraft_player_ui::question_look(&course, &base));
    let height = q.header_height.unwrap_or(4.0);
    let corners = q.option_radius.unwrap_or(6.0);
    let gradient = q.header_fill.is_some() && plain(&q.header_fill).is_none();
    let submit = q.submit_label.clone().unwrap_or_default();
    let shown_submit = if submit.trim().is_empty() { tr("Submit").to_owned() } else { submit.clone() };
    let picture = q.decoration.clone();

    rsx! {
        div { class: "backstage-card",
            h2 { {tr("Questions")} }
            p { class: "studio-muted", {tr("How the panel with a question and its answers looks.")} }
            div { class: "player-question-sample", style: "{sample}", "aria-hidden": "true",
                div { class: "player-question-option on", {tr("The answer a learner picked")} }
                div { class: "player-question-option", {tr("Another answer")} }
                span { class: "player-question-submit", "{shown_submit}" }
            }
            for e in [epoch()] {
                div { key: "{e}", class: "player-fields",
                    ColorField {
                        label: tr("Header colour"),
                        value: plain(&q.header_fill),
                        on_change: move |c: Option<Color>| update(doc, message, |q| q.header_fill = c.map(|color| Fill::Solid { color })),
                        on_done: move |_| doc.seal(),
                    }
                    if gradient {
                        small { class: "studio-muted", {tr("The theme has a gradient here. Choosing a colour replaces it.")} }
                    }
                    if q.header_fill.is_some() {
                        label { class: "player-field",
                            span { {trf!("Header height: {n} px", n = height)} }
                            input {
                                r#type: "range", min: "1", max: "40", step: "1", value: "{height}",
                                "aria-label": tr("Header height"),
                                oninput: move |e| if let Ok(v) = e.value().parse::<f64>() {
                                    update(doc, message, |q| q.header_height = Some(v));
                                },
                                onchange: move |_| doc.seal(),
                            }
                        }
                    }
                    ColorField {
                        label: tr("Answer border"),
                        value: q.option_border_color.clone(),
                        on_change: move |c: Option<Color>| update(doc, message, |q| q.option_border_color = c),
                        on_done: move |_| doc.seal(),
                    }
                    ColorField {
                        label: tr("Picked answer"),
                        value: plain(&q.option_selected_fill),
                        on_change: move |c: Option<Color>| update(doc, message, |q| q.option_selected_fill = c.map(|color| Fill::Solid { color })),
                        on_done: move |_| doc.seal(),
                    }
                    label { class: "player-field",
                        span { {trf!("Answer corners: {n} px", n = corners)} }
                        input {
                            r#type: "range", min: "0", max: "40", step: "1", value: "{corners}",
                            "aria-label": tr("Answer corners"),
                            oninput: move |e| if let Ok(v) = e.value().parse::<f64>() {
                                update(doc, message, |q| q.option_radius = Some(v));
                            },
                            onchange: move |_| doc.seal(),
                        }
                    }
                    label { class: "player-field",
                        span { {tr("Submit button says")} }
                        input {
                            r#type: "text", maxlength: "40", value: "{submit}", placeholder: tr("Submit"),
                            onkeydown: move |e| e.stop_propagation(),
                            oninput: move |e| {
                                let v = e.value();
                                update(doc, message, |q| q.submit_label = (!v.trim().is_empty()).then_some(v));
                            },
                            onchange: move |_| doc.seal(),
                        }
                    }
                }
            }
            strong { class: "player-question-heading", {tr("Picture in the panel")} }
            AssetPicker {
                value: picture.as_ref().map(|d| d.src.to_string()).unwrap_or_default(),
                accept: "image/*",
                on_pick: move |src: MediaSrc| {
                    update(doc, message, |q| match &mut q.decoration {
                        Some(d) => d.src = src,
                        None => q.decoration = Some(QuestionDecoration { src, position: DecorationPosition::TopRight, opacity: None, width_pct: None }),
                    });
                    doc.seal();
                },
            }
            if let Some(d) = picture {
                label { class: "player-field",
                    span { {tr("Where it goes")} }
                    select {
                        onchange: move |e| {
                            if let Some((place, _, _)) = PLACES.iter().find(|(_, key, _)| *key == e.value()) {
                                // The size and strength were for the old place.
                                update(doc, message, |q| if let Some(d) = &mut q.decoration {
                                    (d.position, d.opacity, d.width_pct) = (*place, None, None);
                                });
                                doc.seal();
                            }
                        },
                        for (place , key , label) in PLACES {
                            option { key: "{key}", value: key, selected: d.position == place, {tr(label)} }
                        }
                    }
                }
                button {
                    r#type: "button",
                    class: "studio-button small ghost",
                    onclick: move |_| {
                        update(doc, message, |q| q.decoration = None);
                        doc.seal();
                    },
                    {tr("Remove picture")}
                }
            }
            button {
                r#type: "button",
                class: "studio-button small ghost",
                title: tr("Questions look like the rest of the player again"),
                disabled: q == QuestionChrome::default(),
                onclick: move |_| {
                    update(doc, message, |q| *q = QuestionChrome::default());
                    doc.seal();
                    epoch += 1;
                },
                {tr("Reset questions")}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gradient_is_not_shown_as_a_colour() {
        let solid: Fill = serde_json::from_value(serde_json::json!({ "kind": "solid", "color": "#112233" })).unwrap();
        let gradient: Fill =
            serde_json::from_value(serde_json::json!({ "kind": "linear-gradient", "stops": [{ "color": "#112233", "offset": 0 }, { "color": "#445566", "offset": 1 }] })).unwrap();
        assert_eq!(plain(&Some(solid)).unwrap().as_str(), "#112233");
        assert_eq!(plain(&Some(gradient)), None);
        assert_eq!(plain(&None), None);
    }
}
