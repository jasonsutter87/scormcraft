//! A picture or video as a 360° one: where the learner looks first, and which
//! blocks of the slide keep to a place in it.

use dioxus::prelude::*;
use scormcraft_core::schema::{Block, BlockKind, Panorama, PanoramaPin, Position, Size, Slide, VideoProvider, MAX_PANORAMA_PINS};
use scormcraft_core::Id;
use scormcraft_edit::{find_block, Op, Parent};
use scormcraft_render::components::panorama::{CONTROLS, PanoramaView, PanoramaWords, Source};
use scormcraft_render::css::{Assets, BaseUrl};
use scormcraft_render::panorama::Look;

use super::super::actions;
use super::super::dialog::Dialog;
use super::super::effects::block_label;
use super::super::Doc;
use super::fields::Check;
use crate::i18n::tr;
use crate::trf;

fn panorama(b: &Block) -> Option<&Panorama> {
    match &b.kind {
        BlockKind::Image { panorama, .. } | BlockKind::Video { panorama, .. } => panorama.as_ref(),
        _ => None,
    }
}

fn panorama_mut(b: &mut Block) -> Option<&mut Option<Panorama>> {
    match &mut b.kind {
        BlockKind::Image { panorama, .. } | BlockKind::Video { panorama, .. } => Some(panorama),
        _ => None,
    }
}

/// Where new blocks beside `id` go, and the blocks there.
fn beside<'a>(slide: &'a Slide, id: &Id) -> Option<(Parent, &'a [Block])> {
    let has = |blocks: &[Block]| blocks.iter().any(|b| b.id() == id);
    if has(&slide.base.blocks) {
        return Some((Parent::Slide(slide.id().clone()), &slide.base.blocks));
    }
    slide.base.layers.iter().find(|l| has(&l.blocks)).map(|l| (Parent::Layer(l.id.clone()), l.blocks.as_slice()))
}

/// Change the picture's 360° settings, and put the pinned blocks where they
/// are when the learner starts, so the slide looks right as it is edited.
/// `new` is a block to add beside it.
fn change_op(slide: &Slide, id: &Id, new: Option<Block>, f: impl FnOnce(&mut Panorama)) -> Option<Op> {
    let (parent, blocks) = beside(slide, id)?;
    let mut picture = blocks.iter().find(|b| b.id() == id)?.clone();
    let p = panorama_mut(&mut picture)?.as_mut()?;
    f(p);
    let (look, pins) = (Look::from(&*p), p.pins.clone());
    let (at, mut size) = (picture.base.position, picture.base.size);
    if matches!(picture.kind, BlockKind::Video { .. }) {
        size.height -= f64::from(CONTROLS);
    }
    let moved = |b: &Block| {
        let pin = pins.iter().find(|p| &p.block_id == b.id())?;
        let (x, y) = look.place(pin.yaw, pin.pitch, (size.width, size.height))?;
        let mut b = b.clone();
        b.base.position = Position { x: (at.x + x - b.base.size.width / 2.0).round(), y: (at.y + y - b.base.size.height / 2.0).round() };
        Some(b)
    };
    let mut ops: Vec<Op> = Vec::new();
    if let Some(b) = new {
        ops.push(Op::InsertBlock { parent, index: blocks.len(), block: moved(&b).unwrap_or(b) });
    }
    ops.extend(blocks.iter().filter_map(|b| moved(b).filter(|m| m != b)).map(|block| Op::ReplaceBlock { block }));
    ops.push(Op::ReplaceBlock { block: picture });
    Some(Op::Batch { ops })
}

fn pin_to(p: &mut Panorama, id: &Id, look: Look) {
    match p.pins.iter_mut().find(|x| &x.block_id == id) {
        Some(x) => (x.yaw, x.pitch) = (look.yaw, look.pitch),
        None => p.pins.push(PanoramaPin { block_id: id.clone(), yaw: look.yaw, pitch: look.pitch }),
    }
}

/// Whether a block can be a 360° one: a provider's video has its own player.
pub(super) fn can_be(b: &Block) -> bool {
    matches!(b.kind, BlockKind::Image { .. } | BlockKind::Video { provider: VideoProvider::SelfHosted, .. })
}

