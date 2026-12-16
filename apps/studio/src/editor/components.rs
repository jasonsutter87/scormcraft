//! Components: a set of blocks saved once and used in many places. Every
//! instance draws the component's blocks (scaled to the instance's size), so
//! a logo lock-up or a callout looks the same everywhere. Detaching an
//! instance turns it back into an ordinary group of copies to edit on its
//! own. Each change is one undo step.

use scormcraft_core::schema::{Block, BlockKind, Component, Course, Position, Size};
use scormcraft_core::Id;
use scormcraft_edit::{apply, find_block, locate, remove_blocks, with_fresh_ids, Op};

use super::flow::flow_slot;

fn step(c: &mut Course, ops: &mut Vec<Op>, op: Op) -> Option<()> {
    apply(c, op.clone()).ok()?;
    ops.push(op);
    Some(())
}

/// An instance of `component`, at `position` and the component's own size,
/// named after it.
pub fn instance(component: &Component, position: Position) -> Block {
    let mut b = Block::new(position, Size { width: component.width, height: component.height }, BlockKind::ComponentInstance { component_id: component.id.clone(), changes: Default::default() });
    b.base.name = Some(component.name.clone());
    b
}

/// The box around `blocks`: left, top, width and height. `None` without any.
pub fn bounds<'a>(blocks: impl Iterator<Item = &'a Block>) -> Option<(f64, f64, f64, f64)> {
    let edges = blocks.map(|b| (b.base.position, b.base.size)).map(|(p, s)| (p.x, p.y, p.x + s.width, p.y + s.height));
    let (l, t, r, b) = edges.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))?;
    Some((l, t, (r - l).max(1.0), (b - t).max(1.0)))
}

/// Make `ids` (freely placed blocks with one parent) a new component, and
/// put an instance of it where they were. Returns the op and the instance's
/// id.
pub fn make_op(course: &Course, ids: &[Id]) -> Option<(Op, Id)> {
    let mut placed: Vec<(usize, Block)> = Vec::new();
    let mut parent = None;
    for id in ids {
        if flow_slot(course, id).is_some() || scormcraft_render::flow::is_reflow_root(find_block(course, id)?) {
            return None;
        }
        let (p, index) = locate(course, id)?;
        if parent.get_or_insert_with(|| p.clone()) != &p {
            return None;
        }
        placed.push((index, find_block(course, id)?.clone()));
    }
    let parent = parent?;
    placed.sort_by_key(|(i, _)| *i);
    let (left, top, width, height) = bounds(placed.iter().map(|(_, b)| b))?;
    let name = (1..).map(|n| format!("Component {n}")).find(|n| course.components.iter().all(|c| &c.name != n))?;
    let component = Component {
        id: Id::new(),
        name,
        width,
        height,
        blocks: placed
            .iter()
            .map(|(_, b)| {
                let mut copy = with_fresh_ids(b);
                copy.base.position = Position { x: b.base.position.x - left, y: b.base.position.y - top };
                copy
            })
            .collect(),
    };
    let inst = instance(&component, Position { x: left, y: top });
    let iid = inst.id().clone();
    // The instance takes the frontmost block's place once they're gone.
    let index = placed.last()?.0 + 1 - placed.len();
    let mut scratch = course.clone();
    let mut ops = Vec::new();
    let mut components = course.components.clone();
    components.push(component);
    step(&mut scratch, &mut ops, Op::SetComponents { components })?;
    let ids: Vec<Id> = placed.iter().map(|(_, b)| b.id().clone()).collect();
    let remove = remove_blocks(&scratch, &ids);
    step(&mut scratch, &mut ops, remove)?;
    step(&mut scratch, &mut ops, Op::InsertBlock { parent, index, block: inst })?;
    Some((Op::Batch { ops }, iid))
}

/// Turn instance `id` into a group of copies of its component's blocks,
/// scaled to the instance, in its place. Returns the op and the group's id.
pub fn detach_op(course: &Course, id: &Id) -> Option<(Op, Id)> {
    let inst = find_block(course, id)?;
    let BlockKind::ComponentInstance { component_id, changes } = &inst.kind else { return None };
    let c = course.components.iter().find(|c| &c.id == component_id)?;
    let (sx, sy) = (inst.base.size.width / c.width, inst.base.size.height / c.height);
    let children = c
        .drawn(changes)
        .iter()
        .map(|b| {
            let mut copy = with_fresh_ids(b);
            copy.base.position = Position { x: b.base.position.x * sx, y: b.base.position.y * sy };
            copy.base.size = Size { width: b.base.size.width * sx, height: b.base.size.height * sy };
            copy
        })
        .collect();
    let mut group = Block::new(inst.base.position, inst.base.size, BlockKind::Group { children });
    group.base.id = inst.base.id.clone();
    group.base.name = inst.base.name.clone();
    // Same id, so its animations and triggers carry over.
    Some((Op::ReplaceBlock { block: group }, id.clone()))
}

/// Remove component `id` if nothing uses it.
pub fn delete_op(course: &Course, id: &Id) -> Option<Op> {
    if uses(course, id) > 0 {
        return None;
    }
    Some(Op::SetComponents { components: course.components.iter().filter(|c| &c.id != id).cloned().collect() })
}

