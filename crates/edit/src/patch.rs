//! What changed between two versions of a course, small enough to send to
//! others who are editing it too.
//!
//! An [`Op`](crate::Op) often replaces a whole slide, or the course, to change
//! one thing in it. Sent as it is, it would undo what somebody else did on
//! that slide meanwhile. A [`Patch`] says only which properties changed, of
//! which things, found by their id wherever they are by then. So two patches
//! made against the same version both take effect, unless they change the same
//! property, and then the later one stands.
//!
//! Everyone applies the same patches in the same order, so everything here is
//! a function of the course and the patch alone.

use std::collections::{HashMap, HashSet};

use scormcraft_core::schema::{Course, Slide};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A step into the course's JSON.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Step {
    /// The item with this id, of a list.
    Id { id: String },
    Key(String),
}

/// One change. `at` leads to the object, or for the last three to the list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Edit {
    Set { at: Vec<Step>, key: String, value: Value },
    Unset { at: Vec<Step>, key: String },
    /// Put an item after another (`None`: first). One that was `moved` from
    /// another list comes as it is by now; `item` is for when it has gone.
    Insert {
        at: Vec<Step>,
        after: Option<String>,
        item: Value,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        moved: bool,
    },
    Move { at: Vec<Step>, id: String, after: Option<String> },
    Remove { at: Vec<Step>, id: String },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Patch(pub Vec<Edit>);

/// A course with a patch applied.
#[derive(Debug, Clone)]
pub struct Applied {
    pub course: Course,
    /// Changes to things that are no longer there, which had no effect.
    pub lost: usize,
}

/// The lists that hold the parts of scenes, which can move from one to another.
const PARTS: [&str; 6] = ["scenes", "slides", "layers", "blocks", "children", "innerBlocks"];
/// Changing one of these makes another kind of thing, whose other properties
/// mean something else, so it is replaced whole.
const KINDS: [&str; 2] = ["type", "kind"];

impl Patch {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The change from `a` to `b`.
    pub fn between(a: &Course, b: &Course) -> Patch {
        // Most slides are the same in both, and needn't be looked into.
        let mut slides: HashMap<&str, (&str, &Slide)> = HashMap::new();
        for scene in &a.scenes {
            for slide in &scene.slides {
                slides.insert(slide.id().as_str(), (scene.id.as_str(), slide));
            }
        }
        let same: HashSet<&str> = b
            .scenes
            .iter()
            .flat_map(|scene| scene.slides.iter().map(move |s| (scene.id.as_str(), s)))
            .filter(|(scene, s)| slides.get(s.id().as_str()) == Some(&(*scene, *s)))
            .map(|(_, s)| s.id().as_str())
            .collect();
        difference(&outline(a, &same), &outline(b, &same))
    }

    /// `course` with this change, or `None` if what comes out isn't a course.
    pub fn apply(&self, course: &Course) -> Option<Applied> {
        self.within_a_slide(course).or_else(|| {
            let mut v = serde_json::to_value(course).ok()?;
            let mut known = Known::default();
            let lost = self.0.iter().filter(|e| !change(&mut v, e, 0, &mut known)).count();
            Some(Applied { course: serde_json::from_value(v).ok()?, lost })
        })
    }

    /// The common case, without converting the rest of the course: changes to
    /// what is already on one slide.
    fn within_a_slide(&self, course: &Course) -> Option<Applied> {
        let place = |e: &Edit| match e.at() {
            [Step::Key(scenes), Step::Id { id: scene }, Step::Key(slides), Step::Id { id: slide }, ..] if scenes == "scenes" && slides == "slides" => {
                Some((scene.clone(), slide.clone()))
            }
            _ => None,
        };
        let (scene, slide) = place(self.0.first()?)?;
        if self.0.iter().any(|e| matches!(e, Edit::Insert { .. }) || place(e).is_none_or(|p| p.0 != scene || p.1 != slide)) {
            return None;
        }
        let si = course.scenes.iter().position(|s| s.id.as_str() == scene)?;
        let li = course.scenes[si].slides.iter().position(|s| s.id().as_str() == slide)?;
        let mut v = serde_json::to_value(&course.scenes[si].slides[li]).ok()?;
        // Something that isn't there may have moved to another slide.
        let mut known = Known::default();
        if !self.0.iter().all(|e| change(&mut v, e, 4, &mut known)) {
            return None;
        }
        let changed: Slide = serde_json::from_value(v).ok()?;
        let mut course = course.clone();
        course.scenes[si].slides[li] = changed;
        Some(Applied { course, lost: 0 })
    }

