//! Course edits as data. Applying an [`Op`] returns its exact inverse,
//! which is what undo replays. Ops address entities by id, so they stay
//! meaningful when sent to the server or another collaborator.
//!
//! Nothing sends them yet; the studio applies them locally and saves whole
//! documents. Their serde shape is therefore not a contract. Before it
//! becomes one, note that insert and move ops also carry an `index`, which
//! only means the same thing against the same document revision.

use std::collections::{HashMap, HashSet};

use scormcraft_core::schema::{
    A11yConfig, Block, Component, BlockKind, BranchingPath, Course, CompletionConfig, CourseMetadata, NavigationConfig, PlayerConfig, QuestionPool, Scene,
    FontRegistry, ScoringConfig, Slide, SlideKind, SlideMaster, StageSize, Theme, Variable,
};
use scormcraft_core::Id;
use serde::{Deserialize, Serialize};

/// Where a block lives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "camelCase")]
pub enum Parent {
    Slide(Id),
    Layer(Id),
    /// Inside a group, container or scroll panel.
    Block(Id),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Op {
    InsertScene { index: usize, scene: Scene },
    RemoveScene { id: Id },
    RenameScene { id: Id, name: String },
    InsertSlide { scene: Id, index: usize, slide: Slide },
    RemoveSlide { id: Id },
    MoveSlide { id: Id, scene: Id, index: usize },
    /// Replace a slide's content, keeping its place.
    ReplaceSlide { slide: Slide },
    InsertBlock { parent: Parent, index: usize, block: Block },
    RemoveBlock { id: Id },
    MoveBlock { id: Id, parent: Parent, index: usize },
    ReplaceBlock { block: Block },
    SetMetadata { metadata: CourseMetadata },
    SetTheme { theme: Theme },
    /// Swap the course's font registry whole.
    SetFonts { fonts: FontRegistry },
    SetStageSize { size: StageSize },
    SetNavigation { navigation: NavigationConfig },
    SetScoring { scoring: ScoringConfig },
    SetVariables { variables: Vec<Variable> },
    /// What completes the course (`None`: every slide).
    SetCompletion { completion: Option<CompletionConfig> },
    /// Swap the course's branching paths whole (used to repair them after a removal).
    SetBranchingPaths { paths: Vec<BranchingPath> },
    /// Swap the question pools whole (used to repair them after a removal).
    SetQuestionPools { pools: Vec<QuestionPool> },
    SetPlayer { player: Option<PlayerConfig> },
    /// The course's own JavaScript.
    SetScript { script: Option<String> },
    /// The course's accessibility settings (`None`: SCORMCraft's defaults).
    SetA11y { a11y: Option<A11yConfig> },
    /// Everything at once, as when an earlier version is restored. The
    /// course keeps its id whatever `course` says.
    ReplaceCourse { course: Box<Course> },
    SetSlideMasters { masters: Vec<SlideMaster> },
    SetComponents { components: Vec<Component> },
    /// Several ops applied together; all or nothing.
    Batch { ops: Vec<Op> },
    /// Only the properties that change, as undo is kept while others edit the
    /// course too (see [`History::share`](crate::History::share)).
    Patch { patch: crate::Patch },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error("no such {0} \"{1}\"")]
    NotFound(&'static str, Id),
    #[error("index {0} is out of range")]
    BadIndex(usize),
    #[error("id \"{0}\" is already used in this course")]
    DuplicateId(Id),
    #[error("a block can't be moved inside itself")]
    Cycle,
    #[error("that block can't hold other blocks")]
    NotAContainer,
    #[error("the course has changed too much since")]
    NoLongerFits,
}

pub type Result<T> = std::result::Result<T, EditError>;

/// Apply `op`, returning the op that undoes it. On error the course is
/// unchanged.
pub fn apply(course: &mut Course, op: Op) -> Result<Op> {
    apply_with(course, op, &mut Ids::default())
}

fn apply_with(course: &mut Course, op: Op, ids: &mut Ids) -> Result<Op> {
    if matches!(op, Op::SetVariables { .. } | Op::SetQuestionPools { .. } | Op::SetComponents { .. } | Op::ReplaceCourse { .. } | Op::Patch { .. }) {
        ids.forget();
    }
    match op {
        Op::InsertScene { index, scene } => insert_scene(course, index, scene, ids),
        Op::RemoveScene { id } => remove_scene(course, id, ids),
        Op::RenameScene { id, name } => rename_scene(course, id, name),
        Op::InsertSlide { scene, index, slide } => insert_slide(course, scene, index, slide, ids),
        Op::RemoveSlide { id } => remove_slide(course, id, ids),
        Op::MoveSlide { id, scene, index } => move_slide(course, id, scene, index),
        Op::ReplaceSlide { slide } => replace_slide(course, slide, ids),
        Op::InsertBlock { parent, index, block } => insert_block(course, parent, index, block, ids),
        Op::RemoveBlock { id } => remove_block(course, id, ids),
        Op::MoveBlock { id, parent, index } => move_block(course, id, parent, index),
        Op::ReplaceBlock { block } => replace_block(course, block, ids),
        // Course settings are swapped whole; the old value is the inverse.
        Op::SetMetadata { metadata } => Ok(Op::SetMetadata { metadata: std::mem::replace(&mut course.metadata, metadata) }),
        Op::SetScript { script } => Ok(Op::SetScript { script: std::mem::replace(&mut course.script, script) }),
        Op::SetTheme { theme } => Ok(Op::SetTheme { theme: std::mem::replace(&mut course.theme, theme) }),
        Op::SetFonts { fonts } => Ok(Op::SetFonts { fonts: std::mem::replace(&mut course.fonts, fonts) }),
        Op::SetStageSize { size } => Ok(Op::SetStageSize { size: std::mem::replace(&mut course.stage_size, size) }),
        Op::SetNavigation { navigation } => {
            Ok(Op::SetNavigation { navigation: std::mem::replace(&mut course.navigation, navigation) })
        }
        Op::SetScoring { scoring } => Ok(Op::SetScoring { scoring: std::mem::replace(&mut course.scoring, scoring) }),
        Op::SetVariables { variables } => {
            Ok(Op::SetVariables { variables: std::mem::replace(&mut course.variables, variables) })
        }
        Op::SetCompletion { completion } => {
            Ok(Op::SetCompletion { completion: std::mem::replace(&mut course.completion, completion) })
        }
        Op::SetBranchingPaths { paths } => {
            Ok(Op::SetBranchingPaths { paths: std::mem::replace(&mut course.branching_paths, paths) })
        }
        Op::SetQuestionPools { pools } => {
            Ok(Op::SetQuestionPools { pools: std::mem::replace(&mut course.question_pools, pools) })
        }
        Op::SetPlayer { player } => Ok(Op::SetPlayer { player: std::mem::replace(&mut course.player, player) }),
        Op::SetA11y { a11y } => Ok(Op::SetA11y { a11y: std::mem::replace(&mut course.a11y, a11y) }),
        Op::SetComponents { components } => {
            Ok(Op::SetComponents { components: std::mem::replace(&mut course.components, components) })
        }
        Op::SetSlideMasters { masters } => {
            Ok(Op::SetSlideMasters { masters: std::mem::replace(&mut course.slide_masters, masters) })
        }
        Op::ReplaceCourse { course: mut new } => {
            new.id = course.id.clone();
            Ok(Op::ReplaceCourse { course: Box::new(std::mem::replace(course, *new)) })
        }
        Op::Batch { ops } => apply_batch(course, ops, ids),
        Op::Patch { patch } => {
            let after = patch.apply(course).ok_or(EditError::NoLongerFits)?.course;
            let undo = crate::Patch::between(&after, course);
            *course = after;
            Ok(Op::Patch { patch: undo })
        }
    }
}

/// All or nothing: on the first failure, the steps already applied are
/// undone in reverse.
fn apply_batch(course: &mut Course, ops: Vec<Op>, ids: &mut Ids) -> Result<Op> {
    ids.many |= ops.len() > MANY;
    let mut undo = Vec::with_capacity(ops.len());
    for op in ops {
        match apply_with(course, op, ids) {
            Ok(inv) => undo.push(inv),
            Err(e) => {
                for inv in undo.into_iter().rev() {
                    apply_with(course, inv, ids).expect("inverse of an applied op applies");
                }
                return Err(e);
            }
        }
    }
    undo.reverse();
    Ok(Op::Batch { ops: undo })
}

// ---------------------------------------------------------------------------
// Scenes and slides
// ---------------------------------------------------------------------------

fn insert_scene(course: &mut Course, index: usize, scene: Scene, ids: &mut Ids) -> Result<Op> {
    ids.check(course, scene_ids(&scene), &HashSet::new())?;
    if index > course.scenes.len() {
        return Err(EditError::BadIndex(index));
    }
    let id = scene.id.clone();
    ids.add(|| scene_ids(&scene));
    course.scenes.insert(index, scene);
    Ok(Op::RemoveScene { id })
}

fn remove_scene(course: &mut Course, id: Id, ids: &mut Ids) -> Result<Op> {
    let index = scene_index(course, &id)?;
    let scene = course.scenes.remove(index);
    ids.remove(|| scene_ids(&scene));
    Ok(Op::InsertScene { index, scene })
}

fn rename_scene(course: &mut Course, id: Id, name: String) -> Result<Op> {
    let i = scene_index(course, &id)?;
    let old = std::mem::replace(&mut course.scenes[i].name, name);
    Ok(Op::RenameScene { id, name: old })
}

fn insert_slide(course: &mut Course, scene: Id, index: usize, slide: Slide, ids: &mut Ids) -> Result<Op> {
    ids.check(course, slide_ids(&slide), &HashSet::new())?;
    let si = scene_index(course, &scene)?;
    let slides = &mut course.scenes[si].slides;
    if index > slides.len() {
        return Err(EditError::BadIndex(index));
    }
    let id = slide.id().clone();
    ids.add(|| slide_ids(&slide));
    slides.insert(index, slide);
    Ok(Op::RemoveSlide { id })
}

fn remove_slide(course: &mut Course, id: Id, ids: &mut Ids) -> Result<Op> {
    let (si, li) = slide_pos(course, &id)?;
    let slide = course.scenes[si].slides.remove(li);
    ids.remove(|| slide_ids(&slide));
    Ok(Op::InsertSlide { scene: course.scenes[si].id.clone(), index: li, slide })
}

/// `index` is the slide's place after the move, so within one scene the
/// slide's current place doesn't count towards the bound.
fn move_slide(course: &mut Course, id: Id, scene: Id, index: usize) -> Result<Op> {
    let (si, li) = slide_pos(course, &id)?;
    let to = scene_index(course, &scene)?;
    let max = course.scenes[to].slides.len() - usize::from(si == to);
    if index > max {
        return Err(EditError::BadIndex(index));
    }
    let slide = course.scenes[si].slides.remove(li);
    course.scenes[to].slides.insert(index, slide);
    Ok(Op::MoveSlide { id, scene: course.scenes[si].id.clone(), index: li })
}

/// The new slide may reuse the old one's ids, but no other entity's.
fn replace_slide(course: &mut Course, slide: Slide, ids: &mut Ids) -> Result<Op> {
    let (si, li) = slide_pos(course, slide.id())?;
    let old_ids: HashSet<Id> = slide_ids(&course.scenes[si].slides[li]).collect();
    ids.check(course, slide_ids(&slide), &old_ids)?;
    ids.add(|| slide_ids(&slide));
    let old = std::mem::replace(&mut course.scenes[si].slides[li], slide);
    ids.remove(|| slide_ids(&old));
    Ok(Op::ReplaceSlide { slide: old })
}

// ---------------------------------------------------------------------------
// Blocks
// ---------------------------------------------------------------------------

fn insert_block(course: &mut Course, parent: Parent, index: usize, block: Block, ids: &mut Ids) -> Result<Op> {
    ids.check(course, block_ids(&block), &HashSet::new())?;
    let list = parent_list(course, &parent)?;
    if index > list.len() {
        return Err(EditError::BadIndex(index));
    }
    let id = block.id().clone();
    ids.add(|| block_ids(&block));
    list.insert(index, block);
    Ok(Op::RemoveBlock { id })
}

fn remove_block(course: &mut Course, id: Id, ids: &mut Ids) -> Result<Op> {
    let (parent, index) = locate(course, &id).ok_or(EditError::NotFound("block", id.clone()))?;
    let block = parent_list(course, &parent)?.remove(index);
    ids.remove(|| block_ids(&block));
    Ok(Op::InsertBlock { parent, index, block })
}

/// Like [`move_slide`], `index` is the place after the move. A block can't
/// move into itself or one of its descendants.
fn move_block(course: &mut Course, id: Id, parent: Parent, index: usize) -> Result<Op> {
    let (from, from_index) = locate(course, &id).ok_or(EditError::NotFound("block", id.clone()))?;
    if let Parent::Block(p) = &parent {
        let moving = find_block(course, &id).expect("located");
        if p == &id || block_ids(moving).any(|x| &x == p) {
            return Err(EditError::Cycle);
        }
    }
    let target_len = parent_list(course, &parent)?.len();
    let max = target_len - usize::from(from == parent);
    if index > max {
        return Err(EditError::BadIndex(index));
    }
    let block = parent_list(course, &from)?.remove(from_index);
    parent_list(course, &parent)?.insert(index, block);
    Ok(Op::MoveBlock { id, parent: from, index: from_index })
}

/// The new block may reuse the old one's ids (its own and its children's),
/// but no other entity's.
fn replace_block(course: &mut Course, block: Block, ids: &mut Ids) -> Result<Op> {
    let id = block.id().clone();
    let old = find_block(course, &id).ok_or(EditError::NotFound("block", id.clone()))?;
    let old_ids: HashSet<Id> = block_ids(old).collect();
    ids.check(course, block_ids(&block), &old_ids)?;
    ids.add(|| block_ids(&block));
    let slot = find_block_mut(course, &id).expect("found above");
    let old = std::mem::replace(slot, block);
    ids.remove(|| block_ids(&old));
    Ok(Op::ReplaceBlock { block: old })
}

// ---------------------------------------------------------------------------
// Lookup
// ---------------------------------------------------------------------------

fn scene_index(course: &Course, id: &Id) -> Result<usize> {
    course.scenes.iter().position(|s| &s.id == id).ok_or_else(|| EditError::NotFound("scene", id.clone()))
}

fn slide_pos(course: &Course, id: &Id) -> Result<(usize, usize)> {
    for (si, s) in course.scenes.iter().enumerate() {
        if let Some(li) = s.slides.iter().position(|sl| sl.id() == id) {
            return Ok((si, li));
        }
    }
    Err(EditError::NotFound("slide", id.clone()))
}

/// A container block's children, if it has any.
pub fn children(b: &Block) -> Option<&Vec<Block>> {
    match &b.kind {
        BlockKind::Group { children } | BlockKind::Container { children, .. } => Some(children),
        BlockKind::ScrollPanel { inner_blocks, .. } => Some(inner_blocks),
        _ => None,
    }
}

pub(crate) fn children_mut(b: &mut Block) -> Option<&mut Vec<Block>> {
    match &mut b.kind {
        BlockKind::Group { children } | BlockKind::Container { children, .. } => Some(children),
        BlockKind::ScrollPanel { inner_blocks, .. } => Some(inner_blocks),
        _ => None,
    }
}

fn top_lists(course: &Course) -> impl Iterator<Item = &Vec<Block>> {
    course.slides().flat_map(|s| std::iter::once(&s.base.blocks).chain(s.base.layers.iter().map(|l| &l.blocks)))
}

/// Where a block lives: its parent and index.
pub fn locate(course: &Course, id: &Id) -> Option<(Parent, usize)> {
    /// The block it is in, when it isn't in `list` itself, and its index.
    fn search<'a>(list: &'a [Block], id: &Id) -> Option<(Option<&'a Id>, usize)> {
        if let Some(i) = list.iter().position(|b| b.id() == id) {
            return Some((None, i));
        }
        list.iter().find_map(|b| search(children(b)?, id).map(|(p, i)| (p.or(Some(b.id())), i)))
    }
    let within = |list: &[Block], top: &dyn Fn() -> Parent| search(list, id).map(|(p, i)| (p.map_or_else(top, |p| Parent::Block(p.clone())), i));
    course.slides().find_map(|s| {
        within(&s.base.blocks, &|| Parent::Slide(s.id().clone()))
            .or_else(|| s.base.layers.iter().find_map(|l| within(&l.blocks, &|| Parent::Layer(l.id.clone()))))
    })
}

