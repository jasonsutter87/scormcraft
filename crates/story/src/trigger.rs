//! Storyline triggers into SCORMCraft triggers.
//!
//! A Storyline trigger is `<trig>` holding a `<data>` element: an event
//! (`OnClick`, `OnStart` ...), an action (`jumpToSlide`, `adjustVar` ...)
//! with its arguments spread over child elements, and a list of conditions.
//! Those that SCORMCraft cannot express are dropped and counted in the notes.

use scormcraft_core::schema::{
    ComparisonOperator, Condition, LinkTarget, LogicOperator, ScalarValue, SetOperator, Trigger, TriggerAction, TriggerEvent,
};
use scormcraft_core::Id;
use roxmltree::Node;

use crate::ctx::{Owner, Pending, Scope, Shared};
use crate::shapes::state_name;
use crate::story::VarType;
use crate::xml::{attr, child, children, descendants, flag, guid, num};

/// Most characters of a web address quoted in a note.
const URL_IN_NOTE: usize = 60;

pub fn convert(sh: &mut Shared, sc: &Scope, p: &Pending) -> Option<Trigger> {
    let data = child(p.trig, "data")?;
    let event = event(sh, sc, &p.owner, data)?;
    let conditions = conditions(sh, p.trig)?;
    let actions = actions(sh, sc, &p.owner, data);
    if actions.is_empty() {
        return None;
    }
    Some(Trigger {
        id: Id::with_prefix("trigger"),
        name: attr(p.trig, "name").map(|n| n.chars().take(scormcraft_core::limits::MAX_NAME).collect()),
        event,
        conditions,
        actions,
        once: false,
        enabled: flag(data, "enabled").unwrap_or(true),
    })
}

fn event(sh: &mut Shared, sc: &Scope, owner: &Owner, data: Node) -> Option<TriggerEvent> {
    let name = data.attribute("event").unwrap_or_default();
    let ev = match (owner, name) {
        (Owner::Object(o), "OnClick") => TriggerEvent::Click { target_id: o.id.clone() },
        (Owner::Object(o), "OnMouseOver" | "OnMouseEnter" | "OnHover") => TriggerEvent::Hover { target_id: o.id.clone() },
        (Owner::Slide, "OnStart" | "OnEntersSlide") | (Owner::Object(_), "OnEntersSlide") => TriggerEvent::SlideStart,
        (Owner::Slide, "OnEnd") => TriggerEvent::TimelineEnd,
        (Owner::Object(o), "OnStart") if o.start_ms <= 0.0 => TriggerEvent::SlideStart,
        (Owner::Object(o), "OnStart") => TriggerEvent::TimelineReach { cue_point_id: None, time: Some(o.start_ms) },
        (Owner::Object(o), "OnEnd") if o.until_end || o.dur_ms <= 0.0 => TriggerEvent::TimelineEnd,
        (Owner::Object(o), "OnEnd") => TriggerEvent::TimelineReach { cue_point_id: None, time: Some(o.start_ms + o.dur_ms) },
        // "When the animation completes": a motion path is the one animation SCORMCraft knows.
        (_, "OnAnimationComplete") if animation_path(sc, data).is_some() => TriggerEvent::MotionComplete { path_id: animation_path(sc, data)? },
        (Owner::Slide, "OnClick" | "OnNextButtonClick" | "OnPrevButtonClick" | "OnPreviousButtonClick") => {
            sh.notes.count("triggers on the player's Next and Previous buttons were skipped (the slides play in order)");
            return None;
        }
        (Owner::Layer(_), _) => {
            sh.notes.count("triggers that run when a layer starts were skipped");
            return None;
        }
        (_, other) => {
            sh.notes.count(format!("triggers on the \"{other}\" event were skipped"));
            return None;
        }
    };
    Some(ev)
}

/// The motion path an "animation completes" trigger waits for.
fn animation_path(sc: &Scope, data: Node) -> Option<Id> {
    child(data, "other").and_then(|o| guid(o, "animationG")).and_then(|g| sc.paths.get(g)).cloned()
}