    /// Put before `older`, what undid something earlier: undoing this and then
    /// that. What both set is set once.
    pub fn then_older(mut self, older: &Patch) -> Patch {
        let again: HashSet<(&[Step], &str, bool)> = older.0.iter().filter_map(Edit::target).collect();
        self.0.retain(|e| e.target().is_none_or(|t| !again.contains(&t)));
        self.0.extend(older.0.iter().cloned());
        self
    }
}

/// What of the whole course a lock is on, for things that aren't on a slide,
/// such as the theme.
pub fn course_part(key: &str) -> String {
    format!("course/{key}")
}

impl Patch {
    /// What this changes, as locks name it: a block, layer, slide or scene by its
    /// id, or a [`course_part`]. Changing something in a group changes the group too;
    /// putting a block on a slide doesn't change the slide, nor does changing
    /// a block there. With the course as it was, what is in a removed thing
    /// is counted as well.
    pub fn touches(&self, before: Option<&Course>) -> HashSet<String> {
        let mut out = HashSet::new();
        let mut gone = HashSet::new();
        for e in &self.0 {
            let mut owner = None;
            let steps = e.at();
            for pair in steps.windows(2) {
                if let [Step::Key(list), Step::Id { id }] = pair {
                    if PARTS.contains(&list.as_str()) {
                        owner = Some(id);
                        if !matches!(list.as_str(), "scenes" | "slides") {
                            out.insert(id.clone());
                        }
                    }
                }
            }
            let part = matches!(steps.last(), Some(Step::Key(k)) if PARTS.contains(&k.as_str()));
            let id = match e {
                Edit::Insert { item, .. } => id_of(item),
                Edit::Move { id, .. } | Edit::Remove { id, .. } => Some(id.as_str()),
                Edit::Set { .. } | Edit::Unset { .. } => None,
            };
            match (id, owner, steps.first()) {
                (Some(id), ..) if part => {
                    out.insert(id.to_owned());
                    if matches!(e, Edit::Remove { .. }) {
                        gone.insert(id);
                    }
                }
                (_, Some(owner), _) => {
                    out.insert(owner.clone());
                }
                (_, None, Some(Step::Key(key))) => {
                    out.insert(course_part(key));
                }
                (_, None, _) => {
                    if let Edit::Set { key, .. } | Edit::Unset { key, .. } = e {
                        out.insert(course_part(key));
                    }
                }
            }
        }
        for scene in before.filter(|_| !gone.is_empty()).into_iter().flat_map(|c| &c.scenes) {
            let scene_gone = gone.contains(scene.id.as_str());
            for slide in &scene.slides {
                let slide_gone = scene_gone || gone.contains(slide.id().as_str());
                if slide_gone {
                    out.insert(slide.id().to_string());
                }
                let mut all = Vec::new();
                for (layer, blocks) in std::iter::once((None, &slide.base.blocks)).chain(slide.base.layers.iter().map(|l| (Some(&l.id), &l.blocks))) {
                    let layer_gone = slide_gone || layer.is_some_and(|l| gone.contains(l.as_str()));
                    all.extend(blocks.iter().map(|b| (layer_gone, b)));
                }
                for (gone_with, b) in all {
                    fn within(b: &scormcraft_core::schema::Block, gone: &HashSet<&str>, with: bool, out: &mut HashSet<String>) {
                        let with = with || gone.contains(b.id().as_str());
                        if with {
                            out.insert(b.id().to_string());
                        }
                        for c in crate::ops::children(b).into_iter().flatten() {
                            within(c, gone, with, out);
                        }
                    }
                    within(b, &gone, gone_with, &mut out);
                }
            }
        }
        out
    }
}