/// How many instances of component `id` the course has.
pub fn uses(course: &Course, id: &Id) -> usize {
    fn count(blocks: &[Block], id: &Id) -> usize {
        blocks
            .iter()
            .map(|b| {
                let here = matches!(&b.kind, BlockKind::ComponentInstance { component_id, .. } if component_id == id) as usize;
                let inner = match &b.kind {
                    BlockKind::Group { children } | BlockKind::Container { children, .. } => count(children, id),
                    BlockKind::ScrollPanel { inner_blocks, .. } => count(inner_blocks, id),
                    _ => 0,
                };
                here + inner
            })
            .sum()
    }
    course
        .slides()
        .map(|s| count(&s.base.blocks, id) + s.base.layers.iter().map(|l| count(&l.blocks, id)).sum::<usize>())
        .sum::<usize>()
        + course.slide_masters.iter().map(|m| count(&m.blocks, id)).sum::<usize>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use scormcraft_core::schema::ShapeKind;
    use scormcraft_core::Validate;

    fn shape(x: f64, y: f64) -> Block {
        Block::new(Position { x, y }, Size { width: 100.0, height: 50.0 }, crate::editor::actions::new_shape(ShapeKind::Rectangle))
    }

    #[test]
    fn a_selection_becomes_a_component_instance_and_detaches_back() {
        let (a, b) = (shape(100.0, 100.0), shape(300.0, 200.0));
        let mut course = crate::library::blank_course("T", "en");
        course.scenes[0].slides[0].base.blocks = vec![a.clone(), b.clone()];
        let (op, inst) = make_op(&course, &[a.id().clone(), b.id().clone()]).expect("makes");
        apply(&mut course, op).unwrap();
        assert!(course.check().is_ok(), "{:?}", course.check().err());
        assert_eq!(course.components.len(), 1);
        let c = &course.components[0];
        assert_eq!((c.width, c.height), (300.0, 150.0));
        let blocks = &course.scenes[0].slides[0].base.blocks;
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].id(), &inst);
        assert_eq!(uses(&course, &c.id), 1);
        let cid = c.id.clone();
        assert!(delete_op(&course, &cid).is_none(), "in use");

        let (op, gid) = detach_op(&course, &inst).expect("detaches");
        apply(&mut course, op).unwrap();
        assert_eq!(gid, inst);
        assert!(matches!(&course.scenes[0].slides[0].base.blocks[0].kind, BlockKind::Group { children } if children.len() == 2));
        let del = delete_op(&course, &cid).expect("unused now");
        apply(&mut course, del).unwrap();
        assert!(course.components.is_empty());
        assert!(course.check().is_ok());
    }

    #[test]
    fn a_copy_keeps_its_own_words_and_fill_and_detaches_with_them() {
        use scormcraft_core::schema::{BlockLocalizedString, CopyOverride};
        let a = shape(0.0, 0.0);
        let t = Block::new(Position { x: 0.0, y: 60.0 }, Size { width: 100.0, height: 50.0 }, crate::editor::actions::new_text("en", "Shared", 20.0));
        let mut course = crate::library::blank_course("T", "en");
        course.scenes[0].slides[0].base.blocks = vec![a.clone(), t.clone()];
        let (op, inst) = make_op(&course, &[a.id().clone(), t.id().clone()]).unwrap();
        apply(&mut course, op).unwrap();
        let c = course.components[0].clone();
        let own: std::collections::BTreeMap<_, _> = [
            (c.blocks[0].id().clone(), CopyOverride { fill: Some(scormcraft_core::Color::try_from("#ff0000").unwrap()), ..Default::default() }),
            (c.blocks[1].id().clone(), CopyOverride { content: Some(BlockLocalizedString::single("en", "Mine")), ..Default::default() }),
            (Id::new(), CopyOverride { visible: Some(false), ..Default::default() }),
        ]
        .into();
        let BlockKind::ComponentInstance { changes, .. } = &mut course.scenes[0].slides[0].base.blocks[0].kind else { panic!() };
        *changes = own.clone();
        assert!(course.check().is_ok(), "{:?}", course.check().err());
        let back: Course = serde_json::from_value(serde_json::to_value(&course).unwrap()).unwrap();
        assert_eq!(back, course);
        assert_eq!(c.drawn(&Default::default()), c.blocks);
        let found = scormcraft_edit::find::texts(&course);
        assert!(found.iter().any(|t| t.text == "Mine" && t.html && t.block.as_ref() == Some(&inst)));

        let (op, _) = detach_op(&course, &inst).unwrap();
        apply(&mut course, op).unwrap();
        let BlockKind::Group { children } = &course.scenes[0].slides[0].base.blocks[0].kind else { panic!() };
        assert_eq!(children[0].base.fill.as_ref().unwrap().as_str(), "#ff0000");
        assert!(matches!(&children[1].kind, BlockKind::Text { content, .. } if content.get("en") == Some("Mine")));
        assert!(children.iter().all(|b| b.base.visible));
    }
}
