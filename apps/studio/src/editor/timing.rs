//! When objects come and go, for a selection at a time: start it at the
//! playhead, bring its objects in one after another, cross-fade two, and say
//! how long an object stays.

use dioxus::prelude::*;
use scormcraft_core::schema::{AnimationType, Block, BlockKind, Timeline, TimelineEntry, TimelineMode};
use scormcraft_core::Id;
use scormcraft_edit::ops::{find_in, find_in_mut};

use super::actions::{selected_blocks, ANIMATION_MS};
use super::effects::{category_of, Category};
use super::layers::{edit_blocks, patch_scope, ScopeMut};
use super::ribbon::NumberBox;
use super::ui::Ui;
use super::Doc;
use crate::i18n::tr;

/// The gap between one object's entrance and the next, in ms, to begin with.
const GAP_MS: f64 = 200.0;
/// The longest a gap can be, in ms.
const MAX_GAP_MS: f64 = 60_000.0;
/// How long a cross-fade waits after both objects are there, in ms, when the
/// playhead isn't out to say where it goes.
const CROSS_FADE_AFTER_MS: f64 = 2000.0;

fn appears(b: &Block) -> f64 {
    b.base.start_sec.unwrap_or(0.0) * 1000.0
}

fn set_appears(b: &mut Block, ms: f64) {
    b.base.start_sec = (ms > 0.0).then_some(ms / 1000.0);
}

/// Move `id`'s effects, and the motion paths with a start of their own, by
/// `shift` ms.
pub fn shift_effects(scope: &mut ScopeMut, id: &Id, shift: f64) {
    for e in scope.timeline.iter_mut().flat_map(|t| &mut t.entries).filter(|e| &e.object_id == id) {
        e.start_time = (e.start_time + shift).max(0.0);
    }
    if let Some(b) = find_in_mut(scope.blocks, id) {
        for p in &mut b.base.motion_paths {
            p.start_time = p.start_time.map(|t| (t + shift).max(0.0));
        }
    }
}

/// Make `id` appear at `ms`, its animations coming with it. An object shown
/// for the whole slide keeps that, and only its animations move: the first
/// one starts at `ms`.
pub fn start_at(scope: &mut ScopeMut, id: &Id, ms: f64) {
    let Some(b) = find_in_mut(scope.blocks, id) else { return };
    let shift = if b.base.timeline_mode == Some(TimelineMode::Always) {
        let effects = scope.timeline.iter().flat_map(|t| &t.entries).filter(|e| &e.object_id == id).map(|e| e.start_time);
        let first = effects.chain(b.base.motion_paths.iter().filter_map(|p| p.start_time)).fold(f64::INFINITY, f64::min);
        if first.is_infinite() {
            return;
        }
        ms - first
    } else {
        let shift = ms - appears(b);
        set_appears(b, ms);
        shift
    };
    shift_effects(scope, id, shift);
}

/// `id`'s effect in `category`, else a fade added for it, starting at `ms`.
fn fade(scope: &mut ScopeMut, id: &Id, category: Category, ms: f64) {
    let timeline = scope.timeline.get_or_insert_with(Timeline::default);
    let kind = if category == Category::Exit { AnimationType::FadeOut } else { AnimationType::FadeIn };
    match timeline.entries.iter_mut().find(|e| &e.object_id == id && category_of(e.animation) == category) {
        Some(e) => e.start_time = ms,
        None => timeline.entries.push(TimelineEntry::new(id.clone(), kind, ms, ANIMATION_MS)),
    }
}

/// Let `id` be there by `ms`.
fn there_by(scope: &mut ScopeMut, id: &Id, ms: f64) {
    if let Some(b) = find_in_mut(scope.blocks, id).filter(|b| appears(b) > ms) {
        // It still leaves when it did.
        if let Some(d) = &mut b.base.duration_sec {
            *d += b.base.start_sec.unwrap_or(0.0) - ms / 1000.0;
        }
        set_appears(b, ms);
    }
}

