//! Animations: entrance and exit effects for the selected blocks, and their
//! timing on the slide's timeline.

use dioxus::prelude::*;
use podium_core::schema::AnimationType;

use super::{Big, Group, Hint, NumberBox, Stack};
use crate::editor::actions;
use crate::editor::ui::Ui;
use crate::editor::Doc;

pub const ENTRANCES: [(AnimationType, &str); 10] = [
    (AnimationType::None, "None"),
    (AnimationType::FadeIn, "Fade"),
    (AnimationType::SlideUp, "Fly In"),
    (AnimationType::SlideLeft, "Slide In"),
    (AnimationType::ZoomIn, "Zoom"),
    (AnimationType::Grow, "Grow"),
    (AnimationType::BounceIn, "Bounce"),
    (AnimationType::Wipe, "Wipe"),
    (AnimationType::Typewriter, "Typewriter"),
    (AnimationType::Blur, "Blur In"),
];

pub const EXITS: [(AnimationType, &str); 5] = [
    (AnimationType::None, "None"),
    (AnimationType::FadeOut, "Fade Out"),
    (AnimationType::ZoomOut, "Zoom Out"),
    (AnimationType::Shrink, "Shrink"),
    (AnimationType::BounceOut, "Bounce Out"),
];

#[component]
pub fn AnimationsTab() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let Some(slide) = doc.current_slide() else { return rsx! {} };
    let blocks = actions::selected_blocks(doc);
    let first = blocks.first().cloned();
    let entrance = first.as_ref().and_then(|b| actions::animation_of(&slide, b.id(), false));
    let exit = first.as_ref().and_then(|b| actions::animation_of(&slide, b.id(), true));
    let current_in = entrance.as_ref().map(|e| e.animation).unwrap_or(AnimationType::None);
    let current_out = exit.as_ref().map(|e| e.animation).unwrap_or(AnimationType::None);
    let length = entrance.as_ref().or(exit.as_ref()).map(|e| e.duration / 1000.0).unwrap_or(actions::ANIMATION_MS / 1000.0);
    let appears = first.as_ref().and_then(|b| b.base.start_sec).unwrap_or(0.0);
    let shows = first.as_ref().and_then(|b| b.base.duration_sec).unwrap_or(0.0);
    let off = blocks.is_empty();
    let timeline_open = (ui.timeline)();

    rsx! {
        Group { label: "Preview",
            Big { icon: "play", label: "Preview", title: "Play this slide's timeline on the canvas", onclick: move |_| {
                ui.timeline.set(true);
                ui.playhead.set(Some(0.0));
                ui.playing.set(true);
            } }
        }
        if off {
            Group { label: "Animation", Hint { text: "Select something on the slide to animate it." } }
        } else {
            Group { label: "Entrance",
                div { class: "ribbon-gallery wide",
                    for (kind, label) in ENTRANCES {
                        Big { key: "{label}", icon: if kind == AnimationType::None { "none" } else { "animation" }, label: label,
                            active: current_in == kind, onclick: move |_| actions::set_animation(doc, kind, false) }
                    }
                }
            }
            Group { label: "Exit",
                div { class: "ribbon-gallery wide",
                    for (kind, label) in EXITS {
                        Big { key: "{label}", icon: if kind == AnimationType::None { "none" } else { "exit" }, label: label,
                            active: current_out == kind, onclick: move |_| actions::set_animation(doc, kind, true) }
                    }
                }
            }
            Group { label: "Timing",
                Stack {
                    NumberBox { label: "Effect", unit: "s", step: 0.1, value: length, disabled: entrance.is_none() && exit.is_none(),
                        on_change: move |s: f64| actions::set_animation_duration(doc, s * 1000.0) }
                    NumberBox { label: "Appears at", unit: "s", step: 0.5, value: appears,
                        on_change: move |s: f64| actions::patch_selected(doc, "startSec", move |b| b.base.start_sec = (s > 0.0).then_some(s.clamp(0.0, 86_400.0))) }
                    NumberBox { label: "Shows for", unit: "s", step: 0.5, value: shows,
                        on_change: move |s: f64| actions::patch_selected(doc, "durationSec", move |b| b.base.duration_sec = (s > 0.0).then_some(s.clamp(0.0, 86_400.0))) }
                }
            }
        }
        Group { label: "Advanced",
            Big { icon: "timeline", label: "Timeline", active: timeline_open, title: "Show or hide the timeline", onclick: move |_| ui.timeline.toggle() }
        }
    }
}
