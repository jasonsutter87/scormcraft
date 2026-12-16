//! The Slide Properties dialog: everything slide-level that has no place on
//! the canvas. How the slide advances and for how long it plays, what
//! happens when a learner comes back to it, which player buttons it turns
//! on or off, when it counts as complete, and whether it scrolls.
//!
//! Open it by setting [`Ui::slide_props`] to the slide's id (from the
//! thumbnail menu, the More menu or Story View).

use dioxus::prelude::*;
use scormcraft_core::schema::{AdvanceBehavior, Slide, SlideCompletionRule, SlideNavigation, SlideRevisit, SlideScroll};
use scormcraft_core::Id;
use scormcraft_edit::Op;

use super::dialog::{Choice, Dialog, Number, Section, Text, Toggle};
use super::ui::Ui;
use super::Doc;
use crate::i18n::{mark, tr};

/// Replace the slide `id` with `f` applied. Edits to the same `field` of
/// the same slide merge into one undo step until [`Doc::seal`].
fn patch(doc: Doc, id: &Id, field: &str, f: impl FnOnce(&mut Slide)) {
    let Some(current) = doc.course.peek().find_slide(id).cloned() else { return };
    let mut s = current.clone();
    f(&mut s);
    if s != current {
        doc.edit(Op::ReplaceSlide { slide: s }, Some(&format!("{id}:props:{field}")));
    }
}

// ---------------------------------------------------------------------------
// Option lists and their conversions
// ---------------------------------------------------------------------------

fn options(list: &[(&str, &'static str)]) -> Vec<(String, String)> {
    list.iter().map(|(v, l)| ((*v).to_owned(), tr(l).to_owned())).collect()
}

fn revisit_value(r: SlideRevisit) -> &'static str {
    match r {
        SlideRevisit::Reset => "reset",
        SlideRevisit::Resume => "resume",
        SlideRevisit::Auto => "auto",
    }
}

fn parse_revisit(v: &str) -> SlideRevisit {
    match v {
        "reset" => SlideRevisit::Reset,
        "resume" => SlideRevisit::Resume,
        _ => SlideRevisit::Auto,
    }
}

/// A per-slide setting that either follows the course or is forced.
fn tri(v: Option<bool>) -> &'static str {
    match v {
        None => "inherit",
        Some(true) => "on",
        Some(false) => "off",
    }
}

fn parse_tri(v: &str) -> Option<bool> {
    match v {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

fn tri_options() -> Vec<(String, String)> {
    options(&[("inherit", mark("Same as the course")), ("on", mark("On")), ("off", mark("Off"))])
}

/// Set one navigation override, dropping the whole block once every
/// override is back to following the course.
fn set_navigation(slide: &mut Slide, set: impl FnOnce(&mut SlideNavigation)) {
    let mut nav = slide.base.navigation.take().unwrap_or_default();
    set(&mut nav);
    slide.base.navigation = (nav != SlideNavigation::default()).then_some(nav);
}

fn completion_value(rule: &Option<SlideCompletionRule>) -> &'static str {
    match rule {
        None => "default",
        Some(SlideCompletionRule::Visited) => "visited",
        Some(SlideCompletionRule::Duration { .. }) => "duration",
        Some(SlideCompletionRule::InteractionAttempted) => "attempted",
        Some(SlideCompletionRule::AllInteractions) => "all",
        Some(SlideCompletionRule::ScoreAtLeast { .. }) => "score",
        Some(SlideCompletionRule::MediaComplete { .. } | SlideCompletionRule::VariableEquals { .. }) => "other",
    }
}

/// The rule for a drop-down choice. The choices that need a number start
/// from `minimum` (seconds for `duration`, a percentage for `score`);
/// `other` leaves the rule as it is.
fn parse_completion(v: &str, current: &Option<SlideCompletionRule>) -> Option<SlideCompletionRule> {
    match v {
        "visited" => Some(SlideCompletionRule::Visited),
        "duration" => Some(match current {
            Some(r @ SlideCompletionRule::Duration { .. }) => r.clone(),
            _ => SlideCompletionRule::Duration { minimum_ms: 10_000 },
        }),
        "attempted" => Some(SlideCompletionRule::InteractionAttempted),
        "all" => Some(SlideCompletionRule::AllInteractions),
        "score" => Some(match current {
            Some(r @ SlideCompletionRule::ScoreAtLeast { .. }) => r.clone(),
            _ => SlideCompletionRule::ScoreAtLeast { minimum: 80.0 },
        }),
        "other" => current.clone(),
        _ => None,
    }
}

fn completion_options(current: &Option<SlideCompletionRule>) -> Vec<(String, String)> {
    let mut list = vec![
        ("default", mark("Course default")),
        ("visited", mark("When it has been viewed")),
        ("duration", mark("After a minimum time")),
        ("attempted", mark("When a question is attempted")),
        ("all", mark("When every question is answered")),
        ("score", mark("When the score reaches a minimum")),
    ];
    if completion_value(current) == "other" {
        list.push(("other", mark("Media or variable rule (set elsewhere)")));
    }
    options(&list)
}

const SCROLL_FIELDS: [(&str, &str); 5] = [
    ("desktop", mark("Desktop")),
    ("tablet-landscape", mark("Tablet, landscape")),
    ("tablet-portrait", mark("Tablet, portrait")),
    ("phone-landscape", mark("Phone, landscape")),
    ("phone-portrait", mark("Phone, portrait")),
];

fn scroll_field<'a>(s: &'a mut SlideScroll, key: &str) -> Option<&'a mut Option<bool>> {
    Some(match key {
        "desktop" => &mut s.desktop,
        "tablet-landscape" => &mut s.tablet_landscape,
        "tablet-portrait" => &mut s.tablet_portrait,
        "phone-landscape" => &mut s.phone_landscape,
        "phone-portrait" => &mut s.phone_portrait,
        _ => return None,
    })
}

