//! What completes the course: a list of rules, all or any of which must
//! hold, with a warning on one that can't be met and on a course that could
//! never be completed or is complete as soon as it opens.

use dioxus::prelude::*;
use scormcraft_core::schema::{
    ComparisonOperator, CompletionConfig, Course, CourseCompletionRule, RuleCombinator, ScalarValue, VariableType,
};
use scormcraft_edit::Op;
use scormcraft_player::completion::{blocker, outlook, Blocker, Outlook};

use super::super::triggers::{comparisons_for, default_for, op_key, op_label, Opt, Select, ValueField};
use super::super::Doc;
use super::fields::NumberField;
use crate::i18n::{mark, tr};
use crate::trf;

/// As many as the format takes.
const MAX_RULES: usize = 20;
/// Slides named in a warning before "and more".
const NAMED_SLIDES: usize = 5;

const KINDS: [(&str, &str); 5] = [
    ("all", mark("Every slide is finished")),
    ("slides", mark("A number of slides are viewed")),
    ("percent", mark("A share of the slides is viewed")),
    ("score", mark("The quiz score reaches a minimum")),
    ("variable", mark("A variable has a value")),
];

fn kind_of(rule: &CourseCompletionRule) -> &'static str {
    match rule {
        CourseCompletionRule::AllSlides => "all",
        CourseCompletionRule::SlidesVisited { .. } => "slides",
        CourseCompletionRule::PercentViewed { .. } => "percent",
        CourseCompletionRule::ScoreAtLeast { .. } => "score",
        CourseCompletionRule::Custom { .. } => "variable",
    }
}

/// A new rule of `kind`, starting from what fits the course. `None` for a
/// variable rule in a course without variables.
fn new_rule(kind: &str, course: &Course) -> Option<CourseCompletionRule> {
    Some(match kind {
        "all" => CourseCompletionRule::AllSlides,
        "slides" => CourseCompletionRule::SlidesVisited { minimum: course.slides().count().max(1) as u32 },
        "percent" => CourseCompletionRule::PercentViewed { minimum: 80.0 },
        "score" => CourseCompletionRule::ScoreAtLeast { minimum: course.scoring.passing_score },
        "variable" => {
            let v = course.variables.first()?;
            variable_rule(v.id.clone(), v.kind)
        }
        _ => return None,
    })
}

/// "Is true", "is at least 1" or "is this text": what is most often meant.
fn variable_rule(variable_id: scormcraft_core::Id, kind: VariableType) -> CourseCompletionRule {
    let (operator, value) = match kind {
        VariableType::Boolean => (ComparisonOperator::Eq, ScalarValue::Bool(true)),
        VariableType::Number => (ComparisonOperator::Ge, ScalarValue::Number(1.0)),
        VariableType::String => (ComparisonOperator::Eq, default_for(kind)),
    };
    CourseCompletionRule::Custom { variable_id, operator, value }
}

fn warning(course: &Course, b: &Blocker) -> String {
    match b {
        Blocker::NoQuestions => tr("This can't be met: the course has no scored questions.").to_owned(),
        Blocker::TooFewSlides { slides } => trf!("This can't be met: a learner sees {count} slide(s) at most.", count = slides),
        Blocker::NoVariable => tr("This can't be met: the variable no longer exists.").to_owned(),
        Blocker::NeverSet => tr("This can't be met: no trigger, slider or dial changes this variable.").to_owned(),
        Blocker::Stuck(ids) => {
            let names: Vec<String> = course
                .slides()
                .enumerate()
                .filter(|(_, s)| ids.contains(s.id()))
                .take(NAMED_SLIDES)
                .map(|(i, s)| trf!("Slide {n}: {name}", n = i + 1, name = s.base.name))
                .collect();
            let more = if ids.len() > names.len() { "…" } else { "" };
            trf!("This can't be met: some slides' own completion rules can't be ({slides}).", slides = format!("{}{more}", names.join(", ")))
        }
    }
}