pub fn find_block<'a>(course: &'a Course, id: &Id) -> Option<&'a Block> {
    fn search<'a>(list: &'a [Block], id: &Id) -> Option<&'a Block> {
        list.iter().find_map(|b| if b.id() == id { Some(b) } else { children(b).and_then(|c| search(c, id)) })
    }
    top_lists(course).find_map(|list| search(list, id))
}

/// The block `id` in `list` or anywhere beneath it (inside groups,
/// containers and scroll panels).
pub fn find_in<'a>(list: &'a [Block], id: &Id) -> Option<&'a Block> {
    list.iter().find_map(|b| if b.id() == id { Some(b) } else { children(b).and_then(|c| find_in(c, id)) })
}

/// Like [`find_in`], to change the block.
pub fn find_in_mut<'a>(list: &'a mut [Block], id: &Id) -> Option<&'a mut Block> {
    for b in list.iter_mut() {
        if b.id() == id {
            return Some(b);
        }
        if let Some(found) = children_mut(b).and_then(|c| find_in_mut(c, id)) {
            return Some(found);
        }
    }
    None
}

fn find_block_mut<'a>(course: &'a mut Course, id: &Id) -> Option<&'a mut Block> {
    for scene in course.scenes.iter_mut() {
        for slide in scene.slides.iter_mut() {
            if let Some(b) = find_in_mut(&mut slide.base.blocks, id) {
                return Some(b);
            }
            for layer in slide.base.layers.iter_mut() {
                if let Some(b) = find_in_mut(&mut layer.blocks, id) {
                    return Some(b);
                }
            }
        }
    }
    None
}

