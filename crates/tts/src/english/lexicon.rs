//! The dictionaries, and how a word that isn't in them follows from one that
//! is. After misaki's `Lexicon` (Apache-2.0).

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;

use super::words::Role;
use super::Next;
use crate::error::TtsError;

const PRIMARY: char = 'ˈ';
const SECONDARY: char = 'ˌ';
const VOWELS: &str = "AIOQWYaiuæɑɒɔəɛɜɪʊʌᵻɐ";
const CONSONANTS: &str = "bdfhjklmnpstvwzðŋɡɹɾʃʒʤʧθ";
/// Sounds after which an American "t" is a quick tap.
const TAPS: &str = "AIOWYiuæɑəɛɪɹʊʌ";

/// Words of e-learning and office life the dictionaries lack: American,
/// then British.
const EXTRA: &[(&str, &str, &str)] = &[
    ("scorm", "skˈɔɹm", "skˈɔːm"),
    ("scormcraft", "skˈɔɹmkɹˌæft", "skˈɔːmkɹˌɑːft"),
    ("elearning", "ˈilˌɜɹnɪŋ", "ˈiːlˌɜːnɪŋ"),
    ("storyline", "stˈɔɹilˌIn", "stˈɔːɹilˌIn"),
    ("xapi", "ˌɛksˌApˌiˈI", "ˌɛksˌApˌiːˈI"),
    ("wifi", "wˈIfˌI", "wˈIfˌI"),
    ("oauth", "ˈOˌɔθ", "ˈQˌɔːθ"),
    ("miz", "mɪz", "mɪz"),
    ("nguyen", "wˈɪn", "wˈɪn"),
];

/// Beginnings a listed word can take: "reauthenticate".
const PREFIXES: &[(&str, &str, &str)] = &[("re", "ɹˌi", "ɹˌiː"), ("pre", "pɹˌi", "pɹˌiː"), ("non", "nˌɑn", "nˌɒn"), ("un", "ˌʌn", "ˌʌn"), ("multi", "mˌʌlti", "mˌʌlti"), ("o'", "O", "Q")];

/// Two-letter words people put in capitals for weight; any other pair of
/// capitals in an ordinary sentence is an abbreviation ("the PA").
const SHORT_WORDS: &[&str] = &[
    "NO", "DO", "GO", "SO", "UP", "ON", "IN", "AT", "IF", "BY", "OR", "AN", "TO", "OF", "IS", "BE", "WE", "HE", "ME", "MY", "AS", "OK", "OH", "HI",
];

/// Short words that, in capitals inside an ordinary sentence, are
/// abbreviations.
const INITIALS: &[&str] = &["IT", "US", "WHO", "ID", "PM", "AM", "UN", "AD"];

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub(crate) enum Entry {
    One(String),
    ByRole(HashMap<String, Option<String>>),
}

pub(crate) struct Lexicon {
    pub british: bool,
    gold: HashMap<String, Entry>,
    silver: HashMap<String, String>,
}

/// Whether phonemes begin with a vowel; `None` if they have no letters.
pub(crate) fn starts_with_vowel(ps: &str) -> Option<bool> {
    ps.chars().find_map(|c| if VOWELS.contains(c) { Some(true) } else { CONSONANTS.contains(c).then_some(false) })
}

impl Lexicon {
    pub fn load(dir: &Path, british: bool) -> Result<Self, TtsError> {
        let [gold, silver] = super::files(dir, british);
        let read = |path: &Path| std::fs::read_to_string(path).map_err(|source| TtsError::Read { path: path.to_owned(), source });
        Self::from_json(&read(&gold)?, &read(&silver)?, british)
    }

    pub fn from_json(gold: &str, silver: &str, british: bool) -> Result<Self, TtsError> {
        let bad = |e: serde_json::Error| TtsError::BadModel(format!("the English dictionary: {e}"));
        Ok(Self { british, gold: serde_json::from_str(gold).map_err(bad)?, silver: serde_json::from_str(silver).map_err(bad)? })
    }

