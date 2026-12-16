//! The order slides play in: document order, or the active branching path.

use std::collections::HashMap;

use scormcraft_core::schema::{BranchingPath, Course};
use scormcraft_core::Id;

use crate::vars::Variables;

/// Every slide in document order, with fast lookup by id.
#[derive(Debug, Clone)]
pub struct Outline {
    /// (scene index, slide index) per flat position.
    slots: Vec<(usize, usize)>,
    by_id: HashMap<Id, usize>,
    scene_first: Vec<usize>,
}

impl Outline {
    pub fn new(course: &Course) -> Self {
        let mut slots = Vec::new();
        let mut by_id = HashMap::new();
        let mut scene_first = Vec::new();
        for (si, scene) in course.scenes.iter().enumerate() {
            scene_first.push(slots.len());
            for (li, slide) in scene.slides.iter().enumerate() {
                by_id.insert(slide.id().clone(), slots.len());
                slots.push((si, li));
            }
        }
        Self { slots, by_id, scene_first }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn position(&self, slide: &Id) -> Option<usize> {
        self.by_id.get(slide).copied()
    }

    /// (scene index, slide index) of a flat position.
    pub fn slot(&self, pos: usize) -> (usize, usize) {
        self.slots[pos]
    }

    pub fn scene_start(&self, scene_index: usize) -> Option<usize> {
        self.scene_first.get(scene_index).copied()
    }

    /// Flat positions of every slide in a scene.
    pub fn scene_positions(&self, scene_index: usize) -> impl Iterator<Item = usize> + '_ {
        let at = |i: usize| self.scene_first.get(i).copied().unwrap_or(self.slots.len());
        at(scene_index)..at(scene_index + 1)
    }
}

/// The path to follow: the first path whose entry conditions hold, else
/// the default path, else none (document order). A path with no entry
/// conditions only applies as the default.
pub fn active_path<'c>(course: &'c Course, vars: &Variables) -> Option<&'c BranchingPath> {
    course
        .branching_paths
        .iter()
        .find(|p| !p.entry_conditions.is_empty() && vars.all_hold(&p.entry_conditions))
        .or_else(|| course.branching_paths.iter().find(|p| p.is_default))
}

/// Flat positions in play order. A slide the path comes to again is left out:
/// it plays, and counts, once.
pub fn route(course: &Course, outline: &Outline, vars: &Variables) -> Vec<usize> {
    let Some(path) = active_path(course, vars) else { return (0..outline.len()).collect() };
    let scene_index: HashMap<&Id, usize> = course.scenes.iter().enumerate().map(|(i, s)| (&s.id, i)).collect();
    let mut out = Vec::new();
    let mut seen = vec![false; outline.len()];
    let mut add = |p: usize| {
        if !std::mem::replace(&mut seen[p], true) {
            out.push(p);
        }
    };
    let mut whole = vec![false; course.scenes.len()];
    for step in &path.steps {
        match &step.slide_id {
            Some(slide) => outline.position(slide).into_iter().for_each(&mut add),
            None => {
                if let Some(&si) = scene_index.get(&step.scene_id).filter(|&&si| !std::mem::replace(&mut whole[si], true)) {
                    outline.scene_positions(si).for_each(&mut add);
                }
            }
        }
    }
    out
}

/// The position after `current` on the route. Off the route (after a
/// direct jump), continue in document order.
pub fn next_position(route: &[usize], outline: &Outline, current: usize) -> Option<usize> {
    match route.iter().position(|&p| p == current) {
        Some(k) => route.get(k + 1).copied(),
        None => (current + 1 < outline.len()).then_some(current + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scormcraft_core::schema::ScalarValue;
    use serde_json::json;

    fn id(n: u32) -> String {
        format!("{n:08x}-0000-4000-8000-000000000000")
    }

    fn course(paths: serde_json::Value) -> Course {
        let slide = |n: u32| json!({ "id": id(n), "name": format!("s{n}"), "type": "content" });
        serde_json::from_value(json!({
            "id": id(1),
            "metadata": { "title": { "en": "t" } },
            "variables": [{ "id": id(90), "name": "track", "type": "string", "defaultValue": "" }],
            "scenes": [
                { "id": id(10), "name": "intro", "slides": [slide(11), slide(12)] },
                { "id": id(20), "name": "basic", "slides": [slide(21), slide(22)] },
                { "id": id(30), "name": "advanced", "slides": [slide(31)] }
            ],
            "branchingPaths": paths
        }))
        .unwrap()
    }

    #[test]
    fn document_order_without_paths() {
        let c = course(json!([]));
        let o = Outline::new(&c);
        let v = Variables::new(&c.variables);
        assert_eq!(route(&c, &o, &v), [0, 1, 2, 3, 4]);
        assert_eq!(next_position(&route(&c, &o, &v), &o, 4), None);
    }

    #[test]
    fn a_slide_on_a_path_twice_plays_once() {
        let steps: Vec<_> = (0..500).map(|_| json!({ "sceneId": id(20) })).chain([json!({ "sceneId": id(10), "slideId": id(12) }), json!({ "sceneId": id(10) })]).collect();
        let c = course(json!([{ "id": id(80), "name": "again", "isDefault": true, "steps": steps }]));
        let o = Outline::new(&c);
        assert_eq!(route(&c, &o, &Variables::new(&c.variables)), [2, 3, 1, 0]);
    }

    #[test]
    fn conditional_path_wins_over_default() {
        let c = course(json!([
            { "id": id(80), "name": "basic", "isDefault": true,
              "steps": [{ "sceneId": id(10) }, { "sceneId": id(20) }] },
            { "id": id(81), "name": "advanced",
              "entryConditions": [{ "variableId": id(90), "operator": "==", "value": "adv" }],
              "steps": [{ "sceneId": id(10) }, { "sceneId": id(30) }, { "sceneId": id(20), "slideId": id(22) }] }
        ]));
        let o = Outline::new(&c);
        let mut v = Variables::new(&c.variables);
        assert_eq!(route(&c, &o, &v), [0, 1, 2, 3]);
        v.set(&Id::try_from(id(90)).unwrap(), ScalarValue::String("adv".into()));
        let r = route(&c, &o, &v);
        assert_eq!(r, [0, 1, 4, 3]);
        assert_eq!(next_position(&r, &o, 1), Some(4));
        // Off-route (slide 21 = position 2): document order.
        assert_eq!(next_position(&r, &o, 2), Some(3));
    }
}
