//! Differences between courses, on random edits of real ones.

use scormcraft_core::schema::{Block, Course};
use scormcraft_core::Id;
use scormcraft_edit::patch::{Edit, Patch};
use scormcraft_edit::with_fresh_ids;
use serde_json::{json, Value};

fn samples() -> Vec<Value> {
    ["customer-service", "hiking-safety", "phishing-awareness", "workplace-safety"]
        .iter()
        .map(|n| serde_json::from_str(&std::fs::read_to_string(format!("../../examples/courses/{n}.json")).unwrap()).unwrap())
        .map(|v: Value| serde_json::to_value(serde_json::from_value::<Course>(v).unwrap()).unwrap())
        .collect()
}

fn course(v: &Value) -> Course {
    serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{e}"))
}

/// Small, repeatable randomness.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// Pointers to the lists of scenes, slides and blocks.
fn lists(v: &Value, path: String, out: &mut Vec<(String, String)>) {
    match v {
        Value::Object(m) => {
            for (k, v) in m {
                let p = format!("{path}/{k}");
                if ["scenes", "slides", "blocks", "children", "innerBlocks"].contains(&k.as_str()) && v.is_array() && (path.is_empty() || path.starts_with("/scenes")) {
                    out.push((p.clone(), k.clone()));
                }
                lists(v, p, out);
            }
        }
        Value::Array(a) => a.iter().enumerate().for_each(|(i, v)| lists(v, format!("{path}/{i}"), out)),
        _ => {}
    }
}

fn is_blocks(name: &str) -> bool {
    ["blocks", "children", "innerBlocks"].contains(&name)
}

/// Something an author might do.
fn edit(v: &mut Value, rng: &mut Rng, fresh: &mut usize) {
    let mut all = Vec::new();
    lists(v, String::new(), &mut all);
    let (path, name) = all[rng.below(all.len())].clone();
    let len = v.pointer(&path).unwrap().as_array().unwrap().len();
    let what = rng.below(8);
    match what {
        _ if len == 0 => {}
        // Reorder.
        0 => {
            let (i, j) = (rng.below(len), rng.below(len));
            let l = v.pointer_mut(&path).unwrap().as_array_mut().unwrap();
            let x = l.remove(i);
            l.insert(j, x);
        }
        // Remove, but never the last scene or slide.
        1 if len > 1 => {
            let i = rng.below(len);
            v.pointer_mut(&path).unwrap().as_array_mut().unwrap().remove(i);
        }
        // To another list of its kind.
        2 | 3 if len > 1 || is_blocks(&name) => {
            let i = rng.below(len);
            let item = v.pointer_mut(&path).unwrap().as_array_mut().unwrap().remove(i);
            let mut to = Vec::new();
            lists(v, String::new(), &mut to);
            to.retain(|(_, n)| if is_blocks(&name) { is_blocks(n) } else { *n == name });
            let l = v.pointer_mut(&to[rng.below(to.len())].0).unwrap().as_array_mut().unwrap();
            let j = rng.below(l.len() + 1);
            l.insert(j, item);
        }
        // Group some, or take a group apart.
        4 if is_blocks(&name) => {
            let l = v.pointer_mut(&path).unwrap().as_array_mut().unwrap();
            let i = rng.below(len);
            if l[i]["type"] == "group" {
                let mut group = l.remove(i);
                for c in group["children"].as_array_mut().unwrap().drain(..).rev() {
                    l.insert(i, c);
                }
            } else {
                *fresh += 1;
                let first = l.remove(i);
                let mut group = first.clone();
                let mut held = vec![first];
                if i < l.len() {
                    held.push(l.remove(i));
                }
                let keep = ["id", "position", "size", "name"];
                group.as_object_mut().unwrap().retain(|k, _| keep.contains(&k.as_str()));
                group["id"] = json!(format!("00000000-0000-4000-8000-{:012}", *fresh));
                group["type"] = json!("group");
                group["children"] = json!(held);
                l.insert(i, group);
            }
        }
        // Change what is there.
        5 | 6 => {
            let i = rng.below(len);
            let item = &mut v.pointer_mut(&path).unwrap().as_array_mut().unwrap()[i];
            *fresh += 1;
            if is_blocks(&name) {
                item["position"]["x"] = json!(*fresh as f64 / 7.0);
            } else {
                item["name"] = json!(format!("Name {fresh}"));
            }
        }
        _ => {
            *fresh += 1;
            v["metadata"]["title"]["en"] = json!(format!("Title {fresh}"));
        }
    }
}

