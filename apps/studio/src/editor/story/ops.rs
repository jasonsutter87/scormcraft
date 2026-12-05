//! Story View's course edits beyond what the slide pane already offers:
//! moving a slide between scenes by dragging, and duplicating or deleting a
//! whole scene.

use dioxus::prelude::*;
use scormcraft_core::schema::{Course, Scene};
use scormcraft_core::Id;
use scormcraft_edit::{slide_with_fresh_ids, Op};

use crate::editor::Doc;
use crate::i18n::{mark, tr};
use crate::trf;

/// Why a slide can't be dropped where it was.
pub const LAST_SLIDE: &str = mark("A scene needs at least one slide, so its last slide can't be moved out.");

/// The `MoveSlide` that puts `slide` at `index` in `scene` (the slide takes
/// the place of the one that was there), or why it can't be done. Dropping
/// past the end appends.
pub fn move_op(course: &Course, slide: &Id, scene: &Id, index: usize) -> Result<Option<Op>, &'static str> {
    let from = course.scenes.iter().find(|s| s.slides.iter().any(|x| x.id() == slide)).ok_or(mark("That slide no longer exists."))?;
    let to = course.scenes.iter().find(|s| &s.id == scene).ok_or(mark("That scene no longer exists."))?;
    let same = from.id == to.id;
    if !same && from.slides.len() == 1 {
        return Err(LAST_SLIDE);
    }
    let len_after = to.slides.len() - usize::from(same);
    let index = index.min(len_after);
    let at = from.slides.iter().position(|x| x.id() == slide);
    if same && at == Some(index) {
        return Ok(None);
    }
    Ok(Some(Op::MoveSlide { id: slide.clone(), scene: scene.clone(), index }))
}

pub fn move_slide(mut doc: Doc, slide: &Id, scene: &Id, index: usize) {
    let result = move_op(&doc.course.peek(), slide, scene, index);
    match result {
        Ok(Some(op)) => {
            doc.edit(op, None);
        }
        Ok(None) => {}
        Err(why) => doc.last_error.set(Some(tr(why).to_owned())),
    }
}

/// A copy of `scene` with fresh ids for it and everything in it.
pub fn copy_of(scene: &Scene) -> Scene {
    let mut copy = scene.clone();
    copy.id = Id::new();
    copy.name = trf!("{name} copy", name = scene.name);
    copy.slides = scene.slides.iter().map(slide_with_fresh_ids).collect();
    copy
}

/// Duplicate a scene just after itself and open its first slide.
pub fn duplicate_scene(mut doc: Doc, scene: &Id) {
    let course = doc.course.peek().clone();
    let Some(index) = course.scenes.iter().position(|s| &s.id == scene) else { return };
    let copy = copy_of(&course.scenes[index]);
    let first = copy.slides.first().map(|s| s.id().clone());
    if doc.edit(Op::InsertScene { index: index + 1, scene: copy }, None) {
        if let Some(first) = first {
            doc.slide.set(first);
            doc.select(Vec::new());
        }
    }
}

/// Delete a scene and its slides, unless it is the course's only scene,
/// and fix what pointed into it in the same undo step.
pub fn delete_scene(doc: Doc, scene: &Id) {
    // The op is built first, so the course isn't still being read when the
    // edit writes it.
    let op = (doc.course.peek().scenes.len() > 1).then(|| scormcraft_edit::remove_scene(&doc.course.peek(), scene));
    if op.is_some_and(|op| doc.edit(op, None)) {
        doc.fix_selection();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id(n: u32) -> String {
        format!("{n:08x}-0000-4000-8000-000000000000")
    }

    fn pid(n: u32) -> Id {
        Id::try_from(id(n)).unwrap()
    }

    fn course() -> Course {
        let slide = |n: u32| json!({ "id": id(n), "name": format!("s{n}"), "type": "content",
            "blocks": [{ "id": id(n + 100), "type": "text", "position": { "x": 0, "y": 0 },
                         "size": { "width": 1, "height": 1 }, "content": { "en": "x" } }],
            "triggers": [{ "id": id(n + 200), "event": { "type": "slideStart" }, "actions": [{ "type": "nextSlide" }] }] });
        Course::from_value(json!({
            "id": id(1), "metadata": { "title": { "en": "t" } },
            "scenes": [
                { "id": id(10), "name": "a", "slides": [slide(11), slide(12), slide(13)] },
                { "id": id(20), "name": "b", "slides": [slide(21)] }
            ]
        }))
        .unwrap()
    }

    fn mv(c: &Course, slide: u32, scene: u32, index: usize) -> Result<Option<(Id, usize)>, &'static str> {
        move_op(c, &pid(slide), &pid(scene), index).map(|o| {
            o.map(|op| match op {
                Op::MoveSlide { scene, index, .. } => (scene, index),
                other => panic!("{other:?}"),
            })
        })
    }

    #[test]
    fn moving_within_a_scene_takes_the_target_place() {
        let c = course();
        assert_eq!(mv(&c, 11, 10, 2), Ok(Some((pid(10), 2))));
        assert_eq!(mv(&c, 13, 10, 0), Ok(Some((pid(10), 0))));
        assert_eq!(mv(&c, 12, 10, 1), Ok(None), "already there");
    }

    #[test]
    fn dropping_past_the_end_appends() {
        let c = course();
        assert_eq!(mv(&c, 11, 10, 99), Ok(Some((pid(10), 2))));
        assert_eq!(mv(&c, 11, 20, 99), Ok(Some((pid(20), 1))));
    }

    #[test]
    fn a_scene_keeps_its_last_slide() {
        let c = course();
        assert_eq!(mv(&c, 21, 10, 0), Err(LAST_SLIDE));
        assert_eq!(mv(&c, 21, 20, 0), Ok(None), "moving it within its own scene is fine");
    }

    #[test]
    fn unknown_targets_are_refused() {
        let c = course();
        assert!(mv(&c, 99, 10, 0).is_err());
        assert!(mv(&c, 11, 99, 0).is_err());
    }

    #[test]
    fn every_move_it_proposes_applies_and_keeps_the_course_valid() {
        use scormcraft_core::Validate;
        let c = course();
        for (slide, scene, index) in [(11, 20, 0), (13, 10, 0), (12, 20, 1), (11, 10, 99)] {
            let Ok(Some(op)) = move_op(&c, &pid(slide), &pid(scene), index) else { panic!("{slide} {scene} {index}") };
            let mut next = c.clone();
            scormcraft_edit::apply(&mut next, op).unwrap();
            assert!(next.check().is_ok());
        }
    }

    #[test]
    fn a_copied_scene_shares_no_ids_and_still_validates() {
        use scormcraft_core::Validate;
        let mut c = course();
        let copy = copy_of(&c.scenes[0]);
        assert_eq!(copy.name, "a copy");
        assert_eq!(copy.slides.len(), 3);
        c.scenes.insert(1, copy);
        assert!(c.check().is_ok(), "{:?}", c.check().err());
        // 3 scenes, 7 slides and 7 blocks; a repeated id would shrink the set.
        assert_eq!(scormcraft_edit::ops::all_ids(&c).len(), 3 + 7 + 7);
    }
}