/// Two people's changes to `base` in one course, or `None` if they are about the
/// same thing, so that one would undo the other's.
pub fn merge(base: &Course, theirs: &Course, mine: &Course) -> Option<Course> {
    let (t, m) = (Patch::between(base, theirs), Patch::between(base, mine));
    let (one, other) = (m.apply(theirs)?, t.apply(mine)?);
    // In either order they give the same course, but for the order of what
    // both put in the same place.
    let same = Patch::between(&one.course, &other.course).0.iter().all(|e| matches!(e, Edit::Move { .. }));
    (same && one.lost == 0 && other.lost == 0).then_some(one.course)
}

impl Edit {
    pub fn at(&self) -> &[Step] {
        match self {
            Edit::Set { at, .. } | Edit::Unset { at, .. } | Edit::Insert { at, .. } | Edit::Move { at, .. } | Edit::Remove { at, .. } => at,
        }
    }

    /// What a change decides by itself, whatever it was before.
    fn target(&self) -> Option<(&[Step], &str, bool)> {
        match self {
            Edit::Set { at, key, .. } | Edit::Unset { at, key } => Some((at, key, false)),
            Edit::Move { at, id, .. } => Some((at, id, true)),
            Edit::Insert { .. } | Edit::Remove { .. } => None,
        }
    }
}

/// The course as JSON, with only the id of the slides in `same`.
fn outline(course: &Course, same: &HashSet<&str>) -> Value {
    let mut light = course.clone();
    let slides: Vec<Vec<Slide>> = light.scenes.iter_mut().map(|s| std::mem::take(&mut s.slides)).collect();
    let mut v = serde_json::to_value(&light).expect("a course is JSON");
    for (scene, slides) in v["scenes"].as_array_mut().expect("scenes are a list").iter_mut().zip(&slides) {
        let slides = slides.iter().map(|s| {
            if same.contains(s.id().as_str()) {
                serde_json::json!({ "id": s.id() })
            } else {
                serde_json::to_value(s).expect("a slide is JSON")
            }
        });
        scene["slides"] = Value::Array(slides.collect());
    }
    v
}

// ---------------------------------------------------------------------------
// Finding the difference
// ---------------------------------------------------------------------------

fn id_of(v: &Value) -> Option<&str> {
    v.as_object()?.get("id")?.as_str()
}

/// The ids of a list whose items all have one of their own.
fn ids(list: &[Value]) -> Option<Vec<&str>> {
    let ids: Vec<&str> = list.iter().map(id_of).collect::<Option<_>>()?;
    (ids.iter().collect::<HashSet<_>>().len() == ids.len()).then_some(ids)
}

