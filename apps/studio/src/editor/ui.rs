//! The editor's view state: what's open and how it's shown. None of it is
//! saved with the course.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use scormcraft_core::schema::Block;
use scormcraft_core::Id;

use crate::i18n::tr;
use super::dock::{Layout, PanelId};
use super::ribbon::TabId;
use super::triggers::TriggerDraft;

/// A floating panel opened from the toolbar. `Format` needs a selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Design,
    Transitions,
    Format,
}

impl Panel {
    pub fn label(self) -> &'static str {
        match self {
            Panel::Design => tr("Design"),
            Panel::Transitions => tr("Transitions"),
            Panel::Format => tr("Format"),
        }
    }
}

/// Canvas zoom: fitted to the window, or a fixed percentage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Zoom {
    Fit,
    Percent(u32),
}

/// Zoom steps offered by the status bar's − and + buttons.
pub const ZOOM_STEPS: [u32; 9] = [25, 33, 50, 66, 75, 100, 125, 150, 200];

#[derive(Clone, Copy)]
pub struct Ui {
    /// Panes out in windows of their own (see `popout.rs`).
    pub popped: Signal<BTreeSet<PanelId>>,
    /// Where the panels are (see `dock`).
    pub docks: Signal<Layout>,
    /// The panel being dragged by its tab.
    pub dock_drag: Signal<Option<super::dock::Drag>>,
    /// The panel whose tab takes the keyboard when it next appears.
    pub dock_focus: Signal<Option<PanelId>>,
    /// Where a panel went, said to a screen reader.
    pub dock_said: Signal<String>,
    /// The list of slides is open.
    pub slides_pane: Signal<bool>,
    /// The floating panel under the toolbar, if one is open.
    pub panel: Signal<Option<Panel>>,
    /// Simple interface in use; the pop-out windows redraw on it (see `interface.rs`).
    pub interface: Signal<bool>,
    /// The File backstage covers the editor while open.
    pub backstage: Signal<bool>,
    pub format_pane: Signal<bool>,
    /// The Triggers pane on the right, in place of the Format pane.
    pub triggers_pane: Signal<bool>,
    /// The trigger being edited in the dialog, if one is open.
    pub trigger_editor: Signal<Option<TriggerDraft>>,
    pub variables_dialog: Signal<bool>,
    /// The course's and the slide's JavaScript.
    pub scripts_dialog: Signal<bool>,
    /// Help > About SCORMCraft is open.
    pub about_dialog: Signal<bool>,
    /// Saving a slide and components to a theme.
    pub save_theme: Signal<bool>,
    /// The list of slide masters is open.
    pub masters_dialog: Signal<bool>,
    /// The component or master open on its own, in place of the course.
    pub source: Signal<Option<super::sources::Source>>,
    /// The canvas takes the keyboard when it next appears: what had it went
    /// with the editor that was on screen before.
    pub focus_canvas: Signal<bool>,
    /// Find and Replace, and what it last looked for.
    pub find_dialog: Signal<bool>,
    /// The list of every trigger in the course, and what it is narrowed to.
    pub trigger_list: Signal<bool>,
    pub trigger_filter: Signal<super::triggers::Filter>,
    pub find_terms: Signal<super::find_replace::Terms>,
    /// Check Spelling is open, and what it and the canvas check with.
    pub spelling_dialog: Signal<bool>,
    pub spelling: super::spelling::Spelling,
    pub notes: Signal<bool>,
    pub timeline: Signal<bool>,
    pub zoom: Signal<Zoom>,
    /// The zoom the canvas actually painted at, for the status bar.
    pub painted_zoom: Signal<f64>,
    /// The timeline playhead in ms. While set, the canvas shows the slide at
    /// that moment instead of every block at rest.
    pub playhead: Signal<Option<f64>>,
    pub playing: Signal<bool>,
    /// Where playing stops early, in ms, while previewing one effect.
    pub play_until: Signal<Option<f64>>,
    /// The Animation pane is open on the right.
    pub animation_pane: Signal<bool>,
    /// Blocks copied with Copy or Cut, pasted with Paste.
    pub clipboard: Signal<Vec<Block>>,
    /// The slide a slide show starts from; `None` is the beginning.
    pub preview_from: Signal<Option<Id>>,
    /// Story View covers the editor while open.
    pub story: Signal<bool>,
    /// The Layers panel beside the canvas.
    pub layers_pane: Signal<bool>,
    /// Layers painted on the canvas besides the one being edited (which is
    /// `Doc::active_layer`). A view setting, not saved.
    pub layer_eyes: Signal<BTreeSet<Id>>,
    /// The slide whose Slide Properties dialog is open.
    pub slide_props: Signal<Option<Id>>,
    /// The layer whose Layer Properties dialog is open.
    pub layer_props: Signal<Option<Id>>,
    /// Smart guides: snap to other blocks and the slide while dragging.
    pub snap_guides: Signal<bool>,
    /// Paint the grid on the canvas, and snap drags to it.
    /// Rulers along the slide, with the guides dragged from them.
    pub rulers: Signal<bool>,
    /// Guides stay put until unlocked.
    pub guides_locked: Signal<bool>,
    pub grid_show: Signal<bool>,
    pub grid_snap: Signal<bool>,
    /// Grid spacing, in stage pixels.
    pub grid_size: Signal<u32>,
    /// A block shown on the canvas in one of its states (chosen in the
    /// States section), whatever state it is really in. A view setting.
    pub state_preview: Signal<Option<(Id, String)>>,
    /// The Voiceover window is open, for the current slide.
    pub voiceover: Signal<bool>,
    /// The Review pane on the right: comments and review links.
    pub review_pane: Signal<bool>,
    /// The Change design gallery is open, for the slide on screen.
    pub design_gallery: Signal<bool>,
    /// The dialog that gathers quiz slides into a question pool.
    pub pool_dialog: Signal<bool>,
    /// The dialog that adds questions from a spreadsheet.
    pub question_file: Signal<bool>,
    /// Making a software simulation.
    pub simulation: Signal<bool>,
    /// The canvas shows the slide as a phone held upright lays it out.
    pub phone_view: Signal<bool>,
    /// The Classic ribbon's open tab (see `ribbon/commands.rs`).
    pub ribbon_tab: Signal<TabId>,
    /// The Classic ribbon is folded away, leaving only the tab names.
    pub ribbon_collapsed: Signal<bool>,
    /// The File page to open the backstage on: "info", "export", ...
    pub backstage_page: Signal<&'static str>,
}