/// Bring `ids` in one after another, `gap` ms apart, from when the first of
/// them comes in now. One without an entrance is given a fade.
pub fn one_after_another(scope: &mut ScopeMut, ids: &[Id], gap: f64) {
    let comes_in = |scope: &ScopeMut, id: &Id| {
        let entrance = scope.timeline.iter().flat_map(|t| &t.entries).find(|e| &e.object_id == id && category_of(e.animation) == Category::Entrance);
        entrance.map(|e| e.start_time).or_else(|| find_in(scope.blocks, id).map(appears)).unwrap_or(0.0)
    };
    let first = ids.iter().map(|id| comes_in(scope, id)).fold(f64::INFINITY, f64::min);
    for (i, id) in ids.iter().enumerate() {
        let at = first + gap * i as f64;
        there_by(scope, id, at);
        fade(scope, id, Category::Entrance, at);
    }
}

/// Fade `from` out as `to` fades in, at `at` or, without one, a while after
/// both are there.
pub fn cross_fade(scope: &mut ScopeMut, from: &Id, to: &Id, at: Option<f64>) {
    let at = at.unwrap_or_else(|| {
        let both = [from, to].into_iter().filter_map(|id| find_in(scope.blocks, id)).map(appears).fold(0.0, f64::max);
        both + CROSS_FADE_AFTER_MS
    });
    there_by(scope, from, at);
    there_by(scope, to, at);
    if let Some(b) = find_in_mut(scope.blocks, from) {
        // It mustn't leave before it has faded.
        let end = (at + ANIMATION_MS - appears(b)) / 1000.0;
        b.base.duration_sec = b.base.duration_sec.map(|d| d.max(end));
    }
    fade(scope, from, Category::Exit, at);
    fade(scope, to, Category::Entrance, at);
}

/// How long an object stays: the choices of the timeline's "Stays" list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stays {
    SetTime,
    UntilEnd,
    WholeSlide,
}

impl Stays {
    pub fn of(b: &Block) -> Self {
        match (b.base.timeline_mode, b.base.duration_sec) {
            (Some(TimelineMode::Always), _) => Stays::WholeSlide,
            (Some(TimelineMode::UntilEnd), _) | (_, None) => Stays::UntilEnd,
            _ => Stays::SetTime,
        }
    }

    /// Make `b` stay this long, on a slide `length` ms long.
    pub fn set(self, b: &mut Block, length: f64) {
        b.base.timeline_mode = match self {
            Stays::SetTime => {
                let left = length / 1000.0 - b.base.start_sec.unwrap_or(0.0);
                // To the slide's end as it is now, or a moment if that's past.
                b.base.duration_sec = b.base.duration_sec.or(Some(left.max(1.0)));
                None
            }
            Stays::UntilEnd => Some(TimelineMode::UntilEnd),
            Stays::WholeSlide => Some(TimelineMode::Always),
        };
    }
}

