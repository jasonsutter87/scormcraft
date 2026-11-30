//! The editor's top: a top bar for the course (title, saving, undo, play),
//! one slim toolbar (insert tools, then controls for whatever is selected,
//! then panel buttons), and the floating panel those buttons open.

mod design;
mod format;
pub(super) mod home;
mod insert;
mod toolbar;
mod topbar;
mod transitions;

use dioxus::prelude::*;

use super::a11y;
use super::icons::Icon;
use super::ui::{Panel, Ui};
use super::Doc;

#[component]
pub fn Ribbon() -> Element {
    let ui = use_context::<Ui>();
    let doc = use_context::<Doc>();
    let has_selection = !doc.selection.read().is_empty();
    // The Format panel has nothing to show once its selection goes away.
    let panel = match (ui.panel)() {
        Some(Panel::Format) if !has_selection => None,
        p => p,
    };
    // In the ribbon layout the toolbar is docked and tabbed: Home is the
    // toolbar, Design and Transitions are tabs that replace it with their
    // groups, in the flow under the tabs instead of floating over the canvas.
    let docked = crate::skin::store::layout() == crate::skin::Layout::Ribbon;
    let tab = match panel {
        Some(p @ (Panel::Design | Panel::Transitions)) if docked => Some(p),
        _ => None,
    };
    rsx! {
        div { class: if docked { "ribbon docked" } else { "ribbon" },
            topbar::TopBar {}
            if docked {
                RibbonTabs { tab }
            }
            div { class: "toolbar-wrap",
                match (tab, panel) {
                    (Some(p), _) => rsx! { PanelCard { panel: p } },
                    (None, p) => rsx! {
                        toolbar::Toolbar { docked }
                        if let Some(p) = p {
                            PanelCard { panel: p }
                        }
                    },
                }
            }
        }
    }
}

/// The tab strip of the docked ribbon: Home (the toolbar), Design, Transitions.
#[component]
fn RibbonTabs(tab: Option<Panel>) -> Element {
    let mut ui = use_context::<Ui>();
    let tabs: [(&str, Option<Panel>); 3] = [("Home", None), ("Design", Some(Panel::Design)), ("Transitions", Some(Panel::Transitions))];
    rsx! {
        div { class: "ribbon-tabs", role: "tablist", "aria-label": "Ribbon",
            for (label, p) in tabs {
                button {
                    key: "{label}",
                    r#type: "button",
                    role: "tab",
                    class: if tab == p { "ribbon-tab on" } else { "ribbon-tab" },
                    "aria-selected": if tab == p { "true" } else { "false" },
                    onclick: move |_| ui.panel.set(p),
                    "{label}"
                }
            }
        }
    }
}