    /// `word` as it is listed, or as "Word" for "word" and the other way round.
    fn find<'a, T>(map: &'a HashMap<String, T>, word: &str) -> Option<&'a T> {
        map.get(word).or_else(|| {
            let mut chars = word.chars();
            let first = chars.next()?;
            let rest = chars.as_str();
            if rest.is_empty() || rest.chars().any(char::is_uppercase) {
                return None;
            }
            let other: String = if first.is_uppercase() { first.to_lowercase().chain(rest.chars()).collect() } else { first.to_uppercase().chain(rest.chars()).collect() };
            map.get(&other)
        })
    }

    fn listed(&self, word: &str) -> bool {
        Self::find(&self.gold, word).is_some() || Self::find(&self.silver, word).is_some() || self.extra(word).is_some()
    }

    fn extra(&self, word: &str) -> Option<&'static str> {
        let word = word.to_lowercase();
        EXTRA.iter().find(|(w, ..)| *w == word).map(|(_, us, gb)| if self.british { *gb } else { *us })
    }

    fn known(&self, word: &str) -> bool {
        self.listed(word) || (is_caps(word) && word.is_ascii())
    }

    /// How `word` sounds, or `None` if neither it nor what it is made from
    /// is listed.
    pub fn say(&self, word: &str, role: Role, next: Next, shouting: bool) -> Option<String> {
        if let Some(ps) = self.special(word, role, next, shouting) {
            return Some(ps);
        }
        let caps = is_caps(word) && word.chars().count() > 1;
        // A capital gives a word a little weight, all capitals more.
        let stress = if caps { Some(2.0) } else { word.chars().any(char::is_uppercase).then_some(0.5) };
        let lower = word.to_lowercase();
        let mut word = Cow::Borrowed(word);
        if word.chars().count() > 1 && *word != *lower && !self.listed(&word) && (self.listed(&lower) || self.with_ending(&lower, role, stress, next).is_some()) {
            word = Cow::Owned(lower);
        }
        if self.known(&word) {
            return self.lookup(&word, role, stress, next);
        }
        if let Some(owner) = word.strip_suffix('\'').filter(|w| self.known(w)) {
            return self.lookup(owner, role, stress, next);
        }
        self.with_ending(&word, role, stress, next)
    }

    fn special(&self, word: &str, role: Role, next: Next, shouting: bool) -> Option<String> {
        let lower = word.to_ascii_lowercase();
        Some(match lower.as_str() {
            "a" if role == Role::Letter => "ˈA".into(),
            "a" => "ɐ".into(),
            "an" if word != "AN" || shouting => "ɐn".into(),
            "am" if word == "am" && next.vowel.is_some() => "ɐm".into(),
            "i" if word == "I" && role != Role::Letter => "ˌI".into(),
            "to" => match next.vowel {
                None => return None,
                Some(true) => "tʊ".into(),
                Some(false) => "tə".into(),
            },
            "the" => if next.vowel == Some(true) { "ði" } else { "ðə" }.into(),
            "in" if next.vowel.is_none() => "ˈɪn".into(),
            "in" => "ɪn".into(),
            "vs" => return self.lookup("versus", role, None, next),
            _ if !shouting && (INITIALS.contains(&word) || (word.len() == 2 && is_caps(word) && !SHORT_WORDS.contains(&word))) => return self.spell(word),
            _ => return None,
        })
    }

    fn lookup(&self, word: &str, role: Role, stress: Option<f32>, next: Next) -> Option<String> {
        if let Some(ps) = self.extra(word) {
            return Some(restress(ps, stress));
        }
        let entry = Self::find(&self.gold, word).or_else(|| if is_caps(word) { Self::find(&self.gold, &word.to_lowercase()) } else { None });
        let ps = match entry {
            Some(Entry::One(ps)) => Some(ps.as_str()),
            Some(Entry::ByRole(by)) => {
                let default = || by.get("DEFAULT").and_then(|p| p.as_deref());
                let pause = next.vowel.is_none().then(|| by.get("None")).flatten().and_then(|p| p.as_deref());
                let part = if role == Role::Past && word.eq_ignore_ascii_case("used") {
                    next.to.then(|| by.get("VBD")).flatten().and_then(|p| p.as_deref())
                } else {
                    role.tags().iter().find_map(|t| by.get(*t)).and_then(|p| p.as_deref())
                };
                pause.or(part).or_else(default)
            }
            None => Self::find(&self.silver, word).map(String::as_str),
        };
        match ps {
            Some(ps) => Some(restress(ps, stress)),
            None if is_caps(word) => self.spell(word),
            None => None,
        }
    }

    /// Letter by letter, the last one heaviest: "LMS".
    pub fn spell(&self, word: &str) -> Option<String> {
        let mut all = String::new();
        for c in word.chars().filter(|c| c.is_alphabetic()) {
            match self.gold.get(&c.to_uppercase().to_string())? {
                Entry::One(ps) => all.push_str(ps),
                Entry::ByRole(by) => all.push_str(by.get("DEFAULT")?.as_deref()?),
            }
        }
        let all = all.replace(PRIMARY, "ˌ");
        let at = all.rfind(SECONDARY)?;
        Some(format!("{}{PRIMARY}{}", &all[..at], &all[at + SECONDARY.len_utf8()..]))
    }

    fn with_ending(&self, word: &str, role: Role, stress: Option<f32>, next: Next) -> Option<String> {
        self.plural(word, role, stress, next).or_else(|| self.past(word, role, stress, next)).or_else(|| self.ongoing(word, role, stress, next))
    }

    fn plural(&self, word: &str, role: Role, stress: Option<f32>, next: Next) -> Option<String> {
        let one = word.strip_suffix('s').filter(|_| word.len() > 2)?;
        let stem = if !one.ends_with('s') && self.known(one) {
            one.to_owned()
        } else if let Some(stem) = word.strip_suffix("'s").or_else(|| word.strip_suffix("es").filter(|_| word.len() > 4 && !word.ends_with("ies"))).filter(|s| self.known(s)) {
            stem.to_owned()
        } else {
            let stem = format!("{}y", word.strip_suffix("ies").filter(|_| word.len() > 4)?);
            self.known(&stem).then_some(stem)?
        };
        let ps = self.lookup(&stem, role, stress, next)?;
        let end = match ps.chars().last()? {
            'p' | 't' | 'k' | 'f' | 'θ' => "s",
            's' | 'z' | 'ʃ' | 'ʒ' | 'ʧ' | 'ʤ' => self.pick("ᵻz", "ɪz"),
            _ => "z",
        };
        Some(ps + end)
    }

    fn past(&self, word: &str, role: Role, stress: Option<f32>, next: Next) -> Option<String> {
        let less_d = word.strip_suffix('d').filter(|_| word.len() > 3)?;
        let less_ed = word.strip_suffix("ed").filter(|_| word.len() > 4 && !word.ends_with("eed"));
        let stem = if !less_d.ends_with('d') && self.known(less_d) {
            less_d
        } else if let Some(s) = less_ed.filter(|s| self.known(s)) {
            s
        } else {
            less_ed.and_then(undouble).filter(|s| self.known(s))?
        };
        let ps = self.lookup(stem, role, stress, next)?;
        let before = ps.chars().rev().nth(1);
        Some(match ps.chars().last()? {
            'p' | 'k' | 'f' | 'θ' | 'ʃ' | 's' | 'ʧ' => ps + "t",
            'd' => ps + self.pick("ᵻd", "ɪd"),
            't' if self.british => ps + "ɪd",
            't' if before.is_some_and(|c| TAPS.contains(c)) => format!("{}ɾᵻd", ps.strip_suffix('t')?),
            't' => ps + "ᵻd",
            _ => ps + "d",
        })
    }

    fn ongoing(&self, word: &str, role: Role, stress: Option<f32>, next: Next) -> Option<String> {
        let base = word.strip_suffix("ing").filter(|_| word.len() > 4)?;
        let stem = if word.len() > 5 && self.known(base) {
            base.to_owned()
        } else if self.known(&format!("{base}e")) {
            format!("{base}e")
        } else {
            undouble(base).filter(|s| self.known(s))?.to_owned()
        };
        let ps = self.lookup(&stem, role, stress.or(Some(0.5)), next)?;
        let before = ps.chars().rev().nth(1);
        match ps.chars().last()? {
            't' if !self.british && before.is_some_and(|c| TAPS.contains(c)) => Some(format!("{}ɾɪŋ", ps.strip_suffix('t')?)),
            _ => Some(ps + "ɪŋ"),
        }
    }

    /// Two listed words written as one ("firewall", "SharePoint"), the second
    /// said more lightly. The cut that leaves the parts most even wins.
    pub fn say_parts(&self, word: &str, next: Next) -> Option<String> {
        // Nothing to pronounce without a vowel: "docx", "kph".
        if !word.chars().any(|c| !c.is_ascii() || "aeiouyAEIOUY".contains(c)) {
            return self.spell(word);
        }
        let chars: Vec<char> = word.chars().collect();
        let hump = (1..chars.len().saturating_sub(1)).find(|&i| chars[i].is_uppercase() && chars[i - 1].is_lowercase());
        let mut cuts: Vec<usize> = match hump {
            Some(i) => vec![i],
            None => (3..=chars.len().saturating_sub(3)).collect(),
        };
        cuts.sort_by_key(|&i| (2 * i).abs_diff(chars.len()));
        let whole = cuts.into_iter().find_map(|i| {
            let part = |c: &[char]| c.iter().collect::<String>().to_lowercase();
            let (a, b) = (part(&chars[..i]), part(&chars[i..]));
            if hump.is_none() && !(self.gold.contains_key(&a) && self.gold.contains_key(&b)) {
                return None;
            }
            let a = self.lookup(&a, Role::Other, None, Next { vowel: Some(false), to: false })?;
            let b = self.say(&b, Role::Other, next, false)?;
            Some(a + &restress(&b, Some(-1.0)))
        });
        whole.or_else(|| {
            let lower = word.to_lowercase();
            PREFIXES.iter().find_map(|(prefix, us, gb)| {
                let rest = lower.strip_prefix(prefix).filter(|r| r.len() > 3)?;
                Some(format!("{}{}", self.pick(us, gb), self.say(rest, Role::Other, next, false)?))
            })
        })
    }

    fn pick(&self, us: &'static str, gb: &'static str) -> &'static str {
        if self.british { gb } else { us }
    }
}