/// The timeline's controls for the selected objects.
#[component]
pub fn SelectionTiming(length: f64) -> Element {
    let doc = use_context::<Doc>();
    let ui = use_context::<Ui>();
    let blocks: Vec<Block> = selected_blocks(doc).into_iter().filter(|b| !b.base.locked).collect();
    let none = blocks.is_empty();
    let ids: Vec<Id> = blocks.iter().map(|b| b.id().clone()).collect();
    let stays = blocks.first().map(Stays::of);
    let playhead = (ui.playhead)().unwrap_or(0.0);
    let start = {
        let ids = ids.clone();
        move |ms: f64| {
            patch_scope(doc, "timeline.start", |mut scope| ids.iter().for_each(|id| start_at(&mut scope, id, ms)));
            doc.seal();
        }
    };
    let (to_playhead, to_zero) = (start.clone(), start);
    rsx! {
        button { r#type: "button", class: "ribbon-small", disabled: none || (ui.playhead)().is_none(),
            title: tr("Make the selected objects appear at the playhead, with their animations"),
            onclick: move |_| to_playhead(playhead), {tr("Start at playhead")} }
        button { r#type: "button", class: "ribbon-small", disabled: none,
            title: tr("Make the selected objects appear as the slide starts, with their animations"),
            onclick: move |_| to_zero(0.0), {tr("Start at 0s")} }
        label { class: "ribbon-number",
            span { {tr("Stays")} }
            select {
                class: "timeline-stays",
                disabled: none,
                title: tr("How long the selected objects stay on the slide"),
                onchange: move |e: FormEvent| {
                    let stays = match e.value().as_str() {
                        "set" => Stays::SetTime,
                        "whole" => Stays::WholeSlide,
                        _ => Stays::UntilEnd,
                    };
                    patch_scope(doc, "timeline.stays", |scope| {
                        for id in &ids {
                            if let Some(b) = find_in_mut(scope.blocks, id) { stays.set(b, length); }
                        }
                    });
                    doc.seal();
                },
                option { value: "set", selected: stays == Some(Stays::SetTime), {tr("For a set time")} }
                option { value: "end", selected: matches!(stays, None | Some(Stays::UntilEnd)), {tr("Until the slide ends")} }
                option { value: "whole", selected: stays == Some(Stays::WholeSlide), {tr("The whole slide")} }
            }
        }
    }
}

/// The objects "One after another" works on: the ones selected, or what is
/// inside the one group, row, column or grid that is.
fn in_turn(selected: &[Block]) -> Vec<Id> {
    match selected {
        [Block { kind: BlockKind::Container { children, .. }, .. }] => children.iter().map(|b| b.id().clone()).collect(),
        more => more.iter().map(|b| b.id().clone()).collect(),
    }
}