fn parent_list<'a>(course: &'a mut Course, parent: &Parent) -> Result<&'a mut Vec<Block>> {
    match parent {
        Parent::Slide(id) => {
            let (si, li) = slide_pos(course, id)?;
            Ok(&mut course.scenes[si].slides[li].base.blocks)
        }
        Parent::Layer(id) => course
            .scenes
            .iter_mut()
            .flat_map(|s| s.slides.iter_mut())
            .flat_map(|s| s.base.layers.iter_mut())
            .find(|l| &l.id == id)
            .map(|l| &mut l.blocks)
            .ok_or_else(|| EditError::NotFound("layer", id.clone())),
        Parent::Block(id) => {
            let b = find_block_mut(course, id).ok_or_else(|| EditError::NotFound("block", id.clone()))?;
            children_mut(b).ok_or(EditError::NotAContainer)
        }
    }
}

// ---------------------------------------------------------------------------
// Ids
// ---------------------------------------------------------------------------

fn block_ids(b: &Block) -> impl Iterator<Item = Id> + '_ {
    let mut out = Vec::new();
    b.walk(&mut |x| out.push(x.id().clone()));
    out.into_iter()
}

fn slide_ids(s: &Slide) -> impl Iterator<Item = Id> + '_ {
    let question = match &s.kind {
        SlideKind::Quiz { question } => Some(question.base.id.clone()),
        _ => None,
    };
    std::iter::once(s.id().clone())
        .chain(question)
        .chain(s.base.layers.iter().map(|l| l.id.clone()))
        .chain(s.all_blocks().into_iter().map(|b| b.id().clone()))
}

