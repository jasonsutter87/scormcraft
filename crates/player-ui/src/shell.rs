//! What the chrome remembers: which panels are open, which tab each shows,
//! whether the screen is a phone's, and the exit dialog. The layout itself
//! is data (`theme.player`); this is the learner's use of it.

use crate::i18n::tr;
use std::sync::Arc;

use dioxus::prelude::*;
use scormcraft_core::schema::{RegionName, ResolvedPlayer, Skin, Widget};

/// A panel the learner can open: a tab in a side region, or a dialog from a
/// button elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Menu,
    Resources,
    Glossary,
    Transcript,
    Notes,
}

impl Panel {
    pub fn of(widget: &Widget) -> Option<Panel> {
        Some(match widget {
            Widget::Menu => Panel::Menu,
            Widget::Resources => Panel::Resources,
            Widget::Glossary => Panel::Glossary,
            Widget::Transcript => Panel::Transcript,
            Widget::Notes => Panel::Notes,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Panel::Menu => tr("Menu"),
            Panel::Resources => tr("Resources"),
            Panel::Glossary => tr("Glossary"),
            Panel::Transcript => tr("Transcript"),
            Panel::Notes => tr("Notes"),
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Panel::Menu => "menu",
            Panel::Resources => "resources",
            Panel::Glossary => "glossary",
            Panel::Transcript => "transcript",
            Panel::Notes => "notes",
        }
    }

    /// The icon's SVG path.
    pub fn icon(self) -> &'static str {
        match self {
            Panel::Menu => "M4 6h16M4 12h10M4 18h16",
            Panel::Resources => "M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8zM14 3v5h5",
            Panel::Glossary => "M5 4.5A1.5 1.5 0 0 1 6.5 3H19v15H6.5A1.5 1.5 0 0 0 5 19.5zM5 19.5A1.5 1.5 0 0 0 6.5 21H19",
            Panel::Transcript => "M4 5h16v11H9l-5 4zM8 9h8M8 12h5",
            Panel::Notes => "M6 3h9l4 4v14H6zM9 12h7M9 16h5",
        }
    }
}

/// Where the exit dialog is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Closed,
    Asking,
    /// The learner left; the session is over.
    Left,
}

#[derive(Clone, Copy)]
pub struct Shell {
    pub layout: Signal<Arc<ResolvedPlayer>>,
    /// The screen is narrower than the layout's phone breakpoint.
    pub phone: Signal<bool>,
    /// There is room for the layout's skin, if it has one.
    pub roomy: Signal<bool>,
    left: Signal<bool>,
    right: Signal<bool>,
    /// The side region shown as a drawer or sheet on a phone.
    pub drawer: Signal<Option<RegionName>>,
    /// A panel opened from a button, as a dialog.
    pub popup: Signal<Option<Panel>>,
    /// The subtitle settings are open.
    pub captions: Signal<bool>,
    tab_left: Signal<Option<Panel>>,
    tab_right: Signal<Option<Panel>>,
    pub exit: Signal<Exit>,
    /// A panel was opened by the learner, so its current item takes focus.
    pub focus_current: Signal<bool>,
}

pub fn use_shell(layout: ResolvedPlayer) -> Shell {
    let (left, right) = (layout.left.open, layout.right.open);
    let shell = Shell {
        layout: use_signal(|| Arc::new(layout)),
        phone: use_signal(|| false),
        roomy: use_signal(|| true),
        left: use_signal(|| left),
        right: use_signal(|| right),
        drawer: use_signal(|| None),
        popup: use_signal(|| None),
        captions: use_signal(|| false),
        tab_left: use_signal(|| None),
        tab_right: use_signal(|| None),
        exit: use_signal(|| Exit::Closed),
        focus_current: use_signal(|| false),
    };
    use_context_provider(|| shell);
    shell
}

impl Shell {
    pub fn layout(&self) -> Arc<ResolvedPlayer> {
        self.layout.read().clone()
    }

    /// The skin on show, when the course has one and there is room for it.
    pub fn skin(&self) -> Option<Skin> {
        if *self.phone.read() || !*self.roomy.read() {
            return None;
        }
        self.layout.read().skin.as_deref().cloned()
    }

    /// Whether a side region is showing: its panel on a wide screen, its
    /// drawer on a phone.
    pub fn is_open(&self, region: RegionName) -> bool {
        if *self.phone.read() {
            return *self.drawer.read() == Some(region);
        }
        match region {
            RegionName::Left => *self.left.read(),
            RegionName::Right => *self.right.read(),
            _ => false,
        }
    }

    pub fn toggle(mut self, region: RegionName) {
        let open = !self.is_open(region);
        self.set_open(region, open);
        self.focus_current.set(open);
    }

    pub fn set_open(mut self, region: RegionName, open: bool) {
        if *self.phone.peek() {
            self.drawer.set(open.then_some(region));
            return;
        }
        match region {
            RegionName::Left => self.left.set(open),
            RegionName::Right => self.right.set(open),
            _ => {}
        }
    }

    /// The id of the button that opens `region`.
    pub fn toggle_id(region: RegionName) -> String {
        format!("scormcraft-toggle-{region:?}").to_lowercase()
    }

    /// The tab showing in a side region: the learner's pick if it is still
    /// among `panels`, else the first.
    pub fn tab(&self, region: RegionName, panels: &[Panel]) -> Option<Panel> {
        let picked = match region {
            RegionName::Right => *self.tab_right.read(),
            _ => *self.tab_left.read(),
        };
        picked.filter(|p| panels.contains(p)).or(panels.first().copied())
    }

    pub fn set_tab(mut self, region: RegionName, panel: Panel) {
        match region {
            RegionName::Right => self.tab_right.set(Some(panel)),
            _ => self.tab_left.set(Some(panel)),
        }
    }

    /// Something modal is up, so the page behind it is out of reach.
    pub fn modal(&self) -> bool {
        (*self.phone.read() && self.drawer.read().is_some()) || self.popup.read().is_some() || *self.captions.read() || *self.exit.read() == Exit::Asking
    }
}