/// "stopp" as "stop".
fn undouble(s: &str) -> Option<&str> {
    let mut back = s.chars().rev();
    let (last, before) = (back.next()?, back.next()?);
    (last == before || (last == 'k' && before == 'c')).then(|| &s[..s.len() - last.len_utf8()])
}

fn is_caps(word: &str) -> bool {
    word.chars().any(char::is_alphabetic) && word.chars().all(|c| c.is_uppercase() || c == '\'')
}

/// Make a word's stress heavier or lighter, as misaki's `apply_stress` does.
fn restress(ps: &str, stress: Option<f32>) -> String {
    let Some(stress) = stress else { return ps.to_owned() };
    let (primary, secondary) = (ps.contains(PRIMARY), ps.contains(SECONDARY));
    if stress <= -1.0 {
        return ps.replace(SECONDARY, "").replace(PRIMARY, "ˌ");
    }
    if !primary && !secondary {
        let Some(at) = ps.find(|c| VOWELS.contains(c)) else { return ps.to_owned() };
        let mark = if stress > 1.0 { PRIMARY } else { SECONDARY };
        return format!("{}{mark}{}", &ps[..at], &ps[at..]);
    }
    if stress >= 1.0 && !primary {
        return ps.replace(SECONDARY, "ˈ");
    }
    ps.to_owned()
}
