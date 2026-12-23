//! The editor's panels around the slide: docked on a side, stacked, sharing a
//! place as tabs, or floating over the slide. Drag a panel by its tab, or use
//! the menu beside it, which does the same from the keyboard. The rules are in
//! `model.rs`; this file draws them, follows the drag and keeps the layout.
//!
//! A panel is open or closed by its own signal ([`Ui::pane`]), as it always
//! was; the layout only says where it goes. Both are kept on this computer,
//! one set for the Classic skin and one for the others.

mod model;

use std::collections::BTreeSet;

use dioxus::html::input_data::MouseButton;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

pub use model::{first_open, Layout, PanelId, Side};
use model::{drop_at, Float, Group, Place, Shown, MIN_FLOAT, MIN_HEIGHT};

use super::interface::{self, Pane};
use super::ribbon::{is_office, MenuItem, PopoverMenu};
use super::ui::Ui;
use super::{a11y, animation_pane, icons::Icon, inspector, layers, notes, popout, review, thumbnails, timeline, triggers, Doc};
use crate::i18n::tr;
use crate::page::{self, Rect};
use crate::trf;

/// How far the pointer moves, in px, before a press on a tab is a drag.
const DRAG_PX: f64 = 6.0;
/// The part of the editor that holds the slide and the panels.
pub const MAIN_ID: &str = "editor-main";
/// How far one arrow key press moves an edge, in px.
const KEY_STEP: f64 = 16.0;
/// Height kept for the bars and a slide big enough to work on when a panel
/// above or below it grows.
const KEEP: f64 = 400.0;

/// Provided around a panel the dock draws: the dock shows its name and its
/// close button, so the panel doesn't.
#[derive(Clone, Copy)]
struct Docked;

/// Whether the dock draws this panel's name and buttons.
pub fn is_docked() -> bool {
    try_consume_context::<Docked>().is_some()
}

impl PanelId {
    pub fn title(self) -> &'static str {
        match self {
            PanelId::Slides => tr("Slides"),
            PanelId::Layers => tr("Layers"),
            PanelId::Notes => tr("Notes"),
            PanelId::Timeline => tr("Timeline"),
            PanelId::Format => tr("Format"),
            PanelId::Triggers => tr("Triggers"),
            PanelId::Animation => tr("Animations"),
            PanelId::Review => tr("Review"),
        }
    }

    /// Whether the Simple interface has it.
    pub(super) fn in_interface(self, simple: bool) -> bool {
        let pane = match self {
            PanelId::Layers => Pane::Layers,
            PanelId::Timeline => Pane::Timeline,
            PanelId::Triggers => Pane::Triggers,
            PanelId::Animation => Pane::Animation,
            _ => return true,
        };
        interface::pane_visible(pane, simple)
    }
}

impl Ui {
    /// Whether `panel` is open, as a signal.
    pub fn pane(self, panel: PanelId) -> Signal<bool> {
        match panel {
            PanelId::Slides => self.slides_pane,
            PanelId::Layers => self.layers_pane,
            PanelId::Notes => self.notes,
            PanelId::Timeline => self.timeline,
            PanelId::Format => self.format_pane,
            PanelId::Triggers => self.triggers_pane,
            PanelId::Animation => self.animation_pane,
            PanelId::Review => self.review_pane,
        }
    }

    /// Open `panel` and bring it to the front.
    pub fn show(mut self, panel: PanelId) {
        self.pane(panel).set(true);
        self.docks.write().bring_forward(panel);
    }

    pub fn close(self, panel: PanelId) {
        if panel == PanelId::Timeline {
            self.stop_scrubbing();
        }
        self.pane(panel).set(false);
    }

    /// Close `panel` if it can be seen; else open it and bring it to the front.
    pub fn toggle(self, panel: PanelId) {
        let seen = self.popped.peek().contains(&panel) || self.docks.peek().is_showing(panel, &peek_docked(self));
        if *self.pane(panel).peek() && seen {
            self.close(panel);
        } else {
            self.show(panel);
        }
    }

