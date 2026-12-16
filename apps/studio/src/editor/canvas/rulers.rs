//! Rulers along the slide's top and left edges, and the guides dragged out
//! of them. Guides are saved with the slide and only show while editing;
//! objects snap to them. Dropping one off the slide removes it.

use dioxus::prelude::*;
use scormcraft_core::schema::{Guides, StageSize};

use crate::editor::{actions, ui::Ui, Doc};
use crate::i18n::tr;
use crate::trf;

/// Width of a ruler on screen, in pixels, and its gap from the slide. They
/// fit in the canvas's own padding.
const THICK: f64 = 18.0;
const GAP: f64 = 2.0;
/// Most guides a slide keeps each way (the course format's own limit).
const MAX_GUIDES: usize = 50;

/// A guide being dragged: out of a ruler (`index` is `None`) or along.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pull {
    pub vertical: bool,
    pub index: Option<usize>,
    /// Where it was when the drag began, and where the pointer was.
    from: f64,
    start: f64,
    /// Where it is now, in stage pixels.
    pub at: f64,
}

/// The slide's guides one way.
fn line_list(g: &mut Guides, vertical: bool) -> &mut Vec<i32> {
    if vertical { &mut g.vertical } else { &mut g.horizontal }
}

/// `guides` after `pull` is dropped on a stage that is `length` long that
/// way. Off the slide removes it, or never adds it.
fn dropped(guides: &Guides, pull: &Pull, length: f64) -> Guides {
    let mut out = guides.clone();
    let list = line_list(&mut out, pull.vertical);
    if let Some(i) = pull.index.filter(|i| *i < list.len()) {
        list.remove(i);
    }
    let at = pull.at.round();
    if (0.0..=length).contains(&at) && list.len() < MAX_GUIDES && !list.contains(&(at as i32)) {
        let i = pull.index.unwrap_or(list.len()).min(list.len());
        list.insert(i, at as i32);
    }
    out
}

fn set(doc: Doc, guides: Guides) {
    let guides = Some(guides).filter(|g| !g.vertical.is_empty() || !g.horizontal.is_empty());
    actions::patch_slide(doc, "guides", |s| s.base.guides = guides);
}

/// Follow the pointer. `snap` pulls the line to what is near it.
pub fn pull_to(mut pull: Signal<Option<Pull>>, client: (f64, f64), scale: f64, snap: impl Fn(bool, f64) -> f64) {
    let Some(p) = *pull.peek() else { return };
    let now = if p.vertical { client.0 } else { client.1 };
    let at = snap(p.vertical, p.from + (now - p.start) / scale).round();
    if at != p.at {
        pull.set(Some(Pull { at, ..p }));
    }
}

/// End the drag, keeping the guide where it is (`keep`) or where it was.
pub fn let_go(doc: Doc, mut pull: Signal<Option<Pull>>, keep: bool) {
    let Some(p) = *pull.peek() else { return };
    pull.set(None);
    if keep {
        let stage = doc.course.peek().stage_size;
        let now = doc.current_slide().and_then(|s| s.base.guides).unwrap_or_default();
        // Its own undo step, not more of the arrow-key moves before it.
        doc.seal();
        set(doc, dropped(&now, &p, length(stage, p.vertical)));
        doc.seal();
    }
}

fn length(stage: StageSize, vertical: bool) -> f64 {
    f64::from(if vertical { stage.width } else { stage.height })
}

/// Remove every guide on the slide.
pub fn clear(doc: Doc) {
    set(doc, Guides::default());
    doc.seal();
}

/// Stage pixels between numbers, so they sit at least 50 screen pixels apart.
fn label_step(scale: f64) -> u32 {
    [10, 20, 50, 100, 200, 500, 1000].into_iter().find(|s| f64::from(*s) * scale >= 50.0).unwrap_or(2000)
}

