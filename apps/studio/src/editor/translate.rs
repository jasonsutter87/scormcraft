//! Courses in more than one language: the language being edited, the
//! course's languages, and translation files to and from translators.

use dioxus::prelude::*;
use scormcraft_core::schema::Course;
use scormcraft_core::LocaleKey;
use scormcraft_edit::Op;
use scormcraft_translate::{Format, ImportReport, Unit, LANGUAGES};

use super::Doc;
use crate::i18n::tr;
use crate::trf;

/// A language's own name, or its code when it isn't one the studio lists.
fn label(code: &str) -> String {
    scormcraft_translate::language_name(code).map_or_else(|| code.to_owned(), |n| format!("{n} ({code})"))
}

/// Which language is being edited, in the status bar. Shown once the course
/// has a second language.
#[component]
pub fn LanguageSwitch() -> Element {
    let mut doc = use_context::<Doc>();
    let locales: Vec<String> = doc.course.read().metadata.supported_locales.iter().map(|l| l.to_string()).collect();
    if locales.len() < 2 {
        return rsx! {};
    }
    let current = doc.locale();
    let primary = doc.course.read().metadata.language.to_string();
    rsx! {
        label { class: "statusbar-language",
            span { {tr("Editing in")} }
            select {
                "aria-label": tr("Language being edited"),
                title: tr("Text you type goes into this language. The course's own language is the one learners fall back to."),
                onchange: move |e: FormEvent| {
                    let value = e.value();
                    doc.edit_locale.set(Some(value).filter(|v| *v != primary));
                },
                for l in locales {
                    option { key: "{l}", value: "{l}", lang: "{l}", selected: l == current, {label(&l)} }
                }
            }
        }
    }
}

fn format_of(key: &str) -> Format {
    match key {
        "xliff2" => Format::Xliff20,
        "csv" => Format::Csv,
        _ => Format::Xliff12,
    }
}

