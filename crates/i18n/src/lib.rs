//! The languages SCORMCraft speaks.
//!
//! The English text is the key: code says `tr("Insert")`, and each language's
//! catalog (`catalogs/<tag>.json`) maps that English to its own words. A word
//! with no translation yet shows in English. Text with values in it names them,
//! `"Corner radius ({n}px)"`, so a translation can put them where its grammar
//! wants them.
//!
//! Adding a language is a catalog file plus one entry in [`Lang`]. The tests in
//! `tests/catalogs.rs` keep every catalog in step with the studio's source.

use std::collections::HashMap;
use std::fmt::{Display, Write};
use std::sync::OnceLock;

/// A language the studio can be shown in.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Lang {
    #[default]
    En,
    Es,
    PtBr,
}

impl Lang {
    /// Every language, in the order the Language menu lists them.
    pub const ALL: [Lang; 3] = [Lang::En, Lang::Es, Lang::PtBr];

    /// The BCP 47 tag, for `<html lang>` and for keeping the choice.
    pub fn tag(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Es => "es",
            Lang::PtBr => "pt-BR",
        }
    }

    /// The language's name in that language, as the menu shows it.
    pub fn name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Es => "Español",
            Lang::PtBr => "Português (Brasil)",
        }
    }

    /// The language a kept tag names, exactly.
    pub fn from_tag(tag: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|l| l.tag().eq_ignore_ascii_case(tag))
    }

    /// The language for a system locale such as `es-MX` or `pt_PT`; English
    /// when there is no catalog for it. Any Portuguese gets Brazilian
    /// Portuguese until a European catalog exists.
    pub fn from_system(locale: &str) -> Lang {
        let base = locale.split(['-', '_', '.']).next().unwrap_or("").to_ascii_lowercase();
        match base.as_str() {
            "es" => Lang::Es,
            "pt" => Lang::PtBr,
            _ => Lang::En,
        }
    }

    /// The small number in `Lang::ALL`, for keeping in an atomic.
    pub fn index(self) -> u8 {
        Lang::ALL.iter().position(|l| *l == self).unwrap_or(0) as u8
    }

    pub fn from_index(i: u8) -> Lang {
        Lang::ALL.get(i as usize).copied().unwrap_or_default()
    }

    /// The catalog's file, as shipped.
    fn source(self) -> &'static str {
        match self {
            Lang::En => "{}",
            Lang::Es => include_str!("../catalogs/es.json"),
            Lang::PtBr => include_str!("../catalogs/pt-BR.json"),
        }
    }
}

type Catalog = HashMap<&'static str, &'static str>;

/// The catalog for `lang`, read once. Its strings live for the program's life,
/// so a translation can stand wherever the English `&'static str` did.
fn catalog(lang: Lang) -> &'static Catalog {
    static CATALOGS: [OnceLock<Catalog>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    CATALOGS[lang.index() as usize].get_or_init(|| {
        let parsed: HashMap<String, String> = serde_json::from_str(lang.source()).unwrap_or_default();
        parsed
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| (&*Box::leak(k.into_boxed_str()), &*Box::leak(v.into_boxed_str())))
            .collect()
    })
}

/// `en` in `lang`, or `en` itself when it has no translation.
pub fn lookup(lang: Lang, en: &'static str) -> &'static str {
    if lang == Lang::En {
        return en;
    }
    catalog(lang).get(en).copied().unwrap_or(en)
}

/// `en` in `lang` with its `{name}`s filled in from `args`. A `{name}` with no
/// value is left as it is; `{{` and `}}` are literal braces.
pub fn format(lang: Lang, en: &'static str, args: &[(&str, &dyn Display)]) -> String {
    fill(lookup(lang, en), args)
}

/// `text` with its `{name}`s filled in from `args`.
pub fn fill(text: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
            continue;
        }
        if let (true, Some(end)) = (tail.starts_with('{'), tail.find('}')) {
            let name = &tail[1..end];
            match args.iter().find(|(k, _)| *k == name) {
                Some((_, v)) => {
                    let _ = write!(out, "{v}");
                }
                None => out.push_str(&tail[..=end]),
            }
            rest = &tail[end + 1..];
        } else {
            out.push_str(&tail[..1]);
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

/// The `{name}`s a text uses, sorted, so a translation can be checked against
/// its English.
pub fn placeholders(text: &str) -> Vec<&str> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        let tail = &rest[i..];
        if let Some(after) = tail.strip_prefix("{{") {
            rest = after;
            continue;
        }
        match tail.find('}') {
            Some(end) => {
                names.push(&tail[1..end]);
                rest = &tail[end + 1..];
            }
            None => break,
        }
    }
    names.sort_unstable();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_is_its_own_translation() {
        assert_eq!(lookup(Lang::En, "Insert"), "Insert");
    }

    #[test]
    fn untranslated_text_falls_back_to_english() {
        assert_eq!(lookup(Lang::Es, "A sentence no catalog has \u{1F600}"), "A sentence no catalog has \u{1F600}");
    }

    #[test]
    fn fills_named_values_in_any_order() {
        let (a, b) = (3, "Intro");
        assert_eq!(fill("{b}: {a} slides", &[("a", &a), ("b", &b)]), "Intro: 3 slides");
        assert_eq!(fill("{{literal}} {missing}", &[]), "{literal} {missing}");
    }

    #[test]
    fn system_locales_pick_the_nearest_catalog() {
        assert_eq!(Lang::from_system("es-MX"), Lang::Es);
        assert_eq!(Lang::from_system("pt_PT.UTF-8"), Lang::PtBr);
        assert_eq!(Lang::from_system("de-DE"), Lang::En);
        assert_eq!(Lang::from_tag("PT-br"), Some(Lang::PtBr));
    }

    #[test]
    fn placeholders_are_listed_sorted() {
        assert_eq!(placeholders("{b} of {a} {{x}}"), vec!["a", "b"]);
    }
}
