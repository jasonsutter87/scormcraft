//! Find and Replace (⌘F): search every text in the course, jump to one, or
//! replace the ones that are ticked, as one undo step.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use scormcraft_edit::find::{self, CourseText, Hit, Place, Query, TextKind};
use scormcraft_edit::{find_block, Op};

use super::dialog::{Dialog, Toggle};
use super::ui::Ui;
use super::Doc;
use crate::i18n::tr;
use crate::trf;

/// Rows drawn at once; the rest are counted, and still replaced.
const SHOWN: usize = 200;

/// The search, kept while the editor is open so ⌘F comes back to it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Terms {
    pub query: Query,
    pub with: String,
}

pub(super) fn kind_name(k: TextKind) -> &'static str {
    match k {
        TextKind::Text => tr("Text"),
        TextKind::Label => tr("Label"),
        TextKind::Question => tr("Question"),
        TextKind::Answer => tr("Answer"),
        TextKind::Feedback => tr("Feedback"),
        TextKind::AltText => tr("Alt text"),
        TextKind::Name => tr("Name"),
        TextKind::Description => tr("Description"),
        TextKind::Notes => tr("Notes"),
        TextKind::Subtitle => tr("Subtitle"),
        TextKind::Glossary => tr("Glossary"),
        TextKind::Resource => tr("Resource"),
    }
}

pub(super) fn place_name(p: &Place) -> String {
    match p {
        Place::Slide { number, name, .. } => trf!("Slide {n}: {name}", n = number, name = name),
        Place::Master(name) => trf!("Master: {name}", name = name),
        Place::Component(name) => trf!("Component: {name}", name = name),
        Place::Pool(name) => trf!("Question pool: {name}", name = name),
        Place::Course => tr("Whole course").to_owned(),
    }
}

/// Show a text in the editor: its slide, its layer, and its object selected.
pub(super) fn go_to(mut doc: Doc, mut ui: Ui, t: &CourseText) {
    let Place::Slide { id, .. } = &t.place else { return };
    ui.story.set(false);
    doc.slide.set(id.clone());
    doc.edit_layer(t.layer.clone());
    let block = t.block.clone().filter(|b| find_block(&doc.course.peek(), b).is_some());
    doc.select(block.into_iter().collect());
    match t.kind {
        TextKind::Notes => ui.show(crate::editor::dock::PanelId::Notes),
        _ => ui.show(crate::editor::dock::PanelId::Format),
    }
    ui.find_dialog.set(false);
}

