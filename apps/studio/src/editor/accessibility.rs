//! Accessibility in the studio: the course's settings (File > Settings), the
//! check against its WCAG level with a way to each problem (File > Info),
//! and a block's own screen-reader text (the Format pane).

use dioxus::prelude::*;
use scormcraft_core::schema::{A11yConfig, Block, BlockA11y, WcagLevel};
use scormcraft_core::{Id, LocaleKey};
use scormcraft_edit::Op;

use super::color_fixes::{apply_choices, Choice, ColorFixes};
use super::dialog::Dialog;
use super::inspector::fields::{Check, NumberField, TextField};
use super::ui::Ui;
use super::Doc;
use crate::i18n::{mark, tr};
use crate::trf;

const LEVELS: [(WcagLevel, &str, &str); 3] = [
    (WcagLevel::A, "A", mark("A: the essentials")),
    (WcagLevel::AA, "AA", mark("AA: what most organisations require (recommended)")),
    (WcagLevel::AAA, "AAA", mark("AAA: the strictest")),
];

fn level_name(l: WcagLevel) -> &'static str {
    LEVELS.iter().find(|x| x.0 == l).map_or("AA", |x| x.1)
}

/// Change the course's accessibility settings with `f`.
fn set(doc: Doc, key: &str, f: impl FnOnce(&mut A11yConfig)) {
    let mut a = doc.course.peek().a11y.clone().unwrap_or_default();
    f(&mut a);
    doc.edit(Op::SetA11y { a11y: Some(a) }, Some(&format!("course:a11y.{key}")));
}

/// File > Settings: the level to meet and what the player enforces.
#[component]
pub fn AccessibilitySettings() -> Element {
    let doc = use_context::<Doc>();
    let a = doc.course.read().a11y.clone().unwrap_or_default();
    let done = move |_| doc.seal();
    rsx! {
        h2 { {tr("Accessibility")} }
        label { class: "studio-field wide",
            span { {tr("Meet WCAG")} }
            select {
                "aria-label": tr("Meet WCAG"),
                onchange: move |e: FormEvent| {
                    let level = LEVELS.iter().find(|x| x.1 == e.value()).map_or(WcagLevel::AA, |x| x.0);
                    set(doc, "wcagLevel", |a| a.wcag_level = level);
                },
                for (l, v, label) in LEVELS {
                    option { key: "{v}", value: v, selected: a.wcag_level == l, {tr(label)} }
                }
            }
        }
        NumberField {
            label: tr("Minimum text size (px)"),
            value: a.minimum_font_size,
            on_change: move |v: f64| set(doc, "minimumFontSize", |a| a.minimum_font_size = v.clamp(8.0, 48.0)),
            on_done: done,
        }
        p { class: "studio-muted", {tr("The player raises smaller text to this size, and File > Info lists it.")} }
        Check {
            label: tr("High contrast player controls (always on for learners whose device asks for it)"),
            value: a.high_contrast,
            on_change: move |v: bool| set(doc, "highContrast", |a| a.high_contrast = v),
        }
        Check {
            label: tr("Reduce motion for everyone (it is always reduced for learners who ask their device to)"),
            value: a.reduced_motion,
            on_change: move |v: bool| set(doc, "reducedMotion", |a| a.reduced_motion = v),
        }
    }
}

