//! Where a course variable is used, and what deleting one takes with it.
//! Triggers, bound sliders and dials, and slide completion rules refer to a
//! variable by id, so renaming is free; deleting needs the references
//! cleaned up or the course would no longer validate.

use scormcraft_core::schema::{
    Block, BlockKind, Course, CourseCompletionRule, LearnerVariable, ScoreVariable, Slide, SlideCompletionRule, Trigger, TriggerAction, TriggerEvent, Variable, VariableType,
};
use scormcraft_core::Id;
use scormcraft_edit::Op;

use crate::i18n::tr;
use crate::trf;

/// The longest variable name the editor accepts.
pub const MAX_VARIABLE_NAME: usize = 64;

/// Why `name` can't be a variable's name, if it can't. A name is a plain
/// identifier (letters, digits and underscores, not starting with a digit)
/// that no other variable has, ignoring case.
pub fn check_name(variables: &[Variable], name: &str, own_id: Option<&Id>) -> Result<(), String> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else { return Err(tr("Give the variable a name.").into()) };
    if name.chars().count() > MAX_VARIABLE_NAME {
        return Err(trf!("Use at most {max} characters.", max = MAX_VARIABLE_NAME));
    }
    if !(first.is_ascii_alphabetic() || first == '_') {
        return Err(tr("Start with a letter or an underscore.").into());
    }
    if let Some(bad) = name.chars().find(|c| !(c.is_ascii_alphanumeric() || *c == '_')) {
        return Err(if bad == ' ' {
            tr("Use only letters, digits and underscores, not spaces.").into()
        } else {
            trf!("Use only letters, digits and underscores, not “{bad}”.", bad = bad)
        });
    }
    let clash = variables.iter().any(|v| Some(&v.id) != own_id && v.name.eq_ignore_ascii_case(name));
    if clash {
        return Err(trf!("There is already a variable called “{name}”.", name = name));
    }
    Ok(())
}

/// A name not yet taken: `variable1`, `variable2`, …
pub fn next_name(variables: &[Variable]) -> String {
    (1..)
        .map(|n| format!("variable{n}"))
        .find(|name| check_name(variables, name, None).is_ok())
        .expect("an unused name exists")
}

/// A new variable of `kind` at its natural default.
pub fn new_variable(variables: &[Variable], kind: VariableType) -> Variable {
    Variable {
        id: Id::new(),
        name: next_name(variables),
        kind,
        default_value: default_for(kind),
        scope: Default::default(),
        system: false,
    }
}

/// The quiz score variables the course doesn't have yet, ready to add.
pub fn missing_score_variables(variables: &[Variable]) -> Vec<Variable> {
    ScoreVariable::ALL
        .into_iter()
        .filter(|s| !variables.iter().any(|v| v.score() == Some(*s)))
        .map(|s| Variable {
            id: Id::new(),
            name: format!("Quiz.{}", s.suffix()),
            kind: VariableType::Number,
            default_value: default_for(VariableType::Number),
            scope: Default::default(),
            system: true,
        })
        .collect()
}

/// The learner's names the course doesn't have yet, ready to add. `unnamed` is
/// what they are when the LMS doesn't tell.
pub fn missing_learner_variables(variables: &[Variable], unnamed: &str) -> Vec<Variable> {
    LearnerVariable::ALL
        .into_iter()
        .filter(|l| !variables.iter().any(|v| v.name.eq_ignore_ascii_case(l.name())))
        .map(|l| Variable {
            id: Id::new(),
            name: l.name().to_owned(),
            kind: VariableType::String,
            default_value: scormcraft_core::schema::ScalarValue::String(unnamed.to_owned()),
            scope: Default::default(),
            system: true,
        })
        .collect()
}

pub fn default_for(kind: VariableType) -> scormcraft_core::schema::ScalarValue {
    use scormcraft_core::schema::ScalarValue;
    match kind {
        VariableType::Number => ScalarValue::Number(0.0),
        VariableType::Boolean => ScalarValue::Bool(false),
        VariableType::String => ScalarValue::String(String::new()),
    }
}

/// How many places use a variable.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    /// Triggers that read it, set it or fire when it changes.
    pub triggers: usize,
    /// Individual conditions across those triggers.
    pub conditions: usize,
    /// Sliders and dials bound to it.
    pub controls: usize,
    /// Completion rules that test it, the slides' and the course's.
    pub completion: usize,
}

