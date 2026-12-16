//! The condition rows in the trigger editor. A variable condition: how it
//! joins the ones before it (and / or), the variable, the comparison, and the
//! value or other variable to compare with. An object-state condition: the
//! object, is or is not, and the state.

use dioxus::prelude::*;
use scormcraft_core::schema::{ComparisonOperator, Condition, LogicOperator, ScalarValue, StateCondition, Trigger, VariableType};
use scormcraft_core::Id;

use super::lookup::Lookup;
use super::action_fields::state_options;
use super::model::{comparable_variables, comparisons_for, with_tested_variable};
use super::pick::{block_options, id_value, parse_id, variable_options, Opt, Select, ValueField};
use crate::editor::Doc;
use crate::i18n::tr;

pub fn op_key(op: ComparisonOperator) -> &'static str {
    match op {
        ComparisonOperator::Eq => "eq",
        ComparisonOperator::Ne => "ne",
        ComparisonOperator::Gt => "gt",
        ComparisonOperator::Lt => "lt",
        ComparisonOperator::Ge => "ge",
        ComparisonOperator::Le => "le",
    }
}

pub fn op_label(op: ComparisonOperator) -> String {
    match op {
        ComparisonOperator::Eq => tr("= is equal to"),
        ComparisonOperator::Ne => tr("≠ is not equal to"),
        ComparisonOperator::Gt => tr("> is greater than"),
        ComparisonOperator::Lt => tr("< is less than"),
        ComparisonOperator::Ge => tr("≥ is at least"),
        ComparisonOperator::Le => tr("≤ is at most"),
    }
    .to_owned()
}

/// The condition at `index` of the trigger being edited.
#[component]
pub fn ConditionRow(trigger: Signal<Trigger>, index: usize, slide: Id) -> Element {
    let doc = use_context::<Doc>();
    let set = use_callback(move |c: Condition| {
        if let Some(slot) = trigger.write().conditions.get_mut(index) {
            *slot = c;
        }
    });
    let course = doc.course.read().clone();
    let (Some(cond), Some(current)) = (trigger.read().conditions.get(index).cloned(), course.find_slide(&slide)) else {
        return rsx! {};
    };
    let l = Lookup::new(&course, current);
    let kind = l.variable(&cond.variable_id).map(|v| v.kind);
    let join = match cond.logic_operator.unwrap_or(LogicOperator::And) {
        LogicOperator::And => "and",
        LogicOperator::Or => "or",
    };
    rsx! {
        div { class: "cond-row",
            if index > 0 {
                Select {
                    label: tr("Joined by"),
                    value: join,
                    options: vec![Opt::new("and", tr("and")), Opt::new("or", tr("or"))],
                    on_change: {
                        let cond = cond.clone();
                        move |v: String| {
                            let logic = if v == "or" { LogicOperator::Or } else { LogicOperator::And };
                            set.call(Condition { logic_operator: Some(logic), ..cond.clone() });
                        }
                    },
                }
            }
            Select {
                label: tr("Variable"),
                value: id_value(&cond.variable_id),
                options: variable_options(&l),
                on_change: {
                    let (cond, slide) = (cond.clone(), slide.clone());
                    move |v: String| {
                        let course = doc.course.peek().clone();
                        let Some(current) = course.find_slide(&slide) else { return };
                        let l = Lookup::new(&course, current);
                        let Some(var) = parse_id(&v).and_then(|id| l.variable(&id)) else { return };
                        set.call(with_tested_variable(&cond, var, &l));
                    }
                },
            }
            if let Some(kind) = kind {
                {comparison_and_value(&cond, kind, &l, set)}
            }
            button {
                r#type: "button",
                class: "studio-icon-button",
                title: tr("Remove this condition"),
                "aria-label": tr("Remove this condition"),
                onclick: move |_| {
                    let mut t = trigger.write();
                    if index < t.conditions.len() {
                        t.conditions.remove(index);
                    }
                },
                "✕"
            }
        }
    }
}

/// The "compare with" choice that isn't another variable.
const A_VALUE: &str = "value";

fn comparison_and_value(cond: &Condition, kind: VariableType, l: &Lookup, set: Callback<Condition>) -> Element {
    let mut with = vec![Opt::new(A_VALUE, tr("A value"))];
    with.extend(comparable_variables(l, &cond.variable_id).into_iter().map(|v| Opt::new(&v.id, v.name.clone()).in_group(tr("Another variable"))));
    let other = cond.compare_variable_id.as_ref().map(id_value);
    let for_other = cond.clone();
    let options: Vec<Opt> = comparisons_for(kind).iter().map(|o| Opt::new(op_key(*o), op_label(*o))).collect();
    let (for_op, for_value) = (cond.clone(), cond.clone());
    rsx! {
        Select {
            label: tr("Comparison"),
            value: op_key(cond.operator),
            options,
            on_change: move |v: String| {
                let op = comparisons_for(kind).iter().copied().find(|o| op_key(*o) == v).unwrap_or(ComparisonOperator::Eq);
                set.call(Condition { operator: op, ..for_op.clone() });
            },
        }
        // Nothing to choose between until there is a second variable of this type.
        if with.len() > 1 || other.is_some() {
            Select {
                label: tr("Compare with"),
                value: other.clone().unwrap_or_else(|| A_VALUE.to_owned()),
                options: with,
                on_change: move |v: String| set.call(Condition { compare_variable_id: parse_id(&v), ..for_other.clone() }),
            }
        }
        if other.is_none() {
            ValueField {
                label: tr("Value"),
                kind,
                value: cond.value.clone(),
                on_change: move |v: ScalarValue| set.call(Condition { value: v, ..for_value.clone() }),
            }
        }
    }
}

/// The object-state condition at `index` of the trigger being edited.
#[component]
pub fn StateConditionRow(trigger: Signal<Trigger>, index: usize, slide: Id) -> Element {
    let doc = use_context::<Doc>();
    let set = use_callback(move |c: StateCondition| {
        if let Some(slot) = trigger.write().state_conditions.get_mut(index) {
            *slot = c;
        }
    });
    let course = doc.course.read().clone();
    let (Some(cond), Some(current)) = (trigger.read().state_conditions.get(index).cloned(), course.find_slide(&slide)) else {
        return rsx! {};
    };
    let l = Lookup::new(&course, current);
    let (for_object, for_negate, for_state) = (cond.clone(), cond.clone(), cond.clone());
    rsx! {
        div { class: "cond-row",
            Select {
                label: tr("Object"),
                value: id_value(&cond.target_id),
                options: block_options(&l),
                on_change: move |v: String| if let Some(id) = parse_id(&v) {
                    set.call(StateCondition { target_id: id, ..for_object.clone() })
                },
            }
            Select {
                label: tr("Comparison"),
                value: if cond.negate { "not" } else { "is" },
                options: vec![Opt::new("is", tr("is in state")), Opt::new("not", tr("is not in state"))],
                on_change: move |v: String| set.call(StateCondition { negate: v == "not", ..for_negate.clone() }),
            }
            Select {
                label: tr("State"),
                value: cond.state.clone(),
                options: state_options(&l, &cond.target_id),
                on_change: move |v: String| set.call(StateCondition { state: v, ..for_state.clone() }),
            }
            button {
                r#type: "button",
                class: "studio-icon-button",
                title: tr("Remove this condition"),
                "aria-label": tr("Remove this condition"),
                onclick: move |_| {
                    let mut t = trigger.write();
                    if index < t.state_conditions.len() {
                        t.state_conditions.remove(index);
                    }
                },
                "✕"
            }
        }
    }
}
