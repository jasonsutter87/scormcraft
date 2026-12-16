//! Text that is hard to read, settled colour by colour: each problem shows
//! the words as they look now and as they would look, and the author keeps
//! the colour or picks another. Shown when an import finishes (the library)
//! and from File > Info. Nothing changes until Apply.

use dioxus::prelude::*;
use scormcraft_a11y::{hex, parse_alpha, recolor, ColorProblem};
use scormcraft_core::schema::Course;
use scormcraft_core::Color;

use crate::i18n::tr;
use crate::trf;

/// What the author wants done about one problem.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Choice {
    /// Leave it as the original has it.
    #[default]
    Keep,
    /// Write the words in this colour (`#rrggbb`).
    Use(String),
}

/// `course` with every chosen colour applied, and how many texts changed.
pub fn apply_choices(course: &Course, problems: &[ColorProblem], choices: &[Choice]) -> (Course, usize) {
    let mut out = course.clone();
    let mut changed = 0;
    for (p, c) in problems.iter().zip(choices) {
        if let Choice::Use(color) = c {
            if let Ok(color) = Color::try_from(color.clone()) {
                changed += recolor(&mut out, p, &color);
            }
        }
    }
    (out, changed)
}

/// The colours offered for a problem: the nearest readable shade, and white
/// and black where they can be read. Each once, with its label.
fn offers(p: &ColorProblem) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    let shade = p.readable_shade().map(|s| (tr("Readable shade"), s));
    let plain = [(tr("White"), [255.0; 3]), (tr("Black"), [0.0; 3])].into_iter().filter(|(_, c)| p.ratio_with(*c) >= p.needed).map(|(l, c)| (l, hex(c)));
    for (label, color) in shade.into_iter().chain(plain) {
        if !out.iter().any(|(_, c)| *c == color) {
            out.push((label, color));
        }
    }
    out
}

/// Every problem at its nearest readable shade; one without any is kept.
fn all_readable(problems: &[ColorProblem]) -> Vec<Choice> {
    problems.iter().map(|p| p.readable_shade().map_or(Choice::Keep, Choice::Use)).collect()
}

/// The slides a problem is on, each once: "Slide 4: Outline", or "Slides 2,
/// 5, 6 and 3 more" (imported slides often share a name).
fn slides_of(p: &ColorProblem) -> String {
    const SHOWN: usize = 6;
    let mut seen = std::collections::HashSet::new();
    let slides: Vec<_> = p.places.iter().filter(|x| seen.insert(&x.slide)).collect();
    if let [only] = slides[..] {
        return trf!("Slide {n}: {name}", n = only.slide_number, name = only.slide_name);
    }
    let list = slides.iter().take(SHOWN).map(|x| x.slide_number.to_string()).collect::<Vec<_>>().join(", ");
    match slides.len().saturating_sub(SHOWN) {
        0 => trf!("Slides {numbers}", numbers = list),
        more => trf!("Slides {numbers} and {count} more", numbers = list, count = more),
    }
}

