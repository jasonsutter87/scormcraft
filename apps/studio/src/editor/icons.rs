//! Toolbar icons: thin line drawings on a 24×24 grid, stroked in the
//! current text colour so they follow hover, active and disabled states.
//! Each is a fixed string, so no icon font or image request is needed.

use dioxus::prelude::*;

/// The SVG body for `name`, or a neutral square for an unknown name.
fn body(name: &str) -> &'static str {
    match name {
        "save" => r#"<path d="M5 3h11l3 3v13a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2z"/><path d="M8 3v5h7V3M8 21v-7h8v7"/>"#,
        "undo" => r#"<path d="M9 14 4 9l5-5"/><path d="M4 9h11a5 5 0 0 1 0 10h-3"/>"#,
        "redo" => r#"<path d="m15 14 5-5-5-5"/><path d="M20 9H9a5 5 0 0 0 0 10h3"/>"#,
        "paste" => r#"<rect x="8" y="2" width="8" height="4" rx="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/>"#,
        "cut" => r#"<circle cx="6" cy="18" r="3"/><circle cx="18" cy="18" r="3"/><path d="M8.1 15.9 20 4M15.9 15.9 4 4"/>"#,
        "copy" => r#"<rect x="9" y="9" width="12" height="12" rx="2"/><path d="M5 15H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v1"/>"#,
        "duplicate" => r#"<rect x="8" y="8" width="13" height="13" rx="2"/><path d="M4 16V5a1 1 0 0 1 1-1h11M14.5 11.5v6M11.5 14.5h6"/>"#,
        "slide" => r#"<rect x="2" y="4" width="20" height="14" rx="2"/><path d="M12 18v3M8 21h8M6 8h7M6 12h10"/>"#,
        "add" => r#"<path d="M12 5v14M5 12h14"/>"#,
        "question" => r#"<circle cx="12" cy="12" r="9"/><path d="M9.2 9a3 3 0 0 1 5.8 1c0 2-3 2.5-3 4.5M12 17.5h.01"/>"#,
        "delete" => r#"<path d="M3 6h18M8 6V4h8v2M6 6l1 14a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-14M10 11v6M14 11v6"/>"#,
        "scene" => r#"<rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><rect x="14" y="14" width="7" height="7" rx="1.5"/>"#,
        "text" => r#"<path d="M5 6V4h14v2M12 4v16M9 20h6"/>"#,
        "shape" | "rectangle" => r#"<rect x="3" y="5" width="18" height="14" rx="2"/>"#,
        "circle" => r#"<circle cx="12" cy="12" r="9"/>"#,
        "triangle" => r#"<path d="M12 3.5 21.5 20h-19z"/>"#,
        "line" => r#"<path d="M4 20 20 4"/>"#,
        "arrow" => r#"<path d="M4 12h16M14 6l6 6-6 6"/>"#,
        "star" => r#"<path d="m12 3 2.8 5.7 6.2.9-4.5 4.4 1 6.2L12 17.3 6.5 20.2l1-6.2L3 9.6l6.2-.9z"/>"#,
        "shapes" => r#"<path d="M8.3 10a.7.7 0 0 1-.6-1L11.4 3a.7.7 0 0 1 1.2 0l3.7 6a.7.7 0 0 1-.6 1z"/><rect x="3" y="14" width="7" height="7" rx="1"/><circle cx="17.5" cy="17.5" r="3.5"/>"#,
        "picture" => r#"<rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.1-3.1a2 2 0 0 0-2.8 0L6 21"/>"#,
        "video" => r#"<rect x="2" y="6" width="14" height="12" rx="2"/><path d="m22 8-6 4 6 4z"/>"#,
        "audio" => r#"<path d="M11 5 6 9H2v6h4l5 4zM15.5 8.5a5 5 0 0 1 0 7M19 5a10 10 0 0 1 0 14"/>"#,
        "media" => r#"<rect x="2" y="4" width="20" height="16" rx="2"/><path d="m10 9 5 3-5 3z"/>"#,
        "button" => r#"<rect x="3" y="7" width="18" height="10" rx="5"/><path d="M8 12h8"/>"#,
        "hotspot" => r#"<path d="M18 11V6a2 2 0 0 0-4 0M14 10V4a2 2 0 0 0-4 0v2M10 10.5V6a2 2 0 0 0-4 0v8"/><path d="M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.9-6-2.4l-3.6-3.6a2 2 0 0 1 2.8-2.8L7 15"/>"#,
        "bold" => r#"<path d="M7 4h6a4 4 0 0 1 0 8H7zM7 12h7a4 4 0 0 1 0 8H7z"/>"#,
        "italic" => r#"<path d="M19 4h-9M14 20H5M15 4 9 20"/>"#,
        "underline" => r#"<path d="M6 4v6a6 6 0 0 0 12 0V4M4 20h16"/>"#,
        "align-left" => r#"<path d="M3 6h18M3 12h12M3 18h16"/>"#,
        "align-center" => r#"<path d="M3 6h18M6 12h12M4 18h16"/>"#,
        "align-right" => r#"<path d="M3 6h18M9 12h12M5 18h16"/>"#,
        "align-justify" => r#"<path d="M3 6h18M3 12h18M3 18h18"/>"#,
        "grow-font" => r#"<path d="m3 18 5-12 5 12M4.7 14h6.6M18 6v8M14 10h8"/>"#,
        "shrink-font" => r#"<path d="m3 18 5-12 5 12M4.7 14h6.6M14 10h8"/>"#,
        "font-color" => r#"<path d="m5 16 7-13 7 13M7.5 11.5h9"/>"#,
        "fill" => r#"<path d="m19 11-8-8-8.6 8.6a2 2 0 0 0 0 2.8l5.2 5.2a2 2 0 0 0 2.8 0zM5 2l5 5M2 13h15"/><path d="M22 20a2 2 0 1 1-4 0c0-1.6 1.7-2.4 2-4 .3 1.6 2 2.4 2 4"/>"#,
        "border" => r#"<rect x="3" y="3" width="18" height="18" rx="2" stroke-dasharray="3 2.5"/>"#,
        "front" => r#"<rect x="8" y="8" width="13" height="13" rx="2" fill="currentColor" fill-opacity=".18"/><path d="M4 16V5a1 1 0 0 1 1-1h11"/>"#,
        "back" => r#"<rect x="3" y="3" width="13" height="13" rx="2" fill="currentColor" fill-opacity=".18"/><path d="M20 8v11a1 1 0 0 1-1 1H8"/>"#,
        "arrange" => r#"<path d="m12 2 9 5-9 5-9-5z"/><path d="m3 12 9 5 9-5M3 17l9 5 9-5"/>"#,
        "background" => r#"<rect x="3" y="3" width="18" height="18" rx="2"/><path d="m3 15 5-5 4 4 3-3 6 6"/>"#,
        "size" => r#"<path d="M15 3h6v6M9 21H3v-6M21 3l-7 7M3 21l7-7"/>"#,
        "theme" => r#"<circle cx="13.5" cy="6.5" r="1.5"/><circle cx="17.5" cy="10.5" r="1.5"/><circle cx="8.5" cy="7.5" r="1.5"/><circle cx="6.5" cy="12.5" r="1.5"/><path d="M12 2a10 10 0 0 0 0 20c1 0 1.7-.8 1.7-1.7 0-.4-.2-.8-.4-1.1-.3-.3-.4-.7-.4-1.1 0-.9.8-1.7 1.7-1.7h2a5.6 5.6 0 0 0 5.4-5.6C22 6 17.5 2 12 2"/>"#,
        "transition" => r#"<rect x="2" y="6" width="9" height="12" rx="1.5"/><rect x="13" y="6" width="9" height="12" rx="1.5" stroke-dasharray="2.5 2"/><path d="M9 12h6M13 10l2 2-2 2"/>"#,
        "apply-all" => r#"<path d="M18 6 7 17l-5-5M22 10l-7.5 7.5L13 16"/>"#,
        "animation" => r#"<path d="M9.9 2.6 11.7 8a1 1 0 0 0 .6.6l5.4 1.8a.5.5 0 0 1 0 1l-5.4 1.8a1 1 0 0 0-.6.6L9.9 19.2a.5.5 0 0 1-1 0L7.1 13.8a1 1 0 0 0-.6-.6L1.1 11.4a.5.5 0 0 1 0-1l5.4-1.8a1 1 0 0 0 .6-.6L8.9 2.6a.5.5 0 0 1 1 0M19 2v4M21 4h-4M19 17v4M21 19h-4"/>"#,
        "exit" => r#"<path d="M10 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h5M16 17l5-5-5-5M21 12H9"/>"#,
        "none" => r#"<circle cx="12" cy="12" r="9"/><path d="m5.7 5.7 12.6 12.6"/>"#,
        "timeline" => r#"<path d="M3 5h8M3 12h13M3 19h6"/><rect x="11" y="3" width="8" height="4" rx="1"/><rect x="16" y="10" width="5" height="4" rx="1"/><rect x="9" y="17" width="9" height="4" rx="1"/>"#,
        "notes" => r#"<path d="M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9z"/><path d="M14 3v6h6M8 13h8M8 17h5"/>"#,
        "format-pane" => r#"<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M15 3v18M18 7.5h-.01M18 11h-.01"/>"#,
        "zoom" => r#"<circle cx="11" cy="11" r="7"/><path d="m21 21-5-5M11 8v6M8 11h6"/>"#,
        "fit" => r#"<path d="M8 3H5a2 2 0 0 0-2 2v3M21 8V5a2 2 0 0 0-2-2h-3M3 16v3a2 2 0 0 0 2 2h3M16 21h3a2 2 0 0 0 2-2v-3"/>"#,
        "play" => r#"<path d="M7 4.5v15a1 1 0 0 0 1.5.9l12-7.5a1 1 0 0 0 0-1.8l-12-7.5A1 1 0 0 0 7 4.5" fill="currentColor"/>"#,
        "play-here" => r#"<rect x="2" y="4" width="20" height="14" rx="2"/><path d="m10 8 5 3-5 3z" fill="currentColor"/><path d="M8 21h8"/>"#,
        "pause" => r#"<rect x="6" y="4" width="4" height="16" rx="1"/><rect x="14" y="4" width="4" height="16" rx="1"/>"#,
        "select" => r#"<path d="M5 3h1M10 3h1M15 3h1M19 3a2 2 0 0 1 2 2M21 9v1M21 14v1M3 9v1M3 14v1M3 19a2 2 0 0 0 2 2M9 21h1M3 5a2 2 0 0 1 2-2"/><path d="m13 13 8 3-3.5 1.5L16 21z"/>"#,
        "library" => r#"<rect x="3" y="3" width="7" height="9" rx="1.5"/><rect x="14" y="3" width="7" height="5" rx="1.5"/><rect x="14" y="12" width="7" height="9" rx="1.5"/><rect x="3" y="16" width="7" height="5" rx="1.5"/>"#,
        "info" => r#"<circle cx="12" cy="12" r="9"/><path d="M12 16v-4M12 8h.01"/>"#,
        "settings" => r#"<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1"/>"#,
        "emphasis" => r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9 7 7M17 17l2.1 2.1M4.9 19.1 7 17M17 7l2.1-2.1"/>"#,
        "path-arc" => r#"<path d="M3 18a9 9 0 0 1 18 0" stroke-dasharray="3 2.5"/><circle cx="3" cy="18" r="1.5" fill="currentColor"/><path d="m18 15 3 3 3-3"/>"#,
        "path-loop" => r#"<path d="M2 18h6a4 4 0 1 1 4-4v4h10" stroke-dasharray="3 2.5"/><circle cx="2" cy="18" r="1.5" fill="currentColor"/>"#,
        "path-custom" => r#"<path d="M3 19c3-9 6 2 9-6s5-6 9-8" stroke-dasharray="3 2.5"/><circle cx="3" cy="19" r="1.5" fill="currentColor"/><circle cx="12" cy="13" r="1.5"/>"#,
        "chevron-down" => r#"<path d="m6 9 6 6 6-6"/>"#,
        "more" => r#"<circle cx="5" cy="12" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/>"#,
        "close" => r#"<path d="M18 6 6 18M6 6l12 12"/>"#,
        "cloud" => r#"<path d="M17.5 19a4.5 4.5 0 1 0-1.4-8.8A7 7 0 1 0 4 15.3"/><path d="M4 15.3A4 4 0 0 0 7 19h10.5"/>"#,
        "check" => r#"<path d="M20 6 9 17l-5-5"/>"#,
        "upload" => r#"<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M17 8l-5-5-5 5M12 3v12"/>"#,
        "design" => r#"<path d="M12 22a1 1 0 0 1 0-20 10 9 0 0 1 10 9 5 5 0 0 1-5 5h-2.3a1.8 1.8 0 0 0-1.3 3c.3.4.5.8.5 1.3A1.6 1.6 0 0 1 12 22"/><circle cx="7.5" cy="10.5" r="1"/><circle cx="12" cy="6.5" r="1"/><circle cx="16.5" cy="10.5" r="1"/>"#,
        _ => r#"<rect x="4" y="4" width="16" height="16" rx="2"/>"#,
    }
}

#[component]
pub fn Icon(name: String, size: Option<u32>) -> Element {
    let size = size.unwrap_or(16);
    rsx! {
        svg {
            class: "studio-icon",
            width: "{size}",
            height: "{size}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            "aria-hidden": "true",
            dangerous_inner_html: "{body(&name)}",
        }
    }
}
