//! The languages the studio offers for a course, and which of them are
//! written right to left, and a course cut down to one of them.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::schema::Course;
use crate::types::LocaleKey;
use crate::validate::Validate;

/// `(code, name in its own language, written right to left)`. A course may use
/// any locale code; these are the ones offered in a list.
pub const LANGUAGES: &[(&str, &str, bool)] = &[
    ("ar", "العربية", true),
    ("bg", "Български", false),
    ("cs", "Čeština", false),
    ("da", "Dansk", false),
    ("de", "Deutsch", false),
    ("el", "Ελληνικά", false),
    ("en", "English", false),
    ("es", "Español", false),
    ("fa", "فارسی", true),
    ("fi", "Suomi", false),
    ("fr", "Français", false),
    ("he", "עברית", true),
    ("hi", "हिन्दी", false),
    ("hu", "Magyar", false),
    ("id", "Bahasa Indonesia", false),
    ("it", "Italiano", false),
    ("ja", "日本語", false),
    ("ko", "한국어", false),
    ("nb", "Norsk bokmål", false),
    ("nl", "Nederlands", false),
    ("pl", "Polski", false),
    ("pt", "Português", false),
    ("pt-BR", "Português (Brasil)", false),
    ("ro", "Română", false),
    ("ru", "Русский", false),
    ("sv", "Svenska", false),
    ("th", "ไทย", false),
    ("tr", "Türkçe", false),
    ("uk", "Українська", false),
    ("ur", "اردو", true),
    ("vi", "Tiếng Việt", false),
    ("zh-Hans", "简体中文", false),
    ("zh-Hant", "繁體中文", false),
];

/// Languages written right to left that are not in the list above, by their
/// main subtag (`yi` Yiddish, `ps` Pashto, `sd` Sindhi, `ug` Uyghur, `dv`
/// Dhivehi, `ku` Kurdish when written in Arabic script is left out: it is
/// written both ways).
const RTL: &[&str] = &["ar", "he", "iw", "fa", "ur", "yi", "ps", "sd", "ug", "dv"];

/// Whether text in `locale` runs right to left (`ar`, `he-IL`, `fa_IR`, ...).
pub fn is_rtl(locale: &str) -> bool {
    let main = locale.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    RTL.contains(&main.as_str())
}

/// The name of `locale` in its own language, when it is one of the listed.
pub fn name(locale: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|(c, _, _)| c.eq_ignore_ascii_case(locale)).map(|(_, n, _)| *n)
}

/// The languages, out of `among`, that `v` has text, media or captions in.
fn written(v: &Value, among: &[LocaleKey], found: &mut BTreeSet<LocaleKey>) {
    let mut stack = vec![v];
    while let Some(v) = stack.pop() {
        match v {
            Value::Array(items) => stack.extend(items),
            Value::Object(map) => {
                // A number isn't text: a grid column of one share is `{"fr": 1}`.
                let says = |v: &Value| match v {
                    Value::String(s) => !s.trim().is_empty(),
                    Value::Array(a) => !a.is_empty(),
                    Value::Object(_) => true,
                    _ => false,
                };
                if !map.is_empty() && map.keys().all(|k| LocaleKey::try_from(k.as_str()).is_ok()) {
                    found.extend(among.iter().filter(|l| map.get(l.as_str()).is_some_and(says)).cloned());
                }
                stack.extend(map.values());
            }
            _ => {}
        }
    }
}

impl Course {
    /// The languages a learner can take the course in, its own first: those
    /// it lists that something on its slides is written or recorded in. One
    /// that was only added, and not translated yet, isn't offered.
    pub fn languages(&self) -> Vec<LocaleKey> {
        let own = self.metadata.language.clone();
        let others: Vec<LocaleKey> = self.metadata.supported_locales.iter().filter(|l| **l != own).cloned().collect();
        let mut found = BTreeSet::new();
        if !others.is_empty() {
            for part in [serde_json::to_value(&self.scenes), serde_json::to_value(&self.question_pools)].into_iter().flatten() {
                written(&part, &others, &mut found);
            }
        }
        std::iter::once(own).chain(others.into_iter().filter(|l| found.contains(l))).collect()
    }

