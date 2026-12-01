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

/// Pin an open menu to the window beside the button that opened it, so a
/// panel that scrolls (the docked side panel) can't clip it: below the
/// button, moved left to stay inside the window, above it when there is no
/// room below, and scrolling when it is taller than the space it has.
pub fn place_menu(id: &str) {
    scormcraft_platform::run(&format!("({PLACE_MENU_JS})({});", scormcraft_platform::js_str(id)));
}

const PLACE_MENU_JS: &str = "function (id) {
  const m = document.getElementById(id); if (!m || !m.parentElement) return;
  const b = m.parentElement.querySelector(':scope > button, :scope > [aria-haspopup]') || m.parentElement;
  const a = b.getBoundingClientRect(), W = window.innerWidth, H = window.innerHeight, gap = 6, edge = 8;
  m.style.position = 'fixed'; m.style.right = 'auto'; m.style.bottom = 'auto';
  const w = m.offsetWidth, h = m.offsetHeight;
  let left = a.left; if (left + w > W - edge) left = a.right - w;
  left = Math.min(Math.max(edge, left), Math.max(edge, W - w - edge));
  let top = a.bottom + gap;
  if (top + h > H - edge && a.top - gap - h >= edge) top = a.top - gap - h;
  top = Math.max(edge, top);
  m.style.left = left + 'px'; m.style.top = top + 'px';
  if (top + h > H - edge) { m.style.maxHeight = (H - top - edge) + 'px'; m.style.overflowY = 'auto'; }
}";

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
        p.file_name().is_some_and(|n| n == "native.rs") || p.components().any(|c| c.as_os_str() == "desktop") || p.ends_with("editor/a11y/mod.rs")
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
    fn ids_do_not_repeat() {
        assert_ne!(next_id("a"), next_id("a"));
        assert!(next_id("pop").starts_with("pop-"));
    }
}