    /// Every panel back where it was to begin with.
    pub fn reset_panels(mut self) {
        popout::dock_all(self);
        arrange(self, Layout::first(is_office()), &first_open(is_office()));
        self.dock_said.set(tr("The panels are back where they started.").into());
    }

    fn put(mut self, panel: PanelId, to: Place) {
        popout::dock(self, panel);
        self.docks.write().place(panel, to);
        self.dock_focus.set(Some(panel));
        let name = panel.title();
        self.dock_said.set(match to {
            Place::Side(Side::Left) => trf!("{name} is now on the left.", name = name),
            Place::Side(Side::Right) => trf!("{name} is now on the right.", name = name),
            Place::Side(Side::Top) => trf!("{name} is now above the slide.", name = name),
            Place::Side(Side::Bottom) => trf!("{name} is now below the slide.", name = name),
            Place::Tab(by) => trf!("{name} is now a tab beside {other}.", name = name, other = by.title()),
            Place::Above(by) => trf!("{name} is now above {other}.", name = name, other = by.title()),
            Place::Below(by) => trf!("{name} is now below {other}.", name = name, other = by.title()),
            Place::Float { .. } => trf!("{name} now floats over the slide.", name = name),
        });
    }
}

/// The panels the editor window draws: open, in this interface, and not out
/// in a window of their own.
fn docked(ui: Ui) -> BTreeSet<PanelId> {
    let simple = interface::simple();
    let popped = ui.popped.read();
    PanelId::ALL.into_iter().filter(|p| (ui.pane(*p))() && p.in_interface(simple) && !popped.contains(p)).collect()
}

fn peek_docked(ui: Ui) -> BTreeSet<PanelId> {
    let simple = interface::simple_now();
    PanelId::ALL.into_iter().filter(|p| *ui.pane(*p).peek() && p.in_interface(simple) && !ui.popped.peek().contains(p)).collect()
}

fn arrange(mut ui: Ui, layout: Layout, open: &BTreeSet<PanelId>) {
    ui.docks.set(layout);
    for p in PanelId::ALL {
        let mut pane = ui.pane(p);
        if *pane.peek() != open.contains(&p) {
            pane.set(open.contains(&p));
        }
    }
}

// ---------------------------------------------------------------------------
// Kept between visits
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Kept {
    layout: Layout,
    open: BTreeSet<PanelId>,
}

fn key(ribbon: bool) -> &'static str {
    if ribbon { "scormcraft.panels.classic" } else { "scormcraft.panels" }
}

fn read(kept: Option<&str>, ribbon: bool) -> Kept {
    match kept.and_then(|s| serde_json::from_str::<Kept>(s).ok()) {
        Some(mut k) => {
            // Opening a course isn't reading its comments: they would lose
            // their "new" mark before anyone looked.
            k.open.remove(&PanelId::Review);
            Kept { layout: k.layout.mended(ribbon), open: k.open }
        }
        None => Kept { layout: Layout::first(ribbon), open: first_open(ribbon) },
    }
}

/// In the editor: use the layout kept for this skin, and keep every change.
pub fn use_layout(ui: Ui) {
    // Whose layout is in use, and it as last kept; nothing until it is read.
    let mut current = use_signal(|| None::<(bool, Kept)>);
    let office = use_memo(is_office);
    use_effect(move || {
        let ribbon = office();
        spawn(async move {
            let kept = read(page::storage_get(key(ribbon)).await.as_deref(), ribbon);
            current.set(None);
            arrange(ui, kept.layout.clone(), &kept.open);
            current.set(Some((ribbon, kept)));
        });
    });
    use_effect(move || {
        let now = Kept { layout: ui.docks.read().clone(), open: PanelId::ALL.into_iter().filter(|p| (ui.pane(*p))()).collect() };
        let Some((ribbon, before)) = current.peek().clone() else { return };
        // A panel opened from anywhere comes to the front of its tabs.
        let opened: Vec<_> = now.open.difference(&before.open).copied().collect();
        if let Some(p) = opened.first() {
            if !now.layout.is_showing(*p, &now.open) {
                let mut docks = ui.docks;
                docks.write().bring_forward(*p);
            }
        }
        if now != before {
            // Not mid-drag: the pointer's every step would be written.
            if let Ok(json) = serde_json::to_string(&now) {
                page::storage_set(key(ribbon), &json);
            }
            current.set(Some((ribbon, now)));
        }
    });
}

