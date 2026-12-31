//! The toolbar: new slide and insert tools on the left, controls for the
//! selection in the middle, and the panel buttons on the right. Controls
//! for a kind of block only appear while such a block is selected.

use dioxus::prelude::*;
use scormcraft_core::schema::BlockKind;

use super::format::replace_picture;
use super::home::{ArrangeMenu, NewSlideButton, ShapeTools, TextTools};
use super::insert::InsertTools;
use super::{Divider, MenuItem, Popover, Tool, ToolUpload};
use crate::editor::actions;
use crate::editor::interface;
use crate::editor::canvas::{AlignMenu, FlipTools, GridMenuItems};
use crate::editor::thumbnails::add_scene;
use crate::editor::triggers;
use crate::editor::ui::{Panel, Ui};
use crate::editor::Doc;
use crate::i18n::tr;

#[component]
pub fn Toolbar() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let blocks = actions::selected_blocks(doc);
    let has_text = actions::selected_text_style(doc).is_some();
    let picture = matches!(blocks.first().map(|b| &b.kind), Some(BlockKind::Image { .. }));
    let selected = !blocks.is_empty();
    let panel = (ui.panel)();
    let timeline = (ui.timeline)();
    let simple = interface::simple();

    rsx! {
        div { class: "toolbar", role: "toolbar", "aria-label": tr("Tools"),
            NewSlideButton {}
            Divider {}
            InsertTools { compact: selected && has_text }
            Divider {}
            if selected {
                if has_text {
                    TextTools {}
                    Divider {}
                }
                ShapeTools {}
                if picture {
                    ToolUpload { icon: "picture", title: tr("Replace picture"), accept: "image/*", on_pick: move |e| replace_picture(doc, e) }
                }
                ArrangeMenu {}
                AlignMenu {}
                FlipTools {}
                Tool { icon: "delete", title: tr("Delete (Del)"), onclick: move |_| actions::delete_selected(doc) }
                Tool { icon: "size", label: tr("Position"), title: tr("Size, position, outline and more"),
                    active: panel == Some(Panel::Format), onclick: move |_| ui.toggle_panel(Panel::Format) }
            } else {
                span { class: "toolbar-hint", {tr("Select something on the slide to format it")} }
            }
            span { class: "studio-spacer" }
            if !simple {
                Tool { icon: "design", label: tr("Design"), title: tr("Slide size, theme and background"),
                    active: panel == Some(Panel::Design), onclick: move |_| ui.toggle_panel(Panel::Design) }
                Tool { icon: "transition", label: tr("Transitions"), title: tr("How this slide comes in"),
                    active: panel == Some(Panel::Transitions), onclick: move |_| ui.toggle_panel(Panel::Transitions) }
                Tool { icon: "animation", label: tr("Animate"), title: tr("Effects, timing and motion paths"),
                    active: (ui.animation_pane)(), onclick: move |_| ui.toggle(crate::editor::dock::PanelId::Animation) }
            }
            Tool { icon: "mic", label: tr("Voiceover"), title: tr("Narration and subtitles for this slide"),
                active: (ui.voiceover)(), onclick: move |_| ui.voiceover.set(true) }
            if !simple {
                Tool { icon: "timeline", title: tr("Timeline"), active: timeline, onclick: move |_| ui.toggle(crate::editor::dock::PanelId::Timeline) }
                Tool { icon: "layers", title: tr("Layers"), active: (ui.layers_pane)(), onclick: move |_| ui.toggle(crate::editor::dock::PanelId::Layers) }
                Tool { icon: "story", label: tr("Story"), title: tr("Story View: every scene and where it leads"), onclick: move |_| ui.story.set(true) }
                Tool { icon: "trigger", label: tr("Triggers"), title: tr("Triggers: make the slide react (⌘⇧T)"),
                    active: (ui.triggers_pane)(), onclick: move |_| triggers::toggle_pane(ui) }
            }
            MoreMenu {}
        }
    }
}

