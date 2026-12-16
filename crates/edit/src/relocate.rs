//! Moving blocks between a slide and its layers.

use scormcraft_core::schema::{Block, Course, Slide, Timeline, TimelineEntry};
use scormcraft_core::Id;

use crate::ops::Op;

/// Move the blocks `ids` to `layer` of their slide, or to the slide itself
/// with `None`, on top of what is there and in the order they were stacked.
/// Their effects move with them, since each layer has its own timeline;
/// triggers are the slide's and keep working. Blocks already there, or
/// inside a group or container, stay where they are. `None` when nothing
/// moves.
pub fn move_to_layer(course: &Course, slide: &Id, layer: Option<&Id>, ids: &[Id]) -> Option<Op> {
    let mut slide = course.find_slide(slide)?.clone();
    if layer.is_some_and(|l| slide.base.layers.iter().all(|x| &x.id != l)) {
        return None;
    }
    let mut moved: Vec<Block> = Vec::new();
    let mut effects: Vec<TimelineEntry> = Vec::new();
    for (id, blocks, timeline) in scopes(&mut slide) {
        if id.as_ref() == layer {
            continue;
        }
        let (go, stay) = std::mem::take(blocks).into_iter().partition(|b| ids.contains(b.id()));
        *blocks = stay;
        let go: Vec<Block> = go;
        let mut inside = std::collections::HashSet::new();
        go.iter().for_each(|b| b.walk(&mut |b| {
            inside.insert(b.id().clone());
        }));
        if let Some(t) = timeline {
            let (go, stay) = std::mem::take(&mut t.entries).into_iter().partition(|e| inside.contains(&e.object_id));
            t.entries = stay;
            let go: Vec<TimelineEntry> = go;
            effects.extend(go);
        }
        moved.extend(go);
    }
    if moved.is_empty() {
        return None;
    }
    let (_, blocks, timeline) = scopes(&mut slide).into_iter().find(|(id, ..)| id.as_ref() == layer)?;
    blocks.extend(moved);
    if !effects.is_empty() {
        timeline.get_or_insert_with(Timeline::default).entries.extend(effects);
    }
    Some(Op::ReplaceSlide { slide })
}

type Scope<'a> = (Option<Id>, &'a mut Vec<Block>, &'a mut Option<Timeline>);

/// The slide's own blocks and timeline (`None`), then each layer's.
fn scopes(slide: &mut Slide) -> Vec<Scope<'_>> {
    let base = &mut slide.base;
    let mut out: Vec<Scope> = vec![(None, &mut base.blocks, &mut base.timeline)];
    out.extend(base.layers.iter_mut().map(|l| (Some(l.id.clone()), &mut l.blocks, &mut l.timeline)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::apply;
    use scormcraft_core::Validate;
    use serde_json::json;

    fn id(n: u32) -> Id {
        Id::try_from(format!("00000000-0000-4000-8000-{n:012}")).unwrap()
    }

    fn course() -> Course {
        let block = |n: u32| json!({ "id": id(n), "type": "shape", "shape": "rectangle", "position": { "x": 5, "y": 6 }, "size": { "width": 10, "height": 10 } });
        serde_json::from_value(json!({
            "id": id(1), "metadata": { "title": { "en": "T" } },
            "scenes": [{ "id": id(2), "name": "S", "slides": [{
                "id": id(3), "name": "One", "type": "content",
                "blocks": [block(10), block(11), block(12)],
                "timeline": { "duration": 5000, "entries": [
                    { "objectId": id(10), "startTime": 0, "duration": 500 },
                    { "objectId": id(11), "startTime": 250, "duration": 500 }
                ] },
                "triggers": [{ "id": id(40), "event": { "type": "click", "targetId": id(11) }, "actions": [{ "type": "nextSlide" }] }],
                "layers": [{ "id": id(20), "name": "L", "blocks": [block(21)] }]
            }] }]
        }))
        .unwrap()
    }

    #[test]
    fn blocks_take_their_effects_to_the_layer_and_undo_brings_them_back() {
        let before = course();
        let mut c = before.clone();
        let op = move_to_layer(&c, &id(3), Some(&id(20)), &[id(12), id(11)]).unwrap();
        let undo = apply(&mut c, op).unwrap();
        let base = &c.scenes[0].slides[0].base;
        let ids = |b: &[Block]| b.iter().map(|b| b.id().clone()).collect::<Vec<_>>();
        assert_eq!(ids(&base.blocks), [id(10)]);
        assert_eq!(ids(&base.layers[0].blocks), [id(21), id(11), id(12)]);
        assert_eq!(base.timeline.as_ref().unwrap().entries.len(), 1);
        assert_eq!(base.layers[0].timeline.as_ref().unwrap().entries[0].object_id, id(11));
        assert_eq!(base.triggers.len(), 1);
        assert!(c.check().is_ok(), "{:?}", c.check().err());

        let back = move_to_layer(&c, &id(3), None, &[id(11)]).unwrap();
        let mut again = c.clone();
        apply(&mut again, back).unwrap();
        assert_eq!(ids(&again.scenes[0].slides[0].base.blocks), [id(10), id(11)]);
        assert!(again.check().is_ok());

        apply(&mut c, undo).unwrap();
        assert_eq!(c, before);
    }

    #[test]
    fn nothing_to_move_is_no_edit() {
        let c = course();
        assert!(move_to_layer(&c, &id(3), None, &[id(10)]).is_none());
        assert!(move_to_layer(&c, &id(3), Some(&id(99)), &[id(10)]).is_none());
    }
}