#[component]
pub fn Rulers(scale: f64, stage: StageSize, pull: Signal<Option<Pull>>, on_grab: EventHandler<()>) -> Element {
    let step = label_step(scale);
    let tick = f64::from(step) / 5.0 * scale;
    rsx! {
        for vertical in [false, true] {
            {
                // The top ruler measures across and gives guides that lie
                // flat; the left one measures down and gives upright ones.
                let long = length(stage, !vertical) * scale;
                let (place, turn) = if vertical {
                    (format!("left:{}px;top:0;width:{THICK}px;height:{long}px;", -THICK - GAP), "bottom")
                } else {
                    (format!("left:0;top:{}px;width:{long}px;height:{THICK}px;", -THICK - GAP), "right")
                };
                let edge = if vertical { "right" } else { "bottom" };
                let size = if vertical { "5px 100%" } else { "100% 5px" };
                let style = format!(
                    "{place}background-image:repeating-linear-gradient(to {turn},var(--faint) 0 1px,transparent 1px {tick}px);background-size:{size};background-position:{edge};"
                );
                rsx! {
                    div {
                        key: "{vertical}",
                        class: if vertical { "canvas-ruler down" } else { "canvas-ruler" },
                        style: "{style}",
                        title: tr("Drag onto the slide to add a guide"),
                        "aria-hidden": "true",
                        onpointerdown: move |e: PointerEvent| {
                            e.prevent_default();
                            e.stop_propagation();
                            on_grab.call(());
                            let (c, at) = (e.client_coordinates(), e.element_coordinates());
                            let (start, off) = if vertical { (c.x, at.x) } else { (c.y, at.y) };
                            let from = (off - THICK - GAP) / scale;
                            pull.set(Some(Pull { vertical, index: None, from, start, at: from }));
                        },
                        for n in (0..=(length(stage, !vertical) as u32)).step_by(step as usize) {
                            span { key: "{n}", style: if vertical { format!("top:{}px", f64::from(n) * scale) } else { format!("left:{}px", f64::from(n) * scale) }, "{n}" }
                        }
                    }
                }
            }
        }
    }
}

/// The slide's guides, and the one being dragged. Arrow keys move a focused
/// guide and Delete removes it; `on_gone` then finds focus a new home.
#[component]
pub fn GuideLines(scale: f64, stage: StageSize, pull: Signal<Option<Pull>>, on_gone: EventHandler<()>) -> Element {
    let doc = use_context::<Doc>();
    let ui = use_context::<Ui>();
    let locked = (ui.guides_locked)();
    let guides = doc.current_slide().and_then(|s| s.base.guides).unwrap_or_default();
    let drawn = [(true, &guides.vertical), (false, &guides.horizontal)]
        .into_iter()
        .flat_map(|(v, list)| list.iter().enumerate().map(move |(i, at)| (v, i, f64::from(*at))))
        .collect::<Vec<_>>();
    let held = pull();
    rsx! {
        for (vertical , i , at) in drawn {
            {
                let at = held.filter(|p| p.vertical == vertical && p.index == Some(i)).map_or(at, |p| p.at);
                let label = if vertical { trf!("Guide at {n} px from the left", n = at) } else { trf!("Guide at {n} px from the top", n = at) };
                let guides = guides.clone();
                rsx! {
                    div {
                        key: "{vertical}-{i}",
                        class: if locked { "ruler-guide locked" } else { "ruler-guide" },
                        style: "{line_style(vertical, at, stage, scale)}",
                        role: "separator",
                        "aria-orientation": if vertical { "vertical" } else { "horizontal" },
                        "aria-label": "{label}",
                        "aria-valuenow": "{at}",
                        title: "{label}",
                        tabindex: if locked { "-1" } else { "0" },
                        onpointerdown: move |e: PointerEvent| {
                            e.stop_propagation();
                            let c = e.client_coordinates();
                            pull.set(Some(Pull { vertical, index: Some(i), from: at, start: if vertical { c.x } else { c.y }, at }));
                        },
                        onkeydown: move |e: KeyboardEvent| {
                            let far = if e.modifiers().shift() { 10.0 } else { 1.0 };
                            let to = match (e.key(), vertical) {
                                (Key::ArrowLeft, true) | (Key::ArrowUp, false) => at - far,
                                (Key::ArrowRight, true) | (Key::ArrowDown, false) => at + far,
                                (Key::Delete | Key::Backspace, _) => -1.0,
                                _ => return,
                            };
                            e.prevent_default();
                            e.stop_propagation();
                            let length = length(stage, vertical);
                            // Arrows stop at the slide's edge; only Delete takes it away.
                            let to = if to < 0.0 && at > 0.0 && !matches!(e.key(), Key::Delete | Key::Backspace) { 0.0 } else { to.min(length) };
                            if to < 0.0 && !matches!(e.key(), Key::Delete | Key::Backspace) {
                                return;
                            }
                            set(doc, dropped(&guides, &Pull { vertical, index: Some(i), from: at, start: 0.0, at: to }, length));
                            if to < 0.0 {
                                on_gone.call(());
                            }
                        },
                        onblur: move |_| doc.seal(),
                    }
                }
            }
        }
        if let Some(p) = held.filter(|p| p.index.is_none()) {
            div { class: "ruler-guide", style: "{line_style(p.vertical, p.at, stage, scale)}" }
        }
        if let Some(p) = held {
            div { class: "ruler-guide-at", style: if p.vertical { format!("left:{}px;top:4px;", p.at * scale + 6.0) } else { format!("left:4px;top:{}px;", p.at * scale + 6.0) }, "{p.at}" }
        }
    }
}

