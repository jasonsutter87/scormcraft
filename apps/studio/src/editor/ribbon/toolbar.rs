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
use crate::editor::canvas::{AlignMenu, FlipTools, GridMenuItems};
use crate::editor::thumbnails::add_scene;
use crate::editor::triggers;
use crate::editor::ui::{Panel, Ui};
use crate::editor::Doc;

#[component]
pub fn Toolbar(#[props(default)] docked: bool) -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let blocks = actions::selected_blocks(doc);
    let has_text = actions::selected_text_style(doc).is_some();
    let picture = matches!(blocks.first().map(|b| &b.kind), Some(BlockKind::Image { .. }));
    let selected = !blocks.is_empty();
    let panel = (ui.panel)();
    let timeline = (ui.timeline)();

    rsx! {
        div { class: "toolbar", role: "toolbar", "aria-label": "Tools",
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
                    ToolUpload { icon: "picture", title: "Replace picture", accept: "image/*", on_pick: move |e| replace_picture(doc, e) }
                }
                ArrangeMenu {}
                AlignMenu {}
                FlipTools {}
                Tool { icon: "delete", title: "Delete (Del)", onclick: move |_| actions::delete_selected(doc) }
                Tool { icon: "size", label: "Position", title: "Size, position, outline and more",
                    active: panel == Some(Panel::Format), onclick: move |_| ui.toggle_panel(Panel::Format) }
            } else {
                span { class: "toolbar-hint", "Select something on the slide to format it" }
            }
            span { class: "studio-spacer" }
            // The docked ribbon has these as tabs.
            if !docked {
                Tool { icon: "design", label: "Design", title: "Slide size, theme and background",
                    active: panel == Some(Panel::Design), onclick: move |_| ui.toggle_panel(Panel::Design) }
                Tool { icon: "transition", label: "Transitions", title: "How this slide comes in",
                    active: panel == Some(Panel::Transitions), onclick: move |_| ui.toggle_panel(Panel::Transitions) }
            }
            Tool { icon: "animation", label: "Animate", title: "Effects, timing and motion paths",
                active: (ui.animation_pane)(), onclick: move |_| ui.animation_pane.toggle() }
            Tool { icon: "mic", label: "Voiceover", title: "Narration and subtitles for this slide",
                active: (ui.voiceover)(), onclick: move |_| ui.voiceover.set(true) }
            Tool { icon: "timeline", title: "Timeline", active: timeline, onclick: move |_| ui.timeline.toggle() }
            Tool { icon: "layers", title: "Layers", active: (ui.layers_pane)(), onclick: move |_| ui.layers_pane.toggle() }
            Tool { icon: "story", label: "Story", title: "Story View: every scene and where it leads", onclick: move |_| ui.story.set(true) }
            Tool { icon: "trigger", label: "Triggers", title: "Triggers: make the slide react (⌘⇧T)",
                active: (ui.triggers_pane)(), onclick: move |_| triggers::toggle_pane(ui) }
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
        Popover { icon: "more", title: "More",
            MenuItem { icon: "cut", label: "Cut", hint: "⌘X", disabled: !selected, onclick: move |_| actions::cut(ui, doc) }
            MenuItem { icon: "copy", label: "Copy", hint: "⌘C", disabled: !selected, onclick: move |_| actions::copy(ui, doc) }
            MenuItem { icon: "paste", label: "Paste", hint: "⌘V", disabled: !can_paste, onclick: move |_| actions::paste(ui, doc) }
            MenuItem { icon: "duplicate", label: "Duplicate", hint: "⌘D", disabled: !selected, onclick: move |_| actions::duplicate(doc) }
            MenuItem { icon: "select", label: "Select all", hint: "⌘A", onclick: move |_| actions::select_all(doc) }
            hr {}
            MenuItem { icon: "duplicate", label: "Duplicate slide", onclick: move |_| actions::duplicate_slide(doc) }
            MenuItem { icon: "delete", label: "Delete slide", hint: "⌫ in slide list", onclick: move |_| actions::delete_slide(doc) }
            MenuItem { icon: "scene", label: "New scene", onclick: move |_| add_scene(doc) }
            MenuItem { icon: "settings", label: "Slide properties…", onclick: move |_| { let id = doc.slide.peek().clone(); ui.slide_props.set(Some(id)) } }
            MenuItem { icon: "story", label: "Story View", onclick: move |_| ui.story.set(true) }
            MenuItem { icon: "mic", label: "Voiceover and subtitles…", onclick: move |_| ui.voiceover.set(true) }
            hr {}
            MenuItem { icon: "notes", label: if (ui.notes)() { "Hide notes" } else { "Show notes" }, onclick: move |_| ui.notes.toggle() }
            MenuItem { icon: "variable", label: "Variables…", onclick: move |_| ui.variables_dialog.set(true) }
            MenuItem { icon: "settings", label: "Appearance…", onclick: move |_| crate::skin::store::open_appearance() }
            MenuItem { icon: "format-pane", label: if (ui.format_pane)() { "Hide format pane" } else { "Show format pane" }, onclick: move |_| ui.format_pane.toggle() }
            hr {}
            GridMenuItems {}
        }
    }
}
