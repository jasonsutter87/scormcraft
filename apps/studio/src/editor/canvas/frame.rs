//! The frame around the selection: eight resize handles and a rotation
//! handle above the top edge. A single block's frame turns with it; several
//! blocks share an upright frame around all of them.

use dioxus::prelude::*;
use scormcraft_core::schema::{Block, ContainerLayout};

use super::drag::{Drag, DragKind};
use super::geom::{rotate_vec, Edges, Rect};
use super::selection_key;
use crate::i18n::tr;

/// Handle size on screen, in pixels, at any zoom.
const HANDLE_PX: f64 = 8.0;
/// The rotation handle's diameter and its distance above the top edge.
const ROTATE_PX: f64 = 12.0;
const ROTATE_GAP_PX: f64 = 26.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Handle {
    N,
    S,
    E,
    W,
    Ne,
    Nw,
    Se,
    Sw,
}

impl Handle {
    pub const ALL: [Handle; 8] = [Handle::Nw, Handle::N, Handle::Ne, Handle::E, Handle::Se, Handle::S, Handle::Sw, Handle::W];

    fn class(self) -> &'static str {
        match self {
            Handle::N => "n",
            Handle::S => "s",
            Handle::E => "e",
            Handle::W => "w",
            Handle::Ne => "ne",
            Handle::Nw => "nw",
            Handle::Se => "se",
            Handle::Sw => "sw",
        }
    }

    /// Which edges this handle moves: (left, top, right, bottom).
    pub fn edges(self) -> Edges {
        match self {
            Handle::N => (false, true, false, false),
            Handle::S => (false, false, false, true),
            Handle::E => (false, false, true, false),
            Handle::W => (true, false, false, false),
            Handle::Ne => (false, true, true, false),
            Handle::Nw => (true, true, false, false),
            Handle::Se => (false, false, true, true),
            Handle::Sw => (true, false, false, true),
        }
    }

    /// Where the handle sits on the frame, as percentages (left, top).
    fn at(self) -> (u32, u32) {
        let (l, t, r, b) = self.edges();
        (if l { 0 } else if r { 100 } else { 50 }, if t { 0 } else if b { 100 } else { 50 })
    }
}

/// The frame of the selection. `movable` are the selected blocks that
/// aren't locked; with none, the frame is just an outline. For a block in a
/// flow container, `flow` is that container's layout: the handles then set
/// fixed sizes, and there is no rotation handle.
#[component]
pub fn SelectionFrame(
    rect: Rect,
    rotation: f64,
    group: bool,
    movable: Vec<Block>,
    scale: f64,
    drag: Signal<Option<Drag>>,
    flow: Option<ContainerLayout>,
) -> Element {
    let t = 1.0 / scale;
    let frame = format!(
        "left:{}px;top:{}px;width:{}px;height:{}px;transform:rotate({rotation}deg);outline-width:{}px;",
        rect.x, rect.y, rect.w, rect.h, 1.5 * t
    );
    let can = !movable.is_empty();
    let size = HANDLE_PX * t;
    let (gap, dia) = (ROTATE_GAP_PX * t, ROTATE_PX * t);
    // The rotation handle sits outside the turned frame, upright, so the
    // pointer position inside it is known exactly.
    let up = rotate_vec((0.0, -(rect.h / 2.0 + gap)), rotation);
    let knob = (rect.cx() + up.0, rect.cy() + up.1);
    let knob_style = format!("left:{}px;top:{}px;width:{dia}px;height:{dia}px;border-width:{}px;", knob.0 - dia / 2.0, knob.1 - dia / 2.0, 1.5 * t);
    let stem = format!("height:{gap}px;width:{t}px;margin-left:{}px;", -t / 2.0);
    let key_of = |prefix: &str| selection_key(prefix, &movable.iter().map(|b| b.id().clone()).collect::<Vec<_>>());
    let (resize_key, rotate_key) = (key_of("resize"), key_of("rotate"));
    let originals = movable.clone();
    let rotating = movable.clone();

    rsx! {
        div { class: if group { "canvas-frame group" } else { "canvas-frame" }, style: "{frame}",
            if can {
                if flow.is_none() {
                    div { class: "canvas-rot-stem", style: "{stem}" }
                }
                for h in Handle::ALL {
                    div {
                        key: "{h.class()}",
                        class: "canvas-handle {h.class()}",
                        // Pointer-only: Alt+arrows and the Format pane resize from the keyboard.
                        "aria-hidden": "true",
                        style: "left:{h.at().0}%;top:{h.at().1}%;width:{size}px;height:{size}px;border-width:{1.5 * t}px;",
                        onpointerdown: {
                            let (originals, key) = (originals.clone(), resize_key.clone());
                            move |e: PointerEvent| {
                                e.stop_propagation();
                                let p = e.client_coordinates();
                                let kind = match flow {
                                    Some(parent) => DragKind::FlowResize { handle: h, from: rect, parent },
                                    None => DragKind::Resize(h),
                                };
                                drag.set(Some(Drag { kind, start: (p.x, p.y), anchor: (0.0, 0.0), originals: originals.clone(), key: key.clone() }));
                            }
                        },
                    }
                }
            }
        }
        if can && flow.is_none() {
            div {
                class: "canvas-rotate",
                style: "{knob_style}",
                // Pointer-only: the Format pane's Rotation field turns from the keyboard.
                "aria-hidden": "true",
                title: tr("Rotate (Shift snaps to 15°)"),
                onpointerdown: move |e: PointerEvent| {
                    e.stop_propagation();
                    let p = e.client_coordinates();
                    let local = e.element_coordinates();
                    let anchor = (knob.0 - dia / 2.0 + local.x, knob.1 - dia / 2.0 + local.y);
                    drag.set(Some(Drag { kind: DragKind::Rotate, start: (p.x, p.y), anchor, originals: rotating.clone(), key: rotate_key.clone() }));
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_sit_on_their_edges() {
        assert_eq!(Handle::Nw.at(), (0, 0));
        assert_eq!(Handle::E.at(), (100, 50));
        assert_eq!(Handle::S.at(), (50, 100));
        assert_eq!(Handle::ALL.len(), 8);
    }

    #[test]
    fn corners_move_two_edges() {
        let moved = |h: Handle| {
            let (l, t, r, b) = h.edges();
            [l, t, r, b].iter().filter(|x| **x).count()
        };
        assert_eq!(moved(Handle::Se), 2);
        assert_eq!(moved(Handle::N), 1);
    }
}