impl Usage {
    pub fn is_unused(&self) -> bool {
        *self == Usage::default()
    }

    /// "3 triggers, 1 slider" for a warning; empty when unused.
    pub fn describe(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        match self.triggers {
            0 => {}
            1 => parts.push(tr("1 trigger").into()),
            n => parts.push(trf!("{count} triggers", count = n)),
        }
        match self.conditions {
            0 => {}
            1 => parts.push(tr("1 condition").into()),
            n => parts.push(trf!("{count} conditions", count = n)),
        }
        match self.controls {
            0 => {}
            1 => parts.push(tr("1 slider or dial").into()),
            n => parts.push(trf!("{count} sliders or dials", count = n)),
        }
        match self.completion {
            0 => {}
            1 => parts.push(tr("1 completion rule").into()),
            n => parts.push(trf!("{count} completion rules", count = n)),
        }
        parts.join(", ")
    }
}

fn uses_var(c: &scormcraft_core::schema::Condition, var: &Id) -> bool {
    &c.variable_id == var || c.compare_variable_id.as_ref() == Some(var)
}

fn trigger_uses(t: &Trigger, var: &Id) -> bool {
    matches!(&t.event, TriggerEvent::VariableChange { variable_id } if variable_id == var)
        || t.conditions.iter().any(|c| uses_var(c, var))
        || t.actions.iter().any(|a| matches!(a, TriggerAction::SetVariable { variable_id, .. } if variable_id == var))
}

fn bound_to(b: &Block, var: &Id) -> bool {
    matches!(&b.kind, BlockKind::Slider { variable_id: Some(v), .. } | BlockKind::Dial { variable_id: Some(v), .. } if v == var)
}

fn completion_tests(s: &Slide, var: &Id) -> bool {
    matches!(&s.base.completion_rule, Some(SlideCompletionRule::VariableEquals { variable_id, .. }) if variable_id == var)
}

/// How many of the course's own completion rules test a variable.
fn course_rules_on(course: &Course, var: &Id) -> usize {
    let rules = course.completion.iter().flat_map(|c| &c.course_rules);
    rules.filter(|r| matches!(r, CourseCompletionRule::Custom { variable_id, .. } if variable_id == var)).count()
}

pub fn usage_of(course: &Course, var: &Id) -> Usage {
    let mut u = Usage::default();
    for (_, _, here) in places_of(course, var) {
        u.triggers += here.triggers;
        u.conditions += here.conditions;
        u.controls += here.controls;
        u.completion += here.completion;
    }
    u.completion += course_rules_on(course, var);
    u
}

/// Each slide that uses `var`, in course order: its id, "Slide 4: Quiz",
/// and what on it uses the variable.
pub fn places_of(course: &Course, var: &Id) -> Vec<(Id, String, Usage)> {
    let mut out = Vec::new();
    for (i, slide) in course.slides().enumerate() {
        let mut u = Usage::default();
        for t in &slide.base.triggers {
            if trigger_uses(t, var) {
                u.triggers += 1;
                u.conditions += t.conditions.iter().filter(|c| uses_var(c, var)).count();
            }
        }
        u.controls += slide.all_blocks().into_iter().filter(|b| bound_to(b, var)).count();
        u.completion += usize::from(completion_tests(slide, var));
        if !u.is_unused() {
            out.push((slide.id().clone(), trf!("Slide {n}: {name}", n = i + 1, name = slide.base.name), u));
        }
    }
    out
}

/// A slide with every use of `var` taken out, or `None` if it had none.
/// Conditions and set-actions on it are dropped; a trigger left with no
/// action, or fired by the variable, goes too.
pub fn slide_without(slide: &Slide, var: &Id) -> Option<Slide> {
    let touched = slide.base.triggers.iter().any(|t| trigger_uses(t, var)) || completion_tests(slide, var);
    if !touched {
        return None;
    }
    let mut s = slide.clone();
    s.base.triggers.retain_mut(|t| {
        if matches!(&t.event, TriggerEvent::VariableChange { variable_id } if variable_id == var) {
            return false;
        }
        t.conditions.retain(|c| !uses_var(c, var));
        t.actions.retain(|a| !matches!(a, TriggerAction::SetVariable { variable_id, .. } if variable_id == var));
        !t.actions.is_empty()
    });
    if completion_tests(&s, var) {
        s.base.completion_rule = None;
    }
    Some(s)
}

