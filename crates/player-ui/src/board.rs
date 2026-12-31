//! Tiles the learner puts in places: the answers of matching questions and
//! the items of drag-and-drop ones. A tile can be dragged, or picked and
//! then its place picked, which is also how it works from the keyboard and
//! for anyone who can't drag.

use std::collections::BTreeMap;

use dioxus::html::geometry::euclid::Rect;
use dioxus::prelude::*;

use crate::focus;
use crate::i18n::tr;

/// How far a pointer moves before a press is a drag, in px.
const DRAG_FROM: f64 = 5.0;
/// A click on a tile this soon after it was dropped is the end of the drag,
/// not a pick.
const DROP_CLICK_MS: f64 = 250.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub key: String,
    pub label: String,
    /// What belongs here, to show once there are no tries left.
    pub right: Option<String>,
}

/// Where each tile is, by tile; one that isn't here is still in the list.
pub type Placed = BTreeMap<String, String>;

/// Put `tile` in `place`, or back in the list with `None`. A place that
/// takes one tile gives up the one it has, to where the new one came from.
pub(crate) fn put(placed: &mut Placed, tile: &str, place: Option<&str>, single: bool) {
    let before = placed.remove(tile);
    let Some(place) = place else { return };
    if single {
        if let Some(other) = placed.iter().find(|(_, p)| *p == place).map(|(t, _)| t.clone()) {
            placed.remove(&other);
            if let Some(b) = before.filter(|b| b != place) {
                placed.insert(other, b);
            }
        }
    }
    placed.insert(tile.to_owned(), place.to_owned());
}

type Box2 = Rect<f64, dioxus::html::geometry::Pixels>;

/// Which of the places (`None`: the list) a point on screen is in.
fn hit(boxes: &[(Option<String>, Box2)], x: f64, y: f64) -> Option<Option<String>> {
    let inside = |b: &Box2| x >= b.min_x() && x <= b.max_x() && y >= b.min_y() && y <= b.max_y();
    boxes.iter().find(|(_, b)| inside(b)).map(|(k, _)| k.clone())
}

#[derive(Debug, Clone, PartialEq)]
struct Drag {
    tile: String,
    from: (f64, f64),
    by: (f64, f64),
    moved: bool,
}

fn tile_id(key: &str) -> String {
    format!("scormcraft-tile-{key}")
}

/// Focus a tile in its new place, once it is there.
fn focus_tile(key: &str) {
    let id = tile_id(key);
    #[cfg(target_arch = "wasm32")]
    scormcraft_platform::after(0, move || focus::focus_id_later(&id));
    #[cfg(not(target_arch = "wasm32"))]
    focus::focus_id_later(&id);
}