fn actions(sh: &mut Shared, sc: &Scope, owner: &Owner, data: Node) -> Vec<TriggerAction> {
    let action = data.attribute("action").unwrap_or_default();
    let sub = data.attribute("actSubType").unwrap_or_default();
    let intent = data.attribute("NavigationIntent").unwrap_or_default();
    match action {
        "jumpToSlide" => {
            if let Some(g) = child(data, "slide").and_then(|s| guid(s, "jumpG")) {
                return match sh.slides.get(g) {
                    Some(id) => vec![TriggerAction::GoToSlide { slide_id: id.clone() }],
                    None => {
                        sh.notes.count("jumps to a slide that is not in the file were skipped");
                        Vec::new()
                    }
                };
            }
            if sub == "prev" || intent == "Previous" {
                vec![TriggerAction::PrevSlide]
            } else {
                vec![TriggerAction::NextSlide]
            }
        }
        "showSubSlide" | "hideSubSlide" => {
            let target = child(data, "sldLayer").and_then(|l| guid(l, "showG").or_else(|| guid(l, "hideG")));
            let layer = match (target, owner) {
                (Some(g), _) => sc.layers.get(g).cloned(),
                (None, Owner::Object(o)) if sub == "me" => o.layer.clone(),
                (None, Owner::Layer(id)) if sub == "me" => Some(id.clone()),
                _ => None,
            };
            let Some(layer_id) = layer else {
                sh.notes.count("layer triggers with no layer to act on were skipped");
                return Vec::new();
            };
            vec![if action == "showSubSlide" { TriggerAction::ShowLayer { layer_id } } else { TriggerAction::HideLayer { layer_id } }]
        }
        "changeShapeState" => state_change(sh, sc, owner, data),
        "adjustVar" => set_variable(sh, data).into_iter().collect(),
        "jumpToFileUrl" | "jumpToUrl" => open_url(sh, data).into_iter().collect(),
        // Submitting on a question slide submits its answers.
        "SubmitQuizSL" | "submitInteraction" => vec![TriggerAction::SubmitResults],
        "exitProject" => vec![TriggerAction::ExitCourse],
        "Move" => match child(data, "other").and_then(|o| guid(o, "motionPathG")).and_then(|g| sc.paths.get(g)) {
            Some(path_id) => vec![TriggerAction::MoveAlongPath { path_id: path_id.clone() }],
            None => {
                sh.notes.count("moves along a path that is not on the slide were skipped");
                Vec::new()
            }
        },
        other => {
            sh.notes.count(format!("triggers with the \"{other}\" action were skipped"));
            Vec::new()
        }
    }
}

fn state_change(sh: &mut Shared, sc: &Scope, owner: &Owner, data: Node) -> Vec<TriggerAction> {
    let Some(shape) = child(data, "shape") else { return Vec::new() };
    if shape.attribute("setstateop").is_some_and(|op| op != "ass") {
        sh.notes.count("state changes other than \"set to\" were skipped");
        return Vec::new();
    }
    let Some(state) = attr(shape, "setStateName") else {
        sh.notes.count("state changes with no state were skipped");
        return Vec::new();
    };
    let state = state_name(state);
    // The object to change is `setStateG` ("change state of Button 2"), which
    // need not be the trigger's owner: a slide's "when the timeline ends,
    // set Button 2 to Normal" has no owner object at all.
    if let Some(g) = guid(shape, "setStateG") {
        return match sc.shapes.get(g) {
            Some(p) => set_state(sh, sc, p.id.clone(), &state).into_iter().collect(),
            None => {
                sh.notes.count("state changes to an object SCORMCraft doesn't have (such as the player's Next button) were skipped");
                Vec::new()
            }
        };
    }
    let mut targets: Vec<Id> = child(shape, "stateLst")
        .map(|l| children(l, "g").filter_map(|g| g.text()).filter_map(|g| sc.shapes.get(g.trim()).map(|p| p.id.clone())).collect())
        .unwrap_or_default();
    if targets.is_empty() {
        match owner {
            Owner::Object(o) => targets.push(o.id.clone()),
            _ => sh.notes.count("state changes with no object to change were skipped"),
        }
    }
    targets.into_iter().filter_map(|t| set_state(sh, sc, t, &state)).collect()
}

fn set_state(sh: &mut Shared, sc: &Scope, target: Id, state: &str) -> Option<TriggerAction> {
    let known = scormcraft_core::schema::BUILTIN_STATES.contains(&state) || sc.states.get(&target).is_some_and(|s| s.iter().any(|x| x == state));
    if !known {
        sh.notes.count("state changes to a state the object does not have were skipped");
        return None;
    }
    Some(TriggerAction::SetState { target_id: target, state: state.to_owned() })
}