// ---------------------------------------------------------------------------
// Dragging a panel
// ---------------------------------------------------------------------------

/// A press on a panel's tab, and the drag it may become.
#[derive(Debug, Clone, PartialEq)]
pub struct Drag {
    panel: PanelId,
    start: (f64, f64),
    /// Where the pointer is now.
    at: (f64, f64),
    /// The pointer's place from the panel's corner.
    grab: (f64, f64),
    size: Option<(f64, f64)>,
    moving: bool,
    /// The editor's box and the docked groups', once measured.
    scene: Option<(Rect, Vec<Shown>)>,
    drop: Option<(Place, Rect)>,
}

impl Drag {
    /// Work out where a drop would land, once the page has been measured.
    fn aim(&mut self) {
        if let Some((editor, groups)) = &self.scene {
            let size = self.size.unwrap_or_else(|| self.panel.float_size());
            self.drop = Some(drop_at(self.at.0, self.at.1, *editor, groups, size, self.grab));
        }
    }
}

async fn measure(mut ui: Ui) {
    let Some(editor) = page::rect(".editor-main").await else { return };
    let groups = page::boxes(".dock-group[data-panel]", "data-panel")
        .await
        .into_iter()
        .filter_map(|f| Some(Shown { panel: PanelId::from_key(f.value.as_deref()?)?, rect: f.rect }))
        .collect();
    if let Some(d) = ui.dock_drag.write().as_mut() {
        d.scene = Some((editor, groups));
        d.aim();
    }
}

/// The pointer moved over the editor: carry on a drag that began on a tab.
/// Followed here and not on the tab, which a quick pull leaves at once.
pub fn follow(mut ui: Ui, e: &PointerEvent) {
    let Some(mut d) = ui.dock_drag.peek().clone() else { return };
    // Released where it couldn't be seen.
    if e.held_buttons().is_empty() {
        ui.dock_drag.set(None);
        return;
    }
    let c = e.client_coordinates();
    d.at = (c.x, c.y);
    if !d.moving {
        if (c.x - d.start.0).hypot(c.y - d.start.1) < DRAG_PX {
            return;
        }
        // Only now, so a press that stays put is still a click on its tab.
        a11y::capture_pointer(MAIN_ID, e.data().pointer_id());
        d.moving = true;
        spawn(measure(ui));
    }
    d.aim();
    ui.dock_drag.set(Some(d));
}

/// The pointer was released: put a dragged panel where its box is.
pub fn release(mut ui: Ui) {
    // Peeked first: every release over the editor comes through here.
    if ui.dock_drag.peek().is_none() {
        return;
    }
    let drag = ui.dock_drag.write().take();
    if let Some(Drag { moving: true, panel, drop: Some((place, _)), .. }) = drag {
        ui.put(panel, place);
    }
}

/// Give up the drag in progress, if there is one.
pub fn cancel_drag(mut ui: Ui) -> bool {
    let dragging = ui.dock_drag.peek().as_ref().is_some_and(|d| d.moving);
    if dragging {
        ui.dock_drag.set(None);
    }
    dragging
}

/// The box where the dragged panel would land.
#[component]
fn DropBox() -> Element {
    let ui = use_context::<Ui>();
    let drag = ui.dock_drag.read();
    let Some(Drag { moving: true, panel, drop: Some((place, r)), .. }) = drag.as_ref() else { return rsx! {} };
    let floats = matches!(place, Place::Float { .. });
    rsx! {
        div { class: if floats { "dock-drop float" } else { "dock-drop" }, "aria-hidden": "true",
            style: "left:{r.left}px;top:{r.top}px;width:{r.width}px;height:{r.height}px;",
            span { {panel.title()} }
        }
    }
}

// ---------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------

/// What a side is made of, from the top.
enum Part<'a> {
    /// The panels above and below, and the percentage the one above has.
    Between(PanelId, PanelId, f64),
    Height(usize, f64, PanelId),
    Group(&'a Group, PanelId),
}