/// The ops that delete variable `var`, with every use cleaned up first.
/// Apply them as one batch so a single undo brings it all back.
pub fn delete_ops(course: &Course, var: &Id) -> Vec<Op> {
    let mut ops = Vec::new();
    for slide in course.slides() {
        if let Some(clean) = slide_without(slide, var) {
            ops.push(Op::ReplaceSlide { slide: clean });
        }
        for b in slide.all_blocks().into_iter().filter(|b| bound_to(b, var)) {
            let mut unbound = b.clone();
            if let BlockKind::Slider { variable_id, .. } | BlockKind::Dial { variable_id, .. } = &mut unbound.kind {
                *variable_id = None;
            }
            ops.push(Op::ReplaceBlock { block: unbound });
        }
    }
    if course_rules_on(course, var) > 0 {
        let mut completion = course.completion.clone().unwrap_or_default();
        completion.course_rules.retain(|r| !matches!(r, CourseCompletionRule::Custom { variable_id, .. } if variable_id == var));
        // Back to the default: with no rules left nothing could complete it.
        let completion = (!completion.course_rules.is_empty()).then_some(completion);
        ops.push(Op::SetCompletion { completion });
    }
    let rest: Vec<Variable> = course.variables.iter().filter(|v| &v.id != var).cloned().collect();
    ops.push(Op::SetVariables { variables: rest });
    ops
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::triggers::lookup::fixture::{course, id};
    use scormcraft_core::schema::{ComparisonOperator, Condition, ScalarValue, SetOperator};
    use scormcraft_core::Validate;
    use scormcraft_edit::History;

    fn with_logic() -> Course {
        let mut c = course();
        let slide = &mut c.scenes[0].slides[0];
        let set = |v: u32| TriggerAction::SetVariable { variable_id: id(v), value: ScalarValue::Number(1.0), operator: SetOperator::Add };
        let cond = |v: u32| Condition {
            variable_id: id(v),
            operator: ComparisonOperator::Ge,
            value: ScalarValue::Number(1.0),
            logic_operator: None,
            compare_variable_id: None,
        };
        let mk = |n: u32, event, conditions, actions| Trigger { id: id(n), name: None, event, conditions, state_conditions: vec![], actions, once: false, enabled: true };
        slide.base.triggers = vec![
            // Sets and tests score.
            mk(100, TriggerEvent::Click { target_id: id(4) }, vec![cond(50)], vec![set(50), TriggerAction::NextSlide]),
            // Only sets score: empties out when score goes.
            mk(101, TriggerEvent::Click { target_id: id(9) }, vec![], vec![set(50)]),
            // Fires on score changing.
            mk(102, TriggerEvent::VariableChange { variable_id: id(50) }, vec![], vec![TriggerAction::NextSlide]),
            // Doesn't touch score.
            mk(103, TriggerEvent::SlideStart, vec![cond(51)], vec![set(51)]),
        ];
        slide.base.completion_rule = Some(SlideCompletionRule::VariableEquals { variable_id: id(50), value: ScalarValue::Number(3.0) });
        c.check().expect("fixture stays valid");
        c
    }

    #[test]
    fn names_must_be_identifiers_and_unique() {
        let c = course();
        let vars = &c.variables;
        assert_eq!(check_name(vars, "total_2", None), Ok(()));
        assert_eq!(check_name(vars, "_x", None), Ok(()));
        assert!(check_name(vars, "", None).is_err());
        assert!(check_name(vars, "2fast", None).unwrap_err().contains("Start with"));
        assert!(check_name(vars, "my score", None).unwrap_err().contains("spaces"));
        assert!(check_name(vars, "a-b", None).unwrap_err().contains("“-”"));
        assert!(check_name(vars, &"a".repeat(65), None).is_err());
        assert!(check_name(vars, "Score", None).unwrap_err().contains("already"));
        // Keeping its own name is not a clash.
        assert_eq!(check_name(vars, "score", Some(&id(50))), Ok(()));
    }

    #[test]
    fn new_variables_get_unused_names() {
        let mut c = course();
        assert_eq!(next_name(&c.variables), "variable1");
        c.variables.push(new_variable(&c.variables, VariableType::Boolean));
        assert_eq!(c.variables.last().unwrap().name, "variable1");
        assert_eq!(next_name(&c.variables), "variable2");
        assert!(c.variables.last().unwrap().default_value == ScalarValue::Bool(false));
    }

    #[test]
    fn usage_counts_each_kind_of_use() {
        let c = with_logic();
        let u = usage_of(&c, &id(50));
        assert_eq!(u, Usage { triggers: 3, conditions: 1, controls: 0, completion: 1 });
        assert_eq!(u.describe(), "3 triggers, 1 condition, 1 completion rule");
        assert_eq!(usage_of(&c, &id(51)).triggers, 1);
        assert!(usage_of(&course(), &id(50)).is_unused());
        assert_eq!(Usage::default().describe(), "");
    }

    #[test]
    fn a_course_rule_is_a_use_and_goes_with_its_variable() {
        use scormcraft_core::schema::CompletionConfig;
        let mut c = course();
        let rule = CourseCompletionRule::Custom { variable_id: id(50), operator: ComparisonOperator::Ge, value: ScalarValue::Number(1.0) };
        c.completion = Some(CompletionConfig { course_rules: vec![rule, CourseCompletionRule::AllSlides], ..Default::default() });
        assert_eq!(usage_of(&c, &id(50)).completion, 1);
        for op in delete_ops(&c, &id(50)) {
            scormcraft_edit::apply(&mut c, op).unwrap();
        }
        assert_eq!(c.completion.as_ref().unwrap().course_rules, [CourseCompletionRule::AllSlides]);
        c.check().unwrap();
    }

    #[test]
    fn places_name_each_slide_that_uses_it() {
        let c = with_logic();
        let places = places_of(&c, &id(50));
        assert_eq!(places.len(), 1);
        let (slide, label, here) = &places[0];
        assert_eq!(slide, c.scenes[0].slides[0].id());
        assert_eq!(label, &format!("Slide 1: {}", c.scenes[0].slides[0].base.name));
        assert_eq!(*here, usage_of(&c, &id(50)));
        assert!(places_of(&course(), &id(50)).is_empty());
    }

    #[test]
    fn deleting_cleans_up_and_undoes_in_one_step() {
        let mut c = with_logic();
        let before = c.clone();
        let ops = delete_ops(&c, &id(50));
        let mut history = History::default();
        history.apply(&mut c, Op::Batch { ops }, None).expect("batch applies");

        assert!(c.variables.iter().all(|v| v.id != id(50)));
        c.check().expect("the course still validates");
        let slide = c.find_slide(&id(3)).unwrap();
        let kept: Vec<_> = slide.base.triggers.iter().map(|t| t.id.clone()).collect();
        // 100 loses its condition and set but keeps next-slide; 101 and 102 go.
        assert_eq!(kept, vec![id(100), id(103)]);
        assert!(slide.base.triggers[0].conditions.is_empty());
        assert_eq!(slide.base.triggers[0].actions, vec![TriggerAction::NextSlide]);
        assert!(slide.base.completion_rule.is_none());
        assert!(usage_of(&c, &id(50)).is_unused());

        assert!(history.undo(&mut c).expect("undo applies"));
        assert_eq!(c, before);
    }

    #[test]
    fn unused_variable_deletes_without_touching_slides() {
        let c = course();
        let ops = delete_ops(&c, &id(51));
        assert_eq!(ops.len(), 1);
        assert!(matches!(&ops[0], Op::SetVariables { variables } if variables.len() == 1));
    }

    #[test]
    fn bound_sliders_are_unbound() {
        let mut c = course();
        let slider: Block = serde_json::from_value(serde_json::json!({
            "id": id(60), "type": "slider", "variableId": id(50),
            "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 40 }
        }))
        .unwrap();
        c.scenes[0].slides[0].base.blocks.push(slider);
        c.check().unwrap();
        assert_eq!(usage_of(&c, &id(50)).controls, 1);
        let mut history = History::default();
        let ops = delete_ops(&c, &id(50));
        history.apply(&mut c, Op::Batch { ops }, None).unwrap();
        c.check().expect("slider no longer points at the deleted variable");
    }
}