#[test]
fn applying_the_difference_gives_the_other_course() {
    let mut rng = Rng(0x5C0_2C4AF7);
    let (mut fresh, mut tried) = (0, 0);
    for sample in samples() {
        for round in 0..18 {
            let mut v = sample.clone();
            for _ in 0..rng.below(4) {
                edit(&mut v, &mut rng, &mut fresh);
            }
            let a = course(&v);
            for _ in 0..1 + round % 6 {
                edit(&mut v, &mut rng, &mut fresh);
            }
            let b = course(&v);
            let patch = Patch::between(&a, &b);
            // As it arrives at someone else's.
            let sent: Patch = serde_json::from_str(&serde_json::to_string(&patch).unwrap()).unwrap();
            let got = sent.apply(&a).expect("a course");
            assert!(got.course == b, "round {round}: {patch:#?}\nleft over: {:#?}", Patch::between(&got.course, &b));
            assert_eq!(got.lost, 0);
            assert_eq!(patch.is_empty(), a == b);
            assert!(Patch::between(&b, &a).apply(&b).unwrap().course == a, "and back again");
            // Sent twice, as after a lost connection, it changes nothing more.
            assert!(patch.apply(&got.course).unwrap().course == b, "again: {patch:#?}");
            tried += 1;
        }
    }
    assert_eq!(tried, 72);
}

#[test]
fn two_peoples_changes_to_one_slide_both_stand() {
    let base = samples().remove(1);
    let slide = "/scenes/0/slides/0";
    let (mut a, mut b) = (base.clone(), base.clone());
    a.pointer_mut(slide).unwrap()["name"] = json!("Ana's name");
    b.pointer_mut(&format!("{slide}/blocks/0/position")).unwrap()["x"] = json!(12.5);
    b.pointer_mut(slide).unwrap()["blocks"].as_array_mut().unwrap().reverse();
    let [base, a, b] = [&base, &a, &b].map(course);
    let (ana, bo) = (Patch::between(&base, &a), Patch::between(&base, &b));
    assert_eq!(ana.0.len(), 1, "one property, though the studio replaced the slide: {ana:?}");
    let one = bo.apply(&ana.apply(&base).unwrap().course).unwrap();
    let other = ana.apply(&bo.apply(&base).unwrap().course).unwrap();
    assert!(one.course == other.course && one.lost + other.lost == 0);
    assert_eq!(serde_json::to_value(&one.course).unwrap().pointer(slide).unwrap()["name"], json!("Ana's name"));
}

#[test]
fn a_change_follows_a_thing_that_moved() {
    let base = samples().remove(1);
    let (mut a, mut b) = (base.clone(), base.clone());
    // Ana moves a slide to another scene while Bo works on it.
    let moved = a.pointer_mut("/scenes/0/slides").unwrap().as_array_mut().unwrap().remove(0);
    a.pointer_mut("/scenes/1/slides").unwrap().as_array_mut().unwrap().push(moved);
    b.pointer_mut("/scenes/0/slides/0/blocks/0/position").unwrap()["x"] = json!(77.0);
    let [base, a, b] = [&base, &a, &b].map(course);
    let (ana, bo) = (Patch::between(&base, &a), Patch::between(&base, &b));
    for (first, then) in [(&ana, &bo), (&bo, &ana)] {
        let got = then.apply(&first.apply(&base).unwrap().course).unwrap();
        let slide = got.course.scenes[1].slides.last().unwrap();
        assert_eq!((slide.base.blocks[0].base.position.x, got.lost), (77.0, 0));
    }
}

#[test]
fn a_change_to_something_deleted_is_counted() {
    let base = samples().remove(1);
    let (mut a, mut b) = (base.clone(), base.clone());
    a.pointer_mut("/scenes/0/slides").unwrap().as_array_mut().unwrap().remove(0);
    b.pointer_mut("/scenes/0/slides/0").unwrap()["name"] = json!("Too late");
    let [base, a, b] = [&base, &a, &b].map(course);
    let got = Patch::between(&base, &b).apply(&a).unwrap();
    assert!(got.lost == 1 && got.course == a);
}

/// Any patches at all, in one order, give everyone the same course, with no
/// part of it twice.
#[test]
fn conflicting_changes_never_break_the_course() {
    let mut rng = Rng(77);
    let mut fresh = 0;
    for sample in samples() {
        for _ in 0..12 {
            let base = course(&sample);
            let mut now = base.clone();
            for _ in 0..3 {
                let mut v = sample.clone();
                for _ in 0..3 {
                    edit(&mut v, &mut rng, &mut fresh);
                }
                now = Patch::between(&base, &course(&v)).apply(&now).expect("still a course").course;
            }
            let mut ids: Vec<_> = now.slides().flat_map(|s| s.all_blocks()).map(|b| b.id().clone()).chain(now.slides().map(|s| s.id().clone())).collect();
            let all = ids.len();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), all);
        }
    }
}

#[test]
fn undoing_a_long_drag_stays_small() {
    let base = samples().remove(1);
    let start = course(&base);
    let (mut now, mut undo) = (start.clone(), Patch::default());
    for x in 0..50 {
        let mut next = now.clone();
        next.scenes[0].slides[0].base.blocks[0].base.position.x = x as f64;
        undo = Patch::between(&next, &now).then_older(&undo);
        now = next;
    }
    assert!(matches!(undo.0.as_slice(), [Edit::Set { .. }]), "{undo:?}");
    assert!(undo.apply(&now).unwrap().course == start);
}

