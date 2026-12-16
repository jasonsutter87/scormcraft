//! Office-style ribbon galleries and groups that fold away.
//!
//! A [`Gallery`] shows a fixed window of its items (one or two rows) with
//! small up and down buttons that scroll it a row at a time, and a "more"
//! button that opens every item in a panel under it. The ribbon never gets a
//! scrollbar: when the window is too narrow a group folds into one button
//! (its icon and name) that opens the group's controls in a panel, and
//! [`plan`] says which groups fold.

use std::ops::Range;

use dioxus::prelude::*;

use crate::editor::a11y;
use crate::editor::icons::Icon;
use crate::i18n::tr;
use crate::trf;

// ---------------------------------------------------------------------------
// The item window (pure, tested)
// ---------------------------------------------------------------------------

/// How many rows of `columns` items `count` items make.
pub fn row_count(count: usize, columns: usize) -> usize {
    count.div_ceil(columns.max(1))
}

/// The furthest the window can scroll, in rows.
pub fn max_offset(count: usize, columns: usize, rows: usize) -> usize {
    row_count(count, columns).saturating_sub(rows.max(1))
}

/// The items on show when the window starts at row `offset`.
pub fn window(count: usize, columns: usize, rows: usize, offset: usize) -> Range<usize> {
    let columns = columns.max(1);
    let start = (offset.min(max_offset(count, columns, rows)) * columns).min(count);
    start..(start + columns * rows.max(1)).min(count)
}

/// The window's row after one step up (`-1`) or down (`1`), stopping at the ends.
pub fn scrolled(offset: usize, step: i32, count: usize, columns: usize, rows: usize) -> usize {
    let max = max_offset(count, columns, rows);
    (offset.min(max) as i64 + step as i64).clamp(0, max as i64) as usize
}

/// The window's row that keeps item `index` on show, starting from `offset`.
pub fn reveal(offset: usize, index: usize, count: usize, columns: usize, rows: usize) -> usize {
    let row = index / columns.max(1);
    let rows = rows.max(1);
    let offset = offset.min(max_offset(count, columns, rows));
    if row < offset {
        row
    } else if row >= offset + rows {
        row + 1 - rows
    } else {
        offset
    }
}

// ---------------------------------------------------------------------------
// Folding groups (pure, tested)
// ---------------------------------------------------------------------------

/// The width of a group folded into its button.
pub const FOLDED_WIDTH: f64 = 72.0;

/// Which groups fold, given the room there is and how wide each group is when
/// open (`None` until it has been measured; such a group counts as nothing).
/// Groups fold from the right, as in Office, until the rest fit.
pub fn plan(avail: f64, widths: &[Option<f64>]) -> Vec<bool> {
    let mut folded = vec![false; widths.len()];
    let total = |folded: &[bool]| -> f64 { widths.iter().zip(folded).map(|(w, f)| if *f { FOLDED_WIDTH } else { w.unwrap_or(0.0) }).sum() };
    for i in (0..widths.len()).rev() {
        if avail <= 0.0 || total(&folded) <= avail {
            break;
        }
        // Folding a group that is already narrower than its button gains nothing.
        if widths[i].is_some_and(|w| w > FOLDED_WIDTH) {
            folded[i] = true;
        }
    }
    folded
}

/// The icon on a folded group's button, by the group's name.
pub fn group_icon(label: &str) -> &'static str {
    match label {
        "Clipboard" => "paste",
        "Editing" => "search",
        "Slides" | "Slide" | "Slide Design" => "slide",
        "Font" | "Text" => "text",
        "Drawing" | "Shapes" => "shapes",
        "Publish" | "Preview" => "play",
        "Media" => "media",
        "Interactions" => "hotspot",
        "Scenes" => "scene",
        "Layout" => "layout",
        "Course" | "Course Views" | "Show" | "Window" => "settings",
        "Animation" | "Animations" => "animation",
        "Narration" => "mic",
        "Slide Preview" => "phone",
        "Zoom" => "zoom",
        "Guides" => "grid",
        "Help" | "Updates" => "info",
        "Theme Library" | "Colourway" | "Theme Colours" => "theme",
        "Slide Size" => "size",
        "Background" => "background",
        "Fonts" => "text",
        "Transition to This Slide" | "Timing" => "transition",
        "Styles" => "fill",
        "Arrange" => "arrange",
        "Size and Position" => "size",
        "Adjust" => "picture",
        "Pane" => "format-pane",
        _ => "more",
    }
}

/// What a ribbon's groups share: the room there is, and how wide each is.
#[derive(Clone, Copy)]
pub struct Fit {
    /// Width the groups have, in px (0 until measured).
    pub avail: Signal<f64>,
    /// The groups in the order they were drawn, with their open widths and
    /// the sequence number they took when they were first drawn.
    pub groups: Signal<Vec<(String, Option<f64>, usize)>>,
}

impl Fit {
    /// Whether the group called `label` is folded now.
    pub fn folded(self, label: &str) -> bool {
        let groups = self.groups.read();
        let widths: Vec<Option<f64>> = groups.iter().map(|(_, w, _)| *w).collect();
        let plan = plan((self.avail)(), &widths);
        groups.iter().position(|(l, _, _)| l == label).is_some_and(|i| plan[i])
    }