fn scene_ids(s: &Scene) -> impl Iterator<Item = Id> + '_ {
    std::iter::once(s.id.clone()).chain(s.slides.iter().flat_map(|sl| slide_ids(sl).collect::<Vec<_>>()))
}

fn every_id(course: &Course) -> impl Iterator<Item = Id> + '_ {
    let pools = course.question_pools.iter().flat_map(|p| std::iter::once(&p.id).chain(p.questions.iter().map(|q| &q.base.id)));
    let rest = course.variables.iter().map(|v| &v.id).chain(pools).chain(course.components.iter().map(|c| &c.id));
    course.scenes.iter().flat_map(|s| scene_ids(s).collect::<Vec<_>>()).chain(rest.cloned())
}

/// Every entity id in the course.
pub fn all_ids(course: &Course) -> HashSet<Id> {
    every_id(course).collect()
}

/// A batch of more ops than this keeps an index of the course's ids.
const MANY: usize = 8;

/// The ids in use, for checking new ones against. One op looks through the
/// course; a batch of many looks once, and then keeps count.
#[derive(Default)]
struct Ids {
    many: bool,
    /// How many entities have each id: a course may come with some twice.
    used: Option<HashMap<Id, usize>>,
}

impl Ids {
    fn check(&mut self, course: &Course, new: impl Iterator<Item = Id>, replacing: &HashSet<Id>) -> Result<()> {
        if !self.many {
            return check_new_ids_except(course, new, replacing);
        }
        let mut wanted = HashSet::new();
        for id in new {
            if !replacing.contains(&id) {
                let used = self.used.get_or_insert_with(|| {
                    let mut used = HashMap::new();
                    every_id(course).for_each(|id| *used.entry(id).or_default() += 1);
                    used
                });
                if used.contains_key(&id) {
                    return Err(EditError::DuplicateId(id));
                }
            }
            if let Some(twice) = wanted.replace(id) {
                return Err(EditError::DuplicateId(twice));
            }
        }
        Ok(())
    }

