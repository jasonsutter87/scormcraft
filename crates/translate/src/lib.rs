//! Translating a course: its texts out as XLIFF 1.2, XLIFF 2.0 or a CSV
//! table, and a translation back in as another language of the same course.
//!
//! Every text in a course already holds one version per language, so a
//! translation is more of those versions, not a second course. Texts are
//! matched by the stable id [`units`] gives them. A file coming back is not
//! trusted: it is size-limited, never reads a DTD, brings no markup of its
//! own into rich text, and what it adds goes through the same cleaning as
//! the course's text is shown with.

mod csv;
mod inline;
mod units;
mod xliff;

use std::collections::{HashMap, HashSet};

use scormcraft_core::schema::Course;
use scormcraft_core::{LocaleKey, Validate};
use serde_json::Value;

pub use scormcraft_core::language::{is_rtl, name as language_name, LANGUAGES};
pub use units::Unit;

/// Largest translation file read, in bytes.
pub const MAX_FILE_BYTES: usize = 20 * 1024 * 1024;
/// Most texts a file may carry, and a course may offer.
pub const MAX_UNITS: usize = 100_000;
/// Longest list of ids a report keeps; the counts are exact.
pub const MAX_LISTED: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Xliff12,
    Xliff20,
    Csv,
}

impl Format {
    /// File extension, without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            Format::Xliff12 | Format::Xliff20 => "xlf",
            Format::Csv => "csv",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TranslateError {
    #[error("the file is too large ({0})")]
    TooLarge(String),
    #[error("the file was not read: {0}")]
    Refused(String),
    #[error("the file could not be read: {0}")]
    Malformed(String),
    #[error("no language was given for the translation, and the file does not name one")]
    NoLanguage,
    #[error("\"{0}\" is not a language code")]
    BadLanguage(String),
    #[error("the file is a translation from \"{file}\", but this course is written in \"{course}\"")]
    WrongSource { file: String, course: String },
    #[error("the translation can't replace the course's own language")]
    SameLanguage,
    #[error("the translated course is not valid: {0}")]
    Invalid(String),
}

/// What a file brought in, and what it didn't.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub locale: String,
    /// Texts set in the language.
    pub imported: usize,
    /// Texts the course has and the file gives nothing for (or only an
    /// untouched copy of the source).
    pub missing: Vec<Flagged>,
    pub missing_count: usize,
    /// Texts brought in whose source differs from the course's now: the
    /// translator worked from an older version.
    pub changed: Vec<Flagged>,
    pub changed_count: usize,
    /// Texts in the file that the course has no such id for.
    pub unknown: Vec<String>,
    pub unknown_count: usize,
    /// Texts left out, with why.
    pub rejected: Vec<(String, String)>,
    pub rejected_count: usize,
    /// The file was made from a different course (matching still works by id).
    pub other_course: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flagged {
    pub id: String,
    pub context: String,
}

/// The finished import: the course with the language added, and the report.
#[derive(Debug, Clone)]
pub struct Imported {
    pub course: Course,
    pub report: ImportReport,
}

fn course_json(course: &Course) -> Value {
    serde_json::to_value(course).unwrap_or(Value::Null)
}

/// Every text of `course` that is written in its own language, with the
/// text already in `target` where there is some. Capped at [`MAX_UNITS`].
pub fn units(course: &Course, target: Option<&LocaleKey>) -> Vec<Unit> {
    let mut found = units::find(&course_json(course), course.metadata.language.as_str(), target.map(LocaleKey::as_str));
    found.truncate(MAX_UNITS);
    found
}

/// The course's texts as a file for translators. With `target`, the file
/// says what language it is for and carries what is already translated.
pub fn export(course: &Course, target: Option<&LocaleKey>, format: Format) -> String {
    let list = units(course, target);
    let source = course.metadata.language.as_str();
    let target = target.map(LocaleKey::as_str);
    match format {
        Format::Xliff12 => xliff::write(&list, course.id.as_ref(), source, target, false),
        Format::Xliff20 => xliff::write(&list, course.id.as_ref(), source, target, true),
        Format::Csv => csv::write(&list, source, target),
    }
}

/// Which format a file is, from its first characters.
pub fn detect(data: &[u8]) -> Format {
    let head = String::from_utf8_lossy(&data[..data.len().min(4096)]);
    let head = head.trim_start_matches('\u{feff}').trim_start();
    if head.starts_with('<') {
        if head.contains("urn:oasis:names:tc:xliff:document:2") || head.contains("version=\"2.") {
            Format::Xliff20
        } else {
            Format::Xliff12
        }
    } else {
        Format::Csv
    }
}

/// Add a translation to `course`. `locale` names the language the file is
/// in; it may be left out when the file says (XLIFF's `target-language`, a
/// table's `target (es)` heading). Nothing is changed in `course`: the new
/// version is returned.
pub fn import(course: &Course, data: &[u8], locale: Option<&LocaleKey>) -> Result<Imported, TranslateError> {
    if data.len() > MAX_FILE_BYTES {
        return Err(TranslateError::TooLarge(format!("over {} MB", MAX_FILE_BYTES / 1024 / 1024)));
    }
    let text = std::str::from_utf8(data).map_err(|_| TranslateError::Malformed("the file is not UTF-8 text".into()))?;
    let course_lang = course.metadata.language.as_str();

    // What the file holds, in a neutral shape: for each id, its source and
    // its target, either as pieces (XLIFF, whose codes are looked up) or as
    // raw text (a table).
    enum Side {
        Pieces(Vec<xliff::Piece>),
        Raw(String),
    }
    struct Entry {
        source: Option<Side>,
        target: Option<Side>,
        placeholder: bool,
    }
    let mut entries: HashMap<String, Entry> = HashMap::new();
    let (file_target, file_source, original);
    match detect(data) {
        Format::Csv => {
            let t = csv::read(text, MAX_UNITS)?;
            (file_target, file_source, original) = (t.target_lang, t.source_lang, None);
            for r in t.rows {
                entries.insert(r.id, Entry { source: Some(Side::Raw(r.source)), target: Some(Side::Raw(r.target)), placeholder: false });
            }
        }
        _ => {
            let f = xliff::read(text)?;
            if f.units.len() > MAX_UNITS {
                return Err(TranslateError::TooLarge(format!("more than {MAX_UNITS} texts")));
            }
            (file_target, file_source, original) = (f.target_lang, f.source_lang, f.original);
            for u in f.units {
                entries.insert(u.id, Entry { source: u.source.map(Side::Pieces), target: u.target.map(Side::Pieces), placeholder: u.placeholder });
            }
        }
    }

    let locale = match (locale, file_target) {
        (Some(l), _) => l.clone(),
        (None, Some(f)) => {
            let f = f.replace('_', "-");
            LocaleKey::try_from(f.as_str()).map_err(|_| TranslateError::BadLanguage(f))?
        }
        (None, None) => return Err(TranslateError::NoLanguage),
    };
    if locale.as_str().eq_ignore_ascii_case(course_lang) {
        return Err(TranslateError::SameLanguage);
    }
    if let Some(src) = file_source {
        let primary = |s: &str| s.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
        if primary(&src) != primary(course_lang) {
            return Err(TranslateError::WrongSource { file: src, course: course_lang.to_owned() });
        }
    }

    let mut json = course_json(course);
    let list = units::find(&json, course_lang, Some(locale.as_str()));
    let mut report = ImportReport { locale: locale.to_string(), other_course: original.is_some_and(|o| o != course.id.to_string()), ..Default::default() };
    let mut seen: HashSet<&str> = HashSet::new();
    let mut applied: Vec<(&Unit, String)> = Vec::new();
    for u in list.iter().take(MAX_UNITS) {
        seen.insert(u.id.as_str());
        let flag = |report: &mut ImportReport, missing: bool| {
            let f = Flagged { id: u.id.clone(), context: u.context.clone() };
            let (v, n) = if missing { (&mut report.missing, &mut report.missing_count) } else { (&mut report.changed, &mut report.changed_count) };
            *n += 1;
            if v.len() < MAX_LISTED {
                v.push(f);
            }
        };
        let Some(e) = entries.get(&u.id) else {
            flag(&mut report, true);
            continue;
        };
        let canon_side = |s: &Side| match s {
            Side::Pieces(p) => xliff::canon(p),
            // Longer than any text can be, so not the source: not worth reading.
            Side::Raw(r) if r.len() > u.max * 8 => "\u{0}".into(),
            Side::Raw(r) if u.html => inline::canon(&inline::parse_html(r)),
            Side::Raw(r) => inline::squash(r),
        };
        let mine = if u.html { inline::canon(&inline::parse_html(&u.source)) } else { inline::squash(&u.source) };
        let theirs = e.source.as_ref().map(canon_side);
        let Some(target) = e.target.as_ref() else {
            flag(&mut report, true);
            continue;
        };
        let target_canon = canon_side(target);
        // Nothing, or only the source copied in and left for a translator.
        if target_canon.is_empty() || (e.placeholder && target_canon == mine) {
            flag(&mut report, true);
            continue;
        }
        let built = match target {
            Side::Pieces(p) if u.html => xliff::rebuild(p, &u.source, u.max * 8),
            Side::Pieces(p) => Ok(xliff::plain(p)),
            Side::Raw(r) if u.html && r.chars().count() > u.max => Err(format!("longer than the {} characters this text may have", u.max)),
            Side::Raw(r) if u.html => inline::with_tags_of(r, &[&u.source, u.target.as_deref().unwrap_or_default()]),
            Side::Raw(r) => Ok(r.clone()),
        };
        let text = match built {
            Ok(t) => clean(&t, u.html),
            Err(why) => {
                reject(&mut report, &u.id, why);
                continue;
            }
        };
        if text.trim().is_empty() {
            flag(&mut report, true);
            continue;
        }
        if text.chars().count() > u.max {
            reject(&mut report, &u.id, format!("longer than the {} characters this text may have", u.max));
            continue;
        }
        if theirs.is_some_and(|t| t != mine) {
            flag(&mut report, false);
        }
        applied.push((u, text));
    }
    for id in entries.keys().filter(|k| !seen.contains(k.as_str())) {
        report.unknown_count += 1;
        if report.unknown.len() < MAX_LISTED {
            report.unknown.push(id.clone());
        }
    }
    report.unknown.sort();
    report.imported = applied.len();
    if applied.is_empty() {
        return Ok(Imported { course: course.clone(), report });
    }

    for (u, text) in &applied {
        if let Some(Value::Object(m)) = json.pointer_mut(&u.parent) {
            m.insert(locale.to_string(), Value::String(text.clone()));
        }
    }
    let mut out = Course::decode(json).map_err(|e| TranslateError::Invalid(e.to_string()))?;
    if !out.metadata.supported_locales.contains(&locale) {
        out.metadata.supported_locales.push(locale);
    }
    out.check().map_err(|e| TranslateError::Invalid(e.to_string()))?;
    Ok(Imported { course: out, report })
}

/// A translation as someone edits it in a text box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub text: String,
    /// It is written with its HTML tags, as they fall inside the text.
    /// Otherwise it is plain words, and [`set_text`] puts the tags back.
    pub tags: bool,
}