/// Grid spacings offered in the More menu, in stage pixels.
pub const GRID_SIZES: [u32; 4] = [10, 20, 40, 80];

impl Ui {
    pub fn new() -> Self {
        let docked = crate::skin::store::layout() == crate::skin::Layout::Ribbon;
        Self {
            popped: Signal::new(BTreeSet::new()),
            docks: Signal::new(Layout::first(docked)),
            dock_drag: Signal::new(None),
            dock_focus: Signal::new(None),
            dock_said: Signal::new(String::new()),
            slides_pane: Signal::new(true),
            panel: Signal::new(None),
            interface: Signal::new(super::interface::simple_now()),
            backstage: Signal::new(false),
            // The Classic skin begins with these two open (see `dock::first_open`).
            format_pane: Signal::new(docked),
            triggers_pane: Signal::new(docked),
            trigger_editor: Signal::new(None),
            variables_dialog: Signal::new(false),
            scripts_dialog: Signal::new(false),
            about_dialog: Signal::new(false),
            save_theme: Signal::new(false),
            masters_dialog: Signal::new(false),
            source: Signal::new(None),
            focus_canvas: Signal::new(false),
            find_dialog: Signal::new(false),
            trigger_list: Signal::new(false),
            trigger_filter: Signal::new(Default::default()),
            find_terms: Signal::new(Default::default()),
            spelling_dialog: Signal::new(false),
            spelling: super::spelling::Spelling::new(),
            notes: Signal::new(true),
            timeline: Signal::new(false),
            zoom: Signal::new(Zoom::Fit),
            painted_zoom: Signal::new(1.0),
            playhead: Signal::new(None),
            playing: Signal::new(false),
            play_until: Signal::new(None),
            animation_pane: Signal::new(false),
            clipboard: Signal::new(Vec::new()),
            preview_from: Signal::new(None),
            story: Signal::new(false),
            layers_pane: Signal::new(false),
            layer_eyes: Signal::new(BTreeSet::new()),
            slide_props: Signal::new(None),
            layer_props: Signal::new(None),
            snap_guides: Signal::new(true),
            rulers: Signal::new(false),
            guides_locked: Signal::new(false),
            grid_show: Signal::new(false),
            grid_snap: Signal::new(false),
            grid_size: Signal::new(GRID_SIZES[1]),
            state_preview: Signal::new(None),
            voiceover: Signal::new(false),
            review_pane: Signal::new(false),
            design_gallery: Signal::new(false),
            pool_dialog: Signal::new(false),
            question_file: Signal::new(false),
            simulation: Signal::new(false),
            phone_view: Signal::new(false),
            ribbon_tab: Signal::new(TabId::Home),
            ribbon_collapsed: Signal::new(false),
            backstage_page: Signal::new("info"),
        }
    }

    /// Open `panel`, or close it if it is the one open.
    pub fn toggle_panel(mut self, panel: Panel) {
        let open = *self.panel.peek() == Some(panel);
        self.panel.set((!open).then_some(panel));
    }

    /// Stop showing the slide at a moment; back to every block at rest.
    pub fn stop_scrubbing(mut self) {
        self.playing.set(false);
        self.play_until.set(None);
        self.playhead.set(None);
    }

    /// Step the zoom one notch in or out from what is painted now.
    pub fn step_zoom(mut self, inward: bool) {
        let now = (*self.painted_zoom.peek() * 100.0).round() as u32;
        let next = if inward {
            ZOOM_STEPS.iter().copied().find(|&z| z > now).unwrap_or(*ZOOM_STEPS.last().unwrap())
        } else {
            ZOOM_STEPS.iter().rev().copied().find(|&z| z < now).unwrap_or(ZOOM_STEPS[0])
        };
        self.zoom.set(Zoom::Percent(next));
    }
}