#[component]
pub fn Board(id: String, tiles: Vec<Tile>, places: Vec<Place>, single: bool, on_change: EventHandler<Placed>) -> Element {
    let ctl = use_context::<crate::app::Ctl>();
    // In a team, the board is everyone's: a tile moves when all are told so.
    let team = use_callback(move |()| ctl.live.filter(|l| l.in_team()));
    let let_go = use_callback(move |()| {
        if let Some(live) = team.call(()) {
            live.hold_piece(None);
        }
    });
    let mut placed = use_signal(Placed::new);
    let shared = {
        let id = id.clone();
        use_memo(move || team.call(()).map(|l| l.board(&id)))
    };
    use_effect(move || {
        if let Some(now) = shared.read().clone().filter(|now| *now != *placed.peek()) {
            placed.set(now.clone());
            on_change.call(now);
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut drag = use_signal(|| None::<Drag>);
    let mut dropped = use_signal(|| (String::new(), 0.0f64));
    let mut said = use_signal(String::new);
    // Where the places are on screen, measured as a drag starts.
    let mut boxes = use_signal(Vec::<(Option<String>, Box2)>::new);
    let mut mounted = use_signal(BTreeMap::<Option<String>, std::rc::Rc<MountedData>>::new);
    let done = places.iter().any(|p| p.right.is_some());

    let names: BTreeMap<String, String> = tiles.iter().map(|t| (t.key.clone(), t.label.clone())).collect();
    let place_names: BTreeMap<String, String> = places.iter().map(|p| (p.key.clone(), p.label.clone())).collect();
    let picked_name = picked.read().as_ref().and_then(|k| names.get(k).cloned());

    let move_to = {
        let names = names.clone();
        use_callback(move |(tile, place): (String, Option<String>)| {
            picked.set(None);
            if let Some(live) = team.call(()) {
                live.place(ctl, &id, &tile, place, single);
                return;
            }
            put(&mut placed.write(), &tile, place.as_deref(), single);
            let item = names.get(&tile).cloned().unwrap_or_default();
            said.set(match place.as_ref().and_then(|p| place_names.get(p)) {
                Some(place) => trf!("“{item}” is in “{place}”.", item = item, place = place),
                None => trf!("“{item}” is back in the list.", item = item),
            });
            on_change.call(placed.peek().clone());
        })
    };
    let press = use_callback(move |(tile, e): (String, PointerEvent)| {
        // The page must not take this for a swipe.
        e.stop_propagation();
        let p = e.client_coordinates();
        if let Some(live) = team.call(()) {
            live.hold_piece(Some(tile.clone()));
        }
        drag.set(Some(Drag { tile, from: (p.x, p.y), by: (0.0, 0.0), moved: false }));
        let places = mounted.peek().clone();
        spawn(async move {
            let mut found = Vec::new();
            for (key, el) in places {
                if let Ok(r) = el.get_client_rect().await {
                    found.push((key, r));
                }
            }
            boxes.set(found);
        });
    });
    let click = {
        let names = names.clone();
        use_callback(move |tile: String| {
            let just_dropped = {
                let d = dropped.peek();
                d.0 == tile && scormcraft_platform::epoch_ms() - d.1 < DROP_CLICK_MS
            };
            if just_dropped {
                return;
            }
            let now = picked.peek().clone();
            let here = placed.peek().get(&tile).cloned();
            match (now, here) {
                (Some(p), _) if p == tile => {
                    picked.set(None);
                    let_go.call(());
                }
                // With one picked, a tile in a place stands for its place.
                (Some(p), Some(place)) => {
                    move_to.call((p.clone(), Some(place)));
                    focus_tile(&p);
                }
                _ => {
                    said.set(trf!("“{item}” picked. Now pick where it goes.", item = names.get(&tile).cloned().unwrap_or_default()));
                    if let Some(live) = team.call(()) {
                        live.hold_piece(Some(tile.clone()));
                    }
                    picked.set(Some(tile));
                }
            }
        })
    };

    let over = drag.read().as_ref().filter(|d| d.moved).and_then(|d| hit(&boxes.read(), d.from.0 + d.by.0, d.from.1 + d.by.1));
    let draw = |t: &Tile| {
        let d = drag.read().clone().filter(|d| d.moved && d.tile == t.key);
        let key = t.key.clone();
        rsx! {
            TileButton {
                key: "{key}",
                tile: t.clone(),
                picked: picked.read().as_ref() == Some(&key),
                by: d.map(|d| d.by),
                disabled: done,
                holder: team.call(()).and_then(|l| l.holder(&t.key)),
                on_press: move |e| press.call((key.clone(), e)),
                on_click: { let key = t.key.clone(); move |_| click.call(key.clone()) },
            }
        }
    };
    let waiting: Vec<&Tile> = tiles.iter().filter(|t| !placed.read().contains_key(&t.key)).collect();
    let can_go_back = picked.read().as_ref().is_some_and(|k| placed.read().contains_key(k));

    rsx! {
        div {
            class: if single { "scormcraft-board single" } else { "scormcraft-board" },
            onpointermove: move |e: PointerEvent| {
                let Some(mut d) = drag.peek().clone() else { return };
                if e.held_buttons().is_empty() {
                    // Let go outside the question.
                    drag.set(None);
                    let_go.call(());
                    return;
                }
                let p = e.client_coordinates();
                d.by = (p.x - d.from.0, p.y - d.from.1);
                d.moved |= d.by.0.abs() + d.by.1.abs() > DRAG_FROM;
                drag.set(Some(d));
            },
            onpointerup: move |e: PointerEvent| {
                let Some(d) = drag.take() else { return };
                if !d.moved {
                    return;
                }
                e.stop_propagation();
                dropped.set((d.tile.clone(), scormcraft_platform::epoch_ms()));
                let p = e.client_coordinates();
                let target = hit(&boxes.peek(), p.x, p.y);
                if let Some(place) = target {
                    if placed.peek().get(&d.tile) != place.as_ref() {
                        move_to.call((d.tile, place));
                        return;
                    }
                }
                let_go.call(());
            },
            onpointercancel: move |_| {
                drag.set(None);
                let_go.call(());
            },
            onkeydown: move |e| {
                if e.key() == Key::Escape {
                    picked.set(None);
                    let_go.call(());
                }
            },
            if !done {
                p { class: "scormcraft-board-hint", {tr("Drag each one to its place, or pick one and then pick where it goes.")} }
            }
            div {
                class: "scormcraft-board-list",
                "data-over": (over == Some(None)).then_some("true"),
                role: "group",
                "aria-label": tr("Still to place"),
                onmounted: move |e| { mounted.write().insert(None, e.data()); },
                for t in waiting {
                    {draw(t)}
                }
                if can_go_back {
                    button {
                        r#type: "button",
                        class: "scormcraft-put",
                        onclick: move |_| {
                            let tile = picked.peek().clone();
                            if let Some(t) = tile {
                                move_to.call((t.clone(), None));
                                focus_tile(&t);
                            }
                        },
                        {tr("Put it back")}
                    }
                }
            }
            for p in places.iter() {
                div {
                    key: "{p.key}",
                    class: "scormcraft-place",
                    "data-over": (over == Some(Some(p.key.clone()))).then_some("true"),
                    role: "group",
                    "aria-label": "{p.label}",
                    onmounted: { let key = p.key.clone(); move |e| { mounted.write().insert(Some(key.clone()), e.data()); } },
                    span { class: "scormcraft-place-name", "{p.label}" }
                    div { class: "scormcraft-place-tiles",
                        for t in tiles.iter().filter(|t| placed.read().get(&t.key) == Some(&p.key)) {
                            {draw(t)}
                        }
                        if let Some(item) = picked_name.clone().filter(|_| picked.read().as_ref().and_then(|k| placed.read().get(k).cloned()).as_ref() != Some(&p.key)) {
                            button {
                                r#type: "button",
                                class: "scormcraft-put",
                                "aria-label": trf!("Put “{item}” in “{place}”", item = item, place = p.label),
                                onclick: {
                                    let place = p.key.clone();
                                    move |_| {
                                        let tile = picked.peek().clone();
                                        if let Some(t) = tile {
                                            move_to.call((t.clone(), Some(place.clone())));
                                            focus_tile(&t);
                                        }
                                    }
                                },
                                {tr("Put it here")}
                            }
                        }
                    }
                    if let Some(r) = &p.right {
                        p { class: "scormcraft-right-answer", {trf!("Right answer: {answer}", answer = r)} }
                    }
                }
            }
            div { class: "scormcraft-board-said", role: "status", "{said}" }
        }
    }
}

#[component]
fn TileButton(tile: Tile, picked: bool, by: Option<(f64, f64)>, disabled: bool, holder: Option<String>, on_press: EventHandler<PointerEvent>, on_click: EventHandler<()>) -> Element {
    // Left out of a new style an inline property would stay, so each is always set.
    let style = match by {
        Some((x, y)) => format!("transform:translate({x:.0}px,{y:.0}px);z-index:30;pointer-events:none;"),
        None => "transform:none;z-index:auto;pointer-events:auto;".to_owned(),
    };
    rsx! {
        button {
            r#type: "button",
            id: tile_id(&tile.key),
            class: if by.is_some() { "scormcraft-tile dragging" } else { "scormcraft-tile" },
            style,
            disabled: disabled || holder.is_some(),
            "aria-pressed": "{picked}",
            onpointerdown: move |e| on_press.call(e),
            onclick: move |_| on_click.call(()),
            "{tile.label}"
            if let Some(name) = &holder {
                span { class: "scormcraft-tile-holder", "{name}" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dioxus::html::geometry::euclid::{Point2D, Size2D};

    fn at(p: &Placed, tile: &str) -> Option<String> {
        p.get(tile).cloned()
    }

    #[test]
    fn a_zone_takes_many_and_a_slot_swaps() {
        let mut p = Placed::new();
        put(&mut p, "a", Some("1"), false);
        put(&mut p, "b", Some("1"), false);
        assert_eq!((at(&p, "a"), at(&p, "b")), (Some("1".into()), Some("1".into())));

        let mut p = Placed::new();
        put(&mut p, "a", Some("1"), true);
        // From the list: the one that was there goes back to it.
        put(&mut p, "b", Some("1"), true);
        assert_eq!((at(&p, "a"), at(&p, "b")), (None, Some("1".into())));
        // From another slot: they change places.
        put(&mut p, "a", Some("2"), true);
        put(&mut p, "a", Some("1"), true);
        assert_eq!((at(&p, "a"), at(&p, "b")), (Some("1".into()), Some("2".into())));
        // Where it already is, and back to the list.
        put(&mut p, "a", Some("1"), true);
        assert_eq!(at(&p, "a"), Some("1".into()));
        put(&mut p, "a", None, true);
        assert_eq!((at(&p, "a"), p.len()), (None, 1));
    }

    #[test]
    fn a_drop_lands_in_the_place_under_the_pointer_or_nowhere() {
        let b = |x: f64, y: f64| Rect::new(Point2D::new(x, y), Size2D::new(100.0, 50.0));
        let boxes = [(None, b(0.0, 0.0)), (Some("1".to_owned()), b(0.0, 60.0))];
        assert_eq!(hit(&boxes, 50.0, 20.0), Some(None));
        assert_eq!(hit(&boxes, 50.0, 80.0), Some(Some("1".into())));
        assert_eq!(hit(&boxes, 50.0, 55.0), None);
    }
}
