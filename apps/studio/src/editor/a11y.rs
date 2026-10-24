//! Keyboard helpers shared by the editor's dialogs, menus and custom
//! controls: remembering where focus was so it can go back, keeping Tab
//! inside a modal, arrow-key movement in a menu, and the Enter/Space test
//! for controls that are not real buttons.

use std::sync::atomic::{AtomicUsize, Ordering};

use dioxus::document::eval;
use dioxus::prelude::*;

/// What Tab can reach.
const FOCUSABLE: &str = r#"a[href],button:not([disabled]),input:not([disabled]):not([type=hidden]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])"#;

/// A DOM id that is unique for the page's lifetime, for scripts to find an
/// element by.
pub fn next_id(prefix: &str) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{prefix}-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Enter or Space: what a button treats as a click.
pub fn activates(e: &KeyboardEvent) -> bool {
    matches!(e.key(), Key::Enter) || matches!(e.key(), Key::Character(ref c) if c == " ")
}

/// Remember the focused element now and give focus back to it when the
/// calling component goes away. Call it from a component that is mounted
/// when a dialog or menu opens: the element in focus is still the one that
/// opened it, because the new markup is not on the page yet. A dialog opened
/// from a menu item goes back to what opened the menu, since the item is
/// gone by then. Returns a token that [`menu_keys`] takes for a menu.
pub fn use_return_focus() -> String {
    let token = use_hook(|| {
        let token = next_id("return");
        eval(&format!(
            r#"let el = document.activeElement;
            const menu = el && el.closest && el.closest('[role="menu"]');
            if (menu && menu.__podiumOpener) el = menu.__podiumOpener;
            (window.__podiumReturn = window.__podiumReturn || {{}})["{token}"] = el;"#
        ));
        token
    });
    let owned = token.clone();
    use_drop(move || {
        eval(&format!(
            r#"const saved = window.__podiumReturn || {{}}, el = saved["{owned}"];
            delete saved["{owned}"];
            if (el && el.isConnected && el.focus) setTimeout(() => el.focus(), 0);"#
        ));
    });
    token
}

/// Keep Tab and Shift+Tab inside element `id`, wrapping at the ends. Call it
/// from the element's `onmounted`.
pub fn trap_focus(id: &str) {
    eval(&format!(
        r#"const root = document.getElementById("{id}");
        if (root && !root.__podiumTrap) {{
          root.__podiumTrap = true;
          root.addEventListener("keydown", (e) => {{
            if (e.key !== "Tab") return;
            const all = [...root.querySelectorAll('{FOCUSABLE}')].filter((n) => n.getClientRects().length);
            if (!all.length) {{ e.preventDefault(); root.focus(); return; }}
            const first = all[0], last = all[all.length - 1], at = document.activeElement;
            if (e.shiftKey && (at === first || at === root)) {{ e.preventDefault(); last.focus(); }}
            else if (!e.shiftKey && at === last) {{ e.preventDefault(); first.focus(); }}
          }});
        }}"#
    ));
}

/// Make element `id` a keyboard menu: focus its first item, move between
/// items with the arrow keys, Home and End, and keep Tab among them. Call it
/// from the menu's `onmounted`; `opener` is the token [`use_return_focus`]
/// gave, so a dialog a menu item opens knows where to return.
pub fn menu_keys(id: &str, opener: &str) {
    eval(&format!(
        r#"const root = document.getElementById("{id}");
        if (root && !root.__podiumMenu) {{
          root.__podiumMenu = true;
          root.__podiumOpener = (window.__podiumReturn || {{}})["{opener}"];
          const items = () => [...root.querySelectorAll('[role="menuitem"]:not([disabled])')];
          items()[0]?.focus();
          root.addEventListener("keydown", (e) => {{
            const all = items(), at = all.indexOf(document.activeElement), n = all.length;
            if (!n) return;
            let to = -1;
            if (e.key === "ArrowDown" || (e.key === "Tab" && !e.shiftKey)) to = (at + 1) % n;
            else if (e.key === "ArrowUp" || (e.key === "Tab" && e.shiftKey)) to = (at - 1 + n) % n;
            else if (e.key === "Home") to = 0;
            else if (e.key === "End") to = n - 1;
            else return;
            e.preventDefault();
            all[to].focus();
          }});
        }}"#
    ));
}

/// The top-left of element `id` in client coordinates, or the page's middle
/// if it is not there. Where a keyboard-opened context menu appears.
pub async fn anchor_of(id: &str) -> (f64, f64) {
    let mut ev = eval(&format!(
        r#"const r = document.getElementById("{id}")?.getBoundingClientRect(); dioxus.send(r ? [r.left + 8, r.top + 8] : [innerWidth / 2, innerHeight / 2]);"#
    ));
    ev.recv::<(f64, f64)>().await.unwrap_or((80.0, 80.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_do_not_repeat() {
        assert_ne!(next_id("a"), next_id("a"));
        assert!(next_id("pop").starts_with("pop-"));
    }
}
