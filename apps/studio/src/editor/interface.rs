//! Simple or Advanced interface. Simple hides the tabs, panes and sections
//! that most authors never need (animation, triggers,
//! layers, timeline, Story View) so the studio is calmer to edit text, check
//! quizzes, preview and publish. Nothing is removed or disabled: a slide with
//! triggers or layers keeps working, and Advanced shows everything again.
//!
//! The choice is kept like the language (`i18n.rs`). Components read
//! [`simple`] where they build tabs and panes, so they redraw when it changes;
//! what is shown in each mode is decided by the plain functions below.

use std::sync::atomic::{AtomicBool, Ordering};

use dioxus::prelude::*;
use scormcraft_core::schema::{Slide, TriggerAction};

use super::ribbon::TabId;
use super::ui::{Panel, Ui};
use super::Doc;
use crate::i18n::tr;
use crate::trf;

/// Local-storage key for the chosen interface.
const KEY: &str = "scormcraft.interface";

/// The choice, readable from any window (pop-outs have their own dioxus app).
static NOW: AtomicBool = AtomicBool::new(false);
/// The choice as the main window follows it; [`use_sync`] mirrors it into
/// `Ui::interface`, which the pop-out windows share and redraw on.
static SIMPLE: GlobalSignal<bool> = Signal::global(|| NOW.load(Ordering::Relaxed));

/// Whether the Simple interface is in use; reading it redraws the caller when it changes.
pub fn simple() -> bool {
    if dioxus::core::Runtime::try_current().is_some() {
        match try_consume_context::<Ui>() {
            Some(ui) => drop(ui.interface.read()),
            None => drop(SIMPLE.read()),
        }
    }
    NOW.load(Ordering::Relaxed)
}

fn apply(simple: bool) {
    NOW.store(simple, Ordering::Relaxed);
    if *SIMPLE.peek() != simple {
        *SIMPLE.write() = simple;
    }
}

/// The choice now, without subscribing anyone to it.
pub(super) fn simple_now() -> bool {
    NOW.load(Ordering::Relaxed)
}

/// Switch interface and keep the choice.
pub fn set(simple: bool) {
    apply(simple);
    crate::page::storage_set(KEY, if simple { "simple" } else { "advanced" });
}

/// Whether a kept choice means Simple. Without one the studio is as it always
/// was (Advanced), so nobody's tools go missing after an update.
fn is_simple(kept: Option<&str>) -> bool {
    kept == Some("simple")
}

/// Read the kept choice as the studio starts; Advanced when there is none.
pub async fn load() {
    if is_simple(crate::page::storage_get(KEY).await.as_deref()) {
        apply(true);
    }
}

/// In the browser, read the choice before the first draw so Simple doesn't flash Advanced.
#[cfg(all(target_arch = "wasm32", not(feature = "desktop")))]
pub fn preload() {
    let kept = web_sys::window().and_then(|w| w.local_storage().ok().flatten()).and_then(|s| s.get_item(KEY).ok().flatten());
    NOW.store(is_simple(kept.as_deref()), Ordering::Relaxed);
}

/// In the editor: mirror the choice into `ui`, and close what Simple hides
/// (Story View, the Design and Transitions panels) as it is entered.
pub fn use_sync(mut ui: Ui) {
    use_effect(move || {
        let on = *SIMPLE.read();
        if *ui.interface.peek() != on {
            ui.interface.set(on);
        }
        if on {
            if *ui.story.peek() {
                ui.story.set(false);
            }
            if matches!(*ui.panel.peek(), Some(Panel::Design | Panel::Transitions)) {
                ui.panel.set(None);
            }
        }
    });
}

/// A pane or panel that Simple hides. Notes, Format (properties) and Review stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Triggers,
    Animation,
    Timeline,
    Layers,
    Story,
}

pub fn pane_visible(_pane: Pane, simple: bool) -> bool {
    !simple
}

/// Design, Transitions, Animations and View are hidden in Simple. Home, Insert,
/// Slides, Format (while something is selected) and Help stay.
pub fn tab_visible(id: TabId, simple: bool) -> bool {
    !(simple && matches!(id, TabId::Design | TabId::Transitions | TabId::Animations | TabId::View))
}

/// Groups hidden inside tabs that stay: Home > Drawing (shape colours, arrange),
/// Slides > Course (variables) and Slides > Scenes (Story View; New Scene is in Insert).
pub fn group_visible(tab: TabId, group: &str, simple: bool) -> bool {
    !(simple && matches!((tab, group), (TabId::Home, "Drawing") | (TabId::Slides, "Course" | "Scenes")))
}

/// Actions that imported courses put on almost every slide (gating, scores, tabs
/// and accordions): they are not a reason to warn. The layers they show are
/// edited from the buttons in [`AdvancedNotice`].
fn is_plain(action: &TriggerAction) -> bool {
    matches!(
        action,
        TriggerAction::LockNavigation { .. }
            | TriggerAction::UnlockNavigation { .. }
            | TriggerAction::SetVariable { .. }
            | TriggerAction::ShowLayer { .. }
            | TriggerAction::HideLayer { .. }
            | TriggerAction::ToggleLayer { .. }
    )
}

/// Whether the slide has triggers that do more than gate navigation, set
/// variables or show layers. Layers alone are not advanced: Simple lists them.
pub fn uses_advanced(slide: &Slide) -> bool {
    slide.base.triggers.iter().any(|t| !t.actions.iter().all(is_plain))
}