/// A line a pixel thick on screen, inside a strip wide enough to grab.
fn line_style(vertical: bool, at: f64, stage: StageSize, scale: f64) -> String {
    const GRAB: f64 = 7.0;
    let (at, w, h) = (at * scale - GRAB / 2.0, f64::from(stage.width) * scale, f64::from(stage.height) * scale);
    if vertical {
        format!("left:{at}px;top:0;width:{GRAB}px;height:{h}px;--turn:to right;cursor:ew-resize;")
    } else {
        format!("left:0;top:{at}px;width:{w}px;height:{GRAB}px;--turn:to bottom;cursor:ns-resize;")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pull(vertical: bool, index: Option<usize>, at: f64) -> Pull {
        Pull { vertical, index, from: 0.0, start: 0.0, at }
    }

    #[test]
    fn dropping_adds_moves_and_removes() {
        let g = dropped(&Guides::default(), &pull(true, None, 320.4), 1280.0);
        assert_eq!((g.vertical.as_slice(), g.horizontal.len()), ([320].as_slice(), 0));
        let g = dropped(&g, &pull(true, None, 640.0), 1280.0);
        let g = dropped(&g, &pull(true, Some(0), 100.0), 1280.0);
        assert_eq!(g.vertical, [100, 640]);
        // Off the slide: gone, or never there.
        assert_eq!(dropped(&g, &pull(true, Some(1), 1300.0), 1280.0).vertical, [100]);
        assert_eq!(dropped(&g, &pull(false, None, -8.0), 720.0), g);
        // Two on the same line are one.
        assert_eq!(dropped(&g, &pull(true, None, 100.0), 1280.0), g);
    }

    #[test]
    fn a_slide_keeps_no_more_guides_than_the_format_allows() {
        let full = Guides { vertical: (0..50).collect(), horizontal: vec![] };
        assert_eq!(dropped(&full, &pull(true, None, 900.0), 1280.0), full);
        assert_eq!(dropped(&full, &pull(true, Some(3), 900.0), 1280.0).vertical.len(), 50);
    }

    #[test]
    fn numbers_never_crowd() {
        for scale in [0.1, 0.45, 1.0, 4.0] {
            assert!(f64::from(label_step(scale)) * scale >= 50.0, "{scale}");
        }
        assert_eq!(label_step(1.0), 50);
    }
}
