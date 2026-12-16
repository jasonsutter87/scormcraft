//! Every trigger in the course in one list: search it, see what is broken,
//! edit one where it is, and switch off or delete many at once.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use scormcraft_core::schema::{Course, Trigger};
use scormcraft_core::Id;
use scormcraft_edit::Op;

use super::kinds::{ActionKind, ACTION_GROUPS};
use super::lookup::Lookup;
use super::model::{check_trigger, owner_of, Owner};
use super::sentence::Sentence;
use super::TriggerDraft;
use crate::editor::dialog::Dialog;
use crate::editor::ui::Ui;
use crate::editor::Doc;
use crate::i18n::tr;
use crate::trf;

/// Rows drawn at once; the rest are counted.
const SHOWN: usize = 200;

/// Which triggers the list shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Which {
    #[default]
    All,
    Problems,
    Off,
}

/// The list's search and filters, kept while the editor is open.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filter {
    pub text: String,
    pub which: Which,
    pub action: Option<ActionKind>,
}

/// A trigger and its slide: ids are only sure to be unique within a slide.
type Key = (Id, Id);

#[derive(Debug, Clone, PartialEq)]
struct Row {
    slide: Id,
    place: String,
    trigger: Trigger,
    sentence: String,
    problems: Vec<String>,
}

impl Row {
    fn key(&self) -> Key {
        (self.slide.clone(), self.trigger.id.clone())
    }
}

/// Every trigger, in course order.
fn rows(course: &Course) -> Vec<Row> {
    let mut out = Vec::new();
    for (i, slide) in course.slides().enumerate() {
        let l = Lookup::new(course, slide);
        for t in &slide.base.triggers {
            out.push(Row {
                slide: slide.id().clone(),
                place: trf!("Slide {n}: {name}", n = i + 1, name = slide.base.name),
                trigger: t.clone(),
                sentence: Sentence::of(t, &l).to_plain(),
                problems: check_trigger(t, &l),
            });
        }
    }
    out
}

fn shows(f: &Filter, r: &Row) -> bool {
    let which = match f.which {
        Which::All => true,
        Which::Problems => !r.problems.is_empty(),
        Which::Off => !r.trigger.enabled,
    };
    let text = f.text.trim().to_lowercase();
    let has = |s: &str| s.to_lowercase().contains(&text);
    which
        && f.action.is_none_or(|k| r.trigger.actions.iter().any(|a| ActionKind::of(a) == k))
        && (text.is_empty() || has(&r.sentence) || has(&r.place) || r.trigger.name.as_deref().is_some_and(has))
}

/// What to do to the ticked triggers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bulk {
    Enable(bool),
    Delete,
}

/// The course with `what` done to the triggers in `keys`, and how many of
/// them it changed.
fn apply(course: &Course, keys: &BTreeSet<Key>, what: Bulk) -> (Course, usize) {
    let mut next = course.clone();
    let mut n = 0;
    for slide in next.scenes.iter_mut().flat_map(|s| s.slides.iter_mut()) {
        let id = slide.id().clone();
        let picked = |t: &Trigger| keys.contains(&(id.clone(), t.id.clone()));
        match what {
            Bulk::Enable(on) => {
                for t in slide.base.triggers.iter_mut().filter(|t| picked(t) && t.enabled != on) {
                    t.enabled = on;
                    n += 1;
                }
            }
            Bulk::Delete => {
                let before = slide.base.triggers.len();
                slide.base.triggers.retain(|t| !picked(t));
                n += before - slide.base.triggers.len();
            }
        }
    }
    (next, n)
}

