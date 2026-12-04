//! Keyboard helpers shared by the editor's dialogs, menus and custom
//! controls: remembering where focus was so it can go back, keeping Tab
//! inside a modal, arrow-key movement in a menu, and the Enter/Space test
//! for controls that are not real buttons.
//!
//! In the browser these talk to the DOM directly (`browser`); in the Mac app
//! they call the helpers it installs in its windows (`native`).

use std::sync::atomic::{AtomicUsize, Ordering};

use dioxus::prelude::*;

#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(target_arch = "wasm32")]
pub use browser::*;
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

/// A DOM id that is unique for the page's lifetime, for finding an element
/// again.
pub fn next_id(prefix: &str) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{prefix}-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Where an open menu of size `menu` goes beside its button (`left, top,
/// right, bottom`) in a window of size `window`: its left and top, and a
/// height cap when it can't fit. Shared by the browser and the Mac app.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn menu_spot(button: (f64, f64, f64, f64), menu: (f64, f64), window: (f64, f64)) -> (f64, f64, Option<f64>) {
    let ((bl, bt, br, bb), (w, h), (vw, vh)) = (button, menu, window);
    let (gap, edge) = (6.0, 8.0);
    let mut left = bl;
    if left + w > vw - edge {
        left = br - w;
    }
    left = left.max(edge).min((vw - w - edge).max(edge));
    let mut top = bb + gap;
    if top + h > vh - edge && bt - gap - h >= edge {
        top = bt - gap - h;
    }
    top = top.max(edge);
    let cap = (top + h > vh - edge).then_some(vh - top - edge);
    (left, top, cap)
}

/// Enter or Space: what a button treats as a click.
pub fn activates(e: &KeyboardEvent) -> bool {
    matches!(e.key(), Key::Enter) || matches!(e.key(), Key::Character(ref c) if c == " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Code that only the Mac app runs: a `native.rs` (compiled for native
    /// targets only) or the desktop module. Its window has no such policy.
    fn native_only(p: &std::path::Path) -> bool {
        p.file_name().is_some_and(|n| n == "native.rs") || p.components().any(|c| c.as_os_str() == "desktop")
    }

    /// The server's content security policy blocks evaluated script, and a
    /// blocked call panics the app; the browser UIs must use the DOM.
    #[test]
    fn no_browser_code_evaluates_script_text() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let mut found = Vec::new();
        for dir in ["apps/studio/src", "crates/player-ui/src", "crates/render/src"] {
            let mut stack = vec![std::path::PathBuf::from(format!("{root}/{dir}"))];
            while let Some(path) = stack.pop() {
                for entry in std::fs::read_dir(&path).unwrap().flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        stack.push(p);
                    } else if p.extension().is_some_and(|e| e == "rs") && !native_only(&p) {
                        let text = std::fs::read_to_string(&p).unwrap();
                        // Tests (this one names what it looks for) don't run in a page.
                        let text = text.split("#[cfg(test)]").next().unwrap_or_default();
                        let code = text.lines().filter(|l| !l.trim_start().starts_with("//"));
                        if code.into_iter().any(|l| l.contains("document::eval") || l.contains("eval(") || l.contains("Function::new") || l.contains("scormcraft_platform::run(")) {
                            found.push(p.display().to_string());
                        }
                    }
                }
            }
        }
        assert!(found.is_empty(), "these evaluate script text: {found:?}");
    }

    #[test]
    fn a_menu_opens_below_its_button_and_stays_in_the_window() {
        // Room below: under the button, at its left edge.
        assert_eq!(menu_spot((100.0, 50.0, 140.0, 80.0), (200.0, 300.0), (1000.0, 800.0)), (100.0, 86.0, None));
        // Near the right edge: lined up with the button's right edge.
        assert_eq!(menu_spot((900.0, 50.0, 980.0, 80.0), (200.0, 100.0), (1000.0, 800.0)).0, 780.0);
        // No room below: above the button.
        assert_eq!(menu_spot((100.0, 700.0, 140.0, 730.0), (200.0, 300.0), (1000.0, 800.0)).1, 394.0);
        // Room nowhere: below, capped and scrolling.
        assert_eq!(menu_spot((100.0, 100.0, 140.0, 130.0), (200.0, 900.0), (1000.0, 800.0)), (100.0, 136.0, Some(656.0)));
    }

    #[test]
    fn ids_do_not_repeat() {
        assert_ne!(next_id("a"), next_id("a"));
        assert!(next_id("pop").starts_with("pop-"));
    }
}