/// Every part of the scenes in `v`, by id.
fn parts<'a>(v: &'a Value, out: &mut HashMap<&'a str, &'a Value>) {
    match v {
        Value::Object(m) => {
            for (k, v) in m {
                if let (true, Value::Array(list)) = (PARTS.contains(&k.as_str()), v) {
                    out.extend(list.iter().filter_map(|i| Some((id_of(i)?, i))));
                }
                parts(v, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|v| parts(v, out)),
        _ => {}
    }
}

struct Finder<'a> {
    old: HashMap<&'a str, &'a Value>,
    new: HashMap<&'a str, &'a Value>,
    edits: Vec<Edit>,
    /// Last, when what was in them has moved out.
    removals: Vec<Edit>,
}

fn difference(a: &Value, b: &Value) -> Patch {
    let mut f = Finder { old: HashMap::new(), new: HashMap::new(), edits: Vec::new(), removals: Vec::new() };
    parts(&a["scenes"], &mut f.old);
    parts(&b["scenes"], &mut f.new);
    f.old.extend(a["scenes"].as_array().into_iter().flatten().filter_map(|s| Some((id_of(s)?, s))));
    f.new.extend(b["scenes"].as_array().into_iter().flatten().filter_map(|s| Some((id_of(s)?, s))));
    if let (Value::Object(a), Value::Object(b)) = (a, b) {
        f.object(&mut Vec::new(), a, b);
    }
    f.edits.append(&mut f.removals);
    Patch(f.edits)
}

fn another_kind(a: &Map<String, Value>, b: &Map<String, Value>) -> bool {
    KINDS.iter().any(|k| a.get(*k) != b.get(*k))
}

impl<'a> Finder<'a> {
    fn object(&mut self, at: &mut Vec<Step>, a: &'a Map<String, Value>, b: &'a Map<String, Value>) {
        for (key, new) in b {
            match (a.get(key), new) {
                (Some(old), new) if old == new => {}
                (Some(Value::Object(old)), Value::Object(new)) if !another_kind(old, new) => {
                    at.push(Step::Key(key.clone()));
                    self.object(at, old, new);
                    at.pop();
                }
                // A list that isn't there is an empty one, so that two people
                // can each put the first thing in it.
                (old, Value::Array(new)) if old.is_none_or(Value::is_array) => {
                    let none = Vec::new();
                    let list = old.and_then(Value::as_array).map_or(&[][..], |l| l);
                    match (ids(list), ids(new)) {
                        (Some(x), Some(y)) if !(x.is_empty() && y.is_empty()) => {
                            at.push(Step::Key(key.clone()));
                            self.list(at, key, list, new);
                            at.pop();
                        }
                        _ if old.and_then(Value::as_array).unwrap_or(&none) == new && old.is_some() => {}
                        _ => self.edits.push(Edit::Set { at: at.clone(), key: key.clone(), value: Value::Array(new.clone()) }),
                    }
                }
                _ => self.edits.push(Edit::Set { at: at.clone(), key: key.clone(), value: new.clone() }),
            }
        }
        for key in a.keys().filter(|k| !b.contains_key(*k)) {
            self.edits.push(Edit::Unset { at: at.clone(), key: key.clone() });
        }
    }

    fn list(&mut self, at: &mut Vec<Step>, key: &str, a: &'a [Value], b: &'a [Value]) {
        let is_part = PARTS.contains(&key);
        let was: HashMap<&str, (usize, &'a Value)> = a.iter().enumerate().filter_map(|(i, v)| Some((id_of(v)?, (i, v)))).collect();
        let now: HashSet<&str> = b.iter().filter_map(id_of).collect();
        // The most items that can stay where they are.
        let stay = longest_rising(&b.iter().filter_map(|v| Some((id_of(v)?, was.get(id_of(v)?)?.0))).collect::<Vec<_>>());
        let mut after: Option<String> = None;
        let mut inside: Vec<(&'a str, &'a Value, &'a Value)> = Vec::new();
        for item in b {
            let id = id_of(item).expect("looked at above");
            let old = was.get(id).map(|(_, v)| *v);
            let other = matches!((old, item), (Some(Value::Object(a)), Value::Object(b)) if another_kind(a, b));
            match old {
                Some(old) if !other => {
                    if !stay.contains(id) {
                        self.edits.push(Edit::Move { at: at.clone(), id: id.into(), after: after.clone() });
                    }
                    inside.push((id, old, item));
                }
                _ => {
                    let from = self.old.get(id).copied().filter(|_| is_part && old.is_none());
                    self.edits.push(Edit::Insert { at: at.clone(), after: after.clone(), item: item.clone(), moved: from.is_some() });
                    // Then what changed in it too.
                    if let Some(old) = from {
                        inside.push((id, old, item));
                    }
                }
            }
            after = Some(id.into());
        }
        for (id, old, new) in inside {
            if let (Value::Object(old), Value::Object(new)) = (old, new) {
                at.push(Step::Id { id: id.into() });
                self.object(at, old, new);
                at.pop();
            }
        }
        for id in a.iter().filter_map(id_of).filter(|id| !now.contains(id)) {
            if !(is_part && self.new.contains_key(id)) {
                self.removals.push(Edit::Remove { at: at.clone(), id: id.into() });
            }
        }
    }
}

/// The ids of a longest run whose numbers rise, not needing to be neighbours.
fn longest_rising<'a>(items: &[(&'a str, usize)]) -> HashSet<&'a str> {
    // `ends[n]`: the item a run of n + 1 can end with at the lowest number.
    let (mut ends, mut before): (Vec<usize>, Vec<Option<usize>>) = (Vec::new(), Vec::new());
    for (i, (_, n)) in items.iter().enumerate() {
        let len = ends.partition_point(|&e| items[e].1 < *n);
        before.push(len.checked_sub(1).map(|l| ends[l]));
        if len == ends.len() { ends.push(i) } else { ends[len] = i }
    }
    let mut out = HashSet::new();
    let mut at = ends.last().copied();
    while let Some(i) = at {
        out.insert(items[i].0);
        at = before[i];
    }
    out
}