/// File > Info: what to fix to meet the course's level.
#[component]
pub fn AccessibilityCard() -> Element {
    let mut doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let course = doc.course.read().clone();
    let level = course.a11y.as_ref().map_or(WcagLevel::AA, |a| a.wcag_level);
    let findings = scormcraft_a11y::check(&course);
    let has_colors = findings.iter().any(|f| f.colors.is_some());
    let mut fixing = use_signal(|| false);
    rsx! {
        div { class: "backstage-card",
            h2 { {trf!("Accessibility · WCAG {level}", level = level_name(level))} }
            if findings.is_empty() {
                p { {tr("Nothing to fix: the check found no problems at this level.")} }
            } else {
                p { {trf!("{count} thing(s) to fix to meet WCAG {level}:", count = findings.len(), level = level_name(level))} }
                if has_colors {
                    button { r#type: "button", class: "studio-button small", onclick: move |_| fixing.set(true), {tr("Fix the colours…")} }
                }
                ul { class: "a11y-findings",
                    for (i, f) in findings.into_iter().enumerate().take(100) {
                        li { key: "{i}",
                            div {
                                strong { "{f.slide_name}" }
                                span { class: "studio-muted", " · {f.rule.criterion()}" }
                            }
                            p { "{f.message}" }
                            button {
                                r#type: "button",
                                class: "review-link-button",
                                onclick: move |_| {
                                    doc.slide.set(f.slide.clone());
                                    doc.select(f.block.clone().into_iter().collect());
                                    ui.backstage.set(false);
                                    ui.show(crate::editor::dock::PanelId::Format);
                                },
                                {tr("Go to it")}
                            }
                        }
                    }
                }
            }
            if fixing() {
                FixColors { on_close: move |_| fixing.set(false) }
            }
        }
    }
}

/// The course's hard-to-read colours, each with its choices. Applying them
/// is one undo step.
#[component]
fn FixColors(on_close: EventHandler<()>) -> Element {
    let doc = use_context::<Doc>();
    let problems = use_hook(|| scormcraft_a11y::color_problems(&doc.course.peek()));
    let choices = use_signal(|| vec![Choice::Keep; problems.len()]);
    let chosen = choices.read().iter().filter(|c| **c != Choice::Keep).count();
    let apply = {
        let problems = problems.clone();
        move |_| {
            let (course, changed) = apply_choices(&doc.course.peek(), &problems, &choices.peek());
            if changed == 0 || doc.edit(Op::ReplaceCourse { course: Box::new(course) }, None) {
                doc.seal();
                on_close.call(());
            }
        }
    };
    rsx! {
        Dialog { title: tr("Colours that are hard to read"), wide: true, on_close: move |_| on_close.call(()),
            ColorFixes { problems, choices }
            p { class: "studio-muted", {tr("Text over pictures and gradients can't be checked.")} }
            div { class: "dialog-actions",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| on_close.call(()), {tr("Cancel")} }
                button { r#type: "button", class: "studio-button", disabled: chosen == 0, onclick: apply, {trf!("Apply {count} fix(es)", count = chosen)} }
            }
        }
    }
}

/// The text a screen reader reads for `block`, in `locale`.
fn spoken(block: &Block, locale: &str) -> String {
    let a = block.base.a11y.as_ref();
    a.and_then(|a| a.alt_text.as_ref()).and_then(|t| t.get(locale)).map(str::to_owned).or_else(|| a.and_then(|a| a.aria_label.clone())).unwrap_or_default()
}

/// The Format pane's section for any block: what a screen reader says,
/// or that it is only decoration.
#[component]
pub fn BlockA11ySection(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let locale = doc.course.read().metadata.language.to_string();
    let decorative = block.base.a11y.as_ref().is_some_and(|a| a.decorative);
    let text = spoken(&block, &locale);
    let id: Id = block.id().clone();
    let patch = move |key: &str, f: Box<dyn FnOnce(&mut BlockA11y)>| {
        let Some(current) = scormcraft_edit::find_block(&doc.course.peek(), &id).cloned() else { return };
        let mut b = current.clone();
        f(b.base.a11y.get_or_insert_with(BlockA11y::default));
        if b != current {
            doc.edit(Op::ReplaceBlock { block: b }, Some(&format!("{}:a11y.{key}", current.id())));
        }
    };
    let p1 = patch.clone();
    let p2 = patch;
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Accessibility")} }
            if !decorative {
                TextField {
                    label: tr("Screen reader text"),
                    value: text,
                    on_change: move |v: String| {
                        let loc = locale.clone();
                        p1("altText", Box::new(move |a: &mut BlockA11y| {
                            let mut t = a.alt_text.take().unwrap_or_default();
                            if let Ok(k) = LocaleKey::try_from(loc.as_str()) {
                                if v.trim().is_empty() { t.0.remove(&k); } else { t.0.insert(k, v); }
                            }
                            a.alt_text = (!t.0.is_empty()).then_some(t);
                        }));
                    },
                    on_done: move |_| doc.seal(),
                }
            }
            Check {
                label: tr("Decorative: screen readers skip it"),
                value: decorative,
                on_change: move |v: bool| p2("decorative", Box::new(move |a: &mut BlockA11y| a.decorative = v)),
            }
        }
    }
}

/// File > Info: slides whose triggers keep feeding each other. The player
/// stops such a chain after a fixed number of actions; this tells the author
/// where it happens.
#[component]
pub fn TriggerLoopCard() -> Element {
    let mut doc = use_context::<Doc>();
    let stuck = use_memo(move || scormcraft_player::runaway_slides(&doc.course.read()));
    let course = doc.course.read().clone();
    let named: Vec<(Id, String)> = stuck
        .read()
        .iter()
        .filter_map(|id| course.slides().find(|s| s.id() == id).map(|s| (id.clone(), s.base.name.clone())))
        .collect();
    rsx! {
        div { class: "backstage-card",
            h2 { {tr("Triggers")} }
            if named.is_empty() {
                p { {tr("Nothing to fix: no slide's triggers run away when it opens.")} }
            } else {
                p { {trf!("{count} slide(s) have triggers that keep running each other. The player stops them after {max} actions, but the slide will not behave as intended:", count = named.len(), max = scormcraft_player::engine::MAX_CHAIN_ACTIONS)} }
                ul { class: "a11y-findings",
                    for (id , name) in named.into_iter().take(100) {
                        li { key: "{id}",
                            strong { "{name}" }
                            button {
                                r#type: "button",
                                class: "review-link-button",
                                onclick: move |_| doc.slide.set(id.clone()),
                                {tr("Go to it")}
                            }
                        }
                    }
                }
            }
        }
    }
}
