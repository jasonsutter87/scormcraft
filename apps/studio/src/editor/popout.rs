//! Pop-out panes: Notes, Layers, Timeline or Format in a window of their
//! own, to put on a second screen.
//!
//! The window is a same-origin popup, and the pane in it is rendered by a
//! second VirtualDom on this page that shares the editor's `Doc` and `Ui`.
//! There is no copy to keep in sync: both windows read and edit the same
//! signals, so a change in either shows in both at once, and undo covers
//! both. While a pane is out the editor doesn't dock it. Closing the window
//! (or the pane's own close button, or its status-bar toggle) docks it again.
//!
//! In the Mac app the window is a native one, with its own web view and the
//! same second VirtualDom (see `native`).

use dioxus::prelude::*;

use super::icons::Icon;
use super::ui::{Popout, Ui};
use super::Doc;
use crate::i18n::tr;
use crate::trf;

#[cfg(not(feature = "desktop"))]
pub use browser::{dock, pop_out};
#[cfg(feature = "desktop")]
pub use native::{dock, pop_out};

impl Popout {
    fn key(self) -> &'static str {
        match self {
            Popout::Notes => "notes",
            Popout::Layers => "layers",
            Popout::Timeline => "timeline",
            Popout::Format => "format",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Popout::Notes => tr("Notes"),
            Popout::Layers => tr("Layers"),
            Popout::Timeline => tr("Timeline"),
            Popout::Format => tr("Format"),
        }
    }

    /// The window's first size, in CSS pixels.
    fn size(self) -> (u32, u32) {
        match self {
            Popout::Notes => (640, 360),
            Popout::Layers => (320, 720),
            Popout::Timeline => (1100, 420),
            Popout::Format => (360, 820),
        }
    }

    /// Whether the editor wants the pane shown at all.
    fn wanted(self, ui: Ui) -> bool {
        match self {
            Popout::Notes => (ui.notes)(),
            Popout::Layers => (ui.layers_pane)(),
            Popout::Timeline => (ui.timeline)(),
            Popout::Format => (ui.format_pane)(),
        }
    }
}

/// Provided inside a pop-out window, so a pane can tell where it is.
#[derive(Clone, Copy)]
pub struct InPopout;

/// Whether `which` is out in a window of its own.
pub fn is_out(ui: Ui, which: Popout) -> bool {
    ui.popped.read().contains(&which)
}

#[cfg(not(feature = "desktop"))]
mod browser {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use dioxus::prelude::*;
    use futures_util::future::{abortable, AbortHandle};

    use super::{popout_root, Root};
    use crate::editor::ui::{Popout, Ui};
    use crate::editor::Doc;
    use crate::i18n::tr;

    thread_local! {
        /// The open windows, with the handle that stops each one's VirtualDom.
        static OPEN: RefCell<BTreeMap<Popout, (web_sys::Window, AbortHandle)>> = const { RefCell::new(BTreeMap::new()) };
    }

