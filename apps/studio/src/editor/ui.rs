//! The editor's view state: what's open and how it's shown. None of it is
//! saved with the course.

use dioxus::prelude::*;
use podium_core::schema::Block;
use podium_core::Id;

/// A ribbon tab. `Format` is contextual: it appears while blocks are selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    File,
    Home,
    Insert,
    Design,
    Transitions,
    Animations,
    SlideShow,
    View,
    Format,
}

impl Tab {
    /// The always-present tabs, in ribbon order. `File` opens the backstage.
    pub const STRIP: [Tab; 8] =
        [Tab::File, Tab::Home, Tab::Insert, Tab::Design, Tab::Transitions, Tab::Animations, Tab::SlideShow, Tab::View];

    pub fn label(self) -> &'static str {
        match self {
            Tab::File => "File",
            Tab::Home => "Home",
            Tab::Insert => "Insert",
            Tab::Design => "Design",
            Tab::Transitions => "Transitions",
            Tab::Animations => "Animations",
            Tab::SlideShow => "Slide Show",
            Tab::View => "View",
            Tab::Format => "Format",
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
    pub tab: Signal<Tab>,
    /// The File backstage covers the editor while open.
    pub backstage: Signal<bool>,
    pub format_pane: Signal<bool>,
    pub notes: Signal<bool>,
    pub timeline: Signal<bool>,
    pub zoom: Signal<Zoom>,
    /// The zoom the canvas actually painted at, for the status bar.
    pub painted_zoom: Signal<f64>,
    /// The timeline playhead in ms. While set, the canvas shows the slide at
    /// that moment instead of every block at rest.
    pub playhead: Signal<Option<f64>>,
    pub playing: Signal<bool>,
    /// Blocks copied with Copy or Cut, pasted with Paste.
    pub clipboard: Signal<Vec<Block>>,
    /// The slide a slide show starts from; `None` is the beginning.
    pub preview_from: Signal<Option<Id>>,
}

impl Ui {
    pub fn new() -> Self {
        Self {
            tab: Signal::new(Tab::Home),
            backstage: Signal::new(false),
            format_pane: Signal::new(false),
            notes: Signal::new(true),
            timeline: Signal::new(false),
            zoom: Signal::new(Zoom::Fit),
            painted_zoom: Signal::new(1.0),
            playhead: Signal::new(None),
            playing: Signal::new(false),
            clipboard: Signal::new(Vec::new()),
            preview_from: Signal::new(None),
        }
    }

    pub fn open_tab(mut self, tab: Tab) {
        if tab == Tab::File {
            self.backstage.set(true);
        } else {
            self.tab.set(tab);
        }
    }

    /// Stop showing the slide at a moment; back to every block at rest.
    pub fn stop_scrubbing(mut self) {
        self.playing.set(false);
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
