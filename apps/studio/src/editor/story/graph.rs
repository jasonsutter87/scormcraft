//! Story View's course analysis: which slides lead to which, and which
//! slides have a problem. Pure functions of the course, so the view only
//! draws what this says.
//!
//! Edges come from four places: the order slides play in (document order,
//! or the branching paths when the course has any), `goToSlide` and
//! `goToScene` trigger actions, the navigation settings of buttons and
//! hotspots, and a question's remediation slide. A jump to something that
//! doesn't exist has no edge; it becomes a warning on the slide it starts
//! from. A slide nothing leads to is flagged as unreachable.

use std::collections::{HashMap, HashSet, VecDeque};

use scormcraft_core::schema::{
    BlockKind, ButtonActionType, Course, HotspotActionType, NavigationMode, Slide, SlideKind, TriggerAction, TriggerEvent,
};
use scormcraft_core::Id;

use crate::i18n::tr;
use crate::trf;

/// Where an edge comes from, which decides how it is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    /// The next slide in the order slides play in.
    Flow,
    /// The next step of a branching path.
    Path,
    /// A trigger's `goToSlide` or `goToScene`.
    Trigger,
    /// A button or hotspot that goes to a slide. The player doesn't run
    /// these yet, so they are drawn as intent, not as behaviour.
    Block,
    /// Where a quiz slide sends a learner who got it wrong.
    Remediation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    pub from: Id,
    pub to: Id,
    pub kind: EdgeKind,
    /// What makes it happen, e.g. `click Button 1` or `pass`; empty for flow.
    pub label: String,
}

/// Everything Story View needs to know about the course.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Analysis {
    pub edges: Vec<Edge>,
    /// The slide the course opens on.
    pub start: Option<Id>,
    /// Slides no edge, menu entry or branching path leads to.
    pub unreachable: HashSet<Id>,
    /// Jumps to slides or scenes that don't exist, by the slide they are on.
    pub broken: HashMap<Id, Vec<String>>,
}

impl Analysis {
    /// Why a slide deserves a warning badge, one reason per line.
    pub fn warnings(&self, slide: &Id) -> Vec<String> {
        let mut out: Vec<String> = self.broken.get(slide).into_iter().flatten().cloned().collect();
        if self.unreachable.contains(slide) {
            out.push(tr("No slide, menu entry or branch leads here.").into());
        }
        out
    }
}