    /// Open `which` in a window of its own, or bring its window forward.
    pub fn pop_out(doc: Doc, mut ui: Ui, which: Popout) {
        if let Some(win) = OPEN.with(|o| o.borrow().get(&which).map(|(w, _)| w.clone())) {
            if !win.closed().unwrap_or(true) {
                let _ = win.focus();
                return;
            }
        }
        let Some(main) = web_sys::window() else { return };
        let (w, h) = which.size();
        let opened = main.open_with_url_and_target_and_features("", &format!("scormcraft-{}", which.key()), &format!("popup,width={w},height={h}"));
        let Ok(Some(win)) = opened else {
            let mut last_error = doc.last_error;
            last_error.set(Some(tr("The browser blocked the new window. Allow pop-ups for SCORMCraft and try again.").into()));
            return;
        };
        let (Some(pdoc), Some(src)) = (win.document(), main.document()) else { return };
        let (Some(head), Some(body)) = (pdoc.head(), pdoc.body()) else { return };
        pdoc.set_title(&format!("{} · SCORMCraft", which.title()));
        head.set_inner_html("");
        body.set_inner_html("");
        // The studio's styles, copied so the pane looks the same.
        if let Ok(sheets) = src.query_selector_all("link[rel=stylesheet], style") {
            for i in 0..sheets.length() {
                if let Some(node) = sheets.item(i) {
                    if let Ok(copy) = pdoc.import_node_with_deep(&node, true) {
                        let _ = head.append_child(&copy);
                    }
                }
            }
        }
        share_event_types(&main, &win);
        body.set_class_name(&format!("studio-popout popout-{}", which.key()));
        // The root is made by this page's document, not the window's: dioxus
        // creates every node with its root's document, and nodes from the
        // window's own JavaScript realm fail wasm-bindgen's type checks. It moves
        // into the window once dioxus has taken note of it, and the nodes added
        // to it later move with it.
        let Ok(root) = src.create_element("div") else { return };

        let vdom = VirtualDom::new_with_props(popout_root, Root { doc, ui, which });
        let (run, handle) = abortable(dioxus::web::run(vdom, dioxus::web::Config::new().rootelement(root.clone())));
        wasm_bindgen_futures::spawn_local(async move {
            let _ = run.await;
        });
        wasm_bindgen_futures::spawn_local(async move {
            scormcraft_platform::sleep(0).await;
            let _ = body.append_child(&root);
        });
        OPEN.with(|o| o.borrow_mut().insert(which, (win.clone(), handle)));
        ui.popped.write().insert(which);

        // Dock the pane again once the window closes, however it closes. At the
        // root: the button that opened the window goes with the docked pane.
        dioxus::core::spawn_forever(async move {
            loop {
                scormcraft_platform::sleep(400).await;
                if win.closed().unwrap_or(true) {
                    break;
                }
            }
            dock(ui, which);
        });
    }

    /// The DOM event types dioxus tells apart.
    const EVENT_TYPES: [&str; 17] = [
        "Event", "UIEvent", "MouseEvent", "PointerEvent", "WheelEvent", "DragEvent", "KeyboardEvent", "FocusEvent",
        "InputEvent", "CompositionEvent", "ClipboardEvent", "AnimationEvent", "TransitionEvent", "TouchEvent",
        "CustomEvent", "SubmitEvent", "ToggleEvent",
    ];

    /// Make `win`'s events pass for this page's. dioxus drops an event unless it
    /// is an `instanceof` the type its name implies, checked against this page's
    /// classes, and the window's events are made by its own. Chaining each of
    /// the window's event prototypes onto this page's matching one makes the
    /// check pass for that type alone, and the event keeps its own fields.
    fn share_event_types(main: &web_sys::Window, win: &web_sys::Window) {
        use web_sys::js_sys::{Object, Reflect};
        use web_sys::wasm_bindgen::{JsCast, JsValue};
        let proto = |w: &web_sys::Window, name: &str| -> Option<Object> {
            let class = Reflect::get(w, &JsValue::from_str(name)).ok().filter(|c| !c.is_undefined())?;
            // Not dyn_into: that is an instanceof this page's Object, which the
            // window's objects are not either.
            let proto = Reflect::get(&class, &JsValue::from_str("prototype")).ok()?;
            proto.is_object().then(|| proto.unchecked_into::<Object>())
        };
        for name in EVENT_TYPES {
            if let (Some(theirs), Some(ours)) = (proto(win, name), proto(main, name)) {
                Object::set_prototype_of(&theirs, &ours);
            }
        }
    }

    /// Close `which`'s window, if it is out, and dock the pane.
    pub fn dock(mut ui: Ui, which: Popout) {
        if let Some((win, handle)) = OPEN.with(|o| o.borrow_mut().remove(&which)) {
            handle.abort();
            let _ = win.close();
        }
        if ui.popped.peek().contains(&which) {
            ui.popped.write().remove(&which);
        }
    }
}

#[cfg(feature = "desktop")]
mod native {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::rc::Weak;

    use dioxus::desktop::{Config, DesktopService, LogicalSize, WindowBuilder};
    use dioxus::prelude::*;

    use super::{popout_root, Root};
    use crate::editor::ui::{Popout, Ui};
    use crate::editor::Doc;

    thread_local! {
        /// The open windows.
        static OPEN: RefCell<BTreeMap<Popout, Weak<DesktopService>>> = const { RefCell::new(BTreeMap::new()) };
    }