#[component]
pub(super) fn PanoramaSection(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let mut open = use_signal(|| false);
    let on = panorama(&block).is_some();
    let id = block.id().clone();
    let video = matches!(block.kind, BlockKind::Video { .. });
    rsx! {
        section { class: "studio-section",
            h3 { {tr("360° view")} }
            Check {
                label: if video { tr("A 360° video, to look around in") } else { tr("A 360° picture, to look around in") },
                value: on,
                on_change: super::block::setter(doc, &block, "panorama", |x, on: bool| if let Some(p) = panorama_mut(x) { *p = on.then(Panorama::default) }),
            }
            if on {
                button { r#type: "button", class: "studio-button small ghost", onclick: move |_| open.set(true), {tr("Set the view and places…")} }
            }
        }
        if open() && on {
            PanoramaDialog { id, on_close: move |_| open.set(false) }
        }
    }
}

#[component]
fn PanoramaDialog(id: Id, on_close: EventHandler<()>) -> Element {
    let doc = use_context::<Doc>();
    let words = PanoramaWords {
        group: tr("360° view").into(),
        left: tr("Look left").into(),
        right: tr("Look right").into(),
        up: tr("Look up").into(),
        down: tr("Look down").into(),
        closer: tr("Closer").into(),
        wider: tr("Wider").into(),
        start: tr("Back to the start").into(),
    };
    use_context_provider(|| words);
    let block = find_block(&doc.course.read(), &id).cloned();
    let first = block.as_ref().and_then(panorama).map(Look::from).unwrap_or(Look { yaw: 0.0, pitch: 0.0, zoom: 75.0 });
    let mut look = use_signal(|| first);
    let mut existing = use_signal(|| None::<Id>);
    let slide = doc.course.read().slides().find(|s| s.all_blocks().iter().any(|b| b.id() == &id)).cloned();
    let (Some(block), Some(slide)) = (block, slide) else { return rsx! {} };
    let Some(p) = panorama(&block).cloned() else { return rsx! {} };
    let assets = BaseUrl(crate::api::media_base(&doc.tenant.read()));
    let source = match &block.kind {
        BlockKind::Video { src, .. } => Source::Video { url: assets.url(src), autoplay: false, tracks: vec![] },
        BlockKind::Image { src, .. } => Source::Picture { url: assets.url(src) },
        _ => return rsx! {},
    };
    let size = block.base.size;
    let siblings: Vec<Block> = beside(&slide, &id).map(|(_, b)| b.iter().filter(|b| b.id() != &id).cloned().collect()).unwrap_or_default();
    let pinned: Vec<(PanoramaPin, String)> = p.pins.iter().filter_map(|x| Some((x.clone(), block_label(siblings.iter().find(|b| b.id() == &x.block_id)?)))).collect();
    let free: Vec<(Id, String)> = siblings.iter().filter(|b| !p.pins.iter().any(|x| &x.block_id == b.id())).map(|b| (b.id().clone(), block_label(b))).collect();
    let full = p.pins.len() >= MAX_PANORAMA_PINS;
    let pick = existing().filter(|e| free.iter().any(|(i, _)| i == e)).or(free.first().map(|f| f.0.clone()));

    let change = {
        let id = id.clone();
        move |new: Option<Block>, f: Box<dyn FnOnce(&mut Panorama)>| {
            let op = doc.course.peek().slides().find(|s| s.all_blocks().iter().any(|b| b.id() == &id)).and_then(|s| change_op(s, &id, new, f));
            if let Some(op) = op {
                doc.edit(op, None);
                doc.seal();
            }
        }
    };
    let add = {
        let change = change.clone();
        let n = p.pins.len() + 1;
        move |kind: BlockKind, size: Size| {
            let mut b = Block::new(Position { x: 0.0, y: 0.0 }, size, kind);
            b.base.name = Some(trf!("Place {n}", n = n));
            let (at, to) = (b.id().clone(), *look.peek());
            change(Some(b), Box::new(move |p| pin_to(p, &at, to)));
        }
    };
    let locale = doc.course.read().metadata.language.to_string();
    let (start, keep) = (change.clone(), change.clone());
    let l = look();
    rsx! {
        Dialog { title: tr("360° view"), wide: true, on_close: move |_| on_close.call(()),
            p { class: "studio-muted", {tr("Drag to look around, and use the wheel to come closer. What is in the middle is where a new place goes. What happens when a place is clicked is set in Triggers, like for anything on a slide.")} }
            div { class: "skin-editor",
                div { class: "skin-stage-col",
                    div { class: "panorama-stage", style: "aspect-ratio:{size.width}/{size.height};max-width:min(100%, calc(50vh * {size.width / size.height.max(1.0)}));",
                        PanoramaView { source, alt: tr("The picture as the learner sees it"), start: Look::from(&p), look }
                        span { class: "panorama-middle", "aria-hidden": "true" }
                        for (pin , name) in pinned.iter() {
                            if let Some((x, y)) = l.place(pin.yaw, pin.pitch, (100.0, 100.0 * size.height / size.width.max(1.0))) {
                                span { key: "{pin.block_id}", class: "panorama-place", "aria-hidden": "true", style: "left:{x}%;top:{y * size.width / size.height.max(1.0)}%;", "{name}" }
                            }
                        }
                    }
                    button { r#type: "button", class: "studio-button small", style: "align-self:flex-start;", onclick: move |_| { let to = *look.peek(); start(None, Box::new(move |p| (p.yaw, p.pitch, p.zoom) = (to.yaw, to.pitch, to.zoom))) }, {tr("The learner starts here")} }
                }
                div { class: "skin-side",
                    h3 { {tr("Places in the picture")} }
                    div { class: "player-skin-actions",
                        button { r#type: "button", class: "studio-button small ghost", disabled: full, onclick: { let add = add.clone(); move |_| add(actions::new_marker(&locale), actions::MARKER_SIZE) }, {tr("Add an info marker here")} }
                        button { r#type: "button", class: "studio-button small ghost", disabled: full, onclick: move |_| add(actions::new_hotspot(), actions::HOTSPOT_SIZE), {tr("Add a hotspot here")} }
                    }
                    if let Some(chosen) = pick {
                        div { class: "player-skin-actions",
                            select { "aria-label": tr("Something on the slide"), onchange: move |e| existing.set(Id::try_from(e.value()).ok()),
                                for (i , name) in free {
                                    option { key: "{i}", value: "{i}", selected: i == chosen, "{name}" }
                                }
                            }
                            button { r#type: "button", class: "studio-button small ghost", disabled: full,
                                onclick: move |_| { let (id, to) = (chosen.clone(), *look.peek()); keep(None, Box::new(move |p| pin_to(p, &id, to))) },
                                {tr("Keep it here")}
                            }
                        }
                    }
                    if pinned.is_empty() {
                        p { class: "studio-muted", {tr("None yet.")} }
                    }
                    ul { class: "panorama-places",
                        for (pin , name) in pinned {
                            li { key: "{pin.block_id}",
                                span { "{name}" }
                                button { r#type: "button", class: "studio-button small ghost", "aria-label": trf!("Look at {name}", name = name), onclick: { let pin = pin.clone(); move |_| { let to = look.peek().toward(&pin); look.set(to) } }, {tr("Look at it")} }
                                button { r#type: "button", class: "studio-button small ghost", "aria-label": trf!("Move {name} to the middle", name = name),
                                    onclick: { let (id, change) = (pin.block_id.clone(), change.clone()); move |_| { let (id, to) = (id.clone(), *look.peek()); change(None, Box::new(move |p| pin_to(p, &id, to))) } }, {tr("Put here")} }
                                button { r#type: "button", class: "studio-button small ghost", "aria-label": trf!("Let go of {name}: it stays on the slide", name = name),
                                    onclick: { let (id, change) = (pin.block_id.clone(), change.clone()); move |_| { let id = id.clone(); change(None, Box::new(move |p| p.pins.retain(|x| x.block_id != id))) } }, {tr("Unpin")} }
                            }
                        }
                    }
                }
            }
            div { class: "dialog-actions",
                button { r#type: "button", class: "studio-button", onclick: move |_| on_close.call(()), {tr("Done")} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::triggers::fixture::course;
    use scormcraft_core::Validate;

    #[test]
    fn a_new_place_is_on_the_slide_where_the_learner_sees_it_and_goes_with_its_block() {
        let mut c = course();
        let slide = c.scenes[0].slides[0].id().clone();
        let picture: BlockKind = serde_json::from_value(serde_json::json!({ "type": "image", "src": "media/a.jpg", "alt": { "en": "A hall" }, "panorama": {} })).unwrap();
        let picture = Block::new(Position { x: 100.0, y: 50.0 }, Size { width: 800.0, height: 400.0 }, picture);
        let id = picture.id().clone();
        scormcraft_edit::apply(&mut c, Op::InsertBlock { parent: Parent::Slide(slide.clone()), index: 0, block: picture }).unwrap();
        let before = c.clone();

        let spot = Block::new(Position { x: 0.0, y: 0.0 }, Size { width: 40.0, height: 40.0 }, actions::new_hotspot());
        let at = spot.id().clone();
        let to = Look { yaw: 0.0, pitch: 0.0, zoom: 75.0 };
        let op = change_op(c.find_slide(&slide).unwrap(), &id, Some(spot), |p| pin_to(p, &at, to)).unwrap();
        let undo = scormcraft_edit::apply(&mut c, op).unwrap();
        c.check().unwrap();
        // Its middle is the picture's.
        assert_eq!(find_block(&c, &at).unwrap().base.position, Position { x: 480.0, y: 230.0 });

        // The learner starts more to the right: the place is seen more to the left.
        let op = change_op(c.find_slide(&slide).unwrap(), &id, None, |p| p.yaw = 20.0).unwrap();
        scormcraft_edit::apply(&mut c, op).unwrap();
        assert!(find_block(&c, &at).unwrap().base.position.x < 480.0);

        let op = scormcraft_edit::remove_blocks(&c, std::slice::from_ref(&at));
        scormcraft_edit::apply(&mut c, op).unwrap();
        assert!(panorama(find_block(&c, &id).unwrap()).unwrap().pins.is_empty());

        let mut c2 = before.clone();
        let spot = Block::new(Position { x: 0.0, y: 0.0 }, Size { width: 40.0, height: 40.0 }, actions::new_hotspot());
        let op = change_op(c2.find_slide(&slide).unwrap(), &id, Some(spot), |_| {}).unwrap();
        let back = scormcraft_edit::apply(&mut c2, op).unwrap();
        scormcraft_edit::apply(&mut c2, back).unwrap();
        assert_eq!(c2, before);
        drop(undo);
    }
}