    fn add<I: Iterator<Item = Id>>(&mut self, ids: impl FnOnce() -> I) {
        if let Some(used) = &mut self.used {
            ids().for_each(|id| *used.entry(id).or_default() += 1);
        }
    }

    fn remove<I: Iterator<Item = Id>>(&mut self, ids: impl FnOnce() -> I) {
        let Some(used) = &mut self.used else { return };
        for id in ids() {
            if let Some(n) = used.get_mut(&id) {
                *n -= 1;
                if *n == 0 {
                    used.remove(&id);
                }
            }
        }
    }

    /// Something else changed the course's ids: look again when needed.
    fn forget(&mut self) {
        self.used = None;
    }
}

/// New ids must be unique among themselves and against the course, except
/// ids in `replacing` (the entity being replaced).
///
/// This scans the course by reference, stopping at the first clash, and never
/// builds a set of every id in it, so an edit costs one cheap pass over the
/// course rather than a pass plus a copy of all its ids, and nothing when
/// there are no new ids.
fn check_new_ids_except(course: &Course, new: impl Iterator<Item = Id>, replacing: &HashSet<Id>) -> Result<()> {
    let mut wanted: HashSet<Id> = HashSet::new();
    for id in new {
        if !wanted.insert(id.clone()) {
            return Err(EditError::DuplicateId(id));
        }
    }
    if wanted.is_subset(replacing) {
        return Ok(());
    }
    let clash = |id: &Id| wanted.contains(id) && !replacing.contains(id);
    let mut found: Option<Id> = None;
    let mut check = |id: &Id| {
        if found.is_none() && clash(id) {
            found = Some(id.clone());
        }
        found.is_some()
    };
    'scan: {
        for scene in &course.scenes {
            if check(&scene.id) {
                break 'scan;
            }
            for slide in &scene.slides {
                if check(slide.id()) {
                    break 'scan;
                }
                if let SlideKind::Quiz { question } = &slide.kind {
                    if check(&question.base.id) {
                        break 'scan;
                    }
                }
                if slide.base.layers.iter().any(|l| check(&l.id)) {
                    break 'scan;
                }
                let tops = slide.base.blocks.iter().chain(slide.base.layers.iter().flat_map(|l| &l.blocks));
                let mut stop = false;
                for b in tops {
                    b.walk(&mut |x| {
                        if !stop && check(x.id()) {
                            stop = true;
                        }
                    });
                    if stop {
                        break 'scan;
                    }
                }
            }
        }
        if course.variables.iter().any(|v| check(&v.id))
            || course.question_pools.iter().any(|p| check(&p.id) || p.questions.iter().any(|q| check(&q.base.id)))
            || course.components.iter().any(|c| check(&c.id))
        {
            break 'scan;
        }
    }
    match found {
        Some(id) => Err(EditError::DuplicateId(id)),
        None => Ok(()),
    }
}

