//! Spelling: misspelt words are underlined on the slide, the right-click menu
//! suggests what they might have been, and Check Spelling (F7) walks every
//! text in the course. All of it works offline, from the word lists in
//! `scormcraft-spell`.
//!
//! While a text is being typed in, the browser's own checker underlines it.
//! The author's own words are kept in this browser or app, not in the course.

use std::collections::BTreeSet;
use std::rc::Rc;

use dioxus::prelude::*;
use scormcraft_core::schema::{BlockKind, Course};
use scormcraft_edit::find::{self, CourseText, Hit};
use scormcraft_edit::Op;
use scormcraft_render::components::{Marker, WordMarks};
use scormcraft_spell::{entry, lists, listed, List, Speller};

use super::dialog::Dialog;
use super::find_replace::{go_to, kind_name, place_name};
use super::ui::Ui;
use super::{actions, Doc};
use crate::i18n::tr;
use crate::trf;

/// Local-storage keys: the author's own words, and whether the slide shows
/// misspelt ones.
const WORDS: &str = "scormcraft.words";
const MARKS: &str = "scormcraft.spelling";

/// What the studio checks spelling with.
#[derive(Clone, Copy, PartialEq)]
pub struct Spelling {
    speller: Signal<Loaded>,
    /// Words the author added to their dictionary.
    mine: Signal<BTreeSet<String>>,
    /// Words to leave alone until the editor closes.
    ignored: Signal<BTreeSet<String>>,
    /// Whether misspelt words are underlined on the slide.
    pub marks: Signal<bool>,
}

#[derive(Clone)]
enum Loaded {
    Loading,
    /// There is no word list for the course's language.
    NoList,
    /// The list could not be fetched.
    Failed,
    Ready(Rc<Speller>),
}

impl Spelling {
    pub fn new() -> Self {
        Self { speller: Signal::new(Loaded::Loading), mine: Signal::new(BTreeSet::new()), ignored: Signal::new(BTreeSet::new()), marks: Signal::new(true) }
    }

    pub fn toggle_marks(self) {
        let mut marks = self.marks;
        marks.toggle();
        crate::page::storage_set(MARKS, if *marks.peek() { "on" } else { "off" });
    }

    /// What turns a word down; `None` until a word list is ready. Reading it
    /// redraws the caller when the list or the author's words change.
    fn checker(self) -> Option<impl Fn(&str) -> bool + Clone> {
        let Loaded::Ready(speller) = self.speller.read().clone() else { return None };
        let (mine, ignored) = (self.mine.read().clone(), self.ignored.read().clone());
        Some(move |w: &str| !speller.knows(w) && !listed(&mine, w) && !listed(&ignored, w))
    }

    fn suggest(self, word: &str) -> Vec<String> {
        match &*self.speller.peek() {
            Loaded::Ready(s) => s.suggest(word),
            _ => Vec::new(),
        }
    }

    fn add(self, word: &str) {
        self.keep(|mine| { mine.insert(entry(word)); });
    }

    /// Change the author's own words, and store them.
    fn keep(self, change: impl FnOnce(&mut BTreeSet<String>)) {
        let mut mine = self.mine;
        change(&mut mine.write());
        let words = mine.peek().clone();
        if let Ok(json) = serde_json::to_string(&words) {
            crate::page::storage_set(WORDS, &json);
        }
    }

    fn ignore(self, word: &str) {
        let mut ignored = self.ignored;
        ignored.write().insert(entry(word));
    }
}

/// The files of a word list. The browser fetches them the first time.
#[cfg(target_arch = "wasm32")]
async fn files(list: List) -> Option<(String, String)> {
    let (aff, dic) = scormcraft_spell::addresses(list);
    let get = |url: String| async move {
        let res = gloo_net::http::Request::get(&url).send().await.ok().filter(|r| r.ok())?;
        res.text().await.ok()
    };
    Some((get(aff).await?, get(dic).await?))
}