/// A discreet strip over the slide in Simple: the slide's layers, each one to
/// edit (tabs and accordions from imports keep their text there), and a note when
/// it has triggers that only Advanced can edit.
#[component]
pub fn AdvancedNotice() -> Element {
    let doc = use_context::<Doc>();
    if !simple() {
        return rsx! {};
    }
    let Some(slide) = doc.current_slide() else { return rsx! {} };
    let advanced = uses_advanced(&slide);
    if !advanced && slide.base.layers.is_empty() {
        return rsx! {};
    }
    let active = doc.active_layer();
    rsx! {
        div { class: "interface-notice",
            if advanced {
                span { {tr("This slide uses advanced triggers. Switch to the Advanced interface to edit them.")} }
                button { r#type: "button", onclick: move |_| set(false), {tr("Show all features")} }
            }
            for layer in slide.base.layers.iter() {
                button {
                    key: "{layer.id}",
                    r#type: "button",
                    "aria-current": if active.as_ref() == Some(&layer.id) { "true" } else { "false" },
                    onclick: {
                        let id = layer.id.clone();
                        move |_| doc.edit_layer(Some(id.clone()))
                    },
                    {trf!("Edit: {name}", name = layer.name)}
                }
            }
        }
    }
}

/// The Simple | Advanced switch in the status bar.
#[component]
pub fn InterfaceSwitch() -> Element {
    let on = simple();
    rsx! {
        span { class: "statusbar-device", role: "group", "aria-label": tr("Interface"),
            span { class: "statusbar-percent", {tr("Interface")} ":" }
            button { r#type: "button", class: if on { "statusbar-toggle on" } else { "statusbar-toggle" }, "aria-pressed": if on { "true" } else { "false" }, onclick: move |_| set(true), {tr("Simple")} }
            button { r#type: "button", class: if on { "statusbar-toggle" } else { "statusbar-toggle on" }, "aria-pressed": if on { "false" } else { "true" }, onclick: move |_| set(false), {tr("Advanced")} }
        }
    }
}

/// The Interface setting for File > Settings, beside Language.
#[component]
pub fn InterfacePicker() -> Element {
    let on = simple();
    rsx! {
        label { class: "skin-row",
            span { {tr("Interface")} }
            select {
                "aria-label": tr("Interface"),
                onchange: move |e: FormEvent| set(e.value() != "advanced"),
                option { value: "simple", selected: on, {tr("Simple")} }
                option { value: "advanced", selected: !on, {tr("Advanced")} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [TabId; 9] = [TabId::Home, TabId::Insert, TabId::Slides, TabId::Format, TabId::Design, TabId::Transitions, TabId::Animations, TabId::View, TabId::Help];

    #[test]
    fn simple_is_only_on_once_chosen() {
        assert!(!is_simple(None) && !is_simple(Some("advanced")) && !is_simple(Some("?")));
        assert!(is_simple(Some("simple")));
    }

    #[test]
    fn advanced_shows_everything() {
        assert!(ALL.iter().all(|&t| tab_visible(t, false)));
        assert!(group_visible(TabId::Home, "Drawing", false) && group_visible(TabId::Slides, "Course", false));
        for p in [Pane::Triggers, Pane::Animation, Pane::Timeline, Pane::Layers, Pane::Story] {
            assert!(pane_visible(p, false));
        }
    }

    #[test]
    fn simple_keeps_what_editing_publishing_and_help_need() {
        let shown: Vec<_> = ALL.iter().copied().filter(|&t| tab_visible(t, true)).collect();
        assert_eq!(shown, [TabId::Home, TabId::Insert, TabId::Slides, TabId::Format, TabId::Help]);
        // Preview, Present and Export live in Home > Publish, which stays.
        assert!(group_visible(TabId::Home, "Publish", true) && group_visible(TabId::Home, "Font", true));
        assert!(!group_visible(TabId::Home, "Drawing", true) && !group_visible(TabId::Slides, "Course", true));
        for p in [Pane::Triggers, Pane::Animation, Pane::Timeline, Pane::Layers, Pane::Story] {
            assert!(!pane_visible(p, true));
        }
    }

    fn slide(extra: serde_json::Value) -> Slide {
        let mut v = serde_json::json!({ "id": "00000000-0000-4000-8000-000000000001", "name": "S", "type": "content", "blocks": [] });
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(v).expect("a slide")
    }

    fn trigger(actions: serde_json::Value) -> serde_json::Value {
        serde_json::json!({ "id": "00000000-0000-4000-8000-000000000002", "event": { "type": "slideStart" }, "actions": actions })
    }

    #[test]
    fn only_triggers_beyond_navigation_variables_and_layers_are_advanced() {
        assert!(!uses_advanced(&slide(serde_json::json!({}))));
        let gate = serde_json::json!([{ "type": "lockNavigation" }, { "type": "unlockNavigation" }]);
        assert!(!uses_advanced(&slide(serde_json::json!({ "triggers": [trigger(gate)] }))));
        let mixed = serde_json::json!([{ "type": "lockNavigation" }, { "type": "nextSlide" }]);
        assert!(uses_advanced(&slide(serde_json::json!({ "triggers": [trigger(mixed)] }))));
    }

    #[test]
    fn layers_alone_are_not_advanced() {
        let layer = serde_json::json!({ "id": "00000000-0000-4000-8000-000000000003", "name": "Tab 1" });
        let s = slide(serde_json::json!({ "layers": [layer] }));
        assert_eq!(s.base.layers.len(), 1);
        assert!(!uses_advanced(&s));
    }

    #[test]
    fn scenes_group_is_hidden_in_simple_only() {
        assert!(!group_visible(TabId::Slides, "Scenes", true));
        assert!(group_visible(TabId::Slides, "Scenes", false) && group_visible(TabId::Slides, "Slide", true));
    }
}