/// Clipboard, slide and view commands that don't need a button of their own.
#[component]
fn MoreMenu() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let selected = !doc.selection.read().is_empty();
    let can_paste = !ui.clipboard.read().is_empty();
    rsx! {
        Popover { icon: "more", title: tr("More"),
            MenuItem { icon: "cut", label: tr("Cut"), hint: "⌘X", disabled: !selected, onclick: move |_| actions::cut(ui, doc) }
            MenuItem { icon: "copy", label: tr("Copy"), hint: "⌘C", disabled: !selected, onclick: move |_| actions::copy(ui, doc) }
            MenuItem { icon: "paste", label: tr("Paste"), hint: "⌘V", disabled: !can_paste, onclick: move |_| actions::paste(ui, doc) }
            MenuItem { icon: "duplicate", label: tr("Duplicate"), hint: "⌘D", disabled: !selected, onclick: move |_| actions::duplicate(doc) }
            MenuItem { icon: "select", label: tr("Select all"), hint: "⌘A", onclick: move |_| actions::select_all(doc) }
            MenuItem { icon: "search", label: tr("Find and replace…"), hint: "⌘F", onclick: move |_| ui.find_dialog.set(true) }
            MenuItem { icon: "spelling", label: tr("Check spelling…"), hint: "F7", onclick: move |_| ui.spelling_dialog.set(true) }
            hr {}
            MenuItem { icon: "duplicate", label: tr("Duplicate slide"), onclick: move |_| actions::duplicate_slide(doc) }
            MenuItem { icon: "delete", label: tr("Delete slide"), hint: tr("⌫ in slide list"), onclick: move |_| actions::delete_slide(doc) }
            MenuItem { icon: "scene", label: tr("New scene"), onclick: move |_| add_scene(doc) }
            MenuItem { icon: "settings", label: tr("Slide properties…"), onclick: move |_| { let id = doc.slide.peek().clone(); ui.slide_props.set(Some(id)) } }
            if !interface::simple() {
                MenuItem { icon: "story", label: tr("Story View"), onclick: move |_| ui.story.set(true) }
            }
            MenuItem { icon: "mic", label: tr("Voiceover and subtitles…"), onclick: move |_| ui.voiceover.set(true) }
            hr {}
            MenuItem { icon: "slide", label: if (ui.slides_pane)() { tr("Hide slides") } else { tr("Show slides") }, onclick: move |_| ui.toggle(crate::editor::dock::PanelId::Slides) }
            MenuItem { icon: "notes", label: if (ui.notes)() { tr("Hide notes") } else { tr("Show notes") }, onclick: move |_| ui.toggle(crate::editor::dock::PanelId::Notes) }
            if !interface::simple() {
                MenuItem { icon: "variable", label: tr("Variables…"), onclick: move |_| ui.variables_dialog.set(true) }
                if !crate::editor::interface::simple() {
                    MenuItem { icon: "trigger", label: tr("JavaScript…"), onclick: move |_| ui.scripts_dialog.set(true) }
                }
                MenuItem { icon: "trigger", label: tr("All triggers…"), onclick: move |_| ui.trigger_list.set(true) }
            }
            MenuItem { icon: "settings", label: tr("Appearance…"), onclick: move |_| crate::skin::store::open_appearance() }
            MenuItem { icon: "info", label: tr("About SCORMCraft…"), onclick: move |_| ui.about_dialog.set(true) }
            MenuItem { icon: "format-pane", label: if (ui.format_pane)() { tr("Hide format pane") } else { tr("Show format pane") }, onclick: move |_| ui.toggle(crate::editor::dock::PanelId::Format) }
            MenuItem { icon: "undo", label: tr("Reset panels"), onclick: move |_| ui.reset_panels() }
            hr {}
            GridMenuItems {}
        }
    }
}