#[cfg(not(target_arch = "wasm32"))]
async fn files(list: List) -> Option<(String, String)> {
    let (aff, dic) = scormcraft_spell::built_in(list);
    Some((aff.to_owned(), dic.to_owned()))
}

/// Keep the word list the one for the course's language.
pub fn use_language(doc: Doc, ui: Ui) {
    use_hook(|| {
        let Spelling { mut mine, mut marks, .. } = ui.spelling;
        spawn(async move {
            if let Some(words) = crate::page::storage_get(WORDS).await.and_then(|s| serde_json::from_str(&s).ok()) {
                mine.set(words);
            }
            marks.set(crate::page::storage_get(MARKS).await.as_deref() != Some("off"));
        });
    });
    let language = use_memo(move || doc.locale());
    let mut speller = ui.spelling.speller;
    use_resource(move || {
        let wanted = lists(&language.read());
        async move {
            if wanted.is_empty() {
                speller.set(Loaded::NoList);
                return;
            }
            speller.set(Loaded::Loading);
            let mut got = Vec::new();
            for list in wanted {
                match files(*list).await {
                    Some(f) => got.push(f),
                    None => return speller.set(Loaded::Failed),
                }
            }
            let made = Speller::new(got.iter().map(|(a, d)| (a.as_str(), d.as_str())));
            speller.set(made.map_or(Loaded::Failed, |s| Loaded::Ready(Rc::new(s))));
        }
    });
}

/// Underline misspelt words in the slide drawn below the caller.
pub fn use_marks(ui: Ui) {
    let marks = use_memo(move || {
        let spelling = ui.spelling;
        let bad = (spelling.marks)().then(|| spelling.checker()).flatten()?;
        Some(Marker(Rc::new(move |html: &str| find::mark_words(html, "misspelt", &bad))))
    });
    use_context_provider(|| WordMarks(marks));
}

/// A misspelt word in the course.
#[derive(Clone, PartialEq)]
struct Issue {
    text: Rc<CourseText>,
    nth: usize,
    hit: Hit,
}

/// Whether a text is one to check: in `language`, and not a list of answers
/// to accept, which may hold misspellings on purpose. Texts with only one
/// version (names, notes) are in the course's `own` language.
fn checked(t: &CourseText, language: &str, own: &str) -> bool {
    t.locale.as_deref().unwrap_or(own) == language && !t.path.contains("/acceptedAnswers/")
}

/// Most misspelt words listed at once; the rest follow as these are dealt with.
const LISTED: usize = 1_000;

/// The misspelt words in `language` of the texts `wanted` picks, found as they are asked for.
fn issues(course: &Course, language: &str, wanted: impl Fn(&CourseText) -> bool, bad: impl Fn(&str) -> bool + Clone) -> impl Iterator<Item = Issue> {
    let own = course.metadata.language.as_str();
    find::texts(course)
        .into_iter()
        .filter(|t| checked(t, language, own) && wanted(t))
        .collect::<Vec<_>>()
        .into_iter()
        .flat_map(move |t| {
            let t = Rc::new(t);
            find::misspellings(&t.text, t.html, bad.clone()).into_iter().map(move |m| Issue { text: t.clone(), nth: m.nth, hit: m.hit })
        })
}

/// Make `with` of the word at each of `at`, as one undo step.
fn change(doc: Doc, at: &[Issue], word: &str, with: &str) -> Result<(), String> {
    let places: Vec<(&CourseText, usize)> = at.iter().map(|i| (&*i.text, i.nth)).collect();
    let next = find::correct(&doc.course.peek(), &places, word, with).map_err(|e| e.to_string())?;
    if doc.edit(Op::ReplaceCourse { course: Box::new(next) }, None) {
        doc.seal();
        return Ok(());
    }
    Err(doc.last_error.peek().clone().unwrap_or_default())
}