/// The list of problems with their choices. `choices` is as long as
/// `problems`.
#[component]
pub fn ColorFixes(problems: Vec<ColorProblem>, choices: Signal<Vec<Choice>>) -> Element {
    let for_all = problems.clone();
    let count = problems.len();
    rsx! {
        div { class: "color-fix-all",
            button { r#type: "button", class: "studio-button small ghost", onclick: move |_| choices.set(all_readable(&for_all)), {tr("Use the readable shade for all")} }
            button { r#type: "button", class: "studio-button small ghost", onclick: move |_| choices.set(vec![Choice::Keep; count]), {tr("Keep all")} }
        }
        ul { class: "color-fixes",
            for (i, p) in problems.into_iter().enumerate() {
                ColorFix { key: "{i}", index: i, problem: p, choices }
            }
        }
    }
}

#[component]
fn ColorFix(index: usize, problem: ColorProblem, choices: Signal<Vec<Choice>>) -> Element {
    let mut set = move |c: Choice| {
        if let Some(slot) = choices.write().get_mut(index) {
            *slot = c;
        }
    };
    let choice = choices.read().get(index).cloned().unwrap_or_default();
    let (now, behind) = (hex(problem.text), hex(problem.behind[0]));
    let offers = offers(&problem);
    let own = matches!(&choice, Choice::Use(c) if !offers.iter().any(|(_, o)| o == c));
    let shown = match &choice {
        Choice::Use(c) => c.clone(),
        Choice::Keep => now.clone(),
    };
    let ratio = parse_alpha(&shown).map_or(problem.ratio, |(c, _)| problem.ratio_with(c));
    let readable = ratio >= problem.needed;
    let sample = problem.places.first().map(|p| p.sample.clone()).unwrap_or_default();
    let texts = match problem.places.len() {
        1 => tr("1 text").to_owned(),
        n => trf!("{count} texts", count = n),
    };
    let name = format!("color-fix-{index}");
    rsx! {
        li { class: "color-fix", role: "group", "aria-label": "{sample}",
            div { class: "color-fix-sample", style: "background:{behind};color:{shown}", "{sample}" }
            div { class: "color-fix-about",
                strong { "{texts}" }
                span { class: "studio-muted", " · {slides_of(&problem)}" }
                p { class: if readable { "color-fix-ratio ok" } else { "color-fix-ratio" }, role: "status",
                    if readable {
                        {trf!("✓ Readable: contrast {ratio}:1", ratio = format!("{ratio:.1}"))}
                    } else {
                        {trf!("⚠ Hard to read: contrast {ratio}:1, needs {needed}:1", ratio = format!("{ratio:.1}"), needed = problem.needed)}
                    }
                }
            }
            div { class: "color-fix-options",
                label { class: "color-fix-option",
                    input { r#type: "radio", name: "{name}", checked: choice == Choice::Keep, onchange: move |_| set(Choice::Keep) }
                    span { class: "color-fix-dot", "aria-hidden": "true", style: "background:{now}" }
                    {tr("Keep")}
                }
                for (label , color) in offers {
                    label { key: "{color}", class: "color-fix-option",
                        input {
                            r#type: "radio",
                            name: "{name}",
                            checked: choice == Choice::Use(color.clone()),
                            onchange: { let color = color.clone(); move |_| set(Choice::Use(color.clone())) },
                        }
                        span { class: "color-fix-dot", "aria-hidden": "true", style: "background:{color}" }
                        "{label}"
                    }
                }
                label { class: if own { "color-fix-option on" } else { "color-fix-option" },
                    input { r#type: "color", value: "{shown}", "aria-label": tr("Another colour"), oninput: move |e| set(Choice::Use(e.value())) }
                    {tr("Another colour")}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::triggers::fixture::course;

    fn white_on_white() -> Course {
        let mut v = serde_json::to_value(course()).unwrap();
        v["theme"]["colors"]["background"] = serde_json::json!("#ffffff");
        v["scenes"][0]["slides"][0]["blocks"][1]["style"]["color"] = serde_json::json!("#eeeeee");
        // Clear of the buttons, on the slide itself.
        v["scenes"][0]["slides"][0]["blocks"][1]["position"] = serde_json::json!({ "x": 0, "y": 300 });
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn keeping_changes_nothing_and_the_readable_shades_settle_everything() {
        let c = white_on_white();
        let found = scormcraft_a11y::color_problems(&c);
        assert_eq!(found.len(), 1);
        assert_eq!(apply_choices(&c, &found, &[Choice::Keep]), (c.clone(), 0));
        let (fixed, n) = apply_choices(&c, &found, &all_readable(&found));
        assert_eq!(n, 1);
        assert!(scormcraft_a11y::color_problems(&fixed).is_empty());
        assert!(scormcraft_core::Validate::check(&fixed).is_ok());
        // What a colour field could never send leaves the text alone.
        assert_eq!(apply_choices(&c, &found, &[Choice::Use("url(x)".into())]).1, 0);
    }

    #[test]
    fn only_colours_that_can_be_read_are_offered() {
        let found = scormcraft_a11y::color_problems(&white_on_white());
        let offered: Vec<String> = offers(&found[0]).into_iter().map(|(_, c)| c).collect();
        assert!(offered.contains(&"#000000".to_owned()) && !offered.contains(&"#ffffff".to_owned()), "{offered:?}");
        assert_eq!(slides_of(&found[0]), "Slide 1: Welcome");
    }
}
