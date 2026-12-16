//! The languages SCORMCraft speaks: the studio's, for authors, and the
//! player's, for learners (see [`Domain`]).
//!
//! The English text is the key: code says `tr("Insert")`, and each language's
//! catalog (`catalogs/<domain>/<tag>.json`) maps that English to its own words. A word
//! with no translation yet shows in English. Text with values in it names them,
//! `"Corner radius ({n}px)"`, so a translation can put them where its grammar
//! wants them.
//!
//! Adding a language is a catalog file plus its entries in [`Lang`] and `files!`. The tests in
//! `tests/catalogs.rs` keep every catalog in step with the studio's source.

use std::collections::HashMap;
use std::fmt::{Display, Write};
use std::sync::OnceLock;

/// A language SCORMCraft can speak: the studio in [`Lang::STUDIO`], the
/// learner's player in all of [`Lang::ALL`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Lang {
    #[default]
    En,
    Es,
    PtBr,
    Fr,
    De,
    It,
    Nl,
    Id,
    Pl,
    Tr,
    Ja,
    Ko,
    ZhHans,
    Vi,
    Th,
}

/// Which catalogs: the studio's (for authors) or the player's (for learners).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Domain {
    Studio,
    Player,
}

impl Domain {
    /// The languages this domain has catalogs for, English first.
    pub fn langs(self) -> &'static [Lang] {
        match self {
            Domain::Studio => &Lang::STUDIO,
            Domain::Player => &Lang::ALL,
        }
    }

    /// The folder under `catalogs/`.
    pub fn dir(self) -> &'static str {
        match self {
            Domain::Studio => "studio",
            Domain::Player => "player",
        }
    }
}

impl Lang {
    /// Every language, in the order menus list them.
    pub const ALL: [Lang; 15] = [
        Lang::En,
        Lang::Es,
        Lang::PtBr,
        Lang::Fr,
        Lang::De,
        Lang::It,
        Lang::Nl,
        Lang::Id,
        Lang::Pl,
        Lang::Tr,
        Lang::Ja,
        Lang::Ko,
        Lang::ZhHans,
        Lang::Vi,
        Lang::Th,
    ];

    /// The languages the studio itself can be shown in.
    pub const STUDIO: [Lang; 4] = [Lang::En, Lang::Es, Lang::PtBr, Lang::It];

    /// The BCP 47 tag, for `<html lang>`, a course's language and keeping the choice.
    pub fn tag(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Es => "es",
            Lang::PtBr => "pt-BR",
            Lang::Fr => "fr",
            Lang::De => "de",
            Lang::It => "it",
            Lang::Nl => "nl",
            Lang::Id => "id",
            Lang::Pl => "pl",
            Lang::Tr => "tr",
            Lang::Ja => "ja",
            Lang::Ko => "ko",
            Lang::ZhHans => "zh-Hans",
            Lang::Vi => "vi",
            Lang::Th => "th",
        }
    }

    /// The language's name in that language, as menus show it.
    pub fn name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Es => "Español",
            Lang::PtBr => "Português (Brasil)",
            Lang::Fr => "Français",
            Lang::De => "Deutsch",
            Lang::It => "Italiano",
            Lang::Nl => "Nederlands",
            Lang::Id => "Bahasa Indonesia",
            Lang::Pl => "Polski",
            Lang::Tr => "Türkçe",
            Lang::Ja => "日本語",
            Lang::Ko => "한국어",
            Lang::ZhHans => "简体中文",
            Lang::Vi => "Tiếng Việt",
            Lang::Th => "ไทย",
        }
    }

    /// The language a kept tag names, exactly.
    pub fn from_tag(tag: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|l| l.tag().eq_ignore_ascii_case(tag))
    }

    /// The language for a locale such as `es-MX`, `pt_PT` or `zh-Hans-CN`, if
    /// there is one. Any Portuguese gets Brazilian Portuguese until a European
    /// catalog exists; Traditional Chinese gets none until it has a catalog.
    pub fn nearest(locale: &str) -> Option<Lang> {
        let lower = locale.replace('_', "-").to_ascii_lowercase();
        let base = lower.split(['-', '.']).next().unwrap_or("");
        Some(match base {
            "en" => Lang::En,
            "es" => Lang::Es,
            "pt" => Lang::PtBr,
            "fr" => Lang::Fr,
            "de" => Lang::De,
            "it" => Lang::It,
            "nl" => Lang::Nl,
            "id" | "in" => Lang::Id,
            "pl" => Lang::Pl,
            "tr" => Lang::Tr,
            "ja" => Lang::Ja,
            "ko" => Lang::Ko,
            "vi" => Lang::Vi,
            "th" => Lang::Th,
            "zh" => {
                let traditional = ["-hant", "-tw", "-hk", "-mo"].iter().any(|t| lower.contains(t));
                if traditional {
                    return None;
                }
                Lang::ZhHans
            }
            _ => return None,
        })
    }

    /// The studio's language for a system locale: the nearest one it has,
    /// else English.
    pub fn from_system(locale: &str) -> Lang {
        Lang::nearest(locale).filter(|l| Lang::STUDIO.contains(l)).unwrap_or_default()
    }

    /// The small number in `Lang::ALL`, for keeping in an atomic.
    pub fn index(self) -> u8 {
        Lang::ALL.iter().position(|l| *l == self).unwrap_or(0) as u8
    }

    pub fn from_index(i: u8) -> Lang {
        Lang::ALL.get(i as usize).copied().unwrap_or_default()
    }
}