/// The panels docked on one side; nothing when none is open there.
#[component]
pub fn DockArea(side: Side) -> Element {
    let mut ui = use_context::<Ui>();
    let open = docked(ui);
    let layout = ui.docks.read().clone();
    let groups: Vec<(usize, &Group, PanelId)> = layout.side(side).iter().enumerate().filter_map(|(i, g)| Some((i, g, g.showing(&open)?))).collect();
    if groups.is_empty() {
        return rsx! {};
    }
    let label = match side {
        Side::Left => tr("Panels on the left"),
        Side::Right => tr("Panels on the right"),
        Side::Top => tr("Panels above the slide"),
        Side::Bottom => tr("Panels below the slide"),
    };
    let column = side.is_column();
    let least = groups.iter().map(|(_, _, p)| p.min_width()).fold(0.0, f64::max);
    let width = if side == Side::Left { layout.left_width } else { layout.right_width }.max(least);
    let class = match side {
        Side::Left => "dock-area left",
        Side::Right => "dock-area right",
        Side::Top => "dock-area top",
        Side::Bottom => "dock-area bottom",
    };
    let set_width = move |w: f64| {
        let w = w.min(page::window_size().0 * 0.4).max(least).round();
        let mut docks = ui.docks.write();
        if side == Side::Left { docks.left_width = w } else { docks.right_width = w }
    };
    // The groups with the edges between them, in order.
    let alone = groups.len() == 1;
    // Shares of a column are of what shows: shares adding up to less than one
    // would leave a gap.
    let share: f64 = groups.iter().map(|(_, g, _)| g.size).sum();
    let mut parts = Vec::new();
    for (n, (i, group, front)) in groups.iter().enumerate() {
        if column && n > 0 {
            let above = groups[n - 1].1.size;
            parts.push(Part::Between(groups[n - 1].2, *front, 100.0 * above / (above + group.size)));
        }
        let height = Part::Height(*i, group.size, *front);
        match side {
            Side::Bottom => parts.extend([height, Part::Group(group, *front)]),
            Side::Top => parts.extend([Part::Group(group, *front), height]),
            _ => parts.push(Part::Group(group, *front)),
        }
    }
    rsx! {
        div { class: "{class}", role: "group", "aria-label": label, style: if column { format!("width:{width}px;") } else { String::new() },
            for part in parts {
                {match part {
                    Part::Between(above, below, split) => rsx! { Between { key: "between-{below.key()}", side, above, below, split } },
                    Part::Height(index, now, panel) => rsx! { Height { key: "height-{panel.key()}", side, index, now, panel } },
                    Part::Group(group, front) => rsx! {
                        DockGroup {
                            key: "{front.key()}",
                            tabs: group.tabs.iter().copied().filter(|p| open.contains(p)).collect::<Vec<_>>(),
                            front,
                            style: if column { format!("flex:{} 1 0px;", group.size / share) } else { format!("flex:0 1 {}px;", group.size) },
                            side,
                            alone,
                        }
                    },
                }}
            }
            if column {
                Edge { upright: true, label: tr("Panel width"), now: width, min: least, onset: set_width, grows: if side == Side::Left { 1.0 } else { -1.0 } }
            }
        }
    }
}

/// The edge of a docked group above or below the slide, which sets its height.
#[component]
fn Height(side: Side, index: usize, now: f64, panel: PanelId) -> Element {
    let mut ui = use_context::<Ui>();
    let set = move |h: f64| {
        let h = h.min(page::window_size().1 - KEEP).max(MIN_HEIGHT).round();
        if let Some(g) = ui.docks.write().side_mut(side).get_mut(index) {
            g.size = h;
        }
    };
    rsx! { Edge { upright: false, label: trf!("{name} height", name = panel.title()), now, min: MIN_HEIGHT, onset: set, grows: if side == Side::Top { 1.0 } else { -1.0 } } }
}