pub fn analyze(course: &Course) -> Analysis {
    let slides: HashMap<&Id, &Slide> = course.slides().map(|s| (s.id(), s)).collect();
    let first_of_scene: HashMap<&Id, &Id> =
        course.scenes.iter().filter_map(|sc| sc.slides.first().map(|s| (&sc.id, s.id()))).collect();
    let mut a = Analysis::default();
    let mut seeds: Vec<Id> = Vec::new();

    a.start = course.slides().next().map(|s| s.id().clone());
    let paths = path_routes(course);
    if paths.is_empty() {
        let order: Vec<&Id> = course.slides().map(Slide::id).collect();
        for pair in order.windows(2) {
            a.edges.push(Edge { from: pair[0].clone(), to: pair[1].clone(), kind: EdgeKind::Flow, label: String::new() });
        }
        seeds.extend(a.start.clone());
    } else {
        for (name, is_default, route) in &paths {
            for pair in route.windows(2) {
                a.edges.push(Edge { from: pair[0].clone(), to: pair[1].clone(), kind: EdgeKind::Path, label: name.clone() });
            }
            if let Some(first) = route.first() {
                // A path is entered either by default or when its conditions hold.
                seeds.push(first.clone());
                if *is_default {
                    a.start = Some(first.clone());
                }
            }
        }
        seeds.extend(a.start.clone());
    }

    for slide in course.slides() {
        let jump = |a: &mut Analysis, to: Option<Id>, kind, label: String, what: Gone| match to {
            Some(to) => a.edges.push(Edge { from: slide.id().clone(), to, kind, label }),
            None => {
                let message = match what {
                    Gone::Slide => trf!("{label}: the slide it goes to no longer exists.", label = label),
                    Gone::Scene => trf!("{label}: the scene it goes to no longer exists.", label = label),
                    Gone::Review => trf!("{label}: the review slide no longer exists.", label = label),
                };
                a.broken.entry(slide.id().clone()).or_default().push(message);
            }
        };
        for trigger in slide.base.triggers.iter().filter(|t| t.enabled) {
            let mut label = event_label(slide, &trigger.event);
            if !trigger.conditions.is_empty() {
                label.push_str(tr(" (if)"));
            }
            for action in &trigger.actions {
                match action {
                    TriggerAction::GoToSlide { slide_id } => {
                        let to = slides.contains_key(slide_id).then(|| slide_id.clone());
                        jump(&mut a, to, EdgeKind::Trigger, label.clone(), Gone::Slide);
                    }
                    TriggerAction::GoToScene { scene_id } => {
                        let to = first_of_scene.get(scene_id).map(|s| (*s).clone());
                        jump(&mut a, to, EdgeKind::Trigger, label.clone(), Gone::Scene);
                    }
                    _ => {}
                }
            }
        }
        for block in slide.all_blocks() {
            let name = block_name(slide, block.id());
            let target = match &block.kind {
                BlockKind::Button { action: Some(act), .. } if act.kind == ButtonActionType::GoToSlide => act.target.as_deref(),
                BlockKind::Hotspot { action: Some(act), .. } if act.kind == HotspotActionType::GoToSlide => act.target.as_deref(),
                _ => continue,
            };
            let to = target.and_then(|t| Id::try_from(t).ok()).filter(|id| slides.contains_key(id));
            jump(&mut a, to, EdgeKind::Block, trf!("click {name}", name = name), Gone::Slide);
        }
        if let SlideKind::Quiz { question } = &slide.kind {
            if let Some(r) = &question.base.remediation {
                let to = slides.contains_key(&r.slide_id).then(|| r.slide_id.clone());
                jump(&mut a, to, EdgeKind::Remediation, tr("wrong answer").into(), Gone::Review);
            }
        }
    }

    // Slides listed in the course menu can be opened directly when learners
    // may move freely.
    if course.navigation.mode == NavigationMode::Free && course.navigation.show_menu {
        seeds.extend(course.slides().filter(|s| s.base.show_in_menu).map(|s| s.id().clone()));
    }
    let reached = reachable(&a.edges, &seeds);
    a.unreachable = course.slides().map(|s| s.id().clone()).filter(|id| !reached.contains(id)).collect();
    a
}

/// What a jump points at that isn't there.
#[derive(Clone, Copy)]
enum Gone {
    Slide,
    Scene,
    Review,
}

/// Slides reachable from `seeds` along `edges`.
fn reachable(edges: &[Edge], seeds: &[Id]) -> HashSet<Id> {
    let mut out_of: HashMap<&Id, Vec<&Id>> = HashMap::new();
    for e in edges {
        out_of.entry(&e.from).or_default().push(&e.to);
    }
    let mut seen: HashSet<Id> = seeds.iter().cloned().collect();
    let mut queue: VecDeque<Id> = seeds.iter().cloned().collect();
    while let Some(id) = queue.pop_front() {
        for next in out_of.get(&id).into_iter().flatten() {
            if seen.insert((*next).clone()) {
                queue.push_back((*next).clone());
            }
        }
    }
    seen
}

/// Each branching path as (name, is default, slides in play order). A step
/// without a slide is every slide of its scene.
fn path_routes(course: &Course) -> Vec<(String, bool, Vec<Id>)> {
    let scenes: HashMap<&Id, &scormcraft_core::schema::Scene> = course.scenes.iter().map(|s| (&s.id, s)).collect();
    course
        .branching_paths
        .iter()
        .map(|p| {
            let mut route = Vec::new();
            for step in &p.steps {
                match (&step.slide_id, scenes.get(&step.scene_id)) {
                    (Some(slide), _) => route.push(slide.clone()),
                    (None, Some(scene)) => route.extend(scene.slides.iter().map(|s| s.id().clone())),
                    (None, None) => {}
                }
            }
            (p.name.clone(), p.is_default, route)
        })
        .collect()
}

