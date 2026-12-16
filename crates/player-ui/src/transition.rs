//! Slide transitions. The slide that is leaving stays on screen for the
//! length of the transition, drawn as it last looked, so the two slides can
//! move together: Push shoves the old one out, Uncover slides it away from
//! over the new one, Cube turns both faces. Morph moves each block the two
//! slides share from its old place to its new one.
//!
//! With reduced motion, only the incoming slide's fade plays (the
//! stylesheet turns every entrance into a fade) and nothing leaves.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use scormcraft_core::schema::{Block, BlockKind, Slide, TransitionType};
use scormcraft_core::Id;
use scormcraft_render::components::{Env, MorphDelta, MorphFrom, Stage, View};

/// How a transition moves the two slides: the incoming slide's class, the
/// leaving slide's, and whether the leaving slide is drawn over the new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moves {
    pub enter: &'static str,
    pub leave: &'static str,
    pub leave_on_top: bool,
}

/// [`moves`], or with `back` the same transition run backwards: what slid in
/// from the right slides out to it again.
pub fn moves_going(kind: TransitionType, back: bool) -> Moves {
    use TransitionType::*;
    if !back {
        return moves(kind);
    }
    let (enter, leave, leave_on_top) = match kind {
        SlideLeft => return moves(SlideRight),
        SlideRight => return moves(SlideLeft),
        SlideUp => return moves(SlideDown),
        SlideDown => return moves(SlideUp),
        Zoom => return moves(ZoomOut),
        ZoomOut => return moves(Zoom),
        Push => ("scormcraft-enter-right", "scormcraft-leave-right", false),
        // The slide that covered the other slides off it.
        Cover => ("", "scormcraft-leave-uncover-right", true),
        // The slide that was uncovered is covered again.
        Uncover => ("scormcraft-enter-cover-right", "scormcraft-leave-hold", false),
        Cube => ("scormcraft-enter-cube-right", "scormcraft-leave-cube-right", false),
        // The same either way.
        None | Fade | Dissolve | Flip | Rotate | Morph => return moves(kind),
    };
    Moves { enter, leave, leave_on_top }
}

/// The classes in `player.css` for each transition.
pub fn moves(kind: TransitionType) -> Moves {
    use TransitionType::*;
    let (enter, leave, leave_on_top) = match kind {
        None => ("", "", false),
        // The new slide fades in over the old one.
        Fade => ("scormcraft-enter-fade", "scormcraft-leave-hold", false),
        // A grainy fade, in steps.
        Dissolve => ("scormcraft-enter-dissolve", "scormcraft-leave-hold", false),
        // The new slide slides in as the old one fades.
        SlideLeft => ("scormcraft-enter-left", "scormcraft-leave-fade", false),
        SlideRight => ("scormcraft-enter-right", "scormcraft-leave-fade", false),
        SlideUp => ("scormcraft-enter-up", "scormcraft-leave-fade", false),
        SlideDown => ("scormcraft-enter-down", "scormcraft-leave-fade", false),
        // The new slide pushes the old one out.
        Push => ("scormcraft-enter-left", "scormcraft-leave-left", false),
        // The new slide slides over the old one, which stays put.
        Cover => ("scormcraft-enter-cover", "scormcraft-leave-hold", false),
        // The old slide slides away, showing the new one under it.
        Uncover => ("", "scormcraft-leave-uncover", true),
        Zoom => ("scormcraft-enter-zoom", "scormcraft-leave-fade", false),
        ZoomOut => ("scormcraft-enter-zoom-out", "scormcraft-leave-grow", false),
        // The old slide turns away, then the new one turns in.
        Flip => ("scormcraft-enter-flip", "scormcraft-leave-flip", true),
        // The new slide spins in from small.
        Rotate => ("scormcraft-enter-rotate", "scormcraft-leave-fade", false),
        // Two faces of a cube turning to the left.
        Cube => ("scormcraft-enter-cube", "scormcraft-leave-cube", false),
        // Shared blocks move (see `morph`); the old slide fades over the new.
        Morph => ("", "scormcraft-leave-fade", true),
    };
    Moves { enter, leave, leave_on_top }
}

/// The slide that is leaving, and how it looked when it left.
#[derive(Debug, Clone, PartialEq)]
pub struct Leaving {
    pub slide_id: Id,
    pub view: View,
    pub kind: TransitionType,
    pub duration_ms: f64,
    /// The learner is going back, and the transition runs in reverse.
    pub back: bool,
}

/// The slide leaving, drawn as it last looked, under or over the new one.
/// It can't be clicked or read: it is on its way out.
#[component]
pub fn Outgoing(leaving: Leaving) -> Element {
    let env = use_context::<Env>();
    let view = leaving.view.clone();
    use_context_provider(|| Env { view: Signal::new(view), emit: Callback::new(|_| {}), ..env });
    let m = moves_going(leaving.kind, leaving.back);
    let z = if m.leave_on_top { 2 } else { 0 };
    rsx! {
        div {
            class: "scormcraft-leaving {m.leave}",
            "aria-hidden": "true",
            "inert": "true",
            style: "position:absolute;inset:0;z-index:{z};pointer-events:none;animation-duration:{leaving.duration_ms}ms;",
            Stage { slide_id: leaving.slide_id.clone() }
        }
    }
}