    /// Open `which` in a window of its own, or bring its window forward.
    pub fn pop_out(doc: Doc, mut ui: Ui, which: Popout) {
        if let Some(win) = OPEN.with(|o| o.borrow().get(&which).and_then(Weak::upgrade)) {
            win.window.set_focus();
            return;
        }
        let (w, h) = which.size();
        let window = WindowBuilder::new().with_title(format!("{} · SCORMCraft", which.title())).with_inner_size(LogicalSize::new(w as f64, h as f64));
        let vdom = VirtualDom::new_with_props(popout_root, Root { doc, ui, which });
        let pending = dioxus::desktop::window().new_window(vdom, Config::new().with_window(window));
        ui.popped.write().insert(which);
        // Dock the pane again once the window closes, however it closes.
        dioxus::core::spawn_forever(async move {
            let Ok(ctx) = pending.try_resolve().await else {
                dock(ui, which);
                return;
            };
            let weak = std::rc::Rc::downgrade(&ctx);
            drop(ctx);
            OPEN.with(|o| o.borrow_mut().insert(which, weak.clone()));
            loop {
                scormcraft_platform::sleep(400).await;
                if weak.upgrade().is_none() {
                    break;
                }
            }
            OPEN.with(|o| o.borrow_mut().remove(&which));
            dock(ui, which);
        });
    }

    /// Close `which`'s window, if it is out, and dock the pane.
    pub fn dock(mut ui: Ui, which: Popout) {
        if let Some(win) = OPEN.with(|o| o.borrow_mut().remove(&which)).and_then(|w| w.upgrade()) {
            win.close();
        }
        if ui.popped.peek().contains(&which) {
            ui.popped.write().remove(&which);
        }
    }
}

/// Close every pop-out window: the editor is going away.
pub fn dock_all(ui: Ui) {
    for which in [Popout::Notes, Popout::Layers, Popout::Timeline, Popout::Format] {
        dock(ui, which);
    }
}

#[derive(Clone)]
struct Root {
    doc: Doc,
    ui: Ui,
    which: Popout,
}

fn popout_root(Root { doc, ui, which }: Root) -> Element {
    use_context_provider(|| doc);
    use_context_provider(|| ui);
    use_context_provider(|| InPopout);
    use_context_provider(|| scormcraft_render::components::StatePreview(ui.state_preview));
    // The pane's close button (or its toggle in the editor) closes the window.
    let wanted = which.wanted(ui);
    use_effect(use_reactive!(|wanted| if !wanted {
        dock(ui, which);
    }));
    // A native window starts empty: it gets the studio's styles, the class
    // the browser version gives the window's body, and the server's files.
    #[cfg(feature = "desktop")]
    use_hook(move || crate::desktop::set_body_class(&format!("studio-popout popout-{}", which.key())));
    if !wanted {
        return rsx! {};
    }
    rsx! {
        if cfg!(feature = "desktop") {
            document::Style { {scormcraft_player_ui::STYLES} }
            document::Style { {crate::STYLES} }
            crate::SkinStyle {}
            crate::DesktopFiles {}
        }
        div { class: "studio popout",
            match which {
                Popout::Notes => rsx! { super::notes::NotesPane {} },
                Popout::Layers => rsx! { super::layers::LayersPane {} },
                Popout::Timeline => rsx! { super::timeline::TimelinePane {} },
                Popout::Format => rsx! { super::inspector::Inspector {} },
            }
        }
    }
}

/// The button that sends a pane to its own window. Not shown in that window.
#[component]
pub fn PopOutButton(which: Popout) -> Element {
    let doc = use_context::<Doc>();
    let ui = use_context::<Ui>();
    if try_consume_context::<InPopout>().is_some() {
        return rsx! {};
    }
    let title = trf!("Open {name} in a new window", name = which.title());
    rsx! {
        button {
            r#type: "button",
            class: "tool popout-button",
            title: "{title}",
            "aria-label": "{title}",
            onclick: move |_| pop_out(doc, ui, which),
            Icon { name: "popout", size: 16 }
        }
    }
}