/// An edge that resizes what is beside it: drag it, or focus it and use the
/// arrow keys. While dragging it captures the pointer, so the drag carries on
/// when the pointer leaves it. `grows` is 1 when moving right or down makes
/// the panel bigger, -1 when left or up does.
#[component]
fn Edge(upright: bool, label: String, now: f64, min: f64, onset: EventHandler<f64>, grows: f64) -> Element {
    let dom_id = use_hook(|| a11y::next_id("edge"));
    // Where the drag started: the pointer and the size then.
    let mut drag = use_signal(|| None::<(f64, f64)>);
    let at = move |e: &PointerEvent| if upright { e.client_coordinates().x } else { e.client_coordinates().y };
    let class = match (upright, drag().is_some()) {
        (true, false) => "splitter upright",
        (true, true) => "splitter upright dragging",
        (false, false) => "splitter",
        (false, true) => "splitter dragging",
    };
    rsx! {
        div {
            id: "{dom_id}",
            class,
            role: "separator",
            tabindex: "0",
            "aria-orientation": if upright { "vertical" } else { "horizontal" },
            "aria-label": "{label}",
            "aria-valuenow": "{now.round()}",
            "aria-valuemin": "{min}",
            title: tr("Drag to resize"),
            onpointerdown: {
                let dom_id = dom_id.clone();
                move |e: PointerEvent| {
                    e.prevent_default();
                    a11y::capture_pointer(&dom_id, e.data().pointer_id());
                    drag.set(Some((at(&e), now)));
                }
            },
            onpointermove: move |e: PointerEvent| {
                if let Some((start, size)) = *drag.peek() {
                    onset.call(size + (at(&e) - start) * grows);
                }
            },
            onpointerup: move |_| drag.set(None),
            onlostpointercapture: move |_| drag.set(None),
            onkeydown: move |e: KeyboardEvent| {
                let step = match (e.key(), upright) {
                    (Key::ArrowRight, true) | (Key::ArrowDown, false) => KEY_STEP,
                    (Key::ArrowLeft, true) | (Key::ArrowUp, false) => -KEY_STEP,
                    _ => return,
                };
                e.prevent_default();
                e.stop_propagation();
                onset.call(now + step * grows);
            },
        }
    }
}

/// The edge between two groups stacked on a side: what one gains the other loses.
#[component]
fn Between(side: Side, above: PanelId, below: PanelId, split: f64) -> Element {
    let mut ui = use_context::<Ui>();
    let dom_id = use_hook(|| a11y::next_id("between"));
    let mut dragging = use_signal(|| false);
    // The pointer's start, and the two heights then, once measured.
    let mut from = use_signal(|| None::<(f64, f64, f64)>);
    let heights = move || async move {
        let h = |p: PanelId| async move { page::rect(&format!(".dock-group[data-panel='{}']", p.key())).await.map(|r| r.height) };
        Some((h(above).await?, h(below).await?))
    };
    let mut set = move |(a, b): (f64, f64), by: f64| {
        let least = MIN_HEIGHT.min((a + b) / 2.0);
        let a2 = (a + by).clamp(least, a + b - least);
        let mut docks = ui.docks.write();
        let Some((_, i)) = docks.find(above) else { return };
        let Some((_, j)) = docks.find(below) else { return };
        let groups = docks.side_mut(side);
        // The two keep their share together; only how they split it changes.
        let share = groups[i].size + groups[j].size;
        groups[i].size = share * a2 / (a + b);
        groups[j].size = share - groups[i].size;
    };
    rsx! {
        div {
            id: "{dom_id}",
            class: if dragging() { "splitter dragging" } else { "splitter" },
            role: "separator",
            tabindex: "0",
            "aria-orientation": "horizontal",
            "aria-valuenow": "{split.round()}",
            "aria-label": trf!("Between {above} and {below}", above = above.title(), below = below.title()),
            title: tr("Drag to resize"),
            onpointerdown: {
                let dom_id = dom_id.clone();
                move |e: PointerEvent| {
                    e.prevent_default();
                    a11y::capture_pointer(&dom_id, e.data().pointer_id());
                    let y = e.client_coordinates().y;
                    dragging.set(true);
                    spawn(async move {
                        if let Some((a, b)) = heights().await {
                            from.set(Some((y, a, b)));
                        }
                    });
                }
            },
            onpointermove: move |e: PointerEvent| {
                if let (true, Some((y, a, b))) = (*dragging.peek(), *from.peek()) {
                    set((a, b), e.client_coordinates().y - y);
                }
            },
            onpointerup: move |_| { dragging.set(false); from.set(None); },
            onlostpointercapture: move |_| { dragging.set(false); from.set(None); },
            onkeydown: move |e: KeyboardEvent| {
                let by = match e.key() {
                    Key::ArrowDown => KEY_STEP,
                    Key::ArrowUp => -KEY_STEP,
                    _ => return,
                };
                e.prevent_default();
                e.stop_propagation();
                spawn(async move {
                    if let Some(h) = heights().await {
                        set(h, by);
                    }
                });
            },
        }
    }
}