fn set_variable(sh: &mut Shared, data: Node) -> Option<TriggerAction> {
    let other = child(data, "other")?;
    let Some((id, kind)) = guid(other, "varG").and_then(|g| sh.vars.get(g)).cloned() else {
        sh.notes.count("changes to Storyline's own variables were skipped");
        return None;
    };
    if flag(other, "useVar") == Some(true) {
        sh.notes.count("variables set from another variable were skipped");
        return None;
    }
    let operator = match other.attribute("op").unwrap_or("ass") {
        "ass" => SetOperator::Set,
        "add" => SetOperator::Add,
        "sub" => SetOperator::Subtract,
        "mul" => SetOperator::Multiply,
        "toggle" | "tog" => SetOperator::Toggle,
        op => {
            sh.notes.count(format!("variable changes with the \"{op}\" operation were skipped"));
            return None;
        }
    };
    let value = match kind {
        VarType::Number => ScalarValue::Number(num(other, "dblVal").unwrap_or(0.0)),
        VarType::Text => ScalarValue::String(other.attribute("varVal1").unwrap_or_default().to_owned()),
        VarType::Bool => ScalarValue::Bool(!other.attribute("boolVal").unwrap_or("True").eq_ignore_ascii_case("false")),
    };
    Some(TriggerAction::SetVariable { variable_id: id, value, operator })
}

fn open_url(sh: &mut Shared, data: Node) -> Option<TriggerAction> {
    let url = child(data, "other").and_then(|o| attr(o, "open"))?;
    if !url.starts_with("https://") || url.contains(char::is_whitespace) || url.len() > scormcraft_core::limits::MAX_URL {
        let shown: String = url.chars().take(URL_IN_NOTE).collect();
        sh.notes.count(format!("a link to {shown} was skipped (SCORMCraft opens https:// addresses only)"));
        return None;
    }
    Some(TriggerAction::OpenUrl { url: url.to_owned(), target: LinkTarget::Blank })
}

