//! Small form controls the trigger editor and the variables manager share:
//! a select with optional groups that flags a value it can't find, a typed
//! value box, and the lists of things a trigger can point at.

use dioxus::prelude::*;
use scormcraft_core::schema::{ScalarValue, VariableType};
use scormcraft_core::Id;

use super::lookup::Lookup;
use super::refs::default_for;
use crate::i18n::tr;

/// One choice in a [`Select`]; consecutive choices with the same `group`
/// are listed together under its heading.
#[derive(Debug, Clone, PartialEq)]
pub struct Opt {
    pub value: String,
    pub label: String,
    pub group: Option<String>,
}

impl Opt {
    pub fn new(value: impl ToString, label: impl Into<String>) -> Self {
        Self { value: value.to_string(), label: label.into(), group: None }
    }

    pub fn in_group(mut self, group: impl Into<String>) -> Self {
        self.group = Some(group.into());
        self
    }
}

/// Options split into runs that share a group heading.
fn runs(options: &[Opt]) -> Vec<(Option<String>, Vec<Opt>)> {
    let mut out: Vec<(Option<String>, Vec<Opt>)> = Vec::new();
    for o in options {
        match out.last_mut() {
            Some((g, list)) if *g == o.group => list.push(o.clone()),
            _ => out.push((o.group.clone(), vec![o.clone()])),
        }
    }
    out
}

/// A labelled drop-down. A `value` that isn't among the options is kept as
/// an extra, flagged choice instead of silently showing the first one.
#[component]
pub fn Select(label: String, value: String, options: Vec<Opt>, on_change: EventHandler<String>, wide: Option<bool>) -> Element {
    let known = options.iter().any(|o| o.value == value);
    let groups = runs(&options);
    rsx! {
        label { class: if wide.unwrap_or(false) { "studio-field wide" } else { "studio-field" },
            span { "{label}" }
            select {
                class: if known { "" } else { "invalid" },
                "aria-invalid": if known { "false" } else { "true" },
                onchange: move |e| on_change.call(e.value()),
                onkeydown: crate::editor::dialog::keep_key,
                if !known {
                    option { value: "{value}", selected: true, {tr("⚠ Not available")} }
                }
                for (group, list) in groups {
                    if let Some(g) = group {
                        optgroup { label: "{g}",
                            for o in list {
                                option { key: "{o.value}", value: "{o.value}", selected: o.value == value, "{o.label}" }
                            }
                        }
                    } else {
                        for o in list {
                            option { key: "{o.value}", value: "{o.value}", selected: o.value == value, "{o.label}" }
                        }
                    }
                }
            }
        }
    }
}

/// A box for a value of a variable's type: a number, true/false, or text.
#[component]
pub fn ValueField(label: String, kind: VariableType, value: ScalarValue, on_change: EventHandler<ScalarValue>) -> Element {
    match kind {
        VariableType::Boolean => {
            let current = matches!(value, ScalarValue::Bool(true));
            rsx! {
                Select {
                    label,
                    value: current.to_string(),
                    options: vec![Opt::new("true", tr("True")), Opt::new("false", tr("False"))],
                    on_change: move |v: String| on_change.call(ScalarValue::Bool(v == "true")),
                }
            }
        }
        VariableType::Number => {
            let n = if let ScalarValue::Number(n) = value { n } else { 0.0 };
            rsx! {
                label { class: "studio-field",
                    span { "{label}" }
                    input {
                        r#type: "number",
                        step: "any",
                        value: "{super::lookup::number(n)}",
                        oninput: move |e| if let Ok(v) = e.value().parse::<f64>() { if v.is_finite() { on_change.call(ScalarValue::Number(v)) } },
                        onkeydown: crate::editor::dialog::keep_key,
                    }
                }
            }
        }
        VariableType::String => {
            let s = if let ScalarValue::String(s) = &value { s.clone() } else { String::new() };
            rsx! {
                label { class: "studio-field",
                    span { "{label}" }
                    input {
                        r#type: "text",
                        value: "{s}",
                        oninput: move |e| on_change.call(ScalarValue::String(e.value())),
                        onkeydown: crate::editor::dialog::keep_key,
                    }
                }
            }
        }
    }
}

/// `value` if it already has the variable's type, else the type's default.
pub fn coerce(value: &ScalarValue, kind: VariableType) -> ScalarValue {
    if super::model::scalar_type(value) == kind {
        value.clone()
    } else {
        default_for(kind)
    }
}