/// A floating panel of grouped settings under the toolbar.
#[component]
fn PanelCard(panel: Panel) -> Element {
    let mut ui = use_context::<Ui>();
    rsx! {
        div { class: "panel-card", role: "dialog", "aria-label": "{panel.label()}",
            onkeydown: move |e| if e.key() == Key::Escape { ui.panel.set(None) },
            div { class: "panel-card-head",
                strong { "{panel.label()}" }
                button { r#type: "button", class: "tool", title: "Close", "aria-label": "Close", onclick: move |_| ui.panel.set(None),
                    Icon { name: "close" }
                }
            }
            div { class: "panel-card-body",
                match panel {
                    Panel::Design => rsx! { design::DesignTab {} },
                    Panel::Transitions => rsx! { transitions::TransitionsTab {} },
                    Panel::Format => rsx! { format::FormatTab {} },
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Toolbar building blocks
// ---------------------------------------------------------------------------

/// A compact toolbar button: an icon, optionally with a short label.
#[component]
pub fn Tool(icon: String, title: String, onclick: EventHandler<()>, label: Option<String>, disabled: Option<bool>, active: Option<bool>) -> Element {
    // Only a toggle says whether it is pressed; a plain command doesn't.
    let pressed = active.map(|a| if a { "true" } else { "false" });
    let active = active.unwrap_or(false);
    rsx! {
        button {
            r#type: "button",
            class: if active { "tool active" } else { "tool" },
            "aria-pressed": pressed,
            "aria-label": "{title}",
            title: "{title}",
            disabled: disabled.unwrap_or(false),
            onclick: move |_| onclick.call(()),
            Icon { name: icon, size: 18 }
            if let Some(l) = label { span { "{l}" } }
        }
    }
}

/// A toolbar button that opens a file picker and hands over the chosen file.
#[component]
pub fn ToolUpload(icon: String, title: String, accept: String, on_pick: EventHandler<FormEvent>, label: Option<String>) -> Element {
    rsx! {
        label { class: "tool studio-file", title: "{title}",
            Icon { name: icon, size: 18 }
            if let Some(l) = label { span { "{l}" } }
            input { r#type: "file", "aria-label": "{title}", accept: "{accept}", onchange: move |e| on_pick.call(e) }
        }
    }
}

/// A toolbar button with a menu under it. Choosing an item, or clicking
/// anywhere else, closes the menu; so does Escape, which puts focus back on
/// the button. Arrow keys move between the items.
#[component]
pub fn Popover(icon: String, title: String, children: Element, label: Option<String>, disabled: Option<bool>, wide: Option<bool>) -> Element {
    let mut open = use_signal(|| false);
    rsx! {
        div { class: "tool-pop",
            button {
                r#type: "button",
                class: if open() { "tool open" } else { "tool" },
                title: "{title}",
                "aria-label": "{title}",
                "aria-haspopup": "menu",
                "aria-expanded": if open() { "true" } else { "false" },
                disabled: disabled.unwrap_or(false),
                onclick: move |_| open.toggle(),
                Icon { name: icon, size: 18 }
                if let Some(l) = label { span { "{l}" } }
                Icon { name: "chevron-down", size: 12 }
            }
            if open() {
                PopoverMenu { class: if wide.unwrap_or(false) { "popover wide" } else { "popover" }, label: title.clone(), open, {children} }
            }
        }
    }
}

/// The open menu under a [`Popover`] or the account button: a click-away
/// scrim and the items. A component of its own so focus moves into the menu
/// when it opens and back to the button when it closes. A menu that would
/// run past the right edge of the window opens leftwards from its button.
#[component]
pub fn PopoverMenu(class: String, label: String, open: Signal<bool>, children: Element) -> Element {
    let dom_id = use_hook(|| a11y::next_id("popover"));
    let opener = a11y::use_return_focus();
    let mut flip = use_signal(|| false);
    let class = if flip() { format!("{class} right") } else { class };
    rsx! {
        div { class: "popover-backdrop", "aria-hidden": "true", onclick: move |_| open.set(false) }
        div {
            id: "{dom_id}",
            class: "{class}",
            role: "menu",
            "aria-label": "{label}",
            onmounted: {
                let dom_id = dom_id.clone();
                move |_| {
                    let id = dom_id.clone();
                    spawn(async move {
                        if a11y::overflows_right(&id).await {
                            flip.set(true);
                        }
                    });
                    a11y::menu_keys(&dom_id, &opener)
                }
            },
            onclick: move |_| open.set(false),
            onkeydown: move |e| {
                // The arrows move between items; they are not for the page behind.
                e.stop_propagation();
                if e.key() == Key::Escape {
                    open.set(false);
                }
            },
            {children}
        }
    }
}

/// One choice in a popover menu.
#[component]
pub fn MenuItem(icon: String, label: String, onclick: EventHandler<()>, hint: Option<String>, disabled: Option<bool>) -> Element {
    rsx! {
        button { r#type: "button", role: "menuitem", class: "popover-item", disabled: disabled.unwrap_or(false), onclick: move |_| onclick.call(()),
            Icon { name: icon, size: 18 }
            span { "{label}" }
            if let Some(h) = hint { kbd { "{h}" } }
        }
    }
}

/// A thin rule between clusters of tools.
#[component]
pub fn Divider() -> Element {
    rsx! { span { class: "tool-divider", role: "separator" } }
}

// ---------------------------------------------------------------------------
// Panel building blocks
// ---------------------------------------------------------------------------

/// A labelled group of controls, separated from its neighbours by a rule.
#[component]
pub fn Group(label: String, children: Element) -> Element {
    rsx! {
        div { class: "ribbon-group", role: "group", "aria-label": "{label}",
            div { class: "ribbon-group-items", {children} }
            div { class: "ribbon-group-label", "{label}" }
        }
    }
}

/// A column of small controls.
#[component]
pub fn Stack(children: Element) -> Element {
    rsx! { div { class: "ribbon-stack", {children} } }
}

/// A row of small controls inside a stack.
#[component]
pub fn Row(children: Element) -> Element {
    rsx! { div { class: "ribbon-row", {children} } }
}

/// A tile button: an icon over a label.
#[component]
pub fn Big(icon: String, label: String, onclick: EventHandler<()>, disabled: Option<bool>, active: Option<bool>, title: Option<String>) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: if active.unwrap_or(false) { "ribbon-big active" } else { "ribbon-big" },
            "aria-pressed": active.map(|a| if a { "true" } else { "false" }),
            title: title.unwrap_or_default(),
            disabled: disabled.unwrap_or(false),
            onclick: move |_| onclick.call(()),
            Icon { name: icon, size: 22 }
            span { "{label}" }
        }
    }
}

/// A small button: 16px icon, optionally with a label beside it.
#[component]
pub fn Small(icon: String, label: Option<String>, onclick: EventHandler<()>, disabled: Option<bool>, active: Option<bool>, title: Option<String>) -> Element {
    let aria = label.clone().or(title.clone()).unwrap_or_default();
    let tip = title.clone().or(label.clone()).unwrap_or_default();
    rsx! {
        button {
            r#type: "button",
            class: if active.unwrap_or(false) { "ribbon-small active" } else { "ribbon-small" },
            "aria-pressed": active.map(|a| if a { "true" } else { "false" }),
            "aria-label": "{aria}",
            title: "{tip}",
            disabled: disabled.unwrap_or(false),
            onclick: move |_| onclick.call(()),
            Icon { name: icon }
            if let Some(l) = label { span { "{l}" } }
        }
    }
}

/// A large button that opens a file picker and hands over the chosen file.
#[component]
pub fn BigUpload(icon: String, label: String, accept: String, on_pick: EventHandler<FormEvent>) -> Element {
    rsx! {
        label { class: "ribbon-big studio-file", title: "{label}",
            Icon { name: icon, size: 22 }
            span { "{label}" }
            input { r#type: "file", accept: "{accept}", onchange: move |e| on_pick.call(e) }
        }
    }
}

/// A compact labelled number box. Typing merges into one undo step; leaving
/// the box ends it.
#[component]
pub fn NumberBox(label: String, value: f64, on_change: EventHandler<f64>, step: Option<f64>, disabled: Option<bool>, unit: Option<String>) -> Element {
    let doc = use_context::<Doc>();
    rsx! {
        label { class: "ribbon-number",
            span { "{label}" }
            input {
                r#type: "number",
                step: "{step.unwrap_or(1.0)}",
                disabled: disabled.unwrap_or(false),
                value: "{(value * 100.0).round() / 100.0}",
                oninput: move |e| if let Ok(v) = e.value().parse::<f64>() { if v.is_finite() { on_change.call(v) } },
                onblur: move |_| doc.seal(),
                onkeydown: move |e| e.stop_propagation(),
            }
            if let Some(u) = unit { span { class: "ribbon-unit", "{u}" } }
        }
    }
}

/// A colour swatch button over a native colour picker.
#[component]
pub fn ColorPick(icon: String, label: String, value: String, on_pick: EventHandler<String>, disabled: Option<bool>) -> Element {
    let doc = use_context::<Doc>();
    let hex = if value.len() == 7 && value.starts_with('#') { value.clone() } else { "#000000".into() };
    rsx! {
        label { class: if disabled.unwrap_or(false) { "ribbon-small ribbon-color disabled" } else { "ribbon-small ribbon-color" }, title: "{label}",
            Icon { name: icon }
            span { class: "ribbon-swatch", style: "background:{hex};" }
            input {
                r#type: "color",
                "aria-label": "{label}",
                disabled: disabled.unwrap_or(false),
                value: "{hex}",
                oninput: move |e| on_pick.call(e.value()),
                onchange: move |_| doc.seal(),
            }
        }
    }
}

/// A hint shown in place of controls that need a selection.
#[component]
pub fn Hint(text: String) -> Element {
    rsx! { div { class: "ribbon-hint", "{text}" } }
}