// ---------------------------------------------------------------------------
// Applying it
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Pos {
    Key(String),
    Index(usize),
}

fn get<'a>(v: &'a Value, path: &[Pos]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, p| match p {
        Pos::Key(k) => v.as_object()?.get(k),
        Pos::Index(i) => v.as_array()?.get(*i),
    })
}

fn get_mut<'a>(v: &'a mut Value, path: &[Pos]) -> Option<&'a mut Value> {
    path.iter().try_fold(v, |v, p| match p {
        Pos::Key(k) => v.as_object_mut()?.get_mut(k),
        Pos::Index(i) => v.as_array_mut()?.get_mut(*i),
    })
}

/// Follow `steps` from `path`.
fn follow(root: &Value, mut path: Vec<Pos>, steps: &[Step]) -> Option<Vec<Pos>> {
    let mut v = get(root, &path)?;
    for s in steps {
        let p = match s {
            Step::Key(k) => Pos::Key(k.clone()),
            Step::Id { id } => Pos::Index(v.as_array()?.iter().position(|i| id_of(i) == Some(id))?),
        };
        v = get(v, std::slice::from_ref(&p))?;
        path.push(p);
    }
    Some(path)
}

/// Add to `path` the way from `v` to the part of it with this id.
fn search(v: &Value, id: &str, path: &mut Vec<Pos>) -> bool {
    match v {
        Value::Object(m) => m.iter().any(|(k, v)| {
            path.push(Pos::Key(k.clone()));
            if let (true, Value::Array(list)) = (PARTS.contains(&k.as_str()), v) {
                if let Some(i) = list.iter().position(|i| id_of(i) == Some(id)) {
                    path.push(Pos::Index(i));
                    return true;
                }
            }
            let found = search(v, id, path);
            if !found {
                path.pop();
            }
            found
        }),
        Value::Array(a) => a.iter().enumerate().any(|(i, v)| {
            path.push(Pos::Index(i));
            let found = search(v, id, path);
            if !found {
                path.pop();
            }
            found
        }),
        _ => false,
    }
}

/// Which slide each part of the scenes is on, once one is looked for. A patch
/// can have thousands of parts to look for, and a course is long to read.
#[derive(Default)]
struct Known(Option<HashMap<String, String>>);

impl Known {
    /// What is at `path` has just been put there.
    fn learn(&mut self, root: &Value, path: &[Pos]) {
        if let Some(known) = &mut self.0 {
            known.extend(on_slides(root, path));
        }
    }

    /// What is at `path` is about to go.
    fn forget(&mut self, root: &Value, path: &[Pos]) {
        if let Some(known) = &mut self.0 {
            for (id, _) in on_slides(root, path) {
                known.remove(&id);
            }
        }
    }