/// The slide coming in, with where its shared blocks were for Morph.
#[component]
pub fn Incoming(slide_id: Id, class: &'static str, duration_ms: f64, morph: Option<MorphFrom>) -> Element {
    if let Some(m) = morph {
        use_context_provider(|| m);
    }
    rsx! {
        div {
            class: "{class}",
            style: "position:relative;z-index:1;animation-duration:{duration_ms}ms;",
            Stage { slide_id,
                crate::quiz::PlacedQuestions {}
            }
        }
    }
}

/// For Morph: each block of `new` that `old` also has, and how its box
/// differs there. A block matches the one with the same id, else the same
/// name, else the same kind with the same text.
pub fn morph(old: &Slide, new: &Slide) -> BTreeMap<Id, MorphDelta> {
    let mut taken = vec![false; old.base.blocks.len()];
    let mut out = BTreeMap::new();
    let rules: [fn(&Block, &Block) -> bool; 3] = [
        |a, b| a.id() == b.id(),
        |a, b| a.base.name.as_deref().is_some_and(|n| !n.is_empty() && Some(n) == b.base.name.as_deref()),
        |a, b| a.kind.type_name() == b.kind.type_name() && text_of(a).is_some() && text_of(a) == text_of(b),
    ];
    for rule in rules {
        for b in &new.base.blocks {
            if out.contains_key(b.id()) {
                continue;
            }
            let Some(i) = old.base.blocks.iter().enumerate().position(|(i, a)| !taken[i] && rule(a, b)) else { continue };
            taken[i] = true;
            out.insert(b.id().clone(), delta(&old.base.blocks[i], b));
        }
    }
    out
}

/// What a block says, for matching blocks with no shared id or name.
fn text_of(b: &Block) -> Option<String> {
    match &b.kind {
        BlockKind::Text { content, .. } => Some(format!("{content:?}")),
        BlockKind::Button { label, .. } => Some(format!("{label:?}")),
        BlockKind::Image { src, .. } => Some(format!("{src:?}")),
        _ => None,
    }
}

fn delta(old: &Block, new: &Block) -> MorphDelta {
    let (o, n) = (&old.base, &new.base);
    let centre = |p: &scormcraft_core::schema::Position, s: &scormcraft_core::schema::Size| (p.x + s.width / 2.0, p.y + s.height / 2.0);
    let (oc, nc) = (centre(&o.position, &o.size), centre(&n.position, &n.size));
    let ratio = |a: f64, b: f64| if b > 0.0 { a / b } else { 1.0 };
    MorphDelta { dx: oc.0 - nc.0, dy: oc.1 - nc.1, sx: ratio(o.size.width, n.size.width), sy: ratio(o.size.height, n.size.height) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn slide(blocks: serde_json::Value) -> Slide {
        serde_json::from_value(json!({ "id": "00000000-0000-4000-8000-0000000000aa", "type": "content", "name": "S", "blocks": blocks })).unwrap()
    }

    fn shape(id: u8, name: &str, x: f64, w: f64) -> serde_json::Value {
        json!({ "id": format!("00000000-0000-4000-8000-0000000000{id:02}"), "type": "shape", "shape": "rectangle", "name": name,
                "position": { "x": x, "y": 0 }, "size": { "width": w, "height": 100 } })
    }

    #[test]
    fn every_transition_moves_differently() {
        use TransitionType::*;
        let all = [Fade, SlideLeft, SlideRight, SlideUp, SlideDown, Zoom, ZoomOut, Flip, Rotate, Cube, Cover, Uncover, Push, Morph, Dissolve];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(moves(*a), moves(*b), "{a:?} moves like {b:?}");
            }
        }
        assert_eq!(moves(None).enter, "");
    }

    #[test]
    fn what_moves_sideways_comes_back_the_other_way() {
        use TransitionType::*;
        for k in [SlideLeft, SlideRight, SlideUp, SlideDown, Push, Cover, Uncover, Cube, Zoom, ZoomOut] {
            assert_ne!(moves(k), moves_going(k, true), "{k:?}");
            assert_eq!(moves(k), moves_going(k, false));
        }
        // Every class a transition names is in the stylesheet.
        let css = include_str!("player.css");
        for k in [Fade, SlideLeft, SlideRight, SlideUp, SlideDown, Zoom, ZoomOut, Flip, Rotate, Cube, Cover, Uncover, Push, Morph, Dissolve] {
            for m in [moves(k), moves_going(k, true)] {
                for c in [m.enter, m.leave].into_iter().filter(|c| !c.is_empty()) {
                    assert!(css.contains(&format!(".{c} {{")), "{c}");
                }
            }
        }
    }

    #[test]
    fn morph_matches_by_id_then_name() {
        let old = slide(json!([shape(1, "logo", 0.0, 100.0), shape(2, "card", 500.0, 200.0), shape(3, "", 0.0, 10.0)]));
        let new = slide(json!([shape(1, "logo", 100.0, 100.0), shape(9, "card", 0.0, 100.0), shape(8, "", 0.0, 10.0)]));
        let m = morph(&old, &new);
        assert_eq!(m.len(), 2, "unnamed shapes with no text don't match");
        let logo = m[&Id::try_from("00000000-0000-4000-8000-000000000001".to_owned()).unwrap()];
        assert_eq!((logo.dx, logo.sx), (-100.0, 1.0));
        let card = m[&Id::try_from("00000000-0000-4000-8000-000000000009".to_owned()).unwrap()];
        // Old centre 600, new centre 50; twice as wide before.
        assert_eq!((card.dx, card.sx, card.sy), (550.0, 2.0, 1.0));
    }
}