/// A copy of `block` with fresh ids throughout, for duplicate and paste.
pub fn with_fresh_ids(block: &Block) -> Block {
    let mut b = block.clone();
    fn refresh(b: &mut Block) {
        b.base.id = Id::with_prefix(b.kind.type_name().split('-').next().unwrap_or("block"));
        for m in b.base.motion_paths.iter_mut() {
            m.id = Id::new();
            m.object_id = b.base.id.clone();
        }
        if let Some(c) = children_mut(b) {
            c.iter_mut().for_each(refresh);
        }
    }
    refresh(&mut b);
    b
}

/// A copy of `slide` with fresh ids, for duplicating slides. References
/// inside the slide (triggers, timeline) follow the new ids.
pub fn slide_with_fresh_ids(slide: &Slide) -> Slide {
    let old = serde_json::to_string(slide).expect("slide serializes");
    let mut map = std::collections::HashMap::new();
    for id in slide_ids(slide).chain(slide.base.triggers.iter().map(|t| t.id.clone())) {
        map.entry(id.to_string()).or_insert_with(|| Id::new().to_string());
    }
    for cue in slide.base.timeline.iter().flat_map(|t| &t.cue_points) {
        map.entry(cue.id.to_string()).or_insert_with(|| Id::new().to_string());
    }
    // Ids are UUIDs, so whole-string replacement only touches ids.
    let mut json = old;
    for (from, to) in &map {
        json = json.replace(&format!("\"{from}\""), &format!("\"{to}\""));
    }
    serde_json::from_str(&json).expect("rewritten slide parses")
}
