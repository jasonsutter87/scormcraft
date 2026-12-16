//! Toolbar tools for the canvas: align and distribute, flip, and the
//! grid and guide settings in the More menu. The commands are plain
//! functions over the selection, so the keyboard shares them.

use dioxus::prelude::*;
use scormcraft_core::schema::Block;
use scormcraft_core::Id;
use scormcraft_edit::Op;

use super::geom::{self, Align, Move, Rect};
use crate::editor::actions;
use crate::editor::ribbon::{MenuItem, Popover, Tool};
use crate::editor::ui::{Ui, GRID_SIZES};
use crate::editor::Doc;
use crate::i18n::{mark, tr};
use crate::trf;

/// The selection's blocks with their on-slide bounds.
fn bounds_of(blocks: &[Block]) -> Vec<(Id, Rect)> {
    blocks.iter().map(|b| (b.id().clone(), geom::block_bounds(b))).collect()
}

/// Move blocks by the given amounts as one undo step. Locked blocks stay.
fn apply_moves(doc: Doc, blocks: &[Block], moves: Vec<Move>) {
    let ops: Vec<Op> = moves
        .into_iter()
        .filter_map(|(id, dx, dy)| {
            let b = blocks.iter().find(|b| b.id() == &id).filter(|b| !b.base.locked)?;
            Some(Op::ReplaceBlock { block: actions::moved(b, dx, dy) })
        })
        .collect();
    if !ops.is_empty() && doc.edit(Op::Batch { ops }, None) {
        doc.seal();
    }
}

/// Line the selection up with its own bounds.
pub fn align_selection(doc: Doc, how: Align) {
    let blocks = actions::selected_blocks(doc);
    let items = bounds_of(&blocks);
    if let Some(frame) = geom::union_all(items.iter().map(|i| i.1)).filter(|_| items.len() > 1) {
        apply_moves(doc, &blocks, geom::align(&items, how, frame));
    }
}

/// Line the selection up with the slide's edges or centre.
pub fn align_to_slide(doc: Doc, how: Align) {
    let stage = doc.course.peek().stage_size;
    let frame = Rect::new(0.0, 0.0, stage.width as f64, stage.height as f64);
    let blocks = actions::selected_blocks(doc);
    apply_moves(doc, &blocks, geom::align(&bounds_of(&blocks), how, frame));
}

/// Space three or more blocks evenly between the outermost two.
pub fn distribute_selection(doc: Doc, horizontal: bool) {
    let blocks = actions::selected_blocks(doc);
    apply_moves(doc, &blocks, geom::distribute(&bounds_of(&blocks), horizontal));
}

/// Mirror the selection. Several blocks also swap sides as a group.
pub fn flip_selection(doc: Doc, horizontal: bool) {
    let blocks = actions::selected_blocks(doc);
    let group = geom::union_all(blocks.iter().map(geom::block_bounds)).filter(|_| blocks.len() > 1);
    let ops: Vec<Op> = blocks
        .iter()
        .filter(|b| !b.base.locked)
        .map(|b| Op::ReplaceBlock { block: geom::flipped(b, horizontal, group) })
        .collect();
    if !ops.is_empty() && doc.edit(Op::Batch { ops }, None) {
        doc.seal();
    }
}

/// Align and distribute, as a toolbar menu. Align-to-slide always works;
/// aligning to each other needs two blocks, distributing three.
#[component]
pub fn AlignMenu() -> Element {
    let doc = use_context::<Doc>();
    let count = doc.selection.read().len();
    let to_each_other: [(Align, &str, &str); 6] = [
        (Align::Left, "obj-left", mark("Align left")),
        (Align::Center, "obj-center", mark("Align centres")),
        (Align::Right, "obj-right", mark("Align right")),
        (Align::Top, "obj-top", mark("Align top")),
        (Align::Middle, "obj-middle", mark("Align middles")),
        (Align::Bottom, "obj-bottom", mark("Align bottom")),
    ];
    rsx! {
        Popover { icon: "align-objects", title: tr("Align and distribute"),
            if count > 1 {
                div { class: "popover-title", {tr("Align to each other")} }
                for (how, icon, label) in to_each_other {
                    MenuItem { key: "{label}", icon, label: tr(label), onclick: move |_| align_selection(doc, how) }
                }
            }
            if count > 2 {
                MenuItem { icon: "dist-h", label: tr("Distribute horizontally"), onclick: move |_| distribute_selection(doc, true) }
                MenuItem { icon: "dist-v", label: tr("Distribute vertically"), onclick: move |_| distribute_selection(doc, false) }
            }
            if count > 1 {
                hr {}
            }
            div { class: "popover-title", {tr("Align to slide")} }
            for (how, icon, label) in to_each_other {
                MenuItem { key: "slide-{label}", icon, label: tr(label), onclick: move |_| align_to_slide(doc, how) }
            }
        }
    }
}

/// Flip horizontal and vertical buttons.
#[component]
pub fn FlipTools() -> Element {
    let doc = use_context::<Doc>();
    rsx! {
        Tool { icon: "flip-h", title: tr("Flip horizontal (H)"), onclick: move |_| flip_selection(doc, true) }
        Tool { icon: "flip-v", title: tr("Flip vertical (V)"), onclick: move |_| flip_selection(doc, false) }
    }
}

/// Guide and grid settings, for the More menu.
#[component]
pub fn GridMenuItems() -> Element {
    let mut ui = use_context::<Ui>();
    let doc = use_context::<Doc>();
    let size = (ui.grid_size)();
    rsx! {
        div { class: "popover-title", {tr("Guides and grid")} }
        MenuItem { icon: "select", label: state(mark("Smart guides"), (ui.snap_guides)()), onclick: move |_| ui.snap_guides.toggle() }
        MenuItem { icon: "ruler", label: state(mark("Rulers and guides"), (ui.rulers)()), onclick: move |_| ui.rulers.toggle() }
        MenuItem { icon: "ruler", label: state(mark("Lock guides"), (ui.guides_locked)()), onclick: move |_| ui.guides_locked.toggle() }
        MenuItem { icon: "delete", label: tr("Remove this slide's guides"), onclick: move |_| super::rulers::clear(doc) }
        MenuItem { icon: "grid", label: state(mark("Show grid"), (ui.grid_show)()), onclick: move |_| ui.grid_show.toggle() }
        MenuItem { icon: "grid", label: state(mark("Snap to grid"), (ui.grid_snap)()), onclick: move |_| ui.grid_snap.toggle() }
        for n in GRID_SIZES {
            MenuItem { key: "grid-{n}", icon: "grid", label: { let mut s = trf!("Grid size {n} px", n = n); if n == size { s.push_str("  \u{2713}"); } s }, onclick: move |_| ui.grid_size.set(n) }
        }
    }
}

/// A setting's menu label with its state.
fn state(name: &'static str, on: bool) -> String {
    if on { trf!("{name}: on", name = tr(name)) } else { trf!("{name}: off", name = tr(name)) }
}