// ---------------------------------------------------------------------------
// What a trigger can point at
// ---------------------------------------------------------------------------

/// Every object on the slide: "Button 1 (button)".
pub fn block_options(l: &Lookup) -> Vec<Opt> {
    let blocks = l.slide.all_blocks();
    l.block_labels()
        .into_iter()
        .zip(blocks)
        .map(|((id, label), b)| Opt::new(&id, format!("{label} · {}", crate::editor::inspector::type_label(b.kind.type_name()))))
        .collect()
}

/// Video and audio on the slide.
pub fn media_options(l: &Lookup) -> Vec<Opt> {
    let blocks = l.slide.all_blocks();
    let labels = l.block_labels();
    labels
        .into_iter()
        .zip(blocks)
        .filter(|(_, b)| matches!(b.kind.type_name(), "video" | "audio"))
        .map(|((id, label), b)| Opt::new(&id, format!("{label} · {}", b.kind.type_name())))
        .collect()
}

/// Motion paths on the slide.
pub fn path_options(l: &Lookup) -> Vec<Opt> {
    l.paths().into_iter().map(|(id, label)| Opt::new(&id, label)).collect()
}

pub fn layer_options(l: &Lookup) -> Vec<Opt> {
    l.slide.base.layers.iter().map(|x| Opt::new(&x.id, x.name.clone())).collect()
}

/// Slides grouped by the scene they are in.
pub fn slide_options(l: &Lookup) -> Vec<Opt> {
    l.course
        .scenes
        .iter()
        .flat_map(|sc| sc.slides.iter().map(|s| Opt::new(s.id(), s.base.name.clone()).in_group(sc.name.clone())))
        .collect()
}

pub fn scene_options(l: &Lookup) -> Vec<Opt> {
    l.course.scenes.iter().map(|s| Opt::new(&s.id, s.name.clone())).collect()
}

pub fn variable_options(l: &Lookup) -> Vec<Opt> {
    l.course.variables.iter().map(|v| Opt::new(&v.id, v.name.clone())).collect()
}

/// The variables a trigger can set: all but the quiz score and the learner's name.
pub fn settable_variable_options(l: &Lookup) -> Vec<Opt> {
    l.course.variables.iter().filter(|v| !v.is_managed()).map(|v| Opt::new(&v.id, v.name.clone())).collect()
}

/// An id as a select value.
pub fn id_value(id: &Id) -> String {
    id.as_str().to_owned()
}

/// The id a select value names, if it is one.
pub fn parse_id(value: &str) -> Option<Id> {
    Id::try_from(value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::triggers::lookup::fixture::{course, id};

    #[test]
    fn options_group_by_consecutive_heading() {
        let opts = vec![Opt::new("a", "A").in_group("X"), Opt::new("b", "B").in_group("X"), Opt::new("c", "C"), Opt::new("d", "D").in_group("X")];
        let r = runs(&opts);
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].1.len(), 2);
        assert_eq!(r[1].0, None);
    }

    #[test]
    fn target_lists_name_what_the_slide_has() {
        let c = course();
        let slide = c.find_slide(&id(3)).unwrap();
        let l = Lookup::new(&c, slide);
        let blocks = block_options(&l);
        assert_eq!(blocks.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), vec!["Start · button", "Text 1 · text", "Button 2 · button"]);
        assert!(media_options(&l).is_empty());
        assert_eq!(layer_options(&l)[0].label, "Popup");
        let slides = slide_options(&l);
        assert_eq!(slides[1].label, "Done");
        assert_eq!(slides[1].group.as_deref(), Some("Intro"));
        assert_eq!(variable_options(&l).len(), 2);
    }

    #[test]
    fn values_are_coerced_to_the_variable_type() {
        assert_eq!(coerce(&ScalarValue::Number(3.0), VariableType::Number), ScalarValue::Number(3.0));
        assert_eq!(coerce(&ScalarValue::Number(3.0), VariableType::Boolean), ScalarValue::Bool(false));
        assert_eq!(coerce(&ScalarValue::Bool(true), VariableType::String), ScalarValue::String(String::new()));
        assert_eq!(parse_id("not an id"), None);
        assert_eq!(parse_id(&id_value(&id(4))), Some(id(4)));
    }
}