/// The languages' catalog files in one folder, as shipped.
macro_rules! files {
    ($name:ident, $dir:literal: $($l:ident => $tag:literal),* $(,)?) => {
        fn $name(lang: Lang) -> &'static str {
            match lang {
                $(Lang::$l => include_str!(concat!("../catalogs/", $dir, "/", $tag, ".json")),)*
                #[allow(unreachable_patterns)]
                _ => "{}",
            }
        }
    };
}

// Two functions, and nothing that picks between them while running: a program
// that only speaks one domain (the player in an exported course) then leaves
// the other's catalogs out.
files!(studio_file, "studio": Es => "es", PtBr => "pt-BR", It => "it");
files!(player_file, "player":
    Es => "es", PtBr => "pt-BR", Fr => "fr", De => "de", It => "it", Nl => "nl", Id => "id",
    Pl => "pl", Tr => "tr", Ja => "ja", Ko => "ko", ZhHans => "zh-Hans", Vi => "vi", Th => "th");

type Catalog = HashMap<&'static str, &'static str>;
type Catalogs = [OnceLock<Catalog>; Lang::ALL.len()];

/// The catalog for `lang`, read once. Its strings live for the program's
/// life, so a translation can stand wherever the English `&'static str` did.
fn catalog(kept: &'static Catalogs, file: fn(Lang) -> &'static str, lang: Lang) -> &'static Catalog {
    kept[lang.index() as usize].get_or_init(|| {
        let parsed: HashMap<String, String> = serde_json::from_str(file(lang)).unwrap_or_default();
        parsed
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| (&*Box::leak(k.into_boxed_str()), &*Box::leak(v.into_boxed_str())))
            .collect()
    })
}

/// Ends a text that other languages say differently for an animation than
/// elsewhere ("Exit" the app, an object's "Exit"). Only translators see it.
const ANIMATION_NOTE: &str = " (animation)";

/// `en` in `lang`, or `en` itself when `words` has no translation.
fn find(lang: Lang, en: &'static str, words: impl FnOnce() -> &'static Catalog) -> &'static str {
    let shown = en.strip_suffix(ANIMATION_NOTE).unwrap_or(en);
    if lang == Lang::En {
        return shown;
    }
    words().get(en).copied().unwrap_or(shown)
}

/// `en` in `lang`, from the studio's catalogs, or `en` itself when they have
/// no translation.
pub fn lookup(lang: Lang, en: &'static str) -> &'static str {
    static KEPT: Catalogs = [const { OnceLock::new() }; Lang::ALL.len()];
    find(lang, en, || catalog(&KEPT, studio_file, lang))
}

/// [`lookup`] from the player's catalogs.
pub fn lookup_player(lang: Lang, en: &'static str) -> &'static str {
    static KEPT: Catalogs = [const { OnceLock::new() }; Lang::ALL.len()];
    find(lang, en, || catalog(&KEPT, player_file, lang))
}

/// `en` in `lang` with its `{name}`s filled in from `args`. A `{name}` with no
/// value is left as it is; `{{` and `}}` are literal braces.
pub fn format(lang: Lang, en: &'static str, args: &[(&str, &dyn Display)]) -> String {
    fill(lookup(lang, en), args)
}

/// [`format`] from the player's catalogs.
pub fn format_player(lang: Lang, en: &'static str, args: &[(&str, &dyn Display)]) -> String {
    fill(lookup_player(lang, en), args)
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
    fn the_translators_note_is_not_shown() {
        assert_eq!(lookup(Lang::En, "Exit (animation)"), "Exit");
        assert_eq!(lookup(Lang::Es, "Exit (animation)"), "Salida");
        assert_eq!(lookup(Lang::Es, "No such text (animation)"), "No such text");
    }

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
        assert_eq!(Lang::from_system("de-DE"), Lang::En, "the studio has no German yet");
        assert_eq!(Lang::nearest("de-DE"), Some(Lang::De));
        assert_eq!(Lang::nearest("zh-Hans-CN"), Some(Lang::ZhHans));
        assert_eq!(Lang::nearest("zh-TW"), None);
        assert_eq!(Lang::nearest("sv"), None);
        assert_eq!(Lang::from_tag("PT-br"), Some(Lang::PtBr));
    }

    #[test]
    fn placeholders_are_listed_sorted() {
        assert_eq!(placeholders("{b} of {a} {{x}}"), vec!["a", "b"]);
    }
}