    /// Where a part of the scenes is.
    fn find(&mut self, root: &Value, id: &str) -> Option<Vec<Pos>> {
        let key = |k: &str| Pos::Key(k.into());
        let scenes = root.get("scenes")?.as_array()?;
        if let Some(i) = scenes.iter().position(|s| id_of(s) == Some(id)) {
            return Some(vec![key("scenes"), Pos::Index(i)]);
        }
        let known = self.0.get_or_insert_with(|| on_slides(root, &[key("scenes")]).into_iter().collect());
        let slide = known.get(id)?;
        let (i, j) = scenes.iter().enumerate().find_map(|(i, s)| Some((i, s.get("slides")?.as_array()?.iter().position(|s| id_of(s) == Some(slide))?)))?;
        let mut path = vec![key("scenes"), Pos::Index(i), key("slides"), Pos::Index(j)];
        (slide == id || search(get(root, &path)?, id, &mut path)).then_some(path)
    }
}

/// The parts in what is at `path`, itself among them, each with its slide.
fn on_slides(root: &Value, path: &[Pos]) -> Vec<(String, String)> {
    fn slides<'a>(list: Option<&'a Value>, out: &mut Vec<(&'a Value, &'a str)>) {
        out.extend(list.and_then(Value::as_array).into_iter().flatten().filter_map(|s| Some((s, id_of(s)?))));
    }
    let is = |n: usize, k: &str| matches!(&path[n], Pos::Key(p) if p == k);
    let Some(v) = get(root, path) else { return Vec::new() };
    if path.is_empty() || !is(0, "scenes") || (path.len() > 2 && !is(2, "slides")) {
        return Vec::new();
    }
    let mut on = Vec::new();
    match path.len() {
        1 => v.as_array().into_iter().flatten().for_each(|s| slides(s.get("slides"), &mut on)),
        2 => slides(v.get("slides"), &mut on),
        3 => slides(Some(v), &mut on),
        _ => on.extend(get(root, &path[..4]).and_then(id_of).map(|slide| (v, slide))),
    }
    let in_parts = |p: Option<&Pos>| matches!(p, Some(Pos::Key(k)) if PARTS.contains(&k.as_str()));
    let mut out = Vec::new();
    for (v, slide) in on {
        let mut inside = HashMap::new();
        parts(v, &mut inside);
        match (v, path.split_last()) {
            // A whole list of them.
            (Value::Array(list), Some((last, _))) if in_parts(Some(last)) => inside.extend(list.iter().filter_map(|i| Some((id_of(i)?, i)))),
            (_, Some((Pos::Index(_), list))) if path.len() > 4 && !in_parts(list.last()) => {}
            _ => inside.extend(id_of(v).filter(|_| path.len() <= 4 || matches!(path.last(), Some(Pos::Index(_)))).map(|id| (id, v))),
        }
        out.extend(inside.into_keys().map(|id| (id.to_owned(), slide.to_owned())));
    }
    out
}

/// Where `at` leads: by its steps, or if a thing on the way has moved, from
/// wherever it is now.
fn place(root: &Value, at: &[Step], known: &mut Known) -> Option<Vec<Pos>> {
    follow(root, Vec::new(), at).or_else(|| {
        // The last thing named that can be found, from the inside out.
        let i = at.iter().rposition(|s| matches!(s, Step::Id { .. }))?;
        let found = (0..=i).rev().find_map(|n| match (&at[n], n.checked_sub(1).map(|p| &at[p])) {
            (Step::Id { id }, Some(Step::Key(list))) if PARTS.contains(&list.as_str()) => Some((n, known.find(root, id))),
            _ => None,
        })?;
        follow(root, found.1?, &at[found.0 + 1..])
    })
}

/// The list at `at`, made if its object doesn't have it yet.
fn list_place(root: &mut Value, at: &[Step], known: &mut Known) -> Option<Vec<Pos>> {
    let (Step::Key(key), owner) = at.split_last()? else { return None };
    let mut path = place(root, owner, known)?;
    let owner = get_mut(root, &path)?.as_object_mut()?;
    owner.entry(key.clone()).or_insert_with(|| Value::Array(Vec::new())).as_array()?;
    path.push(Pos::Key(key.clone()));
    Some(path)
}

fn take(root: &mut Value, path: &[Pos], known: &mut Known) -> Option<Value> {
    known.forget(root, path);
    let (Pos::Index(i), list) = path.split_last()? else { return None };
    let list = get_mut(root, list)?.as_array_mut()?;
    (*i < list.len()).then(|| list.remove(*i))
}

