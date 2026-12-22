//! Courses in more than one language: the language being edited, the
//! course's languages, and translation files to and from translators.

use dioxus::prelude::*;
use scormcraft_core::LocaleKey;
use scormcraft_edit::Op;
use scormcraft_translate::{ImportReport, Format, LANGUAGES};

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