/// A block's name for labels: what the author called it, else its type.
fn block_name(slide: &Slide, id: &Id) -> String {
    slide
        .all_blocks()
        .into_iter()
        .find(|b| b.id() == id)
        .map(|b| b.base.name.clone().unwrap_or_else(|| b.kind.type_name().to_owned()))
        .unwrap_or_else(|| tr("object").into())
}

/// A short phrase for what fires a trigger.
pub fn event_label(slide: &Slide, event: &TriggerEvent) -> String {
    match event {
        TriggerEvent::Click { target_id } => trf!("click {name}", name = block_name(slide, target_id)),
        TriggerEvent::Hover { target_id } => trf!("hover {name}", name = block_name(slide, target_id)),
        TriggerEvent::SlideStart => tr("slide starts").into(),
        TriggerEvent::SlideEnd => tr("slide ends").into(),
        TriggerEvent::TimelineEnd => tr("timeline ends").into(),
        TriggerEvent::TimelineReach { time: Some(t), .. } => trf!("at {time}s", time = format!("{:.1}", t / 1000.0)),
        TriggerEvent::TimelineReach { .. } => tr("at cue point").into(),
        TriggerEvent::VariableChange { .. } => tr("variable changes").into(),
        TriggerEvent::MediaComplete { object_id } => trf!("{name} ends", name = block_name(slide, object_id)),
        TriggerEvent::MotionComplete { .. } => tr("motion path ends").into(),
        TriggerEvent::StateChange { target_id, .. } => trf!("{name} changes state", name = block_name(slide, target_id)),
        TriggerEvent::LayerStart { .. } => tr("layer shown").into(),
        TriggerEvent::NextButton => tr("Next pressed").into(),
        TriggerEvent::PrevButton => tr("Previous pressed").into(),
        TriggerEvent::DragDrop { source_id, .. } => trf!("drop {name}", name = block_name(slide, source_id)),
        TriggerEvent::KeyPress { key } => trf!("key {key}", key = key),
        TriggerEvent::Swipe { .. } => tr("swipe").into(),
        TriggerEvent::QuizPass { .. } => tr("pass").into(),
        TriggerEvent::QuizFail { .. } => tr("fail").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id(n: u32) -> String {
        format!("{n:08x}-0000-4000-8000-000000000000")
    }

    fn slide(n: u32) -> serde_json::Value {
        json!({ "id": id(n), "name": format!("s{n}"), "type": "content" })
    }

    fn with(mut s: serde_json::Value, extra: serde_json::Value) -> serde_json::Value {
        s.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        s
    }

    fn course(scenes: serde_json::Value, extra: serde_json::Value) -> Course {
        let base = json!({ "id": id(1), "metadata": { "title": { "en": "t" } }, "scenes": scenes });
        // `Course` decodes without the integrity checks, which these tests
        // want: a broken jump must be representable.
        Course::decode(with(base, extra)).unwrap()
    }

    fn pid(n: u32) -> Id {
        Id::try_from(id(n)).unwrap()
    }

    fn go_to(trigger: u32, button: u32, slide_id: u32) -> serde_json::Value {
        json!({ "id": id(trigger), "event": { "type": "click", "targetId": id(button) },
                "actions": [{ "type": "goToSlide", "slideId": id(slide_id) }] })
    }

    fn button(n: u32, name: &str) -> serde_json::Value {
        json!({ "id": id(n), "type": "button", "name": name, "position": { "x": 0, "y": 0 },
                "size": { "width": 10, "height": 10 }, "label": { "en": "Go" } })
    }

    #[test]
    fn flow_follows_document_order_across_scenes() {
        let c = course(
            json!([{ "id": id(10), "name": "a", "slides": [slide(11), slide(12)] },
                   { "id": id(20), "name": "b", "slides": [slide(21)] }]),
            json!({}),
        );
        let a = analyze(&c);
        let flow: Vec<_> = a.edges.iter().map(|e| (e.from.clone(), e.to.clone())).collect();
        assert_eq!(flow, [(pid(11), pid(12)), (pid(12), pid(21))]);
        assert!(a.edges.iter().all(|e| e.kind == EdgeKind::Flow));
        assert_eq!(a.start, Some(pid(11)));
        assert!(a.unreachable.is_empty());
    }

    #[test]
    fn trigger_jumps_are_labelled_with_their_event() {
        let s11 = with(slide(11), json!({ "blocks": [button(50, "Button 1")], "triggers": [go_to(60, 50, 21)] }));
        let c = course(json!([{ "id": id(10), "name": "a", "slides": [s11, slide(12)] },
                              { "id": id(20), "name": "b", "slides": [slide(21)] }]), json!({}));
        let jumps: Vec<_> = analyze(&c).edges.into_iter().filter(|e| e.kind == EdgeKind::Trigger).collect();
        assert_eq!(jumps.len(), 1);
        assert_eq!((jumps[0].from.clone(), jumps[0].to.clone()), (pid(11), pid(21)));
        assert_eq!(jumps[0].label, "click Button 1");
    }

    #[test]
    fn go_to_scene_lands_on_its_first_slide() {
        let s11 = with(slide(11), json!({ "triggers": [
            { "id": id(60), "event": { "type": "quizFail" }, "conditions": [
                { "variableId": id(90), "operator": "==", "value": true }],
              "actions": [{ "type": "goToScene", "sceneId": id(20) }] }] }));
        let c = course(json!([{ "id": id(10), "name": "a", "slides": [s11] },
                              { "id": id(20), "name": "b", "slides": [slide(21), slide(22)] }]), json!({}));
        let jump = analyze(&c).edges.into_iter().find(|e| e.kind == EdgeKind::Trigger).unwrap();
        assert_eq!(jump.to, pid(21));
        assert_eq!(jump.label, "fail (if)");
    }

    #[test]
    fn disabled_triggers_draw_nothing() {
        let mut t = go_to(60, 50, 21);
        t["enabled"] = json!(false);
        let s11 = with(slide(11), json!({ "blocks": [button(50, "B")], "triggers": [t] }));
        let c = course(json!([{ "id": id(10), "name": "a", "slides": [s11, slide(21)] }]), json!({}));
        assert!(analyze(&c).edges.iter().all(|e| e.kind == EdgeKind::Flow));
    }

    #[test]
    fn a_jump_to_nothing_warns_on_its_slide() {
        let s11 = with(slide(11), json!({ "blocks": [button(50, "B")], "triggers": [go_to(60, 50, 99)] }));
        let c = course(json!([{ "id": id(10), "name": "a", "slides": [s11, slide(12)] }]), json!({}));
        let a = analyze(&c);
        assert!(a.edges.iter().all(|e| e.kind == EdgeKind::Flow));
        let w = a.warnings(&pid(11));
        assert_eq!(w.len(), 1);
        assert!(w[0].contains("no longer exists"), "{w:?}");
        assert!(a.warnings(&pid(12)).is_empty());
    }

    #[test]
    fn button_targets_are_plain_strings_and_may_dangle() {
        let ok = json!({ "id": id(50), "type": "button", "name": "Skip", "position": { "x": 0, "y": 0 },
            "size": { "width": 10, "height": 10 }, "label": { "en": "Skip" },
            "action": { "type": "goToSlide", "target": id(12) } });
        let bad = json!({ "id": id(51), "type": "button", "position": { "x": 0, "y": 0 },
            "size": { "width": 10, "height": 10 }, "label": { "en": "Bad" },
            "action": { "type": "goToSlide", "target": "not an id" } });
        let s11 = with(slide(11), json!({ "blocks": [ok, bad] }));
        let c = course(json!([{ "id": id(10), "name": "a", "slides": [s11, slide(12)] }]), json!({}));
        let a = analyze(&c);
        let blocks: Vec<_> = a.edges.iter().filter(|e| e.kind == EdgeKind::Block).collect();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].label, "click Skip");
        assert_eq!(a.warnings(&pid(11)).len(), 1);
    }

    #[test]
    fn branching_paths_replace_document_order_and_orphans_are_unreachable() {
        let c = course(
            json!([{ "id": id(10), "name": "a", "slides": [slide(11), slide(12)] },
                   { "id": id(20), "name": "b", "slides": [slide(21)] },
                   { "id": id(30), "name": "c", "slides": [slide(31)] }]),
            json!({ "branchingPaths": [
                { "id": id(80), "name": "main", "isDefault": true,
                  "steps": [{ "sceneId": id(10) }, { "sceneId": id(20) }] }] }),
        );
        let a = analyze(&c);
        assert!(a.edges.iter().all(|e| e.kind == EdgeKind::Path && e.label == "main"));
        assert_eq!(a.edges.len(), 2);
        assert_eq!(a.unreachable, HashSet::from([pid(31)]));
        assert_eq!(a.warnings(&pid(31)).len(), 1);
    }

    #[test]
    fn a_jump_rescues_an_orphan() {
        let s11 = with(slide(11), json!({ "blocks": [button(50, "B")], "triggers": [go_to(60, 50, 31)] }));
        let c = course(
            json!([{ "id": id(10), "name": "a", "slides": [s11] }, { "id": id(30), "name": "c", "slides": [slide(31)] }]),
            json!({ "branchingPaths": [{ "id": id(80), "name": "main", "isDefault": true, "steps": [{ "sceneId": id(10) }] }] }),
        );
        assert!(analyze(&c).unreachable.is_empty());
    }

    #[test]
    fn free_navigation_menu_reaches_listed_slides() {
        let hidden = with(slide(31), json!({ "showInMenu": false }));
        let scenes = json!([{ "id": id(10), "name": "a", "slides": [slide(11)] }, { "id": id(30), "name": "c", "slides": [slide(32), hidden] }]);
        let paths = json!({ "id": id(80), "name": "main", "isDefault": true, "steps": [{ "sceneId": id(10) }] });
        let locked = course(scenes.clone(), json!({ "branchingPaths": [paths.clone()] }));
        assert_eq!(analyze(&locked).unreachable.len(), 2);
        let free = course(scenes, json!({ "branchingPaths": [paths], "navigation": { "mode": "free" } }));
        assert_eq!(analyze(&free).unreachable, HashSet::from([pid(31)]));
    }

    #[test]
    fn remediation_is_an_edge() {
        let quiz = json!({ "id": id(11), "name": "q", "type": "quiz", "question": {
            "id": id(70), "prompt": { "en": "?" }, "type": "true-false", "correctAnswer": true,
            "remediation": { "slideId": id(21) } } });
        let c = course(json!([{ "id": id(10), "name": "a", "slides": [quiz, slide(12)] },
                              { "id": id(20), "name": "b", "slides": [slide(21)] }]), json!({}));
        let r = analyze(&c).edges.into_iter().find(|e| e.kind == EdgeKind::Remediation).unwrap();
        assert_eq!((r.from, r.to), (pid(11), pid(21)));
    }

    #[test]
    fn event_labels_read_naturally() {
        let c = course(json!([{ "id": id(10), "name": "a", "slides": [with(slide(11), json!({ "blocks": [button(50, "Next")] }))] }]), json!({}));
        let s = c.slides().next().unwrap();
        assert_eq!(event_label(s, &TriggerEvent::SlideEnd), "slide ends");
        assert_eq!(event_label(s, &TriggerEvent::QuizPass { question_id: None }), "pass");
        assert_eq!(event_label(s, &TriggerEvent::TimelineReach { cue_point_id: None, time: Some(2500.0), layer_id: None }), "at 2.5s");
        assert_eq!(event_label(s, &TriggerEvent::Hover { target_id: pid(50) }), "hover Next");
        assert_eq!(event_label(s, &TriggerEvent::Click { target_id: pid(99) }), "click object");
    }
}