#[component]
pub fn AllTriggers() -> Element {
    let mut ui = use_context::<Ui>();
    let mut doc = use_context::<Doc>();
    let mut filter = ui.trigger_filter;
    let mut ticked = use_signal(BTreeSet::<Key>::new);
    let mut said = use_signal(|| None::<Result<String, String>>);
    let all = use_memo(move || rows(&doc.course.read()));
    let found = use_memo(move || {
        let f = filter.read();
        all.read().iter().filter(|r| shows(&f, r)).cloned().collect::<Vec<_>>()
    });
    let list = found.read();
    let total = all.read().len();
    let broken = all.read().iter().filter(|r| !r.problems.is_empty()).count();
    // Only what is listed counts: a tick hidden by the search does nothing.
    let chosen = list.iter().filter(|r| ticked.read().contains(&r.key())).count();
    let Filter { text, which, action } = filter();
    let used: Vec<ActionKind> = {
        let rows = all.read();
        let has = |k: &ActionKind| rows.iter().any(|r| r.trigger.actions.iter().any(|a| ActionKind::of(a) == *k));
        ACTION_GROUPS.iter().flat_map(|(_, ks)| ks.iter()).copied().filter(has).collect()
    };
    let mut bulk = move |what: Bulk| {
        let keys: BTreeSet<Key> = found.peek().iter().map(Row::key).filter(|k| ticked.peek().contains(k)).collect();
        let course = doc.course.peek().clone();
        let (next, n) = apply(&course, &keys, what);
        if n == 0 {
            return;
        }
        if !doc.edit(Op::ReplaceCourse { course: Box::new(next) }, None) {
            said.set(Some(Err(doc.last_error.peek().clone().unwrap_or_default())));
            return;
        }
        doc.seal();
        said.set(Some(Ok(match what {
            Bulk::Delete => trf!("Deleted {count}. Undo brings them back.", count = n),
            Bulk::Enable(true) => trf!("Switched on {count}.", count = n),
            Bulk::Enable(false) => trf!("Switched off {count}.", count = n),
        })));
        if what == Bulk::Delete {
            ticked.write().clear();
        }
    };

    rsx! {
        Dialog { title: tr("All triggers in the course"), wide: true, field_first: true, on_close: move |_| ui.trigger_list.set(false),
            div { class: "find-fields",
                label { class: "props-row",
                    span { {tr("Search")} }
                    input {
                        r#type: "text",
                        value: "{text}",
                        placeholder: tr("A slide, object, layer or variable"),
                        onmounted: move |e| { spawn(async move { let _ = e.set_focus(true).await; }); },
                        oninput: move |e| filter.write().text = e.value(),
                    }
                }
                label { class: "props-row",
                    span { {tr("Show")} }
                    select {
                        onchange: move |e| filter.write().which = match e.value().as_str() {
                            "problems" => Which::Problems,
                            "off" => Which::Off,
                            _ => Which::All,
                        },
                        option { value: "all", selected: which == Which::All, {tr("Every trigger")} }
                        option { value: "problems", selected: which == Which::Problems, {trf!("With a problem ({count})", count = broken)} }
                        option { value: "off", selected: which == Which::Off, {tr("Switched off")} }
                    }
                }
                label { class: "props-row",
                    span { {tr("What it does")} }
                    select {
                        onchange: move |e| filter.write().action = ActionKind::from_key(&e.value()),
                        option { value: "", selected: action.is_none(), {tr("Anything")} }
                        for k in used {
                            option { key: "{k.info().0}", value: k.info().0, selected: action == Some(k), {tr(k.info().1)} }
                        }
                    }
                }
            }
            p { class: "studio-muted", role: "status",
                if total == 0 {
                    {tr("This course has no triggers yet.")}
                } else {
                    {trf!("{shown} of {total} triggers", shown = list.len(), total = total)}
                }
            }
            match said() {
                Some(Ok(m)) => rsx! { p { class: "studio-notice", role: "status", "{m}" } },
                Some(Err(m)) => rsx! { p { class: "studio-error", role: "alert", "{m}" } },
                None => rsx! {},
            }
            if !list.is_empty() {
                div { class: "color-fix-all",
                    button {
                        r#type: "button",
                        class: "studio-button small ghost",
                        onclick: move |_| {
                            let keys: Vec<Key> = found.peek().iter().map(Row::key).collect();
                            ticked.write().extend(keys);
                        },
                        {tr("Tick all")}
                    }
                    button { r#type: "button", class: "studio-button small ghost", onclick: move |_| ticked.write().clear(), {tr("Untick all")} }
                }
                ul { class: "find-results", "aria-label": tr("Triggers"),
                    for r in list.iter().take(SHOWN).cloned() {
                        RowView {
                            key: "{r.slide}-{r.trigger.id}",
                            on: ticked.read().contains(&r.key()),
                            on_toggle: { let key = r.key(); move |on: bool| { if on { ticked.write().insert(key.clone()); } else { ticked.write().remove(&key); } } },
                            on_edit: {
                                let r = r.clone();
                                move |_| ui.trigger_editor.set(Some(TriggerDraft { slide: r.slide.clone(), trigger: r.trigger.clone(), is_new: false, selected: None }))
                            },
                            on_go: {
                                let r = r.clone();
                                move |_| {
                                    let owner = {
                                        let course = doc.course.peek();
                                        course.find_slide(&r.slide).map(|s| owner_of(&r.trigger.event, &Lookup::new(&course, s)))
                                    };
                                    ui.story.set(false);
                                    doc.slide.set(r.slide.clone());
                                    doc.edit_layer(None);
                                    doc.select(match owner { Some(Owner::Block(id)) => vec![id], _ => vec![] });
                                    if !*ui.triggers_pane.peek() {
                                        super::toggle_pane(ui);
                                    }
                                    ui.trigger_list.set(false);
                                }
                            },
                            row: r,
                        }
                    }
                }
                if list.len() > SHOWN {
                    p { class: "studio-muted", {trf!("{count} more are not listed. Tick all includes them; search to see them.", count = list.len() - SHOWN)} }
                }
            }
            div { class: "dialog-actions",
                button { r#type: "button", class: "studio-button ghost", disabled: chosen == 0, onclick: move |_| bulk(Bulk::Enable(true)), {tr("Switch on")} }
                button { r#type: "button", class: "studio-button ghost", disabled: chosen == 0, onclick: move |_| bulk(Bulk::Enable(false)), {tr("Switch off")} }
                button { r#type: "button", class: "studio-button", disabled: chosen == 0, onclick: move |_| bulk(Bulk::Delete), {trf!("Delete {count}", count = chosen)} }
            }
        }
    }
}

#[component]
fn RowView(row: Row, on: bool, on_toggle: EventHandler<bool>, on_edit: EventHandler<()>, on_go: EventHandler<()>) -> Element {
    let name = row.trigger.name.clone().unwrap_or_else(|| row.sentence.clone());
    rsx! {
        li { class: if row.trigger.enabled { "find-result" } else { "find-result trigger-row-off" },
            input { r#type: "checkbox", checked: on, "aria-label": trf!("Tick: {name}", name = name), onchange: move |e| on_toggle.call(e.checked()) }
            div { class: "find-result-text",
                p {
                    if row.trigger.name.is_some() { strong { "{name}: " } }
                    "{row.sentence}"
                }
                small { class: "studio-muted",
                    "{row.place}"
                    if !row.trigger.enabled { " · " {tr("Switched off")} }
                }
                for (i , p) in row.problems.iter().enumerate() {
                    small { key: "{i}", class: "trigger-missing trigger-row-problem", "⚠ {p}" }
                }
            }
            button { r#type: "button", class: "review-link-button", "aria-label": trf!("Edit: {name}", name = name), onclick: move |_| on_edit.call(()), {tr("Edit")} }
            button { r#type: "button", class: "review-link-button", "aria-label": trf!("Go to: {name}", name = name), onclick: move |_| on_go.call(()), {tr("Go to it")} }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::lookup::fixture::{course, id};
    use super::super::model::new_trigger;
    use super::*;
    use scormcraft_core::schema::{TriggerAction, TriggerEvent};

    /// Welcome: a good jump, one to a slide that is gone, and one that is off
    /// and does nothing. Done: a good one.
    fn sample() -> Course {
        let mut c = course();
        let click = || TriggerEvent::Click { target_id: id(4) };
        let mut off = new_trigger(click(), vec![]);
        off.enabled = false;
        let slides = &mut c.scenes[0].slides;
        slides[0].base.triggers = vec![
            new_trigger(click(), vec![TriggerAction::GoToSlide { slide_id: id(7) }]),
            new_trigger(click(), vec![TriggerAction::GoToSlide { slide_id: id(99) }]),
            off,
        ];
        slides[1].base.triggers = vec![new_trigger(TriggerEvent::SlideStart, vec![TriggerAction::ExitCourse])];
        c
    }

    fn count(c: &Course, f: Filter) -> usize {
        rows(c).iter().filter(|r| shows(&f, r)).count()
    }

    #[test]
    fn the_list_covers_every_slide_and_flags_what_is_broken() {
        let c = sample();
        let all = rows(&c);
        assert_eq!(all.iter().map(|r| r.place.as_str()).collect::<Vec<_>>(), ["Slide 1: Welcome", "Slide 1: Welcome", "Slide 1: Welcome", "Slide 2: Done"]);
        assert_eq!(all.iter().map(|r| r.problems.is_empty()).collect::<Vec<_>>(), [true, false, false, true], "a missing slide, and no action at all");
    }

    #[test]
    fn filters_narrow_the_list_together() {
        let c = sample();
        assert_eq!(count(&c, Filter::default()), 4);
        assert_eq!(count(&c, Filter { which: Which::Problems, ..Default::default() }), 2);
        assert_eq!(count(&c, Filter { which: Which::Off, ..Default::default() }), 1);
        assert_eq!(count(&c, Filter { action: Some(ActionKind::GoToSlide), ..Default::default() }), 2);
        assert_eq!(count(&c, Filter { action: Some(ActionKind::GoToSlide), which: Which::Problems, ..Default::default() }), 1);
        assert_eq!(count(&c, Filter { text: " CLICKS START ".into(), ..Default::default() }), 3, "the button's name, in its sentence");
        assert_eq!(count(&c, Filter { text: "welcome".into(), ..Default::default() }), 3, "the slide's name");
    }

    #[test]
    fn many_change_at_once() {
        let c = sample();
        let keys: BTreeSet<Key> = rows(&c).iter().filter(|r| !r.problems.is_empty()).map(Row::key).collect();
        let (next, n) = apply(&c, &keys, Bulk::Enable(false));
        assert_eq!((n, count(&next, Filter { which: Which::Off, ..Default::default() })), (1, 2), "one was off already");
        let (next, n) = apply(&c, &keys, Bulk::Delete);
        assert_eq!((n, rows(&next).len(), count(&next, Filter { which: Which::Problems, ..Default::default() })), (2, 2, 0));
    }
}