/// One place: its tabs, the buttons for the panel in front, and that panel.
#[component]
fn DockGroup(tabs: Vec<PanelId>, front: PanelId, style: String, side: Option<Side>, alone: bool) -> Element {
    use_context_provider(|| Docked);
    let doc = use_context::<Doc>();
    // The slides are drawn anew when another language is picked.
    let locale = use_memo(move || doc.locale());
    rsx! {
        section { class: if side.is_some() { "dock-group" } else { "dock-group floating" }, "data-panel": side.map(|_| front.key()), style: "{style}",
            Head { tabs, front, side, alone }
            div { class: "dock-panel", role: "tabpanel", id: "dock-panel-{front.key()}", "aria-labelledby": "dock-tab-{front.key()}",
                match front {
                    PanelId::Slides => rsx! { for l in [locale()] { thumbnails::Thumbnails { key: "{l}" } } },
                    PanelId::Layers => rsx! { layers::LayersPane {} },
                    PanelId::Notes => rsx! { notes::NotesPane {} },
                    PanelId::Timeline => rsx! { timeline::TimelinePane {} },
                    PanelId::Format => rsx! { inspector::Inspector {} },
                    PanelId::Triggers => rsx! { triggers::TriggersPane {} },
                    PanelId::Animation => rsx! { animation_pane::AnimationPane {} },
                    PanelId::Review => rsx! { review::ReviewPane {} },
                }
            }
        }
    }
}

#[component]
fn Head(tabs: Vec<PanelId>, front: PanelId, side: Option<Side>, alone: bool) -> Element {
    let mut ui = use_context::<Ui>();
    let mut pressed = use_signal(|| None::<PanelId>);
    let moving = ui.dock_drag.read().as_ref().is_some_and(|d| d.moving && tabs.contains(&d.panel));
    let count = tabs.len();
    let order = tabs.clone();
    rsx! {
        div {
            class: if moving { "dock-head moving" } else { "dock-head" },
            onpointerdown: move |e: PointerEvent| {
                let panel = pressed.write().take().unwrap_or(front);
                if e.trigger_button() != Some(MouseButton::Primary) {
                    return;
                }
                let (c, o) = (e.client_coordinates(), e.element_coordinates());
                let float = ui.docks.peek().float(panel).cloned();
                ui.dock_drag.set(Some(Drag {
                    panel,
                    start: (c.x, c.y),
                    at: (c.x, c.y),
                    grab: (o.x.clamp(0.0, 200.0), o.y.clamp(0.0, 30.0)),
                    size: float.map(|f| (f.width, f.height)),
                    moving: false,
                    scene: None,
                    drop: None,
                }));
            },
            div { class: "dock-tabs", role: "tablist", "aria-label": tr("Panels"),
                for (i, t) in tabs.into_iter().enumerate() {
                    button {
                        key: "{t.key()}",
                        id: "dock-tab-{t.key()}",
                        r#type: "button",
                        role: "tab",
                        class: if t == front { "dock-tab on" } else { "dock-tab" },
                        "aria-selected": if t == front { "true" } else { "false" },
                        "aria-controls": if t == front { Some(format!("dock-panel-{}", t.key())) } else { None },
                        tabindex: if t == front { "0" } else { "-1" },
                        title: trf!("{name}: drag to move it", name = t.title()),
                        onmounted: move |e| {
                            if *ui.dock_focus.peek() == Some(t) {
                                ui.dock_focus.set(None);
                                spawn(async move { let _ = e.set_focus(true).await; });
                            }
                        },
                        onpointerdown: move |_| pressed.set(Some(t)),
                        onclick: move |_| if t != front { ui.docks.write().bring_forward(t) },
                        onkeydown: {
                            let order = order.clone();
                            move |e: KeyboardEvent| {
                                let to = match e.key() {
                                    Key::ArrowRight => (i + 1) % count,
                                    Key::ArrowLeft => (i + count - 1) % count,
                                    Key::Home => 0,
                                    Key::End => count - 1,
                                    _ => return,
                                };
                                e.prevent_default();
                                e.stop_propagation();
                                if order[to] != front {
                                    ui.dock_focus.set(Some(order[to]));
                                    ui.docks.write().bring_forward(order[to]);
                                }
                            }
                        },
                        {t.title()}
                    }
                }
            }
            PanelMenu { panel: front, side, alone: alone && count == 1 }
            button { r#type: "button", class: "dock-button", title: trf!("Close {name}", name = front.title()), "aria-label": trf!("Close {name}", name = front.title()),
                onpointerdown: move |e| e.stop_propagation(),
                onclick: move |_| ui.close(front),
                Icon { name: "close", size: 14 }
            }
        }
    }
}