fn put(list: &mut Vec<Value>, after: Option<&str>, item: Value) -> usize {
    let i = match after {
        None => 0,
        // After something that has gone: at the end.
        Some(id) => list.iter().position(|v| id_of(v) == Some(id)).map_or(list.len(), |i| i + 1),
    };
    list.insert(i, item);
    i
}

/// Make one change; false if what it is about is no longer there. `skip` steps
/// of its `at` lead to `root` itself.
fn change(root: &mut Value, edit: &Edit, skip: usize, known: &mut Known) -> bool {
    let at = &edit.at()[skip..];
    match edit {
        Edit::Set { key, .. } | Edit::Unset { key, .. } => {
            let Some(mut path) = place(root, at, known) else { return false };
            if !get(root, &path).is_some_and(Value::is_object) {
                return false;
            }
            path.push(Pos::Key(key.clone()));
            known.forget(root, &path);
            let o = get_mut(root, &path[..path.len() - 1]).and_then(Value::as_object_mut).expect("it is an object");
            if let Edit::Set { value, .. } = edit {
                o.insert(key.clone(), value.clone());
                known.learn(root, &path);
            } else {
                o.remove(key);
            }
            true
        }
        Edit::Move { id, after, .. } => {
            let Some(list) = place(root, at, known).and_then(|p| get_mut(root, &p)).and_then(Value::as_array_mut) else { return false };
            let Some(i) = list.iter().position(|v| id_of(v) == Some(id)) else { return false };
            let item = list.remove(i);
            put(list, after.as_deref(), item);
            true
        }
        Edit::Remove { id, .. } => {
            // Gone already is as good.
            let Some(mut path) = place(root, at, known) else { return skip == 0 };
            let Some(i) = get(root, &path).and_then(Value::as_array).and_then(|l| l.iter().position(|v| id_of(v) == Some(id))) else { return skip == 0 };
            path.push(Pos::Index(i));
            take(root, &path, known).is_some()
        }
        Edit::Insert { after, item, moved, .. } => insert(root, at, after.as_deref(), item, *moved, known).is_some(),
    }
}

fn insert(root: &mut Value, at: &[Step], after: Option<&str>, item: &Value, moved: bool, known: &mut Known) -> Option<()> {
    let id = id_of(item)?;
    let list = list_place(root, at, known)?;
    let is_part = matches!(at.last(), Some(Step::Key(k)) if PARTS.contains(&k.as_str()));
    let here = get(root, &list)?.as_array()?.iter().position(|v| id_of(v) == Some(id));
    let mut item = item.clone();
    match here {
        // Here already: someone else moved it here too, or it is sent again,
        // and then this is how it is now.
        Some(i) => {
            let here = take(root, &[list.as_slice(), &[Pos::Index(i)]].concat(), known)?;
            if moved {
                item = here;
            }
        }
        None => {
            if let Some(old) = is_part.then(|| known.find(root, id)).flatten() {
                if list.starts_with(&old) {
                    return None; // into itself
                }
                item = take(root, &old, known)?;
            }
        }
    }
    // What it holds isn't anywhere else any more, as when things are grouped.
    let mut held = HashMap::new();
    if is_part {
        parts(&item, &mut held);
    }
    let held: Vec<String> = held.into_keys().map(str::to_owned).collect();
    let mut elsewhere = Vec::new();
    for id in &held {
        if let Some(p) = known.find(root, id) {
            if place(root, &at[..at.len() - 1], known)?.starts_with(&p) {
                return None;
            }
            elsewhere.push(id);
        }
    }
    for id in elsewhere {
        if let Some(p) = known.find(root, id) {
            take(root, &p, known);
        }
    }
    let list = list_place(root, at, known)?;
    let i = put(get_mut(root, &list)?.as_array_mut()?, after, item);
    known.learn(root, &[list.as_slice(), &[Pos::Index(i)]].concat());
    Some(())
}