/// The rules, in the course settings.
#[component]
pub(super) fn CompletionRules() -> Element {
    let doc = use_context::<Doc>();
    let outlook = use_memo(move || outlook(&doc.course.read()));
    let course = doc.course.read().clone();
    let config = course.completion.clone().unwrap_or_default();
    let warnings: Vec<Option<String>> = config.course_rules.iter().map(|r| blocker(&course, r).map(|b| warning(&course, &b))).collect();
    let save = use_callback(move |(config, merge): (CompletionConfig, Option<String>)| {
        doc.edit(Op::SetCompletion { completion: Some(config) }, merge.as_deref());
        if merge.is_none() {
            doc.seal();
        }
    });
    let count = config.course_rules.len();
    // The next rule to add: one the course doesn't have yet.
    let next = ["score", "all", "percent", "slides"]
        .into_iter()
        .find(|k| !config.course_rules.iter().any(|r| kind_of(r) == *k))
        .unwrap_or("score");
    let any = config.logic_operator == RuleCombinator::Any;
    let (for_join, for_add) = (config.clone(), config.clone());
    rsx! {
        fieldset { class: "completion-rules",
            legend { {tr("The course is complete when")} }
            if count > 1 {
                Select {
                    label: tr("How many of these"),
                    value: if any { "any" } else { "all" },
                    options: vec![Opt::new("all", tr("All of these are true")), Opt::new("any", tr("Any of these is true"))],
                    on_change: move |v: String| {
                        let logic_operator = if v == "any" { RuleCombinator::Any } else { RuleCombinator::All };
                        save.call((CompletionConfig { logic_operator, ..for_join.clone() }, None));
                    },
                }
            }
            for (i , rule) in config.course_rules.iter().cloned().enumerate() {
                RuleRow {
                    key: "{i}",
                    index: i,
                    rule,
                    warning: warnings[i].clone(),
                    on_change: {
                        let config = config.clone();
                        move |(rule, merge): (CourseCompletionRule, bool)| {
                            let mut c = config.clone();
                            c.course_rules[i] = rule;
                            save.call((c, merge.then(|| format!("course:completion.{i}"))));
                        }
                    },
                    on_remove: {
                        let config = config.clone();
                        move |_| {
                            let mut c = config.clone();
                            c.course_rules.remove(i);
                            save.call((c, None));
                        }
                    },
                }
            }
            button {
                r#type: "button",
                class: "studio-button small",
                disabled: count >= MAX_RULES,
                onclick: move |_| {
                    let mut c = for_add.clone();
                    // Let go of the course before it is edited.
                    let rule = new_rule(next, &doc.course.peek());
                    if let Some(rule) = rule {
                        c.course_rules.push(rule);
                        save.call((c, None));
                    }
                },
                {tr("+ Add a rule")}
            }
            div { role: "status",
                match *outlook.read() {
                    Outlook::Never if count == 0 => rsx! {
                        p { class: "completion-warning", {tr("With no rules, the LMS never shows this course as complete.")} }
                    },
                    Outlook::Never => rsx! {
                        p { class: "completion-warning", {tr("As it stands, no learner can complete this course.")} }
                    },
                    Outlook::AtOnce => rsx! {
                        p { class: "completion-warning", {tr("The course is complete as soon as it opens, before the learner does anything.")} }
                    },
                    Outlook::Fine => rsx! {},
                }
            }
        }
    }
}

