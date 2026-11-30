//! Transitions: how the current slide enters, its timing, and advancing.

use dioxus::prelude::*;
use scormcraft_core::schema::{AdvanceBehavior, TransitionType};

use super::{Big, Group, NumberBox, Small, Stack};
use crate::editor::actions;
use crate::editor::Doc;

/// Transitions offered in the gallery. The player plays each of these.
pub const TRANSITIONS: [(TransitionType, &str); 9] = [
    (TransitionType::None, "None"),
    (TransitionType::Fade, "Fade"),
    (TransitionType::SlideLeft, "Push Left"),
    (TransitionType::SlideRight, "Push Right"),
    (TransitionType::SlideUp, "Push Up"),
    (TransitionType::SlideDown, "Push Down"),
    (TransitionType::Zoom, "Zoom In"),
    (TransitionType::ZoomOut, "Zoom Out"),
    (TransitionType::Flip, "Flip"),
];

#[component]
pub fn TransitionsTab() -> Element {
    let doc = use_context::<Doc>();
    let Some(slide) = doc.current_slide() else { return rsx! {} };
    let current = slide.base.transition.as_ref().map(|t| t.kind).unwrap_or(TransitionType::None);
    let seconds = slide.base.transition.as_ref().map(|t| t.duration / 1000.0).unwrap_or(actions::TRANSITION_MS / 1000.0);
    let auto = slide.base.advance_behavior == AdvanceBehavior::Auto;
    let delay = slide.base.advance_delay_ms as f64 / 1000.0;
    rsx! {
        Group { label: "Transition to This Slide",
            div { class: "ribbon-gallery wide",
                for (kind, label) in TRANSITIONS {
                    Big {
                        key: "{label}",
                        icon: if kind == TransitionType::None { "none" } else { "transition" },
                        label: label,
                        active: current == kind,
                        onclick: move |_| actions::set_transition(doc, kind),
                    }
                }
            }
        }
        Group { label: "Timing",
            Stack {
                NumberBox {
                    label: "Duration",
                    unit: "s",
                    value: seconds,
                    step: 0.1,
                    disabled: current == TransitionType::None,
                    on_change: move |s: f64| actions::patch_slide(doc, "transition.duration", |sl| if let Some(t) = &mut sl.base.transition { t.duration = (s * 1000.0).clamp(1.0, 10_000.0) }),
                }
                Small { icon: "apply-all", label: "Apply To All", onclick: move |_| actions::transition_to_all(doc) }
            }
            Stack {
                label { class: "ribbon-check",
                    input { r#type: "checkbox", checked: !auto, onchange: move |e: FormEvent| {
                        let on_click = e.checked();
                        actions::patch_slide(doc, "advanceBehavior", |s| s.base.advance_behavior = if on_click { AdvanceBehavior::User } else { AdvanceBehavior::Auto });
                        doc.seal();
                    } }
                    span { "On Mouse Click" }
                }
                label { class: "ribbon-check",
                    input { r#type: "checkbox", checked: auto, onchange: move |e: FormEvent| {
                        let after = e.checked();
                        actions::patch_slide(doc, "advanceBehavior", |s| s.base.advance_behavior = if after { AdvanceBehavior::Auto } else { AdvanceBehavior::User });
                        doc.seal();
                    } }
                    span { "After timeline" }
                }
                NumberBox {
                    label: "Wait",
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
