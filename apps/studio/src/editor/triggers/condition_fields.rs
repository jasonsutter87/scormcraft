//! One condition row in the trigger editor: how it joins the ones before
//! it (and / or), the variable, the comparison and the value.

use dioxus::prelude::*;
use scormcraft_core::schema::{ComparisonOperator, Condition, LogicOperator, ScalarValue, Trigger, VariableType};
use scormcraft_core::Id;

use super::lookup::Lookup;
use super::model::comparisons_for;
use super::pick::{coerce, id_value, parse_id, variable_options, Opt, Select, ValueField};
use super::sentence::operator_symbol;
use crate::editor::Doc;

fn op_key(op: ComparisonOperator) -> &'static str {
    match op {
        ComparisonOperator::Eq => "eq",
        ComparisonOperator::Ne => "ne",
        ComparisonOperator::Gt => "gt",
        ComparisonOperator::Lt => "lt",
        ComparisonOperator::Ge => "ge",
        ComparisonOperator::Le => "le",
    }
}

fn op_label(op: ComparisonOperator) -> String {
    let words = match op {
        ComparisonOperator::Eq => "is equal to",
        ComparisonOperator::Ne => "is not equal to",
        ComparisonOperator::Gt => "is greater than",
        ComparisonOperator::Lt => "is less than",
        ComparisonOperator::Ge => "is at least",
        ComparisonOperator::Le => "is at most",
    };
    format!("{} {words}", operator_symbol(op))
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
    let variables = course.variables.clone();
    let join = match cond.logic_operator.unwrap_or(LogicOperator::And) {
        LogicOperator::And => "and",
        LogicOperator::Or => "or",
    };
    rsx! {
        div { class: "cond-row",
            if index > 0 {
                Select {
                    label: "Joined by",
                    value: join,
                    options: vec![Opt::new("and", "and"), Opt::new("or", "or")],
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
                label: "Variable",
                value: id_value(&cond.variable_id),
                options: variable_options(&l),
                on_change: {
                    let cond = cond.clone();
                    move |v: String| {
                        let Some(var) = parse_id(&v).and_then(|id| variables.iter().find(|x| x.id == id)) else { return };
                        let operator = if comparisons_for(var.kind).contains(&cond.operator) { cond.operator } else { ComparisonOperator::Eq };
                        set.call(Condition { variable_id: var.id.clone(), operator, value: coerce(&cond.value, var.kind), ..cond.clone() });
                    }
                },
            }
            if let Some(kind) = kind {
                {comparison_and_value(&cond, kind, set)}
            }
            button {
                r#type: "button",
                class: "studio-icon-button",
                title: "Remove this condition",
                "aria-label": "Remove this condition",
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

fn comparison_and_value(cond: &Condition, kind: VariableType, set: Callback<Condition>) -> Element {
    let options: Vec<Opt> = comparisons_for(kind).iter().map(|o| Opt::new(op_key(*o), op_label(*o))).collect();
    let (for_op, for_value) = (cond.clone(), cond.clone());
    rsx! {
        Select {
            label: "Comparison",
            value: op_key(cond.operator),
            options,
            on_change: move |v: String| {
                let op = comparisons_for(kind).iter().copied().find(|o| op_key(*o) == v).unwrap_or(ComparisonOperator::Eq);
                set.call(Condition { operator: op, ..for_op.clone() });
            },
        }
        ValueField {
            label: "Value",
            kind,
            value: cond.value.clone(),
            on_change: move |v: ScalarValue| set.call(Condition { value: v, ..for_value.clone() }),
        }
    }
}
