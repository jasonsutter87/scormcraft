//! Ribbon icons: small inline SVGs in the classic Office palette. Each is a
//! fixed string drawn on a 32×32 grid, so no icon font or image request is
//! needed.

use dioxus::prelude::*;

const BLUE: &str = "#2b579a";
const ORANGE: &str = "#d24726";
const GREEN: &str = "#217346";
const YELLOW: &str = "#f2b51c";
const GREY: &str = "#5f5f5f";
const PAPER: &str = "#ffffff";

/// The SVG body for `name`, or a neutral square for an unknown name.
fn body(name: &str) -> String {
    match name {
        "save" => format!(r#"<rect x="5" y="5" width="22" height="22" rx="2" fill="{BLUE}"/><rect x="9" y="5" width="14" height="8" fill="{PAPER}"/><rect x="18" y="6" width="3" height="6" fill="{BLUE}"/><rect x="9" y="17" width="14" height="10" fill="{PAPER}"/>"#),
        "undo" => format!(r#"<path d="M11 9 L5 15 L11 21" fill="none" stroke="{BLUE}" stroke-width="3" stroke-linejoin="round"/><path d="M6 15 H19 a7 7 0 0 1 0 14 H14" fill="none" stroke="{BLUE}" stroke-width="3"/>"#),
        "redo" => format!(r#"<path d="M21 9 L27 15 L21 21" fill="none" stroke="{BLUE}" stroke-width="3" stroke-linejoin="round"/><path d="M26 15 H13 a7 7 0 0 0 0 14 H18" fill="none" stroke="{BLUE}" stroke-width="3"/>"#),
        "paste" => format!(r#"<rect x="6" y="6" width="20" height="23" rx="2" fill="{YELLOW}"/><rect x="11" y="3" width="10" height="6" rx="1" fill="{GREY}"/><rect x="13" y="12" width="16" height="18" fill="{PAPER}" stroke="{GREY}"/><path d="M16 17 H26 M16 21 H26 M16 25 H23" stroke="{GREY}" stroke-width="1.5"/>"#),
        "cut" => format!(r#"<circle cx="10" cy="23" r="4" fill="none" stroke="{GREY}" stroke-width="2.5"/><circle cx="22" cy="23" r="4" fill="none" stroke="{GREY}" stroke-width="2.5"/><path d="M12 20 L22 5 M20 20 L10 5" stroke="{GREY}" stroke-width="2.5"/>"#),
        "copy" => format!(r#"<rect x="5" y="4" width="15" height="19" fill="{PAPER}" stroke="{GREY}" stroke-width="2"/><rect x="12" y="10" width="15" height="19" fill="{PAPER}" stroke="{BLUE}" stroke-width="2"/>"#),
        "duplicate" => format!(r#"<rect x="4" y="4" width="16" height="16" fill="{ORANGE}" opacity=".45"/><rect x="12" y="12" width="16" height="16" fill="{ORANGE}"/>"#),
        "slide" => format!(r#"<rect x="3" y="7" width="26" height="18" fill="{PAPER}" stroke="{ORANGE}" stroke-width="2"/><rect x="7" y="11" width="18" height="3" fill="{ORANGE}"/><path d="M7 18 H22 M7 21 H18" stroke="{GREY}" stroke-width="1.5"/>"#),
        "question" => format!(r#"<rect x="3" y="7" width="26" height="18" fill="{PAPER}" stroke="{GREEN}" stroke-width="2"/><text x="16" y="22" font-size="14" font-weight="700" font-family="Segoe UI,Arial" text-anchor="middle" fill="{GREEN}">?</text>"#),
        "delete" => format!(r#"<path d="M8 8 L24 24 M24 8 L8 24" stroke="{ORANGE}" stroke-width="3.5" stroke-linecap="round"/>"#),
        "scene" => format!(r#"<rect x="3" y="5" width="12" height="9" fill="{ORANGE}"/><rect x="17" y="5" width="12" height="9" fill="{ORANGE}" opacity=".6"/><rect x="3" y="18" width="12" height="9" fill="{ORANGE}" opacity=".6"/><rect x="17" y="18" width="12" height="9" fill="{ORANGE}" opacity=".35"/>"#),
        "text" => format!(r#"<rect x="3" y="5" width="26" height="22" fill="{PAPER}" stroke="{GREY}" stroke-dasharray="3 2"/><text x="16" y="24" font-size="18" font-weight="700" font-family="Georgia,serif" text-anchor="middle" fill="{BLUE}">A</text>"#),
        "shape" | "rectangle" => format!(r#"<rect x="5" y="8" width="22" height="16" fill="{BLUE}"/>"#),
        "circle" => format!(r#"<circle cx="16" cy="16" r="11" fill="{BLUE}"/>"#),
        "triangle" => format!(r#"<path d="M16 5 L28 27 H4 Z" fill="{BLUE}"/>"#),
        "line" => format!(r#"<path d="M5 26 L27 6" stroke="{BLUE}" stroke-width="3"/>"#),
        "arrow" => format!(r#"<path d="M4 12 H18 V6 L28 16 L18 26 V20 H4 Z" fill="{BLUE}"/>"#),
        "star" => format!(r#"<path d="M16 3 L19.5 12 L29 12 L21.5 18 L24.5 28 L16 22 L7.5 28 L10.5 18 L3 12 L12.5 12 Z" fill="{YELLOW}"/>"#),
        "picture" => format!(r#"<rect x="3" y="6" width="26" height="20" fill="{PAPER}" stroke="{GREY}" stroke-width="2"/><circle cx="10" cy="12" r="3" fill="{YELLOW}"/><path d="M4 25 L13 15 L19 21 L23 17 L28 25 Z" fill="{GREEN}"/>"#),
        "video" => format!(r#"<rect x="3" y="8" width="19" height="16" rx="2" fill="{BLUE}"/><path d="M22 14 L29 9 V23 L22 18 Z" fill="{BLUE}"/>"#),
        "audio" => format!(r#"<path d="M5 12 H10 L17 6 V26 L10 20 H5 Z" fill="{BLUE}"/><path d="M21 11 a7 7 0 0 1 0 10 M24 8 a11 11 0 0 1 0 16" fill="none" stroke="{BLUE}" stroke-width="2"/>"#),
        "button" => format!(r#"<rect x="3" y="10" width="26" height="12" rx="6" fill="{ORANGE}"/><path d="M10 16 H22" stroke="{PAPER}" stroke-width="2"/>"#),
        "hotspot" => format!(r#"<rect x="5" y="5" width="22" height="22" fill="none" stroke="{ORANGE}" stroke-width="2" stroke-dasharray="4 3"/><path d="M14 12 L24 18 L19 19 L22 25 L20 26 L17 20 L14 23 Z" fill="{GREY}"/>"#),
        "bold" => format!(r#"<text x="16" y="24" font-size="20" font-weight="800" font-family="Segoe UI,Arial" text-anchor="middle" fill="{GREY}">B</text>"#),
        "italic" => format!(r#"<text x="16" y="24" font-size="20" font-style="italic" font-family="Georgia,serif" text-anchor="middle" fill="{GREY}">I</text>"#),
        "underline" => format!(r#"<text x="16" y="22" font-size="18" font-family="Segoe UI,Arial" text-anchor="middle" fill="{GREY}">U</text><path d="M9 27 H23" stroke="{GREY}" stroke-width="2"/>"#),
        "align-left" => format!(r#"<path d="M5 8 H27 M5 13 H19 M5 18 H27 M5 23 H19" stroke="{GREY}" stroke-width="2.5"/>"#),
        "align-center" => format!(r#"<path d="M5 8 H27 M9 13 H23 M5 18 H27 M9 23 H23" stroke="{GREY}" stroke-width="2.5"/>"#),
        "align-right" => format!(r#"<path d="M5 8 H27 M13 13 H27 M5 18 H27 M13 23 H27" stroke="{GREY}" stroke-width="2.5"/>"#),
        "align-justify" => format!(r#"<path d="M5 8 H27 M5 13 H27 M5 18 H27 M5 23 H27" stroke="{GREY}" stroke-width="2.5"/>"#),
        "grow-font" => format!(r#"<text x="12" y="25" font-size="20" font-family="Segoe UI,Arial" text-anchor="middle" fill="{GREY}">A</text><path d="M22 12 L26 6 L30 12" fill="none" stroke="{BLUE}" stroke-width="2.5"/>"#),
        "shrink-font" => format!(r#"<text x="12" y="25" font-size="16" font-family="Segoe UI,Arial" text-anchor="middle" fill="{GREY}">A</text><path d="M22 6 L26 12 L30 6" fill="none" stroke="{BLUE}" stroke-width="2.5"/>"#),
        "font-color" => format!(r#"<text x="16" y="21" font-size="18" font-weight="700" font-family="Segoe UI,Arial" text-anchor="middle" fill="{GREY}">A</text><rect x="6" y="24" width="20" height="4" fill="{ORANGE}"/>"#),
        "fill" => format!(r#"<path d="M7 15 L15 7 L24 16 L16 24 Z" fill="{PAPER}" stroke="{GREY}" stroke-width="2"/><path d="M25 18 q3 5 0 6 q-3 -1 0 -6" fill="{BLUE}"/><rect x="4" y="27" width="24" height="3" fill="{YELLOW}"/>"#),
        "border" => format!(r#"<rect x="6" y="6" width="20" height="18" fill="none" stroke="{ORANGE}" stroke-width="3"/><rect x="4" y="27" width="24" height="3" fill="{GREY}"/>"#),
        "front" => format!(r#"<rect x="4" y="4" width="14" height="14" fill="{GREY}" opacity=".4"/><rect x="14" y="14" width="14" height="14" fill="{GREY}" opacity=".4"/><rect x="9" y="9" width="14" height="14" fill="{BLUE}"/>"#),
        "back" => format!(r#"<rect x="9" y="9" width="14" height="14" fill="{BLUE}" opacity=".5"/><rect x="4" y="4" width="14" height="14" fill="{GREY}" opacity=".6"/><rect x="14" y="14" width="14" height="14" fill="{GREY}" opacity=".6"/>"#),
        "background" => format!(r#"<rect x="3" y="7" width="26" height="18" fill="{BLUE}" opacity=".25" stroke="{BLUE}" stroke-width="2"/><path d="M9 21 L16 11 L23 21 Z" fill="{BLUE}"/>"#),
        "size" => format!(r#"<rect x="3" y="9" width="26" height="15" fill="none" stroke="{GREY}" stroke-width="2"/><path d="M7 5 H25 M7 3 V7 M25 3 V7" stroke="{ORANGE}" stroke-width="2"/>"#),
        "theme" => format!(r#"<rect x="3" y="6" width="12" height="20" fill="{ORANGE}"/><rect x="17" y="6" width="5" height="20" fill="{BLUE}"/><rect x="24" y="6" width="5" height="20" fill="{GREEN}"/>"#),
        "transition" => format!(r#"<rect x="2" y="8" width="14" height="16" fill="{ORANGE}" opacity=".45"/><rect x="16" y="8" width="14" height="16" fill="{ORANGE}"/><path d="M11 16 H21 M18 13 L21 16 L18 19" stroke="{PAPER}" stroke-width="2" fill="none"/>"#),
        "apply-all" => format!(r#"<rect x="3" y="5" width="10" height="8" fill="{ORANGE}"/><rect x="3" y="18" width="10" height="8" fill="{ORANGE}"/><rect x="19" y="5" width="10" height="8" fill="{ORANGE}"/><rect x="19" y="18" width="10" height="8" fill="{ORANGE}"/>"#),
        "animation" => format!(r#"<path d="M20 5 L22.5 11 L29 11 L24 15 L26 22 L20 18 L14 22 L16 15 L11 11 L17.5 11 Z" fill="{GREEN}"/><path d="M3 22 H11 M5 26 H13" stroke="{GREEN}" stroke-width="2"/>"#),
        "exit" => format!(r#"<path d="M20 5 L22.5 11 L29 11 L24 15 L26 22 L20 18 L14 22 L16 15 L11 11 L17.5 11 Z" fill="{ORANGE}"/><path d="M3 22 H11 M5 26 H13" stroke="{ORANGE}" stroke-width="2"/>"#),
        "none" => format!(r#"<circle cx="16" cy="16" r="11" fill="none" stroke="{GREY}" stroke-width="2.5"/><path d="M8 24 L24 8" stroke="{GREY}" stroke-width="2.5"/>"#),
        "timeline" => format!(r#"<path d="M4 8 H28 M4 16 H28 M4 24 H28" stroke="{GREY}" stroke-width="1"/><rect x="6" y="5" width="12" height="6" fill="{BLUE}"/><rect x="11" y="13" width="14" height="6" fill="{GREEN}"/><rect x="8" y="21" width="9" height="6" fill="{ORANGE}"/><path d="M21 3 V29" stroke="{ORANGE}" stroke-width="2"/>"#),
        "notes" => format!(r#"<rect x="5" y="4" width="22" height="24" fill="{PAPER}" stroke="{GREY}" stroke-width="2"/><path d="M9 11 H23 M9 16 H23 M9 21 H18" stroke="{BLUE}" stroke-width="2"/>"#),
        "format-pane" => format!(r#"<rect x="3" y="5" width="26" height="22" fill="{PAPER}" stroke="{GREY}" stroke-width="2"/><rect x="19" y="5" width="10" height="22" fill="{ORANGE}"/><path d="M21 10 H27 M21 14 H27 M21 18 H27" stroke="{PAPER}" stroke-width="1.5"/>"#),
        "zoom" => format!(r#"<circle cx="13" cy="13" r="8" fill="none" stroke="{GREY}" stroke-width="3"/><path d="M19 19 L27 27" stroke="{GREY}" stroke-width="4" stroke-linecap="round"/>"#),
        "fit" => format!(r#"<rect x="4" y="7" width="24" height="18" fill="none" stroke="{GREY}" stroke-width="2"/><path d="M9 12 V10 H12 M20 10 H23 V12 M23 20 V22 H20 M12 22 H9 V20" stroke="{BLUE}" stroke-width="2" fill="none"/>"#),
        "play" => format!(r#"<path d="M9 5 L26 16 L9 27 Z" fill="{GREEN}"/>"#),
        "play-here" => format!(r#"<rect x="3" y="7" width="16" height="18" fill="{PAPER}" stroke="{ORANGE}" stroke-width="2"/><path d="M17 9 L29 16 L17 23 Z" fill="{GREEN}"/>"#),
        "pause" => format!(r#"<rect x="8" y="6" width="5" height="20" fill="{GREY}"/><rect x="19" y="6" width="5" height="20" fill="{GREY}"/>"#),
        "select" => format!(r#"<path d="M8 4 L8 24 L13 19 L17 28 L20 27 L16 18 L23 18 Z" fill="{PAPER}" stroke="{GREY}" stroke-width="2" stroke-linejoin="round"/>"#),
        "library" => format!(r#"<rect x="4" y="5" width="6" height="22" fill="{ORANGE}"/><rect x="12" y="5" width="6" height="22" fill="{BLUE}"/><path d="M21 7 L26 6 L29 26 L24 27 Z" fill="{GREEN}"/>"#),
        "info" => format!(r#"<circle cx="16" cy="16" r="12" fill="{BLUE}"/><rect x="14.5" y="14" width="3" height="10" fill="{PAPER}"/><circle cx="16" cy="10" r="2" fill="{PAPER}"/>"#),
        "settings" => format!(r#"<circle cx="16" cy="16" r="5" fill="none" stroke="{GREY}" stroke-width="3"/><path d="M16 3 V8 M16 24 V29 M3 16 H8 M24 16 H29 M7 7 L10.5 10.5 M21.5 21.5 L25 25 M25 7 L21.5 10.5 M10.5 21.5 L7 25" stroke="{GREY}" stroke-width="3"/>"#),
        _ => format!(r#"<rect x="6" y="6" width="20" height="20" fill="{GREY}" opacity=".4"/>"#),
    }
}

/// An icon at `size` CSS pixels (16 for small ribbon buttons, 32 for large).
#[component]
pub fn Icon(name: String, size: Option<u32>) -> Element {
    let size = size.unwrap_or(16);
    rsx! {
        svg {
            class: "studio-icon",
            width: "{size}",
            height: "{size}",
            view_box: "0 0 32 32",
            "aria-hidden": "true",
            dangerous_inner_html: "{body(&name)}",
        }
    }
}