    /// `seq` is taken while the group is drawn (see [`next_seq`]). The write
    /// waits until after the render, and tasks don't run in the order they
    /// were spawned, so the groups are put in order by `seq`, not by arrival.
    fn register(self, label: &str, seq: usize) {
        let label = label.to_owned();
        let mut groups = self.groups;
        spawn(async move {
            if !groups.peek().iter().any(|(l, _, _)| *l == label) {
                let mut list = groups.write();
                let at = list.iter().position(|(_, _, s)| *s > seq).unwrap_or(list.len());
                list.insert(at, (label, None, seq));
            }
        });
    }

    fn forget(self, label: &str) {
        let mut groups = self.groups;
        groups.write().retain(|(l, _, _)| l != label);
    }

    fn measured(self, label: &str, width: f64) {
        let mut groups = self.groups;
        let changed = groups.peek().iter().any(|(l, w, _)| l == label && w.is_none_or(|w| (w - width).abs() > 0.5));
        if changed {
            if let Some(slot) = groups.write().iter_mut().find(|(l, _, _)| l == label) {
                slot.1 = Some(width);
            }
        }
    }
}

thread_local! {
    static SEQ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A number that grows with each call, so groups drawn later get larger ones.
fn next_seq() -> usize {
    SEQ.with(|s| {
        s.set(s.get() + 1);
        s.get()
    })
}

/// The ribbon's shared room and group widths; call once where the groups' parent is.
pub fn use_fit() -> Fit {
    Fit { avail: use_signal(|| 0.0), groups: use_signal(Vec::new) }
}

/// A labelled group of ribbon controls. In a ribbon with a [`Fit`] it folds
/// into a single button (its icon and name) when there isn't room, and the
/// button opens the controls in a panel.
#[component]
pub fn FoldGroup(label: &'static str, children: Element) -> Element {
    let text = tr(label);
    let fit = try_use_context::<Fit>();
    let mut open = use_signal(|| false);
    let name = label;
    use_hook(|| {
        let seq = next_seq();
        if let Some(f) = fit {
            f.register(name, seq);
        }
    });
    let gone = label;
    use_drop(move || {
        if let Some(f) = fit {
            f.forget(gone);
        }
    });
    let folded = fit.is_some_and(|f| f.folded(label));
    let panel_id = use_hook(|| a11y::next_id("fold"));
    let class = match (folded, open()) {
        (false, _) => "ribbon-group",
        (true, false) => "ribbon-group folded",
        (true, true) => "ribbon-group folded open",
    };
    rsx! {
        div {
            class: "{class}",
            role: "group",
            "aria-label": "{text}",
            onresize: {
                move |e: ResizeEvent| {
                    // The ribbon listens for its own size; this one isn't it.
                    e.stop_propagation();
                    // A folded group is the width of its button, not its controls.
                    if !folded {
                        if let (Some(f), Ok(size)) = (fit, e.get_border_box_size()) {
                            f.measured(label, size.width);
                        }
                    }
                }
            },
            onkeydown: move |e| if open() && e.key() == Key::Escape {
                e.stop_propagation();
                open.set(false);
            },
            if folded {
                button {
                    r#type: "button",
                    class: if open() { "ribbon-fold open" } else { "ribbon-fold" },
                    title: "{text}",
                    "aria-label": "{text}",
                    "aria-haspopup": "true",
                    "aria-expanded": if open() { "true" } else { "false" },
                    "aria-controls": "{panel_id}",
                    onclick: move |_| open.toggle(),
                    Icon { name: group_icon(label), size: 32 }
                    span { class: "ribbon-label", "{text}" Icon { name: "chevron-down", size: 10 } }
                }
                if open() {
                    div { class: "ribbon-fold-scrim", "aria-hidden": "true", onclick: move |_| open.set(false) }
                }
            }
            div { id: "{panel_id}", class: "ribbon-group-items", {children} }
            div { class: "ribbon-group-label", "{text}" }
        }
    }
}

// ---------------------------------------------------------------------------
// The gallery
// ---------------------------------------------------------------------------

/// A gallery: `count` items, `columns` x `rows` of them on show. `tile`
/// draws one item for the ribbon; the children are what the "more" panel
/// holds (usually the same items laid out in full, with whatever actions go
/// with them).
#[component]
pub fn Gallery(label: String, count: usize, columns: usize, rows: usize, tile: Callback<usize, Element>, children: Element, selected: Option<usize>, open: Signal<bool>) -> Element {
    let mut offset = use_signal(|| 0usize);
    let mut open = open;
    // Keep the chosen item on show.
    let shown = match selected {
        Some(i) if i < count => reveal(offset(), i, count, columns, rows),
        _ => offset().min(max_offset(count, columns, rows)),
    };
    let range = window(count, columns, rows, shown);
    let max = max_offset(count, columns, rows);
    rsx! {
        div { class: "gallery", role: "group", "aria-label": "{label}",
            div { class: "gallery-items", style: "--g-cols:{columns};--g-rows:{rows};",
                for i in range {
                    {tile.call(i)}
                }
            }
            div { class: "gallery-ctl",
                button { r#type: "button", class: "gallery-btn", title: tr("Scroll up"), "aria-label": trf!("{label}: scroll up", label = label), disabled: shown == 0,
                    onclick: move |_| offset.set(scrolled(shown, -1, count, columns, rows)),
                    Icon { name: "arrow-up", size: 10 }
                }
                button { r#type: "button", class: "gallery-btn", title: tr("Scroll down"), "aria-label": trf!("{label}: scroll down", label = label), disabled: shown >= max,
                    onclick: move |_| offset.set(scrolled(shown, 1, count, columns, rows)),
                    Icon { name: "arrow-down", size: 10 }
                }
                button { r#type: "button", class: if open() { "gallery-btn more open" } else { "gallery-btn more" }, title: tr("More"), "aria-label": trf!("{label}: show all", label = label),
                    "aria-haspopup": "dialog", "aria-expanded": if open() { "true" } else { "false" },
                    onclick: move |_| open.toggle(),
                    Icon { name: "chevron-down", size: 10 }
                }
            }
            if open() {
                GalleryPanel { label: label.clone(), open, {children} }
            }
        }
    }
}

/// The panel under a gallery with every item in it. Escape closes it and
/// puts focus back on the button that opened it.
#[component]
fn GalleryPanel(label: String, open: Signal<bool>, children: Element) -> Element {
    let mut open = open;
    let _return = a11y::use_return_focus();
    rsx! {
        div { class: "popover-backdrop", "aria-hidden": "true", onclick: move |_| open.set(false) }
        div {
            class: "gallery-panel",
            role: "dialog",
            "aria-label": "{label}",
            tabindex: "-1",
            onmounted: move |e| { spawn(async move { let _ = e.data().set_focus(true).await; }); },
            onkeydown: move |e| {
                if e.key() == Key::Escape {
                    e.stop_propagation();
                    open.set(false);
                }
            },
            {children}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_shows_a_fixed_number_of_items() {
        assert_eq!(window(9, 5, 1, 0), 0..5);
        assert_eq!(window(9, 5, 1, 1), 5..9);
        assert_eq!(window(9, 3, 2, 0), 0..6);
        assert_eq!(window(2, 3, 2, 0), 0..2);
        assert_eq!(window(0, 3, 2, 0), 0..0);
        // An offset past the end is held at the last full window.
        assert_eq!(window(9, 5, 1, 7), 5..9);
    }

    #[test]
    fn scrolling_stops_at_both_ends() {
        assert_eq!(max_offset(9, 3, 2), 1);
        assert_eq!(max_offset(6, 3, 2), 0);
        assert_eq!(max_offset(1, 3, 2), 0);
        assert_eq!(scrolled(0, -1, 9, 3, 2), 0);
        assert_eq!(scrolled(0, 1, 9, 3, 2), 1);
        assert_eq!(scrolled(1, 1, 9, 3, 2), 1);
        assert_eq!(scrolled(5, 1, 9, 3, 2), 1);
    }

    #[test]
    fn the_chosen_item_is_kept_on_show() {
        assert_eq!(reveal(0, 8, 9, 3, 2), 1);
        assert_eq!(reveal(1, 0, 9, 3, 2), 0);
        assert_eq!(reveal(1, 4, 9, 3, 2), 1);
        assert_eq!(reveal(0, 2, 9, 3, 2), 0);
    }

    #[test]
    fn groups_fold_from_the_right_until_the_rest_fit() {
        let w = [Some(200.0), Some(150.0), Some(300.0), Some(100.0)];
        assert_eq!(plan(1000.0, &w), vec![false; 4]);
        assert_eq!(plan(740.0, &w), vec![false, false, false, true]);
        assert_eq!(plan(700.0, &w), vec![false, false, true, true]);
        let narrow = plan(450.0, &w);
        assert_eq!(narrow, vec![false, true, true, true]);
        let total: f64 = w.iter().zip(&narrow).map(|(w, f)| if *f { FOLDED_WIDTH } else { w.unwrap() }).sum();
        assert!(total <= 450.0);
        // Nothing fits: everything folds, and no more.
        assert_eq!(plan(50.0, &w), vec![true; 4]);
    }

    #[test]
    fn unmeasured_groups_and_unknown_room_never_fold() {
        assert_eq!(plan(0.0, &[Some(500.0)]), vec![false]);
        assert_eq!(plan(300.0, &[None, None]), vec![false, false]);
        // A group no wider than its button isn't folded.
        assert_eq!(plan(10.0, &[Some(60.0)]), vec![false]);
    }

    #[test]
    fn every_group_has_a_button_icon() {
        use crate::editor::ribbon::commands::TABS;
        use crate::editor::ribbon::commands::Content;
        for tab in TABS {
            if let Content::Groups(groups) = tab.content {
                for g in groups {
                    assert_ne!(group_icon(g.name), "more", "{} has no folded-button icon", g.name);
                }
            }
        }
    }
}