#[test]
fn a_lock_covers_what_it_says() {
    let v = samples().remove(1);
    let base = course(&v);
    let slide = &base.scenes[0].slides[0];
    let block = slide.base.blocks[0].id().to_string();
    let touched = |change: &dyn Fn(&mut Course)| {
        let mut c = base.clone();
        change(&mut c);
        Patch::between(&base, &c).touches(Some(&base))
    };
    let just = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<std::collections::HashSet<_>>();
    assert_eq!(touched(&|c| c.scenes[0].slides[0].base.blocks[0].base.position.x += 1.0), just(&[&block]), "not the slide");
    assert_eq!(touched(&|c| c.scenes[0].slides[0].base.name.push('!')), just(&[slide.id().as_str()]), "not its blocks");
    assert_eq!(touched(&|c| c.scenes[0].name.push('!')), just(&[base.scenes[0].id.as_str()]));
    assert_eq!(touched(&|c| c.stage_size.width += 1), just(&["course/stageSize"]));
    let gone = touched(&|c| { c.scenes[0].slides.remove(0); });
    assert!(gone.contains(&block) && gone.contains(slide.id().as_str()), "all that was on it");
}

#[test]
fn merging_stops_where_two_people_changed_the_same_thing() {
    let base = course(&samples().remove(1));
    let with = |change: &dyn Fn(&mut Course)| { let mut c = base.clone(); change(&mut c); c };
    let x = |to: f64| move |c: &mut Course| c.scenes[0].slides[0].base.blocks[0].base.position.x = to;
    let name = with(&|c| c.scenes[0].slides[0].base.name = "Mine".into());
    let both = scormcraft_edit::merge(&base, &with(&x(5.0)), &name).unwrap();
    assert!(both.scenes[0].slides[0].base.name == "Mine" && both.scenes[0].slides[0].base.blocks[0].base.position.x == 5.0);
    assert!(scormcraft_edit::merge(&base, &with(&x(5.0)), &with(&x(6.0))).is_none());
    assert!(scormcraft_edit::merge(&base, &with(&x(5.0)), &with(&x(5.0))).is_some(), "the same change twice is one");
    let gone = with(&|c| { c.scenes[0].slides.remove(0); });
    assert!(scormcraft_edit::merge(&base, &gone, &name).is_none() && scormcraft_edit::merge(&base, &name, &gone).is_none(), "a deletion never hides work");
}

#[test]
fn undo_leaves_other_peoples_work_alone() {
    use scormcraft_edit::{History, Op};
    let mut c = course(&samples().remove(1));
    let mut h = History::default();
    let rename = |c: &Course, name: &str| {
        let mut slide = c.scenes[0].slides[0].clone();
        slide.base.name = name.into();
        Op::ReplaceSlide { slide }
    };
    let start = c.clone();
    let op = rename(&c, "First");
    h.apply(&mut c, op, None).unwrap();
    // Bo moves a block on the same slide.
    h.share(&c);
    c.scenes[0].slides[0].base.blocks[0].base.position.x = 321.0;
    for n in 0..3 {
        let op = rename(&c, &format!("Second {n}"));
        h.apply(&mut c, op, Some("name")).unwrap();
    }
    c.scenes[0].slides[0].base.blocks[0].base.position.y = 123.0;
    let mut names = Vec::new();
    while h.undo(&mut c).unwrap() {
        names.push(c.scenes[0].slides[0].base.name.clone());
    }
    assert_eq!(names, ["First".to_owned(), start.scenes[0].slides[0].base.name.clone()]);
    let p = &c.scenes[0].slides[0].base.blocks[0].base.position;
    assert_eq!((p.x, p.y), (321.0, 123.0));
    assert!(h.redo(&mut c).unwrap() && h.redo(&mut c).unwrap());
    assert_eq!(c.scenes[0].slides[0].base.name, "Second 2");
}

/// Each thing added is looked for in the whole course, in case it moved. That
/// is one look for all of them, not one each.
#[test]
fn many_new_things_in_a_large_course_are_quick() {
    let mut course = course(&samples()[0]);
    let block: Block = course.slides().flat_map(|s| s.all_blocks()).next().unwrap().clone();
    let slide = course.scenes[0].slides[0].clone();
    for _ in 0..60 {
        let mut s = slide.clone();
        s.base.id = Id::new();
        s.base.layers.clear();
        s.base.blocks = (0..60).map(|_| with_fresh_ids(&block)).collect();
        course.scenes[0].slides.push(s);
    }
    let mut larger = course.clone();
    for i in 0..1_500 {
        larger.scenes[0].slides[1 + i % 60].base.blocks.push(with_fresh_ids(&block));
    }
    let patch = Patch::between(&course, &larger);
    let started = std::time::Instant::now();
    let done = patch.apply(&course).unwrap();
    // About 0.5 s in a debug build; a minute with a look for each.
    assert!(started.elapsed().as_secs() < 10, "took {:?}", started.elapsed());
    assert!(done.course == larger && done.lost == 0);
}