/// Check Spelling: one misspelt word at a time, with what to do about it.
#[component]
pub fn CheckSpelling() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let spelling = ui.spelling;
    // Words passed over this once, by where they are.
    let mut passed = use_signal(BTreeSet::<(String, usize)>::new);
    let mut failed = use_signal(|| None::<String>);
    let left = use_memo(move || {
        let bad = spelling.checker()?;
        let passed = passed.read();
        Some(issues(&doc.course.read(), &doc.locale(), |_| true, bad).filter(|i| !passed.contains(&(i.text.path.clone(), i.nth))).take(LISTED).collect::<Vec<_>>())
    });
    let now = use_memo(move || left.read().as_ref().and_then(|l| l.first().cloned()));
    let options = use_memo(move || now.read().as_ref().map(|i| spelling.suggest(&i.hit.found)).unwrap_or_default());
    // What the author typed instead; the first suggestion until they do.
    let mut typed = use_signal(|| None::<String>);
    let with = typed().or_else(|| options.read().first().cloned()).unwrap_or_default();
    let mut next = move || {
        typed.set(None);
        failed.set(None);
    };
    let mut fix = move |with: String, all: bool| {
        let Some(issue) = now.peek().clone() else { return };
        let word = issue.hit.found.clone();
        let at: Vec<Issue> = if all { left.peek().iter().flatten().filter(|i| i.hit.found == word).cloned().collect() } else { vec![issue] };
        match change(doc, &at, &word, with.trim()) {
            Ok(()) => next(),
            Err(e) => failed.set(Some(e)),
        }
    };
    let count = left.read().as_ref().map_or(0, Vec::len);
    let shown = if count == LISTED { format!("{count}+") } else { count.to_string() };
    let same = now.read().as_ref().map_or(0, |n| left.read().iter().flatten().filter(|i| i.hit.found == n.hit.found).count());
    let ready = !with.trim().is_empty();
    let state = spelling.speller.read().clone();

    rsx! {
        Dialog { title: tr("Check spelling"), wide: true, on_close: move |_| ui.spelling_dialog.set(false),
            match (state, now.read().clone()) {
                (Loaded::Loading, _) => rsx! { p { class: "studio-muted", role: "status", {tr("Getting the word list…")} } },
                (Loaded::Failed, _) => rsx! { p { class: "studio-error", role: "alert", {tr("The word list could not be fetched. Check your connection and open the course again.")} } },
                (Loaded::NoList, _) => rsx! { p { class: "studio-muted", role: "status", {tr("SCORMCraft has a word list for English only, for now. Your browser still checks text as you type it.")} } },
                (Loaded::Ready(_), None) => rsx! { p { class: "studio-notice", role: "status", {tr("No misspelt words.")} } },
                (Loaded::Ready(_), Some(issue)) => {
                    let word = issue.hit.found.clone();
                    let place = format!("{} · {}", place_name(&issue.text.place), kind_name(issue.text.kind));
                    let on_slide = matches!(issue.text.place, find::Place::Slide { .. });
                    let (w1, w2) = (word.clone(), word.clone());
                    let key = (issue.text.path.clone(), issue.nth);
                    rsx! {
                        p { class: "studio-muted", role: "status", {trf!("{count} to look at", count = shown)} }
                        div { class: "spelling-now",
                            p { "{issue.hit.before}" mark { "{word}" } "{issue.hit.after}" }
                            small { class: "studio-muted", "{place}" }
                            if on_slide {
                                button { r#type: "button", class: "review-link-button",
                                    onclick: { let t = issue.text.clone(); move |_| { go_to(doc, ui, &t); ui.spelling_dialog.set(false); } },
                                    {tr("Go to it")}
                                }
                            }
                        }
                        if !options.read().is_empty() {
                            div { class: "spelling-options", role: "group", "aria-label": tr("Suggestions"),
                                for s in options.read().iter().cloned() {
                                    button { key: "{s}", r#type: "button", class: "studio-button small ghost", "aria-pressed": "{s == with}",
                                        onclick: { let s = s.clone(); move |_| typed.set(Some(s.clone())) },
                                        ondoubleclick: { let s = s.clone(); move |_| fix(s.clone(), false) },
                                        "{s}"
                                    }
                                }
                            }
                        }
                        label { class: "props-row",
                            span { {tr("Change to")} }
                            input { r#type: "text", value: "{with}", spellcheck: "false", oninput: move |e| typed.set(Some(e.value())) }
                        }
                        if let Some(m) = failed() {
                            p { class: "studio-error", role: "alert", "{m}" }
                        }
                        div { class: "spelling-actions",
                            button { r#type: "button", class: "studio-button", disabled: !ready, onclick: { let w = with.clone(); move |_| fix(w.clone(), false) }, {tr("Change")} }
                            if same > 1 {
                                button { r#type: "button", class: "studio-button ghost", disabled: !ready, onclick: { let w = with.clone(); move |_| fix(w.clone(), true) }, {trf!("Change all {count}", count = same)} }
                            }
                            button { r#type: "button", class: "studio-button ghost", onclick: move |_| { passed.write().insert(key.clone()); next(); }, {tr("Ignore")} }
                            button { r#type: "button", class: "studio-button ghost", onclick: move |_| { spelling.ignore(&w1); next(); }, {tr("Ignore everywhere")} }
                            button { r#type: "button", class: "studio-button ghost", onclick: move |_| { spelling.add(&w2); next(); }, {tr("Add to my dictionary")} }
                        }
                    }
                }
            }
            MyWords {}
            div { class: "dialog-actions",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| ui.spelling_dialog.set(false), {tr("Close")} }
            }
        }
    }
}

/// The author's own words, to take one out again.
#[component]
fn MyWords() -> Element {
    let ui = use_context::<Ui>();
    let spelling = ui.spelling;
    let words: Vec<String> = spelling.mine.read().iter().cloned().collect();
    if words.is_empty() {
        return rsx! {};
    }
    rsx! {
        details { class: "spelling-mine",
            summary { {trf!("My dictionary ({count})", count = words.len())} }
            ul {
                for w in words {
                    li { key: "{w}",
                        "{w}"
                        button { r#type: "button", class: "review-link-button", "aria-label": trf!("Remove {name}", name = w),
                            onclick: { let w = w.clone(); move |_| spelling.keep(|mine| { mine.remove(&w); }) },
                            {tr("Remove")}
                        }
                    }
                }
            }
        }
    }
}

/// How many of a text's misspelt words the right-click menu has room for.
const IN_MENU: usize = 2;
const SUGGESTIONS_IN_MENU: usize = 3;

/// The selected text's misspelt words, and what they might have been.
#[derive(Clone, PartialEq)]
pub struct Fixes(Vec<(Issue, Vec<String>)>);

impl Fixes {
    pub fn for_selection(doc: Doc, ui: Ui) -> Self {
        let spelling = ui.spelling;
        let selected = actions::selected_blocks(doc);
        let [block] = selected.as_slice() else { return Self(Vec::new()) };
        if block.base.locked || !matches!(block.kind, BlockKind::Text { .. }) {
            return Self(Vec::new());
        }
        let Some(bad) = (*spelling.marks.peek()).then(|| spelling.checker()).flatten() else { return Self(Vec::new()) };
        let mut seen = BTreeSet::new();
        let found = issues(&doc.course.peek(), &doc.locale(), |t| t.block.as_ref() == Some(block.id()), bad)
            .filter(|i| seen.insert(i.hit.found.clone()))
            .take(IN_MENU)
            .map(|i| {
                let options = spelling.suggest(&i.hit.found).into_iter().take(SUGGESTIONS_IN_MENU).collect();
                (i, options)
            })
            .collect();
        Self(found)
    }

    /// How many rows these add to the menu.
    pub fn rows(&self) -> usize {
        if self.0.is_empty() { 0 } else { 2 + self.0.iter().map(|(_, o)| 3 + o.len()).sum::<usize>() }
    }
}

/// The top of the canvas's right-click menu.
#[component]
pub fn MenuFixes(fixes: Fixes, on_close: EventHandler<()>) -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let spelling = ui.spelling;
    let Fixes(found) = fixes;
    if found.is_empty() {
        return rsx! {};
    }
    rsx! {
        for (issue , options) in found {
            div { key: "{issue.nth}", class: "spelling-menu", role: "group", "aria-label": trf!("Spelling of “{word}”", word = issue.hit.found),
                span { class: "spelling-menu-word", "{issue.hit.found}" }
                for s in options {
                    button { key: "{s}", r#type: "button", role: "menuitem", class: "spelling-menu-fix",
                        onclick: { let (issue, s) = (issue.clone(), s.clone()); move |_| {
                            let _ = change(doc, std::slice::from_ref(&issue), &issue.hit.found, &s);
                            on_close.call(());
                        } },
                        "{s}"
                    }
                }
                button { r#type: "button", role: "menuitem", onclick: { let w = issue.hit.found.clone(); move |_| { spelling.ignore(&w); on_close.call(()); } }, {tr("Ignore everywhere")} }
                button { r#type: "button", role: "menuitem", onclick: { let w = issue.hit.found.clone(); move |_| { spelling.add(&w); on_close.call(()); } }, {tr("Add to my dictionary")} }
            }
        }
        button { r#type: "button", role: "menuitem", onclick: move |_| { ui.spelling_dialog.set(true); on_close.call(()); }, {tr("Check spelling…")} }
        hr {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn texts_in_the_courses_language_are_checked_and_accepted_answers_are_not() {
        let id = |n: u32| format!("{n:08x}-0000-4000-8000-000000000000");
        let course: Course = serde_json::from_value(json!({
            "id": id(1), "metadata": { "title": { "en": "Saftey" }, "language": "en" },
            "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "Quiz", "type": "quiz", "notes": "Recieve it.",
                "question": { "id": id(4), "type": "fill-in-blank", "prompt": { "en": "Teh capital?", "fr": "La capitale ?" },
                    "acceptedAnswers": [{ "value": "Pariss" }] } }] }]
        })).unwrap();
        let speller = Speller::new(lists("en").iter().map(|l| scormcraft_spell::built_in(*l))).unwrap();
        let found: Vec<String> = issues(&course, "en", |_| true, |w: &str| !speller.knows(w)).map(|i| i.hit.found).collect();
        assert_eq!(found, ["Saftey", "Recieve", "Teh"]);
        // Editing the French: its own texts only, not the notes, which are English.
        let french: Vec<String> = issues(&course, "fr", |_| true, |_: &str| true).map(|i| i.hit.found).collect();
        assert_eq!(french, ["La", "capitale"]);
    }

    #[test]
    fn a_long_text_is_kept_once_for_all_its_words() {
        let id = |n: u32| format!("{n:08x}-0000-4000-8000-000000000000");
        let course: Course = serde_json::from_value(json!({
            "id": id(1), "metadata": { "title": { "en": "Safety" }, "language": "en" },
            "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "Quiz", "type": "quiz",
                "question": { "id": id(4), "type": "true-false", "prompt": { "en": "qzx ".repeat(5_000) }, "correctAnswer": true } }] }]
        })).unwrap();
        let found: Vec<Issue> = issues(&course, "en", |_| true, |w: &str| w == "qzx").take(LISTED).collect();
        assert_eq!(found.len(), LISTED);
        assert!(found.iter().all(|i| Rc::ptr_eq(&i.text, &found[0].text)));
        assert_eq!(issues(&course, "en", |_| false, |_: &str| true).count(), 0);
    }
}