#[component]
fn RuleRow(
    index: usize,
    rule: CourseCompletionRule,
    warning: Option<String>,
    /// The new rule, and whether it merges with the edit before (typing).
    on_change: EventHandler<(CourseCompletionRule, bool)>,
    on_remove: EventHandler<()>,
) -> Element {
    let doc = use_context::<Doc>();
    let course = doc.course.read().clone();
    let kind = kind_of(&rule);
    let options: Vec<Opt> = KINDS
        .iter()
        .filter(|(k, _)| *k != "variable" || kind == "variable" || !course.variables.is_empty())
        .map(|(k, l)| Opt::new(k, tr(l)))
        .collect();
    let done = move |_| doc.seal();
    rsx! {
        div { class: "completion-rule", role: "group", "aria-label": trf!("Rule {n}", n = index + 1),
            div { class: "completion-rule-head",
                Select {
                    label: trf!("Rule {n}", n = index + 1),
                    value: kind,
                    options,
                    on_change: move |v: String| {
                        let rule = new_rule(&v, &doc.course.peek());
                        if let Some(r) = rule {
                            on_change.call((r, false));
                        }
                    },
                }
                button {
                    r#type: "button",
                    class: "studio-icon-button",
                    title: tr("Remove this rule"),
                    "aria-label": trf!("Remove rule {n}", n = index + 1),
                    onclick: move |_| on_remove.call(()),
                    "✕"
                }
            }
            match rule {
                CourseCompletionRule::AllSlides => rsx! {},
                CourseCompletionRule::SlidesVisited { minimum } => rsx! {
                    NumberField {
                        label: tr("Slides"),
                        value: minimum as f64,
                        on_change: move |v: f64| on_change.call((CourseCompletionRule::SlidesVisited { minimum: v.round().clamp(1.0, 1000.0) as u32 }, true)),
                        on_done: done,
                    }
                },
                CourseCompletionRule::PercentViewed { minimum } => rsx! {
                    NumberField {
                        label: tr("Viewed at least (%)"),
                        value: minimum,
                        on_change: move |v: f64| on_change.call((CourseCompletionRule::PercentViewed { minimum: v.clamp(0.0, 100.0) }, true)),
                        on_done: done,
                    }
                },
                CourseCompletionRule::ScoreAtLeast { minimum } => rsx! {
                    NumberField {
                        label: tr("Score at least (%)"),
                        value: minimum,
                        on_change: move |v: f64| on_change.call((CourseCompletionRule::ScoreAtLeast { minimum: v.clamp(0.0, 100.0) }, true)),
                        on_done: done,
                    }
                },
                CourseCompletionRule::Custom { variable_id, operator, value } => {
                    let variable = course.variables.iter().find(|v| v.id == variable_id).map(|v| v.kind);
                    let for_value = variable_id.clone();
                    let (for_op, op_value) = (variable_id.clone(), value.clone());
                    rsx! {
                        Select {
                            label: tr("Variable"),
                            value: variable_id.as_str(),
                            options: course.variables.iter().map(|v| Opt::new(&v.id, v.name.clone())).collect::<Vec<_>>(),
                            on_change: move |id: String| {
                                let course = doc.course.peek().clone();
                                if let Some(v) = course.variables.iter().find(|v| v.id.as_str() == id) {
                                    on_change.call((variable_rule(v.id.clone(), v.kind), false));
                                }
                            },
                        }
                        if let Some(kind) = variable {
                            Select {
                                label: tr("Comparison"),
                                value: op_key(operator),
                                options: comparisons_for(kind).iter().map(|o| Opt::new(op_key(*o), op_label(*o))).collect::<Vec<_>>(),
                                on_change: move |v: String| {
                                    let operator = comparisons_for(kind).iter().copied().find(|o| op_key(*o) == v).unwrap_or(ComparisonOperator::Eq);
                                    on_change.call((CourseCompletionRule::Custom { variable_id: for_op.clone(), operator, value: op_value.clone() }, false));
                                },
                            }
                            ValueField {
                                label: tr("Value"),
                                kind,
                                value,
                                on_change: move |value: ScalarValue| {
                                    on_change.call((CourseCompletionRule::Custom { variable_id: for_value.clone(), operator, value }, true));
                                },
                            }
                        }
                    }
                }
            }
            if let Some(w) = warning {
                p { class: "completion-warning", "{w}" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::triggers::fixture::course;
    use scormcraft_core::Validate;

    #[test]
    fn every_kind_makes_a_valid_rule_of_that_kind() {
        let mut c = course();
        for (kind, _) in KINDS {
            let rule = new_rule(kind, &c).unwrap();
            assert_eq!(kind_of(&rule), kind);
            c.completion = Some(CompletionConfig { course_rules: vec![rule], ..Default::default() });
            c.check().unwrap();
        }
        c.variables.clear();
        assert_eq!(new_rule("variable", &c), None);
    }
}