/// The Animation pane's effects for several objects.
#[component]
pub fn Together() -> Element {
    let doc = use_context::<Doc>();
    let ui = use_context::<Ui>();
    let mut gap = use_signal(|| GAP_MS);
    // In the order they were picked, which is the order they come in.
    let selected: Vec<Block> = {
        let Some(slide) = doc.current_slide() else { return rsx! {} };
        let layer = doc.active_layer();
        let blocks = edit_blocks(&slide, layer.as_ref());
        doc.selection.read().iter().filter_map(|id| find_in(blocks, id).cloned()).collect()
    };
    let turns = in_turn(&selected);
    if turns.len() < 2 {
        return rsx! {};
    }
    let pair = match selected.as_slice() {
        [a, b] => Some((a.id().clone(), b.id().clone())),
        _ => None,
    };
    rsx! {
        div { class: "anim-together", role: "group", "aria-label": tr("Several objects"),
            div { class: "anim-together-row",
                button { r#type: "button", class: "studio-button small ghost",
                    title: tr("Bring these in one at a time, in the order you selected them"),
                    onclick: move |_| {
                        patch_scope(doc, "timeline.turns", |mut scope| one_after_another(&mut scope, &turns, *gap.peek()));
                        doc.seal();
                    },
                    {tr("One after another")}
                }
                NumberBox { label: tr("Gap"), unit: "s", step: 0.1, value: gap() / 1000.0,
                    on_change: move |v: f64| gap.set((v * 1000.0).clamp(0.0, MAX_GAP_MS)) }
            }
            if let Some((from, to)) = pair {
                button { r#type: "button", class: "studio-button small ghost",
                    title: tr("The first object you selected fades out as the second fades in, at the playhead if it is out"),
                    onclick: move |_| {
                        let at = *ui.playhead.peek();
                        patch_scope(doc, "timeline.crossfade", |mut scope| cross_fade(&mut scope, &from, &to, at));
                        doc.seal();
                    },
                    {tr("Cross-fade")}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id(n: u8) -> Id {
        Id::try_from(format!("0000000{n}-0000-4000-8000-000000000000")).unwrap()
    }

    fn block(n: u8, extra: serde_json::Value) -> Block {
        let mut b = json!({ "id": id(n), "type": "shape", "shape": "rectangle", "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } });
        b.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(b).unwrap()
    }

    fn starts(t: &Option<Timeline>) -> Vec<(u8, AnimationType, f64)> {
        let n = |e: &TimelineEntry| (1..9).find(|n| id(*n) == e.object_id).unwrap();
        t.iter().flat_map(|t| &t.entries).map(|e| (n(e), e.animation, e.start_time)).collect()
    }

    #[test]
    fn an_object_starts_at_the_playhead_with_its_animations() {
        let mut blocks = vec![block(1, json!({ "startSec": 2, "durationSec": 3 }))];
        let mut timeline = Some(Timeline::default());
        timeline.as_mut().unwrap().entries = vec![TimelineEntry::new(id(1), AnimationType::FadeIn, 2000.0, 500.0), TimelineEntry::new(id(1), AnimationType::FadeOut, 4500.0, 500.0)];
        let mut scope = ScopeMut { blocks: &mut blocks, timeline: &mut timeline };
        start_at(&mut scope, &id(1), 500.0);
        assert_eq!(starts(&timeline), [(1, AnimationType::FadeIn, 500.0), (1, AnimationType::FadeOut, 3000.0)]);
        assert_eq!((blocks[0].base.start_sec, blocks[0].base.duration_sec), (Some(0.5), Some(3.0)));
        let mut scope = ScopeMut { blocks: &mut blocks, timeline: &mut timeline };
        start_at(&mut scope, &id(1), 0.0);
        assert_eq!(blocks[0].base.start_sec, None);
    }

    #[test]
    fn objects_come_in_one_after_another() {
        let mut blocks = vec![block(1, json!({ "startSec": 1 })), block(2, json!({ "startSec": 5, "durationSec": 2 })), block(3, json!({}))];
        let mut timeline = Some(Timeline::default());
        timeline.as_mut().unwrap().entries = vec![TimelineEntry::new(id(3), AnimationType::ZoomIn, 3000.0, 800.0)];
        let mut scope = ScopeMut { blocks: &mut blocks, timeline: &mut timeline };
        one_after_another(&mut scope, &[id(1), id(2), id(3)], 200.0);
        assert_eq!(starts(&timeline), [(3, AnimationType::ZoomIn, 1400.0), (1, AnimationType::FadeIn, 1000.0), (2, AnimationType::FadeIn, 1200.0)]);
        assert_eq!((blocks[1].base.start_sec, blocks[1].base.duration_sec), (Some(1.2), Some(5.8)), "there in time, and leaves when it did");
    }

    #[test]
    fn two_objects_cross_fade() {
        let mut blocks = vec![block(1, json!({ "durationSec": 1 })), block(2, json!({ "startSec": 9 }))];
        let mut timeline = None;
        cross_fade(&mut ScopeMut { blocks: &mut blocks, timeline: &mut timeline }, &id(1), &id(2), Some(3000.0));
        assert_eq!(starts(&timeline), [(1, AnimationType::FadeOut, 3000.0), (2, AnimationType::FadeIn, 3000.0)]);
        assert_eq!((blocks[0].base.duration_sec, blocks[1].base.start_sec), (Some(3.5), Some(3.0)));
    }

    #[test]
    fn how_long_an_object_stays() {
        let mut b = block(1, json!({ "startSec": 1 }));
        assert_eq!(Stays::of(&b), Stays::UntilEnd);
        for s in [Stays::SetTime, Stays::WholeSlide, Stays::UntilEnd, Stays::SetTime] {
            s.set(&mut b, 5000.0);
            assert_eq!(Stays::of(&b), s);
        }
        assert_eq!(b.base.duration_sec, Some(4.0));
    }
}