/// `None` when a condition cannot be expressed; the whole trigger is then dropped.
fn conditions(sh: &mut Shared, trig: Node) -> Option<Vec<Condition>> {
    let Some(list) = child(trig, "condLst") else { return Some(Vec::new()) };
    let mut out = Vec::new();
    for c in descendants(list, "trigCond") {
        let against_state = child(c, "shapeState").and_then(|s| guid(s, "shapeG")).is_some();
        if c.attribute("dataType") == Some("var") || guid(c, "varG2").is_some() || against_state {
            sh.notes.count("triggers whose condition compares two values or checks a state were skipped");
            return None;
        }
        let Some((id, kind)) = guid(c, "varG").and_then(|g| sh.vars.get(g)).cloned() else {
            sh.notes.count("triggers whose condition uses one of Storyline's own variables were skipped");
            return None;
        };
        let operator = match c.attribute("op").unwrap_or("eq") {
            "eq" => ComparisonOperator::Eq,
            "ne" | "neq" => ComparisonOperator::Ne,
            "gt" => ComparisonOperator::Gt,
            "lt" => ComparisonOperator::Lt,
            "gte" | "ge" => ComparisonOperator::Ge,
            "lte" | "le" => ComparisonOperator::Le,
            op => {
                sh.notes.count(format!("triggers with the \"{op}\" condition were skipped"));
                return None;
            }
        };
        let value = match kind {
            VarType::Number => ScalarValue::Number(num(c, "floatVal1").unwrap_or(0.0)),
            VarType::Text => ScalarValue::String(c.attribute("strVal1").unwrap_or_default().to_owned()),
            VarType::Bool => ScalarValue::Bool(c.attribute("boolVal").is_some_and(|b| b.eq_ignore_ascii_case("true"))),
        };
        let logic_operator = (!out.is_empty()).then(|| if c.attribute("andOr") == Some("or") { LogicOperator::Or } else { LogicOperator::And });
        out.push(Condition { variable_id: id, operator, value, logic_operator });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::Package;
    use crate::ctx::{Notes, Placed};
    use crate::media::{AssetSink, MediaFiles};
    use roxmltree::Document;
    use std::collections::HashMap;

    const SLIDE_G: &str = "slide-guid";
    const LAYER_G: &str = "layer-guid";
    const SHAPE_G: &str = "shape-guid";
    const VAR_G: &str = "var-guid";

    struct World {
        pkg: Package,
        files: MediaFiles,
    }

    fn world() -> World {
        World { pkg: Package::default(), files: MediaFiles::default() }
    }

    fn shared(w: &World) -> Shared<'_> {
        Shared {
            pkg: &w.pkg,
            files: &w.files,
            media: HashMap::new(),
            assets: AssetSink::default(),
            notes: Notes::default(),
            locale: scormcraft_core::LocaleKey::try_from("en").unwrap(),
            vars: HashMap::from([(VAR_G.to_owned(), (Id::with_prefix("var"), VarType::Number))]),
            slides: HashMap::from([(SLIDE_G.to_owned(), Id::with_prefix("slide"))]),
            backgrounds: HashMap::new(),
            pass_score: None,
            slide_names: HashMap::new(),
            slide_media: Vec::new(),
            stand_ins: HashMap::new(),
        }
    }

    fn placed(start: f64, dur: f64, until_end: bool, layer: Option<Id>) -> Placed {
        Placed { id: Id::with_prefix("button"), start_ms: start, dur_ms: dur, until_end, layer }
    }

    fn scope<'d>(object: &Placed, layer: &Id) -> Scope<'d> {
        let mut sc = Scope::default();
        sc.shapes.insert(SHAPE_G.into(), object.clone());
        sc.layers.insert(LAYER_G.into(), layer.clone());
        sc.states.insert(object.id.clone(), vec!["Down".into()]);
        sc
    }

    fn run(xml: &str, owner: Owner, w: &World) -> (Option<Trigger>, Vec<String>) {
        let object = match &owner {
            Owner::Object(o) => o.clone(),
            _ => placed(0.0, 0.0, true, None),
        };
        run_with(xml, owner, w, &object)
    }

    /// Run a trigger on a slide where `object` is the block with guid `SHAPE_G`.
    fn run_with(xml: &str, owner: Owner, w: &World, object: &Placed) -> (Option<Trigger>, Vec<String>) {
        let wrapped = format!("<trig name=\"t\">{xml}</trig>");
        let doc = Document::parse(&wrapped).unwrap();
        let mut sh = shared(w);
        let layer = Id::with_prefix("layer");
        let sc = scope(object, &layer);
        let pending = Pending { owner, trig: doc.root_element() };
        let t = convert(&mut sh, &sc, &pending);
        (t, sh.notes.finish())
    }

    fn data(event: &str, action: &str, sub: &str, body: &str) -> String {
        format!("<data enabled=\"true\" event=\"{event}\" action=\"{action}\" actSubType=\"{sub}\" NavigationIntent=\"Unspecified\">{body}</data><condLst/>")
    }

    #[test]
    fn a_click_jumps_to_a_slide_next_or_previous() {
        let w = world();
        let o = placed(0.0, 0.0, true, None);
        let body = format!("<slide jumpG=\"{SLIDE_G}\"/>");
        let (t, notes) = run(&data("OnClick", "jumpToSlide", "spec", &body), Owner::Object(o.clone()), &w);
        let t = t.unwrap();
        assert!(matches!(t.event, TriggerEvent::Click { ref target_id } if *target_id == o.id));
        assert!(matches!(t.actions[0], TriggerAction::GoToSlide { .. }));
        assert!(notes.is_empty());
        let (t, _) = run(&data("OnClick", "jumpToSlide", "prev", "<slide/>"), Owner::Object(o.clone()), &w);
        assert_eq!(t.unwrap().actions, [TriggerAction::PrevSlide]);
        let (t, _) = run(&data("OnClick", "jumpToSlide", "next", "<slide/>"), Owner::Object(o.clone()), &w);
        assert_eq!(t.unwrap().actions, [TriggerAction::NextSlide]);
        let (t, notes) = run(&data("OnClick", "jumpToSlide", "spec", "<slide jumpG=\"gone\"/>"), Owner::Object(o), &w);
        assert!(t.is_none() && notes.len() == 1);
    }

    #[test]
    fn layers_show_and_a_group_in_a_layer_hides_its_own() {
        let w = world();
        let layer = Id::with_prefix("layer");
        let o = placed(0.0, 0.0, true, Some(layer.clone()));
        let (t, _) = run(&data("OnClick", "showSubSlide", "spec", &format!("<sldLayer showG=\"{LAYER_G}\"/>")), Owner::Object(o.clone()), &w);
        assert!(matches!(t.unwrap().actions[0], TriggerAction::ShowLayer { .. }));
        let (t, _) = run(&data("OnClick", "hideSubSlide", "me", "<sldLayer/>"), Owner::Object(o), &w);
        assert_eq!(t.unwrap().actions, [TriggerAction::HideLayer { layer_id: layer }]);
        let (t, notes) = run(&data("OnClick", "hideSubSlide", "me", "<sldLayer/>"), Owner::Object(placed(0.0, 0.0, true, None)), &w);
        assert!(t.is_none() && notes.len() == 1);
    }

    #[test]
    fn state_changes_name_their_targets_or_mean_the_owner() {
        let w = world();
        let o = placed(0.0, 0.0, true, None);
        let named = format!("<shape setStateName=\"Disabled\" setstateop=\"ass\"><stateLst><g>{SHAPE_G}</g><g>other</g></stateLst></shape>");
        let (t, _) = run_with(&data("OnStart", "changeShapeState", "spec", &named), Owner::Slide, &w, &o);
        assert_eq!(t.as_ref().unwrap().event, TriggerEvent::SlideStart);
        assert_eq!(t.unwrap().actions, [TriggerAction::SetState { target_id: o.id.clone(), state: "disabled".into() }]);
        let own = "<shape setStateName=\"Down\" setstateop=\"ass\"><stateLst/></shape>";
        let (t, _) = run(&data("OnEntersSlide", "changeShapeState", "next", own), Owner::Object(o.clone()), &w);
        assert_eq!(t.unwrap().actions, [TriggerAction::SetState { target_id: o.id.clone(), state: "Down".into() }]);
        // `setStateG` names the object, whoever owns the trigger.
        let other = placed(0.0, 0.0, true, None);
        let by_g = format!("<shape setStateG=\"{SHAPE_G}\" setStateName=\"Normal\" setstateop=\"ass\"><stateLst/></shape>");
        let (t, _) = run_with(&data("OnEnd", "changeShapeState", "next", &by_g), Owner::Slide, &w, &other);
        assert_eq!(t.unwrap().actions, [TriggerAction::SetState { target_id: other.id.clone(), state: "normal".into() }]);
        let player = "<shape setStateG=\"not-on-the-slide\" setStateName=\"Disabled\" setstateop=\"ass\"><stateLst/></shape>";
        let (t, notes) = run(&data("OnEnd", "changeShapeState", "next", player), Owner::Slide, &w);
        assert!(t.is_none() && notes.len() == 1, "{notes:?}");
        let missing = "<shape setStateName=\"Glowing\" setstateop=\"ass\"><stateLst/></shape>";
        let (t, notes) = run(&data("OnClick", "changeShapeState", "next", missing), Owner::Object(o), &w);
        assert!(t.is_none() && notes.len() == 1);
    }

    #[test]
    fn variables_are_set_by_type_and_builtins_are_skipped() {
        let w = world();
        let o = placed(0.0, 0.0, true, None);
        let body = format!("<other varG=\"{VAR_G}\" op=\"add\" dblVal=\"2\" useVar=\"false\"/>");
        let (t, _) = run(&data("OnClick", "adjustVar", "next", &body), Owner::Object(o.clone()), &w);
        match &t.unwrap().actions[0] {
            TriggerAction::SetVariable { value, operator, .. } => assert_eq!((value, operator), (&ScalarValue::Number(2.0), &SetOperator::Add)),
            other => panic!("{other:?}"),
        }
        let (t, notes) = run(&data("OnClick", "adjustVar", "next", "<other varG=\"builtin\" op=\"ass\"/>"), Owner::Object(o.clone()), &w);
        assert!(t.is_none() && notes.len() == 1);
        let bad_op = format!("<other varG=\"{VAR_G}\" op=\"pow\"/>");
        assert!(run(&data("OnClick", "adjustVar", "next", &bad_op), Owner::Object(o), &w).0.is_none());
    }

    #[test]
    fn links_open_only_https() {
        let w = world();
        let o = placed(0.0, 0.0, true, None);
        let (t, _) = run(&data("OnClick", "jumpToFileUrl", "next", "<other open=\"https://example.com/a\"/>"), Owner::Object(o.clone()), &w);
        assert_eq!(t.unwrap().actions, [TriggerAction::OpenUrl { url: "https://example.com/a".into(), target: LinkTarget::Blank }]);
        let (t, notes) = run(&data("OnClick", "jumpToFileUrl", "next", "<other open=\"http://example.com/a\"/>"), Owner::Object(o), &w);
        assert!(t.is_none());
        assert!(notes[0].contains("http://example.com/a"), "{notes:?}");
    }

    #[test]
    fn timeline_events_follow_the_object() {
        let w = world();
        let ev = |owner: Owner, name: &str| {
            let body = format!("<shape setStateName=\"Normal\" setstateop=\"ass\"><stateLst><g>{SHAPE_G}</g></stateLst></shape>");
            let (t, _) = run(&data(name, "changeShapeState", "next", &body), owner, &w);
            t.map(|t| t.event)
        };
        let later = placed(2000.0, 3000.0, false, None);
        assert_eq!(ev(Owner::Object(later.clone()), "OnStart"), Some(TriggerEvent::TimelineReach { cue_point_id: None, time: Some(2000.0) }));
        assert_eq!(ev(Owner::Object(later), "OnEnd"), Some(TriggerEvent::TimelineReach { cue_point_id: None, time: Some(5000.0) }));
        assert_eq!(ev(Owner::Object(placed(0.0, 0.0, true, None)), "OnStart"), Some(TriggerEvent::SlideStart));
        assert_eq!(ev(Owner::Object(placed(1.0, 2.0, true, None)), "OnEnd"), Some(TriggerEvent::TimelineEnd));
        assert_eq!(ev(Owner::Slide, "OnEnd"), Some(TriggerEvent::TimelineEnd));
        assert_eq!(ev(Owner::Slide, "OnNextButtonClick"), None);
        assert_eq!(ev(Owner::Slide, "OnClick"), None);
        assert_eq!(ev(Owner::Layer(Id::new()), "OnStart"), None);
    }

    #[test]
    fn conditions_compare_a_variable_to_a_value() {
        let w = world();
        let ok = format!(
            "<data event=\"OnStart\" action=\"SubmitQuizSL\"/><condLst>\
             <trigCond op=\"gte\" dataType=\"num\" floatVal1=\"3\" varG=\"{VAR_G}\" varG2=\"00000000-0000-0000-0000-000000000000\" andOr=\"and\"><shapeState shapeG=\"00000000-0000-0000-0000-000000000000\"/></trigCond>\
             <trigCond op=\"lt\" dataType=\"num\" floatVal1=\"9\" varG=\"{VAR_G}\" andOr=\"or\"/></condLst>"
        );
        let (t, _) = run(&ok, Owner::Slide, &w);
        let t = t.unwrap();
        assert_eq!(t.actions, [TriggerAction::SubmitResults]);
        assert_eq!(t.conditions.len(), 2);
        assert_eq!((t.conditions[0].operator, t.conditions[0].logic_operator), (ComparisonOperator::Ge, None));
        assert_eq!((t.conditions[1].operator, t.conditions[1].logic_operator), (ComparisonOperator::Lt, Some(LogicOperator::Or)));

        let two_vars = format!("<data event=\"OnStart\" action=\"SubmitQuizSL\"/><condLst><trigCond op=\"gte\" dataType=\"var\" varG=\"{VAR_G}\" varG2=\"{VAR_G}\"/></condLst>");
        let (t, notes) = run(&two_vars, Owner::Slide, &w);
        assert!(t.is_none() && notes.len() == 1);
    }

    #[test]
    fn what_scormcraft_cannot_do_is_counted() {
        let w = world();
        let o = placed(0.0, 0.0, true, None);
        let (t, notes) = run(&data("OnClick", "teleport", "spec", ""), Owner::Object(o.clone()), &w);
        assert!(t.is_none() && notes.len() == 1);
        let (t, _) = run(&data("OnClick", "exitProject", "spec", ""), Owner::Object(o.clone()), &w);
        assert_eq!(t.unwrap().actions, [TriggerAction::ExitCourse]);
    }
}