/// Everything a drag can do, as a menu.
#[component]
fn PanelMenu(panel: PanelId, side: Option<Side>, alone: bool) -> Element {
    let doc = use_context::<super::Doc>();
    let ui = use_context::<Ui>();
    let mut open = use_signal(|| false);
    let title = trf!("Move or float {name}", name = panel.title());
    // The other places on screen, by what they show.
    let others: Vec<PanelId> = if open() {
        let seen = docked(ui);
        let docks = ui.docks.read();
        Side::ALL.into_iter().flat_map(|s| docks.side(s)).filter_map(|g| g.showing(&seen)).filter(|p| *p != panel).collect()
    } else {
        vec![]
    };
    rsx! {
        div { class: "tool-pop", onpointerdown: move |e| e.stop_propagation(),
            button { r#type: "button", class: if open() { "dock-button open" } else { "dock-button" }, title: "{title}", "aria-label": "{title}", "aria-haspopup": "menu", "aria-expanded": if open() { "true" } else { "false" },
                onclick: move |_| open.toggle(),
                Icon { name: "more", size: 14 }
            }
            if open() {
                PopoverMenu { class: "popover", label: title.clone(), open,
                    for (to, icon, label) in [
                        (Side::Left, "obj-left", tr("Move to the left")),
                        (Side::Right, "obj-right", tr("Move to the right")),
                        (Side::Top, "obj-top", tr("Move above the slide")),
                        (Side::Bottom, "obj-bottom", tr("Move below the slide")),
                    ] {
                        if !(alone && side == Some(to)) {
                            MenuItem { key: "{label}", icon, label, onclick: move |_| ui.put(panel, Place::Side(to)) }
                        }
                    }
                    for by in others {
                        MenuItem { key: "{by.key()}", icon: "duplicate", label: trf!("Tab with {name}", name = by.title()), onclick: move |_| ui.put(panel, Place::Tab(by)) }
                    }
                    hr {}
                    if side.is_some() {
                        MenuItem { icon: "layers", label: tr("Float over the slide"), onclick: move |_| ui.put(panel, Place::Float { x: 260.0, y: 60.0 }) }
                    }
                    if popout::can(panel) {
                        MenuItem { icon: "popout", label: tr("Open in a new window"), onclick: move |_| popout::pop_out(doc, ui, panel) }
                    }
                    MenuItem { icon: "undo", label: tr("Reset panels"), onclick: move |_| ui.reset_panels() }
                }
            }
        }
    }
}

/// The floating panels, the box a drag would drop into, and the words that
/// tell a screen reader where a panel went.
#[component]
pub fn Floats() -> Element {
    let ui = use_context::<Ui>();
    let open = docked(ui);
    let floats: Vec<Float> = ui.docks.read().floats.iter().filter(|f| open.contains(&f.panel)).cloned().collect();
    rsx! {
        for f in floats {
            FloatingPanel { key: "{f.panel.key()}", float: f }
        }
        DropBox {}
        div { class: "dock-said", role: "status", "{ui.dock_said}" }
    }
}