fn scrolls(slide: &Slide, key: &str) -> bool {
    let mut scroll = slide.base.scroll.clone().unwrap_or_default();
    scroll_field(&mut scroll, key).and_then(|f| *f).unwrap_or(false)
}

/// Turn scrolling on or off for one breakpoint; with every breakpoint off,
/// the setting goes away altogether.
fn set_scroll(slide: &mut Slide, key: &str, on: bool) {
    let mut scroll = slide.base.scroll.take().unwrap_or_default();
    if let Some(f) = scroll_field(&mut scroll, key) {
        *f = on.then_some(true);
    }
    slide.base.scroll = (scroll != SlideScroll::default()).then_some(scroll);
}

// ---------------------------------------------------------------------------
// The dialog
// ---------------------------------------------------------------------------

#[component]
pub fn SlideProps() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let Some(id) = (ui.slide_props)() else { return rsx! {} };
    let Some(slide) = doc.course.read().find_slide(&id).cloned() else { return rsx! {} };
    let masters: Vec<(String, String)> = std::iter::once(("".to_owned(), tr("None").to_owned()))
        .chain(doc.course.read().slide_masters.iter().map(|m| (m.id.to_string(), m.name.clone())))
        .collect();
    let done = move |_| doc.seal();
    let auto = slide.base.advance_behavior == AdvanceBehavior::Auto;
    let rule = slide.base.completion_rule.clone();
    let nav = slide.base.navigation.clone().unwrap_or_default();
    let scrolling = SCROLL_FIELDS.iter().any(|(k, _)| scrolls(&slide, k));

    // One setter per field; each is a single undoable edit.
    let (name_id, adv_id, delay_id, len_id, menu_id, rev_id, comp_id, comp_min_id, master_id, height_id) =
        (id.clone(), id.clone(), id.clone(), id.clone(), id.clone(), id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
    let nav_id = id.clone();
    let scroll_id = id.clone();
    let nav_row = move |label: &'static str, value: Option<bool>, set: fn(&mut SlideNavigation, Option<bool>)| {
        let id = nav_id.clone();
        rsx! {
            Choice {
                label: tr(label),
                value: tri(value),
                options: tri_options(),
                on_change: move |v: String| {
                    patch(doc, &id, label, |s| set_navigation(s, |n| set(n, parse_tri(&v))));
                    doc.seal();
                },
            }
        }
    };

    rsx! {
        Dialog { title: tr("Slide Properties"), on_close: move |_| ui.slide_props.set(None),
            Text {
                label: tr("Name"),
                value: slide.base.name.clone(),
                on_change: move |v: String| if !v.trim().is_empty() { patch(doc, &name_id, "name", |s| s.base.name = v.trim().to_owned()) },
                on_done: done,
            }
            Section { title: tr("Playing"),
                Choice {
                    label: tr("Advance"),
                    value: if auto { "auto" } else { "user" },
                    options: options(&[("user", mark("When the learner clicks Next")), ("auto", mark("Automatically, after the timeline ends"))]),
                    on_change: move |v: String| {
                        patch(doc, &adv_id, "advanceBehavior", |s| s.base.advance_behavior = if v == "auto" { AdvanceBehavior::Auto } else { AdvanceBehavior::User });
                        doc.seal();
                    },
                }
                if auto {
                    Number {
                        label: tr("Wait before advancing"),
                        unit: "s",
                        step: 0.5,
                        value: slide.base.advance_delay_ms as f64 / 1000.0,
                        on_change: move |v: f64| patch(doc, &delay_id, "advanceDelayMs", |s| s.base.advance_delay_ms = (v * 1000.0).clamp(0.0, 3_600_000.0) as u64),
                        on_done: done,
                    }
                }
                Number {
                    label: tr("Slide length"),
                    unit: "s",
                    step: 0.5,
                    value: slide.base.duration.unwrap_or(0.0) / 1000.0,
                    on_change: move |v: f64| patch(doc, &len_id, "duration", |s| s.base.duration = (v > 0.0).then(|| (v * 1000.0).min(3_600_000.0))),
                    on_done: done,
                }
                p { class: "props-note", {tr("0 uses the length of the slide's content.")} }
                Toggle {
                    label: tr("Show in the course menu"),
                    hint: tr("A hidden slide still plays when it is reached."),
                    value: slide.base.show_in_menu,
                    on_change: move |v: bool| { patch(doc, &menu_id, "showInMenu", |s| s.base.show_in_menu = v); doc.seal(); },
                }
            }
            Section { title: tr("When a learner comes back"),
                Choice {
                    label: tr("Revisiting"),
                    value: revisit_value(slide.base.revisit_behavior),
                    options: options(&[
                        ("auto", mark("Reset content slides, resume quiz slides")),
                        ("reset", mark("Always start over")),
                        ("resume", mark("Pick up where they left off")),
                    ]),
                    on_change: move |v: String| {
                        patch(doc, &rev_id, "revisitBehavior", |s| s.base.revisit_behavior = parse_revisit(&v));
                        doc.seal();
                    },
                }
            }
            Section { title: tr("Player buttons on this slide"),
                {nav_row(mark("Back button"), nav.allow_back, |n, v| n.allow_back = v)}
                {nav_row(mark("Skipping ahead"), nav.allow_skip, |n, v| n.allow_skip = v)}
                {nav_row(mark("Next button"), nav.show_next, |n, v| n.show_next = v)}
                {nav_row(mark("Previous button"), nav.show_prev, |n, v| n.show_prev = v)}
                {nav_row(mark("Submit button"), nav.show_submit, |n, v| n.show_submit = v)}
            }
            Section { title: tr("Completion"),
                Choice {
                    label: tr("This slide is complete"),
                    value: completion_value(&rule),
                    options: completion_options(&rule),
                    on_change: {
                        let rule = rule.clone();
                        move |v: String| {
                            patch(doc, &comp_id, "completionRule", |s| s.base.completion_rule = parse_completion(&v, &rule));
                            doc.seal();
                        }
                    },
                }
                if let Some(SlideCompletionRule::Duration { minimum_ms }) = rule {
                    Number {
                        label: tr("Minimum time"),
                        unit: "s",
                        value: minimum_ms as f64 / 1000.0,
                        on_change: {
                            let id = comp_min_id.clone();
                            move |v: f64| patch(doc, &id, "completionRule", |s| s.base.completion_rule = Some(SlideCompletionRule::Duration { minimum_ms: (v * 1000.0).clamp(0.0, 3_600_000.0) as u64 }))
                        },
                        on_done: done,
                    }
                }
                if let Some(SlideCompletionRule::ScoreAtLeast { minimum }) = rule {
                    Number {
                        label: tr("Minimum score"),
                        unit: "%",
                        value: minimum,
                        on_change: move |v: f64| patch(doc, &comp_min_id, "completionRule", |s| s.base.completion_rule = Some(SlideCompletionRule::ScoreAtLeast { minimum: v.clamp(0.0, 100.0) })),
                        on_done: done,
                    }
                }
            }
            Section { title: tr("Scrolling"),
                for (key, label) in SCROLL_FIELDS {
                    Toggle {
                        key: "{key}",
                        label: tr(label),
                        value: scrolls(&slide, key),
                        on_change: {
                            let id = scroll_id.clone();
                            move |v: bool| { patch(doc, &id, key, |s| set_scroll(s, key, v)); doc.seal(); }
                        },
                    }
                }
                if scrolling {
                    Number {
                        label: tr("Scrolling height"),
                        unit: "px",
                        step: 10.0,
                        value: slide.base.scroll_height.unwrap_or(0) as f64,
                        on_change: move |v: f64| patch(doc, &height_id, "scrollHeight", |s| s.base.scroll_height = (v >= 1.0).then(|| v.clamp(240.0, 16_000.0) as u32)),
                        on_done: done,
                    }
                }
            }
            Section { title: tr("Design"),
                if masters.len() > 1 {
                    Choice {
                        label: tr("Slide master"),
                        value: slide.base.slide_master_id.as_ref().map(|m| m.to_string()).unwrap_or_default(),
                        options: masters,
                        on_change: move |v: String| {
                            patch(doc, &master_id, "slideMasterId", |s| s.base.slide_master_id = Id::try_from(v.as_str()).ok());
                            doc.seal();
                        },
                    }
                }
                p { class: "studio-muted", {tr("A master draws its blocks (a logo, a footer) and background behind every slide that uses it.")} }
                div { class: "props-buttons",
                    button { r#type: "button", class: "studio-button ghost small", onclick: { let id = slide.id().clone(); move |_| { super::masters::make_master(doc, Some(&id)); } }, {tr("New master from this slide")} }
                    if let Some(m) = slide.base.slide_master_id.clone() {
                        button { r#type: "button", class: "studio-button ghost small", onclick: { let m = m.clone(); move |_| { ui.slide_props.set(None); ui.source.set(Some(super::sources::Source::Master(m.clone()))); } }, {tr("Edit this master")} }
                        button { r#type: "button", class: "studio-button ghost small", onclick: move |_| super::masters::delete_master(doc, &m), {tr("Delete this master")} }
                    }
                }
            }
            div { class: "props-actions",
                span { class: "studio-spacer" }
                button { r#type: "button", class: "studio-button", onclick: move |_| ui.slide_props.set(None), {tr("Done")} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn slide() -> Slide {
        serde_json::from_value(json!({ "id": "00000001-0000-4000-8000-000000000000", "name": "s", "type": "content" })).unwrap()
    }

    #[test]
    fn tri_state_values_round_trip() {
        for v in [None, Some(true), Some(false)] {
            assert_eq!(parse_tri(tri(v)), v);
        }
    }

    #[test]
    fn navigation_overrides_vanish_when_all_follow_the_course() {
        let mut s = slide();
        set_navigation(&mut s, |n| n.allow_back = Some(false));
        assert_eq!(s.base.navigation.as_ref().unwrap().allow_back, Some(false));
        set_navigation(&mut s, |n| n.show_next = Some(true));
        set_navigation(&mut s, |n| n.allow_back = None);
        assert!(s.base.navigation.is_some());
        set_navigation(&mut s, |n| n.show_next = None);
        assert_eq!(s.base.navigation, None);
    }

    #[test]
    fn scrolling_is_per_breakpoint_and_clears_when_off() {
        let mut s = slide();
        assert!(SCROLL_FIELDS.iter().all(|(k, _)| !scrolls(&s, k)));
        set_scroll(&mut s, "phone-portrait", true);
        assert!(scrolls(&s, "phone-portrait"));
        assert!(!scrolls(&s, "desktop"));
        set_scroll(&mut s, "phone-portrait", false);
        assert_eq!(s.base.scroll, None);
    }

    #[test]
    fn completion_choices_keep_their_numbers_when_reselected() {
        let rule = Some(SlideCompletionRule::Duration { minimum_ms: 4000 });
        assert_eq!(parse_completion("duration", &rule), rule);
        assert_eq!(parse_completion("score", &rule), Some(SlideCompletionRule::ScoreAtLeast { minimum: 80.0 }));
        assert_eq!(parse_completion("default", &rule), None);
        let other = Some(SlideCompletionRule::VariableEquals {
            variable_id: Id::try_from("00000002-0000-4000-8000-000000000000").unwrap(),
            value: scormcraft_core::schema::ScalarValue::Bool(true),
        });
        assert_eq!(completion_value(&other), "other");
        assert_eq!(parse_completion("other", &other), other, "choosing the shown rule changes nothing");
        assert!(completion_options(&other).iter().any(|(v, _)| v == "other"));
        assert!(!completion_options(&None).iter().any(|(v, _)| v == "other"));
    }

    #[test]
    fn revisit_values_round_trip() {
        for r in [SlideRevisit::Auto, SlideRevisit::Reset, SlideRevisit::Resume] {
            assert_eq!(parse_revisit(revisit_value(r)), r);
        }
    }
}
