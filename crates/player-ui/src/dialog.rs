//! A modal: the page behind it is out of reach, Tab stays inside, Escape
//! closes it and focus goes back to where it was.

use dioxus::prelude::*;

use crate::focus;

fn next_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(1);
    format!("scormcraft-dialog-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// What had focus when the dialog opened, to give it back on close.
struct Return(Option<focus::Focusable>);

impl Drop for Return {
    fn drop(&mut self) {
        focus::focus_later(self.0.take());
    }
}

#[component]
pub fn Dialog(
    /// What a screen reader calls it.
    label: String,
    class: String,
    on_close: EventHandler<()>,
    /// `alertdialog` for a verdict the learner must read.
    #[props(default = "dialog")]
    role: &'static str,
    /// Whether Escape closes it.
    #[props(default = true)]
    escapable: bool,
    /// Id of the element that explains it, for a screen reader.
    #[props(default)]
    described_by: Option<&'static str>,
    children: Element,
) -> Element {
    let id = use_hook(next_id);
    use_hook(|| std::rc::Rc::new(Return(focus::active())));
    rsx! {
        div {
            id: "{id}",
            class: "{class}",
            role,
            "aria-modal": "true",
            "aria-label": "{label}",
            "aria-describedby": described_by,
            tabindex: "-1",
            onmounted: {
                let id = id.clone();
                move |_| focus::focus_first(&id)
            },
            onkeydown: {
                let id = id.clone();
                move |e| {
                    // Keys typed here are the dialog's, not slide navigation.
                    e.stop_propagation();
                    if e.key() == Key::Escape && escapable {
                        on_close.call(());
                    } else {
                        focus::trap_tab(&id, &e);
                    }
                }
            },
            {children}
        }
    }
}