/// The text to edit for `u`'s translation: empty when there is none yet.
pub fn draft(u: &Unit) -> Draft {
    let target = u.target.as_deref().unwrap_or_default();
    match plain_words(u) {
        Some(text) => Draft { text, tags: false },
        None => Draft { text: target.to_owned(), tags: u.html },
    }
}

/// The translation of a rich text as plain words, if it and the text it was
/// made from are one run of text in the same tags.
fn plain_words(u: &Unit) -> Option<String> {
    let (before, _, after) = u.html.then(|| inline::one_run(&u.source)).flatten()?;
    match u.target.as_deref().filter(|t| !t.trim().is_empty()) {
        None => Some(String::new()),
        Some(t) => inline::one_run(t).filter(|(b, _, a)| (b, a) == (&before, &after)).map(|(_, text, _)| text),
    }
}

/// `course` with `text`, written as [`draft`] gives it, as the translation of
/// the text called `id`. Empty takes the translation out. It is held to the
/// rules of an imported one; the error says which it broke.
pub fn set_text(course: &Course, locale: &LocaleKey, id: &str, text: &str) -> Result<Course, TranslateError> {
    if *locale == course.metadata.language {
        return Err(TranslateError::SameLanguage);
    }
    let mut json = course_json(course);
    let list = units::find(&json, course.metadata.language.as_str(), Some(locale.as_str()));
    let u = list.iter().find(|u| u.id == id).ok_or_else(|| TranslateError::Refused("the course no longer has this text".into()))?;
    let long = || TranslateError::Refused(format!("longer than the {} characters this text may have", u.max));
    if text.chars().count() > u.max {
        return Err(long());
    }
    let built = match inline::one_run(&u.source).filter(|_| u.html && plain_words(u).is_some()) {
        _ if text.trim().is_empty() => String::new(),
        Some((before, _, after)) => inline::in_tags(&before, text.trim(), &after),
        None if u.html => inline::with_tags_of(text, &[&u.source, u.target.as_deref().unwrap_or_default()]).map_err(TranslateError::Refused)?,
        None => text.to_owned(),
    };
    let done = clean(&built, u.html);
    if done.chars().count() > u.max {
        return Err(long());
    }
    if let Some(Value::Object(m)) = json.pointer_mut(&u.parent) {
        if done.is_empty() {
            m.remove(locale.as_str());
        } else {
            m.insert(locale.to_string(), Value::String(done));
        }
    }
    let mut out = Course::decode(json).map_err(|e| TranslateError::Invalid(e.to_string()))?;
    if !out.metadata.supported_locales.contains(locale) {
        out.metadata.supported_locales.push(locale.clone());
    }
    out.check().map_err(|e| TranslateError::Invalid(e.to_string()))?;
    Ok(out)
}

fn reject(report: &mut ImportReport, id: &str, why: String) {
    report.rejected_count += 1;
    if report.rejected.len() < MAX_LISTED {
        report.rejected.push((id.to_owned(), why));
    }
}

/// A translated text made fit to keep: control characters and characters
/// that reorder text from outside (embeddings and overrides) are removed,
/// and rich text goes through the cleaning the player shows text with. The
/// marks that set the direction of Arabic and Hebrew stay.
fn clean(text: &str, html: bool) -> String {
    let plain: String = text.replace("\r\n", "\n").chars().filter(|&c| !is_unsafe(c)).collect();
    let out = if html { scormcraft_render::html::sanitize(&plain) } else { plain };
    out.trim().to_owned()
}

fn is_unsafe(c: char) -> bool {
    (c.is_control() && !matches!(c, '\n' | '\t'))
        || matches!(c as u32, 0x202A..=0x202E | 0x2066..=0x2069 | 0xFEFF | 0xE0000..=0xE007F | 0x2060..=0x2064)
}

#[cfg(test)]
mod tests;
