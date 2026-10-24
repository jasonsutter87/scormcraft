//! The chrome's icons: stroked SVG paths on a 24-unit grid.

use dioxus::prelude::*;

pub const MENU: &str = "M4 6h16M4 12h16M4 18h16";
pub const CLOSE: &str = "M6 6l12 12M18 6L6 18";
pub const PREV: &str = "M15 6l-6 6 6 6";
pub const NEXT: &str = "M9 6l6 6-6 6";
pub const REPLAY: &str = "M4 12a8 8 0 1 0 2.4-5.7M4 4v4h4";
pub const EXIT: &str = "M15 4h3a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-3M10 16l-4-4 4-4M6 12h10";
pub const VOLUME: &str = "M4 9v6h4l5 4V5L8 9zM16.5 8.5a5 5 0 0 1 0 7M19 6a8.5 8.5 0 0 1 0 12";
pub const MUTED: &str = "M4 9v6h4l5 4V5L8 9zM17 9l5 6M22 9l-5 6";
pub const CHECK: &str = "M5 12.5l4.5 4.5L19 7.5";
pub const ALERT: &str = "M12 7v6M12 17h.01";
pub const DOWNLOAD: &str = "M12 4v11M7 10l5 5 5-5M5 20h14";
pub const LINK: &str = "M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1";

#[component]
pub fn Icon(path: &'static str, #[props(default = 20)] size: u32, #[props(default = 2.0)] stroke: f64) -> Element {
    rsx! {
        svg {
            width: "{size}",
            height: "{size}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "{stroke}",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            "aria-hidden": "true",
            path { d: "{path}" }
        }
    }
}

/// A filled play triangle.
#[component]
pub fn PlayIcon(#[props(default = 18)] size: u32) -> Element {
    rsx! {
        svg { width: "{size}", height: "{size}", view_box: "0 0 24 24", fill: "currentColor", "aria-hidden": "true", path { d: "M7 4.5v15l12-7.5z" } }
    }
}

/// A filled pause sign.
#[component]
pub fn PauseIcon(#[props(default = 18)] size: u32) -> Element {
    rsx! {
        svg {
            width: "{size}",
            height: "{size}",
            view_box: "0 0 24 24",
            fill: "currentColor",
            "aria-hidden": "true",
            rect { x: "6", y: "5", width: "4", height: "14", rx: "1" }
            rect { x: "14", y: "5", width: "4", height: "14", rx: "1" }
        }
    }
}
