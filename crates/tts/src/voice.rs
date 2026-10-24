//! Voice ids and what they say about a voice.
//!
//! A Kokoro voice id is `<language><gender>_<name>`: `af_heart` is the
//! American English female voice Heart.

/// A voice an author can pick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceInfo {
    pub id: String,
    pub name: String,
    /// English name of the language, such as "American English".
    pub language: String,
    /// BCP 47 tag, such as "en-US".
    pub locale: String,
    /// "female" or "male".
    pub gender: String,
}

/// A language Kokoro has voices for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Language {
    pub name: &'static str,
    pub locale: &'static str,
    /// Voice name for espeak-ng, or `None` while the language is
    /// unsupported.
    pub espeak: Option<&'static str>,
}

pub(crate) fn language(prefix: char) -> Option<Language> {
    let (name, locale, espeak) = match prefix {
        'a' => ("American English", "en-US", Some("en-us")),
        'b' => ("British English", "en-GB", Some("en-gb")),
        'e' => ("Spanish", "es", Some("es")),
        'f' => ("French", "fr-FR", Some("fr-fr")),
        'h' => ("Hindi", "hi", Some("hi")),
        'i' => ("Italian", "it", Some("it")),
        'p' => ("Brazilian Portuguese", "pt-BR", Some("pt-br")),
        'j' => ("Japanese", "ja", None),
        'z' => ("Mandarin Chinese", "zh", None),
        _ => return None,
    };
    Some(Language { name, locale, espeak })
}

/// Whether `id` has the shape of a voice id: two lowercase letters, then
/// optionally `_` and a name. Anything else can't name a voice file.
pub(crate) fn is_well_formed(id: &str) -> bool {
    let (head, name) = match id.split_once('_') {
        Some((h, n)) => (h, Some(n)),
        None => (id, None),
    };
    head.len() == 2
        && head.bytes().all(|b| b.is_ascii_lowercase())
        && name.is_none_or(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

impl VoiceInfo {
    /// Work a voice out from its id; `None` if the id isn't one of Kokoro's.
    pub fn from_id(id: &str) -> Option<Self> {
        if !is_well_formed(id) {
            return None;
        }
        let mut chars = id.chars();
        let lang = language(chars.next()?)?;
        let gender = match chars.next()? {
            'f' => "female",
            'm' => "male",
            _ => return None,
        };
        let name = match id.split_once('_') {
            Some((_, n)) => capitalize(n),
            None => "Default".to_owned(),
        };
        Some(Self { id: id.to_owned(), name, language: lang.name.into(), locale: lang.locale.into(), gender: gender.into() })
    }
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_voice_from_its_id() {
        let v = VoiceInfo::from_id("af_heart").unwrap();
        assert_eq!((v.name.as_str(), v.language.as_str(), v.locale.as_str(), v.gender.as_str()), ("Heart", "American English", "en-US", "female"));
        let v = VoiceInfo::from_id("bm_george").unwrap();
        assert_eq!((v.language.as_str(), v.gender.as_str()), ("British English", "male"));
        assert_eq!(VoiceInfo::from_id("pf_dora").unwrap().locale, "pt-BR");
    }

    #[test]
    fn a_bare_prefix_is_the_default_voice() {
        assert_eq!(VoiceInfo::from_id("af").unwrap().name, "Default");
    }

    #[test]
    fn rejects_ids_that_are_not_voices() {
        for id in ["", "a", "xx_nope", "af_", "../af_heart", "af_he/art", "AF_heart", "af_heart.bin", "ax_heart"] {
            assert!(VoiceInfo::from_id(id).is_none(), "{id}");
        }
    }

    #[test]
    fn japanese_and_chinese_have_no_phonemizer_yet() {
        assert!(language('j').unwrap().espeak.is_none());
        assert!(language('z').unwrap().espeak.is_none());
        assert_eq!(language('a').unwrap().espeak, Some("en-us"));
    }
}
