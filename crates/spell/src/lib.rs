//! Spell checking: which words a language's dictionary knows, and what a
//! misspelt one might have been. Works offline, from Hunspell word lists.
//!
//! English is the only language so far. American and British spelling are
//! separate lists; plain `en` accepts either, as a course that doesn't say
//! which it uses can't be told off for "colour" or for "color".

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use spellbook::Dictionary;

/// A word list SCORMCraft has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum List {
    EnUs,
    EnGb,
}

/// The word lists for a language tag; empty when there is none for it.
pub fn lists(tag: &str) -> &'static [List] {
    let tag = tag.to_ascii_lowercase().replace('_', "-");
    let mut parts = tag.split('-');
    if parts.next() != Some("en") {
        return &[];
    }
    match parts.next_back() {
        Some("us") => &[List::EnUs],
        Some("gb" | "uk" | "ie" | "au" | "nz" | "za" | "in") => &[List::EnGb],
        _ => &[List::EnUs, List::EnGb],
    }
}

/// The lists built into a native app: (affixes, words). The browser fetches
/// the same files when it needs them instead.
#[cfg(not(target_arch = "wasm32"))]
pub fn built_in(list: List) -> (&'static str, &'static str) {
    match list {
        List::EnUs => (include_str!("../files/en-US.aff"), include_str!("../files/en-US.dic")),
        List::EnGb => (include_str!("../files/en-GB.aff"), include_str!("../files/en-GB.dic")),
    }
}

/// Where the browser gets the same files: (affixes, words).
#[cfg(target_arch = "wasm32")]
pub fn addresses(list: List) -> (String, String) {
    use manganis::{asset, Asset};
    static US: (Asset, Asset) = (asset!("/files/en-US.aff"), asset!("/files/en-US.dic"));
    static GB: (Asset, Asset) = (asset!("/files/en-GB.aff"), asset!("/files/en-GB.dic"));
    let (aff, dic) = match list {
        List::EnUs => &US,
        List::EnGb => &GB,
    };
    (aff.to_string(), dic.to_string())
}

/// How many suggestions a word gets.
const SUGGESTIONS: usize = 5;

/// Words that are right whatever the lists say: what the trade writes, and
/// the lists don't have.
const TRADE: &[&str] = &["elearning", "scorm", "scormcraft", "lms", "xapi", "onboarding", "gamification", "microlearning", "phishing", "ransomware", "malware", "signage", "storyline", "powerpoint", "voiceover", "timeline", "checklist", "wellbeing", "login", "smartphone", "online", "email", "webinar"];

pub struct Speller {
    dictionaries: Vec<Dictionary>,
    /// Answers already worked out: the same words come round at every draw.
    seen: RefCell<HashMap<String, bool>>,
}

impl Speller {
    /// From (affixes, words) pairs; `None` if one can't be read.
    pub fn new<'a>(files: impl IntoIterator<Item = (&'a str, &'a str)>) -> Option<Self> {
        let dictionaries = files.into_iter().map(|(aff, dic)| Dictionary::new(aff, dic).ok()).collect::<Option<Vec<_>>>()?;
        (!dictionaries.is_empty()).then(|| Self { dictionaries, seen: RefCell::default() })
    }

    /// Whether `word` is spelt right, in any of the lists.
    pub fn knows(&self, word: &str) -> bool {
        if let Some(known) = self.seen.borrow().get(word) {
            return *known;
        }
        let plain = straight(word);
        let base = plain.strip_suffix("'s").unwrap_or(&plain).to_lowercase();
        let known = TRADE.contains(&base.as_str()) || self.dictionaries.iter().any(|d| d.check(&plain));
        self.seen.borrow_mut().insert(word.to_owned(), known);
        known
    }

    /// What `word` might have been, likeliest first.
    pub fn suggest(&self, word: &str) -> Vec<String> {
        let plain = straight(word);
        let mut lists: Vec<std::vec::IntoIter<String>> = self
            .dictionaries
            .iter()
            .map(|d| {
                let mut out = Vec::new();
                d.suggest(&plain, &mut out);
                out.into_iter()
            })
            .collect();
        // Each list's best first, then each one's second best.
        let mut out: Vec<String> = Vec::new();
        while out.len() < SUGGESTIONS {
            let round: Vec<String> = lists.iter_mut().filter_map(Iterator::next).collect();
            if round.is_empty() {
                break;
            }
            for s in round {
                let s = if word.contains('’') { s.replace('\'', "’") } else { s };
                if !out.contains(&s) && s != word {
                    out.push(s);
                }
            }
        }
        out.truncate(SUGGESTIONS);
        out
    }
}

/// The lists write apostrophes straight.
fn straight(word: &str) -> String {
    word.replace('’', "'")
}

/// A word as a personal list keeps it: without its case or a trailing `'s`.
pub fn entry(word: &str) -> String {
    let w = straight(word.trim()).to_lowercase();
    w.strip_suffix("'s").map(str::to_owned).unwrap_or(w)
}

/// Whether the personal list has `word`.
pub fn listed(words: &BTreeSet<String>, word: &str) -> bool {
    !words.is_empty() && words.contains(&entry(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speller(tag: &str) -> Speller {
        Speller::new(lists(tag).iter().map(|l| built_in(*l))).unwrap()
    }

    #[test]
    fn a_tag_picks_its_spelling() {
        assert_eq!(lists("en-US"), [List::EnUs]);
        assert_eq!(lists("en_GB"), [List::EnGb]);
        assert_eq!(lists("en-Latn-AU"), [List::EnGb]);
        assert_eq!(lists("en"), [List::EnUs, List::EnGb]);
        assert!(lists("fr").is_empty() && lists("enm").is_empty() && lists("").is_empty());
    }

    #[test]
    fn american_british_and_either() {
        let (us, gb, en) = (speller("en-US"), speller("en-GB"), speller("en"));
        assert!(us.knows("color") && !us.knows("colour"));
        assert!(gb.knows("colour") && !gb.knows("color"));
        assert!(en.knows("color") && en.knows("colour"));
        for s in [&us, &gb, &en] {
            assert!(s.knows("safety") && s.knows("Safety") && s.knows("SAFETY") && s.knows("don’t") && s.knows("it's") && s.knows("London"));
            assert!(s.knows("SCORM") && s.knows("eLearning") && s.knows("SCORMCraft’s"));
            assert!(!s.knows("recieve") && !s.knows("teh") && !s.knows("saftey"));
        }
    }

    #[test]
    fn suggestions_put_the_right_word_near_the_top() {
        let en = speller("en");
        for (wrong, right) in [("recieve", "receive"), ("teh", "the"), ("saftey", "safety"), ("Occured", "Occurred"), ("accomodate", "accommodate")] {
            let s = en.suggest(wrong);
            assert!(s.iter().take(3).any(|s| s == right), "{wrong}: {s:?}");
            assert!(s.len() <= SUGGESTIONS);
        }
        assert!(en.suggest("dont’").iter().all(|s| !s.contains('\'')));
    }

    #[test]
    fn a_personal_word_matches_in_any_case_and_its_possessive() {
        let mine = BTreeSet::from([entry("Globex")]);
        assert!(listed(&mine, "GLOBEX") && listed(&mine, "globex’s") && !listed(&mine, "Globexes"));
    }

    #[test]
    fn a_broken_list_is_refused() {
        assert!(Speller::new([]).is_none());
    }
}