    /// The course as a single-language one, for a package of just that language:
    /// every text is the one in `locale`, or the course's own language where
    /// there is no translation yet, and a recording or captions made for other
    /// languages are left out. `None` when the course can't be rewritten.
    pub fn for_language(&self, locale: &LocaleKey) -> Option<Course> {
        let mut timed;
        let mut course = self;
        if *locale != self.metadata.language {
            timed = self.clone();
            for audio in timed.scenes.iter_mut().flat_map(|s| &mut s.slides).filter_map(|s| s.base.audio.as_mut()) {
                audio.duration_ms = audio.length_in(locale, &self.metadata.language);
                audio.lengths.clear();
            }
            course = &timed;
        }
        let own = course.metadata.language.as_str();
        let want = locale.as_str();
        let mut json = serde_json::to_value(course).ok()?;
        let mut stack = vec![&mut json];
        while let Some(v) = stack.pop() {
            match v {
                Value::Array(items) => stack.extend(items.iter_mut()),
                Value::Object(map) => {
                    // Text by language, or media and captions by language.
                    let by_locale = !map.is_empty() && map.iter().all(|(k, v)| v.is_string() && LocaleKey::try_from(k.as_str()).is_ok());
                    if by_locale {
                        let pick = map.get(want).or_else(|| map.get(own)).cloned();
                        if let Some(text) = pick {
                            map.clear();
                            map.insert(want.to_owned(), text);
                        }
                        continue;
                    }
                    for (k, child) in map.iter_mut() {
                        // Captions and generated voices hold more than a string
                        // for each language.
                        if matches!(k.as_str(), "captions" | "generated") {
                            if let Value::Object(m) = child {
                                let keep = [want, own].into_iter().find(|l| m.contains_key(*l));
                                if let Some(keep) = keep.filter(|_| m.keys().all(|k| LocaleKey::try_from(k.as_str()).is_ok())) {
                                    m.retain(|k, _| k == keep);
                                }
                                continue;
                            }
                        }
                        stack.push(child);
                    }
                }
                _ => {}
            }
        }
        let mut out = Course::decode(json).ok()?;
        out.metadata.language = locale.clone();
        out.metadata.supported_locales = vec![locale.clone()];
        out.check().ok()?;
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_is_offered_once_something_is_in_it() {
        let course = |text: Value| {
            Course::from_json(
                &serde_json::json!({
                    "id": "00000000-0000-4000-8000-000000000001",
                    "metadata": { "title": { "en": "T", "fr": "T" }, "language": "en", "supportedLocales": ["en", "es", "fr"] },
                    "scenes": [{ "id": "00000000-0000-4000-8000-000000000002", "name": "S", "slides": [
                        { "id": "00000000-0000-4000-8000-000000000003", "name": "A", "type": "content", "blocks": [
                            { "id": "00000000-0000-4000-8000-000000000004", "type": "button", "label": text, "position": { "x": 0, "y": 0 }, "size": { "width": 9, "height": 9 } }
                        ] }
                    ] }]
                })
                .to_string(),
            )
            .unwrap()
            .languages()
            .iter()
            .map(|l| l.to_string())
            .collect::<Vec<_>>()
        };
        assert_eq!(course(serde_json::json!({ "en": "Go", "es": "Ir" })), ["en", "es"], "a title alone isn't a translation");
        assert_eq!(course(serde_json::json!({ "en": "Go", "es": "" })), ["en"]);
        let mut found = BTreeSet::new();
        written(&serde_json::json!({ "columns": [{ "fr": 1 }] }), &[LocaleKey::try_from("fr").unwrap()], &mut found);
        assert!(found.is_empty(), "a share of a grid isn't French");
    }

    #[test]
    fn each_language_has_its_own_narration() {
        let key = |l: &str| LocaleKey::try_from(l).unwrap();
        let cue = |t: &str| serde_json::json!([{ "id": "00000000-0000-4000-8000-000000000009", "start": 0, "end": 500, "text": t }]);
        let mut c = Course::from_json(
            &serde_json::json!({
                "id": "00000000-0000-4000-8000-000000000001",
                "metadata": { "title": { "en": "T" }, "language": "en", "supportedLocales": ["en", "de", "es", "fr"] },
                "scenes": [{ "id": "00000000-0000-4000-8000-000000000002", "name": "S", "slides": [
                    { "id": "00000000-0000-4000-8000-000000000003", "name": "A", "type": "content", "audio": {
                        "src": {}, "captions": { "de": cue("Hallo"), "en": cue("Hello") } } }
                ] }]
            })
            .to_string(),
        )
        .unwrap();
        let src = |n: &str| crate::types::MediaSrc::try_from(n).unwrap();
        let audio = c.scenes[0].slides[0].base.audio.as_mut().unwrap();
        audio.record(&key("en"), &key("en"), src("media/en.mp3"), 4_000.0);
        audio.record(&key("es"), &key("en"), src("media/es.mp3"), 6_000.0);
        assert_eq!(audio.duration_ms, Some(4_000.0), "the course's own is left as it was");

        let heard = |l: &str| {
            let one = c.for_language(&key(l)).unwrap();
            let a = one.scenes[0].slides[0].base.audio.clone().unwrap();
            let text = a.captions.values().next().unwrap()[0].text.clone();
            (a.src.into_values().next().unwrap().to_string(), a.duration_ms, a.lengths.len(), text)
        };
        assert_eq!(heard("es"), ("media/es.mp3".into(), Some(6_000.0), 0, "Hello".into()));
        assert_eq!(heard("fr"), ("media/en.mp3".into(), Some(4_000.0), 0, "Hello".into()), "the course's own, not the first there is");

        let mut only = c.scenes[0].slides[0].base.audio.clone().unwrap();
        only.forget(&key("fr"), &key("en"));
        assert_eq!(only.duration_ms, Some(4_000.0), "there was nothing in French");
        let mut untimed = only.clone();
        untimed.src.insert(key("de"), src("media/de.mp3"));
        untimed.forget(&key("de"), &key("en"));
        assert_eq!(untimed.duration_ms, Some(4_000.0), "the course's own is still there");
        only.forget(&key("en"), &key("en"));
        assert_eq!((only.src.len(), only.duration_ms), (1, Some(6_000.0)), "the Spanish one is heard now");

        let spanish = c.with_language(key("es")).unwrap();
        let a = spanish.scenes[0].slides[0].base.audio.as_ref().unwrap();
        assert_eq!((a.duration_ms, a.lengths.get(&key("en"))), (Some(6_000.0), Some(&4_000.0)));
    }

    #[test]
    fn right_to_left() {
        for l in ["ar", "ar-EG", "he", "he-IL", "fa_IR", "UR"] {
            assert!(is_rtl(l), "{l}");
        }
        for l in ["en", "es-419", "zh-Hans", "pt-BR", "hebrew", ""] {
            assert!(!is_rtl(l), "{l}");
        }
        assert!(LANGUAGES.iter().all(|(c, _, rtl)| is_rtl(c) == *rtl));
    }
}