#[component]
pub fn FindReplace() -> Element {
    let mut ui = use_context::<Ui>();
    let doc = use_context::<Doc>();
    let mut terms = ui.find_terms;
    // Texts left out of the replacement, by where they are.
    let mut skipped = use_signal(BTreeSet::<String>::new);
    let mut said = use_signal(|| None::<Result<String, String>>);
    let texts = use_memo(move || find::texts(&doc.course.read()));
    let found = use_memo(move || {
        let q = terms.read().query.clone();
        texts.read().iter().filter_map(|t| Some((t.clone(), find::find_in(t, &q))).filter(|(_, h)| !h.is_empty())).collect::<Vec<(CourseText, Vec<Hit>)>>()
    });
    let mut search = move |f: &dyn Fn(&mut Query)| {
        f(&mut terms.write().query);
        skipped.write().clear();
        said.set(None);
    };
    let Terms { query, with } = terms();
    let rows = found.read();
    let total: usize = rows.iter().map(|(_, h)| h.len()).sum();
    let chosen: usize = rows.iter().filter(|(t, _)| !skipped.read().contains(&t.path)).map(|(_, h)| h.len()).sum();

    let replace = move |_| {
        let Terms { query, with } = terms.peek().clone();
        let picked: Vec<CourseText> = found.peek().iter().map(|(t, _)| t.clone()).filter(|t| !skipped.peek().contains(&t.path)).collect();
        let result = find::replace(&doc.course.peek(), &picked, &query, &with);
        said.set(Some(match result {
            Ok((course, n)) => {
                if doc.edit(Op::ReplaceCourse { course: Box::new(course) }, None) {
                    doc.seal();
                    Ok(trf!("Replaced {count}. Undo brings them back.", count = n))
                } else {
                    Err(doc.last_error.peek().clone().unwrap_or_default())
                }
            }
            Err(e) => Err(trf!("Nothing was replaced, because the course would no longer be valid: {reason}", reason = e)),
        }));
    };

    rsx! {
        Dialog { title: tr("Find and replace"), wide: true, field_first: true, on_close: move |_| ui.find_dialog.set(false),
            div { class: "find-fields",
                label { class: "props-row",
                    span { {tr("Find")} }
                    input {
                        r#type: "text",
                        value: "{query.find}",
                        onmounted: move |e| { spawn(async move { let _ = e.set_focus(true).await; }); },
                        oninput: move |e| search(&|q| q.find = e.value()),
                    }
                }
                label { class: "props-row",
                    span { {tr("Replace with")} }
                    input { r#type: "text", value: "{with}", oninput: move |e| terms.write().with = e.value() }
                }
            }
            div { class: "find-options",
                Toggle { label: tr("Match case"), value: query.match_case, on_change: move |v| search(&|q| q.match_case = v) }
                Toggle { label: tr("Whole words only"), value: query.whole_word, on_change: move |v| search(&|q| q.whole_word = v) }
            }
            p { class: "studio-muted", role: "status",
                if query.find.is_empty() {
                    {tr("Searches slides, layers, masters, questions, feedback, alt text, notes, subtitles and the glossary.")}
                } else if total == 0 {
                    {tr("No matches.")}
                } else {
                    {trf!("{matches} match(es) in {texts} text(s)", matches = total, texts = rows.len())}
                }
            }
            match said() {
                Some(Ok(m)) => rsx! { p { class: "studio-notice", role: "status", "{m}" } },
                Some(Err(m)) => rsx! { p { class: "studio-error", role: "alert", "{m}" } },
                None => rsx! {},
            }
            if !rows.is_empty() {
                div { class: "color-fix-all",
                    button { r#type: "button", class: "studio-button small ghost", onclick: move |_| skipped.write().clear(), {tr("Tick all")} }
                    button {
                        r#type: "button",
                        class: "studio-button small ghost",
                        onclick: move |_| {
                            let all = found.peek().iter().map(|(t, _)| t.path.clone()).collect();
                            skipped.set(all);
                        },
                        {tr("Untick all")}
                    }
                }
                ul { class: "find-results", "aria-label": tr("Matches"),
                    for (t , hits) in rows.iter().take(SHOWN).cloned() {
                        Found {
                            key: "{t.path}",
                            on: !skipped.read().contains(&t.path),
                            text: t.clone(),
                            hits,
                            on_toggle: { let path = t.path.clone(); move |on: bool| { if on { skipped.write().remove(&path); } else { skipped.write().insert(path.clone()); } } },
                            on_go: move |_| go_to(doc, ui, &t),
                        }
                    }
                }
                if rows.len() > SHOWN {
                    p { class: "studio-muted", {trf!("{count} more texts are not listed. Replace changes them too.", count = rows.len() - SHOWN)} }
                }
            }
            div { class: "dialog-actions",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| ui.find_dialog.set(false), {tr("Close")} }
                button { r#type: "button", class: "studio-button", disabled: chosen == 0, onclick: replace, {trf!("Replace {count}", count = chosen)} }
            }
        }
    }
}

/// One text with its matches: the first in context, and how many more.
#[component]
fn Found(text: CourseText, hits: Vec<Hit>, on: bool, on_toggle: EventHandler<bool>, on_go: EventHandler<()>) -> Element {
    let place = place_name(&text.place);
    let on_slide = matches!(text.place, Place::Slide { .. });
    let Some(first) = hits.first() else { return rsx! {} };
    let label = trf!("Replace in {place}", place = place);
    rsx! {
        li { class: "find-result",
            input { r#type: "checkbox", checked: on, "aria-label": "{label}", onchange: move |e| on_toggle.call(e.checked()) }
            div { class: "find-result-text",
                p { "{first.before}" mark { "{first.found}" } "{first.after}" }
                small { class: "studio-muted",
                    "{place} · {kind_name(text.kind)}"
                    if hits.len() > 1 { " · " {trf!("{count} matches", count = hits.len())} }
                }
            }
            if on_slide {
                button { r#type: "button", class: "review-link-button", onclick: move |_| on_go.call(()), {tr("Go to it")} }
            }
        }
    }
}