#[component]
fn FloatingPanel(float: Float) -> Element {
    let mut ui = use_context::<Ui>();
    let dom_id = use_hook(|| a11y::next_id("float-size"));
    let mut drag = use_signal(|| None::<((f64, f64), (f64, f64))>);
    let Float { panel, x, y, width, height } = float;
    let mut resize = move |w: f64, h: f64| {
        let (ww, wh) = page::window_size();
        if let Some(f) = ui.docks.write().floats.iter_mut().find(|f| f.panel == panel) {
            f.width = w.clamp(MIN_FLOAT.0, ww.max(MIN_FLOAT.0)).round();
            f.height = h.clamp(MIN_FLOAT.1, wh.max(MIN_FLOAT.1)).round();
        }
    };
    rsx! {
        // Kept inside when the window is smaller than it was.
        div { class: "dock-float", style: "left:max(0px, min({x}px, calc(100% - {width}px)));top:max(0px, min({y}px, calc(100% - {height}px)));width:{width}px;height:{height}px;",
            DockGroup { tabs: vec![panel], front: panel, style: "flex:1;", side: None::<Side>, alone: true }
            div {
                id: "{dom_id}",
                class: "dock-corner",
                role: "separator",
                tabindex: "0",
                "aria-label": trf!("{name} size", name = panel.title()),
                "aria-valuenow": "{width.round()}",
                title: tr("Drag to resize"),
                onpointerdown: {
                    let dom_id = dom_id.clone();
                    move |e: PointerEvent| {
                        e.prevent_default();
                        a11y::capture_pointer(&dom_id, e.data().pointer_id());
                        let c = e.client_coordinates();
                        drag.set(Some(((c.x, c.y), (width, height))));
                    }
                },
                onpointermove: move |e: PointerEvent| {
                    if let Some((from, size)) = *drag.peek() {
                        let c = e.client_coordinates();
                        resize(size.0 + c.x - from.0, size.1 + c.y - from.1);
                    }
                },
                onpointerup: move |_| drag.set(None),
                onlostpointercapture: move |_| drag.set(None),
                onkeydown: move |e: KeyboardEvent| {
                    let (dx, dy) = match e.key() {
                        Key::ArrowRight => (KEY_STEP, 0.0),
                        Key::ArrowLeft => (-KEY_STEP, 0.0),
                        Key::ArrowDown => (0.0, KEY_STEP),
                        Key::ArrowUp => (0.0, -KEY_STEP),
                        _ => return,
                    };
                    e.prevent_default();
                    e.stop_propagation();
                    resize(width + dx, height + dy);
                },
            }
        }
    }
}

/// A panel's own title bar, for when the dock doesn't draw one (its own
/// window, or a component edited by itself). Its tools show either way.
#[component]
pub fn PaneTitle(panel: PanelId, tools: Option<Element>, #[props(default = true)] closable: bool) -> Element {
    let ui = use_context::<Ui>();
    if is_docked() {
        return match tools {
            Some(tools) => rsx! { div { class: "pane-tools", {tools} } },
            None => rsx! {},
        };
    }
    let name = panel.title();
    rsx! {
        div { class: "pane-title",
            span { {name} }
            div { class: "pane-actions",
                {tools}
                if closable {
                    button { r#type: "button", class: "tool", title: trf!("Close {name}", name = name), "aria-label": trf!("Close {name}", name = name), onclick: move |_| ui.close(panel),
                        Icon { name: "close" }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_layout_comes_back_and_a_bad_one_is_the_first() {
        for ribbon in [true, false] {
            let mut k = read(None, ribbon);
            assert_eq!(k.open, first_open(ribbon));
            k.layout.place(PanelId::Review, Place::Float { x: 10.0, y: 20.0 });
            k.open.insert(PanelId::Layers);
            let mut with_review = k.clone();
            with_review.open.insert(PanelId::Review);
            assert_eq!(read(Some(&serde_json::to_string(&with_review).unwrap()), ribbon), k);
            assert_eq!(read(Some("{\"layout\":3}"), ribbon), read(None, ribbon));
        }
    }
}
