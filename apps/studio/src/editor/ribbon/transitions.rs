//! Transitions: how the current slide enters, its timing, and advancing.

use dioxus::prelude::*;
use scormcraft_core::schema::{AdvanceBehavior, TransitionType};

use super::gallery::Gallery;
use super::{Group, NumberBox, Small, Stack};
use crate::editor::icons::Icon;
use crate::editor::actions;
use crate::editor::Doc;
use crate::i18n::{mark, tr};

/// Transitions offered in the gallery. The player plays each of these.
pub const TRANSITIONS: [(TransitionType, &str); 16] = [
    (TransitionType::None, mark("None")),
    (TransitionType::Fade, mark("Fade")),
    (TransitionType::SlideLeft, mark("Push Left")),
    (TransitionType::SlideRight, mark("Push Right")),
    (TransitionType::SlideUp, mark("Push Up")),
    (TransitionType::SlideDown, mark("Push Down")),
    (TransitionType::Zoom, mark("Zoom In")),
    (TransitionType::ZoomOut, mark("Zoom Out")),
    (TransitionType::Flip, mark("Flip")),
    (TransitionType::Dissolve, mark("Dissolve")),
    (TransitionType::Push, mark("Push Out")),
    (TransitionType::Cover, mark("Cover (animation)")),
    (TransitionType::Uncover, mark("Uncover")),
    (TransitionType::Cube, mark("Cube")),
    (TransitionType::Rotate, mark("Rotate")),
    (TransitionType::Morph, mark("Morph")),
];

/// The transitions as a gallery: one row of tiles, scrolled with the arrows,
/// all of them in the "more" panel.
#[component]
fn TransitionGallery(current: TransitionType) -> Element {
    let open = use_signal(|| false);
    let selected = TRANSITIONS.iter().position(|(k, _)| *k == current);
    rsx! {
        Gallery {
            label: tr("Transitions"),
            count: TRANSITIONS.len(),
            columns: 5,
            rows: 1,
            selected,
            open,
            tile: Callback::new(move |i: usize| {
                let (kind, label) = TRANSITIONS[i];
                rsx! { TransitionTile { key: "{label}", kind, label: tr(label).to_owned(), on: current == kind } }
            }),
            div { class: "gallery-all",
                for (kind, label) in TRANSITIONS {
                    TransitionTile { key: "{label}", kind, label: tr(label).to_owned(), on: current == kind }
                }
            }
        }
    }
}

#[component]
fn TransitionTile(kind: TransitionType, label: String, on: bool) -> Element {
    let doc = use_context::<Doc>();
    rsx! {
        button {
            r#type: "button",
            class: if on { "gallery-tile icon on" } else { "gallery-tile icon" },
            "aria-pressed": if on { "true" } else { "false" },
            title: "{label}",
            onclick: move |_| actions::set_transition(doc, kind),
            Icon { name: if kind == TransitionType::None { "none" } else { "transition" }, size: 24 }
            span { class: "gallery-tile-name", "{label}" }
        }
    }
}

#[component]
pub fn TransitionsTab() -> Element {
    let doc = use_context::<Doc>();
    let Some(slide) = doc.current_slide() else { return rsx! {} };
    let current = slide.base.transition.as_ref().map(|t| t.kind).unwrap_or(TransitionType::None);
    let seconds = slide.base.transition.as_ref().map(|t| t.duration / 1000.0).unwrap_or(actions::TRANSITION_MS / 1000.0);
    let auto = slide.base.advance_behavior == AdvanceBehavior::Auto;
    let delay = slide.base.advance_delay_ms as f64 / 1000.0;
    rsx! {
        Group { label: mark("Transition to This Slide"),
            TransitionGallery { current }
        }
        Group { label: mark("Timing"),
            Stack {
                NumberBox {
                    label: tr("Duration"),
                    unit: "s",
                    value: seconds,
                    step: 0.1,
                    disabled: current == TransitionType::None,
                    on_change: move |s: f64| actions::patch_slide(doc, "transition.duration", |sl| if let Some(t) = &mut sl.base.transition { t.duration = (s * 1000.0).clamp(1.0, 10_000.0) }),
                }
                label { class: "ribbon-check", title: tr("When the learner goes back from this slide, its transition plays the other way"),
                    input { r#type: "checkbox", checked: slide.base.transition.as_ref().is_some_and(|t| t.reverse_on_back), disabled: current == TransitionType::None,
                        onchange: move |e: FormEvent| {
                            let on = e.checked();
                            actions::patch_slide(doc, "transition.reverseOnBack", |s| if let Some(t) = &mut s.base.transition { t.reverse_on_back = on });
                            doc.seal();
                        } }
                    span { {tr("Reverse when going back")} }
                }
                Small { icon: "apply-all", label: tr("Apply To All"), onclick: move |_| actions::transition_to_all(doc) }
            }
            Stack {
                label { class: "ribbon-check",
                    input { r#type: "checkbox", checked: !auto, onchange: move |e: FormEvent| {
                        let on_click = e.checked();
                        actions::patch_slide(doc, "advanceBehavior", |s| s.base.advance_behavior = if on_click { AdvanceBehavior::User } else { AdvanceBehavior::Auto });
                        doc.seal();
                    } }
                    span { {tr("On Mouse Click")} }
                }
                label { class: "ribbon-check",
                    input { r#type: "checkbox", checked: auto, onchange: move |e: FormEvent| {
                        let after = e.checked();
                        actions::patch_slide(doc, "advanceBehavior", |s| s.base.advance_behavior = if after { AdvanceBehavior::Auto } else { AdvanceBehavior::User });
                        doc.seal();
                    } }
                    span { {tr("After timeline")} }
                }
                NumberBox {
                    label: tr("Wait"),
                    unit: "s",
                    value: delay,
                    step: 0.5,
                    disabled: !auto,
                    on_change: move |s: f64| actions::patch_slide(doc, "advanceDelayMs", |sl| sl.base.advance_delay_ms = (s * 1000.0).clamp(0.0, 3_600_000.0) as u64),
                }
            }
        }
    }
}