/// The Translation card of the Export page: add languages, send the text to
/// translators, bring a translation back.
#[component]
pub fn TranslationCard() -> Element {
    let mut doc = use_context::<Doc>();
    let mut add = use_signal(String::new);
    let mut target = use_signal(String::new);
    let mut format = use_signal(|| "xliff12");
    let mut import_lang = use_signal(String::new);
    let mut message = use_signal(|| None::<(bool, String)>);
    let mut report = use_signal(|| None::<ImportReport>);

    let course = doc.course.read().clone();
    let primary = course.metadata.language.to_string();
    let others: Vec<String> = course.metadata.supported_locales.iter().map(|l| l.to_string()).filter(|l| *l != primary).collect();
    let target_now = if others.contains(&target()) { target() } else { others.first().cloned().unwrap_or_default() };

    let add_language = move |_| {
        let Ok(key) = LocaleKey::try_from(add().as_str()) else { return };
        let mut metadata = doc.course.read().metadata.clone();
        if !metadata.supported_locales.contains(&key) {
            metadata.supported_locales.push(key);
            doc.edit(Op::SetMetadata { metadata }, None);
        }
        target.set(add());
        add.set(String::new());
    };

    let target_for_export = target_now.clone();
    let download = move |_| {
        let Ok(locale) = LocaleKey::try_from(target_for_export.as_str()) else { return };
        let fmt = format_of(format());
        let text = scormcraft_translate::export(&doc.course.read(), Some(&locale), fmt);
        let name = format!("translation-{locale}.{}", fmt.extension());
        let mime = if fmt == Format::Csv { "text/csv" } else { "application/xliff+xml" };
        spawn(async move {
            let saved = crate::page::save_file(&name, mime, text.into_bytes()).await;
            message.set(Some(if saved { (true, trf!("Saved {name}.", name = name)) } else { (false, tr("Not saved.").into()) }));
        });
    };

    let import = move |e: FormEvent| async move {
        let Some(file) = e.files().into_iter().next() else { return };
        report.set(None);
        let bytes = match file.read_bytes().await {
            Ok(b) => b.to_vec(),
            Err(err) => {
                message.set(Some((false, trf!("Couldn't read {file}: {err}", file = file.name(), err = err))));
                return;
            }
        };
        let locale = LocaleKey::try_from(import_lang().as_str()).ok();
        let result = scormcraft_translate::import(&doc.course.read(), &bytes, locale.as_ref());
        match result {
            Ok(done) => {
                let n = done.report.imported;
                if n > 0 {
                    doc.edit(Op::ReplaceCourse { course: Box::new(done.course) }, None);
                    doc.edit_locale.set(Some(done.report.locale.clone()));
                }
                message.set(Some((n > 0, if n > 0 { trf!("Imported {n} text(s) in {language}.", n = n, language = done.report.locale) } else { tr("Nothing was imported.").into() })));
                report.set(Some(done.report));
            }
            Err(err) => message.set(Some((false, trf!("Couldn't import {file}: {reason}", file = file.name(), reason = err)))),
        }
    };

    let candidates = LANGUAGES.iter().filter(|(c, _, _)| !course.metadata.supported_locales.iter().any(|l| l.as_str() == *c));

    rsx! {
        div { class: "backstage-card",
            h2 { {tr("Translation")} }
            p { {tr("Keep every language of the course together. Add a language, send the text to a translator as an XLIFF or spreadsheet file, and bring the translation back. Switch the language you are editing from the status bar.")} }
            div { class: "backstage-row",
                label { class: "studio-field",
                    span { {tr("Add a language")} }
                    select { "aria-label": tr("Language to add"), value: "{add}", onchange: move |e| add.set(e.value()),
                        option { value: "", {tr("Choose…")} }
                        for (code, name, _) in candidates { option { key: "{code}", value: "{code}", lang: "{code}", "{name} ({code})" } }
                    }
                }
                button { r#type: "button", class: "studio-button ghost", disabled: add().is_empty(), onclick: add_language, {tr("Add")} }
            }
            if others.is_empty() {
                p { class: "backstage-note", {tr("This course has one language. Add another to export text for translation.")} }
            } else {
                div { class: "backstage-row",
                    label { class: "studio-field",
                        span { {tr("Translate into")} }
                        select { "aria-label": tr("Language to translate into"), onchange: move |e| target.set(e.value()),
                            for l in others.clone() { option { key: "{l}", value: "{l}", lang: "{l}", selected: l == target_now, {label(&l)} } }
                        }
                    }
                    label { class: "studio-field",
                        span { {tr("File type")} }
                        select { "aria-label": tr("Translation file type"), onchange: move |e| format.set(match e.value().as_str() { "xliff2" => "xliff2", "csv" => "csv", _ => "xliff12" }),
                            option { value: "xliff12", "XLIFF 1.2" }
                            option { value: "xliff2", "XLIFF 2.0" }
                            option { value: "csv", {tr("Spreadsheet (CSV)")} }
                        }
                    }
                    button { r#type: "button", class: "studio-button", onclick: download, {tr("Download translation file")} }
                }
            }
            label { class: "studio-button ghost studio-file",
                {tr("Import a translation…")}
                input { r#type: "file", accept: ".xlf,.xliff,.csv,application/xliff+xml,text/csv", onchange: import }
            }
            label { class: "studio-field",
                span { {tr("Language of the file")} }
                select { "aria-label": tr("Language of the translation file"), onchange: move |e| import_lang.set(e.value()),
                    option { value: "", {tr("Read it from the file")} }
                    for (code, name, _) in LANGUAGES.iter().filter(|(c, _, _)| *c != primary) { option { key: "{code}", value: "{code}", lang: "{code}", "{name} ({code})" } }
                }
            }
            p { class: "backstage-note", {tr("An imported translation can be undone in one step.")} }
            if let Some((ok, text)) = message() {
                p { class: if ok { "backstage-result" } else { "backstage-result bad" }, role: "status", "{text}" }
            }
            if let Some(r) = report() {
                ReportView { report: r }
            }
        }
    }
}

/// Texts shown at once in the side-by-side view.
const ROWS: usize = 25;

/// Each text of the course beside its translation, to read and write them
/// together. Shown once the course has a second language.
#[component]
pub fn SideBySide() -> Element {
    let doc = use_context::<Doc>();
    let mut open = use_signal(|| false);
    let others: Vec<String> = {
        let m = &doc.course.read().metadata;
        m.supported_locales.iter().filter(|l| **l != m.language).map(|l| l.to_string()).collect()
    };
    if others.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "backstage-card translate-card",
            h2 { {tr("Translate side by side")} }
            p { {tr("Every text of the course beside its translation. Type a translation here, or check one that came back from a translator.")} }
            if open() {
                Table { others }
            } else {
                button { r#type: "button", class: "studio-button", onclick: move |_| open.set(true), {tr("Show the texts")} }
            }
        }
    }
}

#[component]
fn Table(others: Vec<String>) -> Element {
    let doc = use_context::<Doc>();
    let mut picked = use_signal(|| doc.edit_locale.peek().clone().unwrap_or_default());
    let mut missing = use_signal(|| false);
    let mut search = use_signal(String::new);
    let mut page = use_signal(|| 0usize);
    let target = if others.contains(&picked()) { picked() } else { others.first().cloned().unwrap_or_default() };
    let locale = LocaleKey::try_from(target.as_str()).ok();
    let units = scormcraft_translate::units(&doc.course.read(), locale.as_ref());
    let has = |u: &Unit| u.target.as_deref().is_some_and(|t| !t.trim().is_empty());
    let done = units.iter().filter(|u| has(u)).count();

    // What the list holds is settled when it is asked for: a text that has
    // just been translated stays where it is until then.
    let wanted = (target.clone(), missing(), search().trim().to_lowercase());
    let mut kept = use_signal(|| (None, Vec::<String>::new()));
    if kept.peek().0.as_ref() != Some(&wanted) {
        let (_, only, words) = &wanted;
        let ids = units
            .iter()
            .filter(|u| !(*only && has(u)))
            .filter(|u| words.is_empty() || [&u.source, &u.context].into_iter().chain(&u.target).any(|t| t.to_lowercase().contains(words.as_str())))
            .map(|u| u.id.clone())
            .collect();
        kept.set((Some(wanted), ids));
    }
    let ids = kept.read().1.clone();
    let pages = ids.len().div_ceil(ROWS).max(1);
    let at = page().min(pages - 1);
    let by_id: std::collections::HashMap<&str, &Unit> = units.iter().map(|u| (u.id.as_str(), u)).collect();
    let rows: Vec<Unit> = ids.iter().skip(at * ROWS).take(ROWS).filter_map(|id| by_id.get(id.as_str()).map(|u| (*u).clone())).collect();
    let own = doc.course.read().metadata.language.to_string();

    rsx! {
        div { class: "translate-tools",
            label { class: "studio-field",
                span { {tr("Translation")} }
                select { "aria-label": tr("Language to translate side by side"), onchange: move |e| { picked.set(e.value()); page.set(0); },
                    for l in others { option { key: "{l}", value: "{l}", lang: "{l}", selected: l == target, {label(&l)} } }
                }
            }
            label { class: "studio-field",
                span { {tr("Find")} }
                input { r#type: "search", value: "{search}", oninput: move |e| { search.set(e.value()); page.set(0); } }
            }
            label { class: "studio-check",
                input { r#type: "checkbox", checked: missing(), onchange: move |e| { missing.set(e.checked()); page.set(0); } }
                {tr("Only what isn't translated")}
            }
        }
        p { class: "backstage-note", role: "status", {trf!("{done} of {total} texts translated", done = done, total = units.len())} }
        if rows.is_empty() {
            p { {tr("No texts to show.")} }
        }
        div { class: "translate-rows",
            for u in rows {
                Row { key: "{target}-{u.id}", unit: u, own: own.clone(), target: target.clone() }
            }
        }
        if pages > 1 {
            div { class: "translate-pages",
                button { r#type: "button", class: "studio-button ghost", disabled: at == 0, onclick: move |_| page.set(at.saturating_sub(1)), {tr("Previous")} }
                span { {trf!("Page {n} of {total}", n = at + 1, total = pages)} }
                button { r#type: "button", class: "studio-button ghost", disabled: at + 1 >= pages, onclick: move |_| page.set(at + 1), {tr("Next")} }
            }
        }
    }
}

/// The edit that makes `old` into `new`, no bigger than it has to be. Undo
/// keeps only a few steps that hold a whole course, and someone translating
/// makes hundreds.
fn smallest(old: &Course, new: Course) -> Op {
    let mut ops: Vec<Op> = old
        .slides()
        .zip(new.slides())
        .filter(|(a, b)| a != b)
        .map(|(_, b)| Op::ReplaceSlide { slide: b.clone() })
        .collect();
    if old.metadata != new.metadata {
        ops.push(Op::SetMetadata { metadata: new.metadata.clone() });
    }
    if old.question_pools != new.question_pools {
        ops.push(Op::SetQuestionPools { pools: new.question_pools.clone() });
    }
    let op = if ops.len() == 1 { ops.remove(0) } else { Op::Batch { ops } };
    // Something else may hold text too: then it is the whole course after all.
    let mut made = old.clone();
    match scormcraft_edit::History::default().apply(&mut made, op.clone(), None) {
        Ok(()) if made == new => op,
        _ => Op::ReplaceCourse { course: Box::new(new) },
    }
}

#[component]
fn Row(unit: Unit, own: String, target: String) -> Element {
    let doc = use_context::<Doc>();
    let mut error = use_signal(|| None::<String>);
    let draft = scormcraft_translate::draft(&unit);
    // What the box holds: a text that was refused stays, to be put right.
    let mut typed = use_signal(|| None::<String>);
    let shown = typed().unwrap_or_else(|| draft.text.clone());
    let before = draft.text.clone();
    let dir = |l: &str| if scormcraft_translate::is_rtl(l) { "rtl" } else { "ltr" };
    let (id, lang) = (unit.id.clone(), target.clone());
    let save = move |e: FormEvent| {
        let text = e.value();
        if text == before {
            typed.set(None);
            error.set(None);
            return;
        }
        let Ok(locale) = LocaleKey::try_from(lang.as_str()) else { return };
        let result = scormcraft_translate::set_text(&doc.course.peek(), &locale, &id, &text);
        match result {
            Ok(course) => {
                let op = smallest(&doc.course.peek(), course);
                doc.edit(op, None);
                typed.set(None);
                error.set(None);
            }
            Err(why) => {
                typed.set(Some(text));
                error.set(Some(why.to_string()));
            }
        }
    };
    let rows = (shown.chars().count().max(unit.source.chars().count()) / 45 + 1).clamp(1, 8);
    rsx! {
        div { class: "translate-row",
            small { class: "translate-where", "{unit.context}" }
            if unit.html {
                div { class: "translate-source", lang: "{own}", dir: dir(&own), dangerous_inner_html: scormcraft_render::html::sanitize(&unit.source) }
            } else {
                div { class: "translate-source", lang: "{own}", dir: dir(&own), "{unit.source}" }
            }
            div { class: "translate-target",
                textarea { rows: "{rows}", lang: "{target}", dir: dir(&target), "aria-label": trf!("Translation of: {place}", place = unit.context), "aria-invalid": error().is_some(),
                    placeholder: tr("Not translated"), value: "{shown}", onchange: save,
                    onkeydown: move |e: KeyboardEvent| if e.key() != Key::Escape { e.stop_propagation() },
                }
                if draft.tags {
                    small { class: "studio-muted", {tr("This text has formatting inside it: keep the tags, such as <strong>, around the right words.")} }
                    code { class: "translate-tags", "{unit.source}" }
                }
                if let Some(why) = error() {
                    p { class: "backstage-result bad", role: "alert", {trf!("Not saved: {reason}", reason = why)} }
                }
            }
        }
    }
}

#[component]
fn ReportView(report: ImportReport) -> Element {
    rsx! {
        div { class: "translation-report", role: "status",
            if report.other_course {
                p { class: "backstage-note", {tr("This file was made from a different course. Texts are matched by id, so check the result.")} }
            }
            if report.changed_count > 0 {
                h3 { {trf!("{n} text(s) changed since the file was made", n = report.changed_count)} }
                p { class: "backstage-note", {tr("They were imported, but the translator worked from older text. Check them.")} }
                ul { for f in report.changed.iter().take(20) { li { key: "{f.id}", "{f.context}" } } }
            }
            if report.missing_count > 0 {
                h3 { {trf!("{n} text(s) have no translation", n = report.missing_count)} }
                ul { for f in report.missing.iter().take(20) { li { key: "{f.id}", "{f.context}" } } }
            }
            if report.rejected_count > 0 {
                h3 { {trf!("{n} text(s) were left out", n = report.rejected_count)} }
                ul { for (id, why) in report.rejected.iter().take(20) { li { key: "{id}", "{id}: {why}" } } }
            }
            if report.unknown_count > 0 {
                h3 { {trf!("{n} text(s) in the file are not in this course", n = report.unknown_count)} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translating_one_text_is_a_small_edit() {
        let id = |n: u8| format!("000000{n:02}-0000-4000-8000-000000000000");
        let course: Course = serde_json::from_value(serde_json::json!({
            "id": id(1),
            "metadata": { "title": { "en": "T" }, "language": "en", "supportedLocales": ["en", "es"] },
            "scenes": [{ "id": id(2), "name": "S", "slides": [{ "id": id(3), "name": "A", "type": "content", "blocks": [
                { "id": id(4), "type": "button", "label": { "en": "Next" }, "position": { "x": 0, "y": 0 }, "size": { "width": 9, "height": 9 } }
            ] }] }]
        }))
        .unwrap();
        let es = LocaleKey::try_from("es").unwrap();
        let mut history = scormcraft_edit::History::default();
        let mut now = course.clone();
        for u in scormcraft_translate::units(&course, None) {
            let new = scormcraft_translate::set_text(&now, &es, &u.id, "Hola").unwrap();
            let op = smallest(&now, new.clone());
            assert!(matches!(op, Op::ReplaceSlide { .. } | Op::SetMetadata { .. }), "{}", u.id);
            history.apply(&mut now, op, None).unwrap();
            assert!(now == new);
        }
        while matches!(history.undo(&mut now), Ok(true)) {}
        assert!(now == course);
    }
}
