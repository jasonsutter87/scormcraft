//! Written English as the words someone would say: numbers, money, symbols
//! and hyphens written out, and a guess at each word's part in the sentence.

use super::numbers;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Token {
    Word(String),
    Mark(char),
}

/// What a word is doing, as far as its neighbours tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    Noun,
    Verb,
    /// After "have" or "was": "you have read".
    Past,
    /// "A" as the letter.
    Letter,
    Other,
}

impl Role {
    /// The dictionary's names for it, best first.
    pub fn tags(self) -> &'static [&'static str] {
        match self {
            Self::Noun => &["NOUN"],
            Self::Verb => &["VERB"],
            Self::Past => &["VBN"],
            Self::Letter | Self::Other => &[],
        }
    }
}

const BEFORE_VERB: &[&str] = &[
    "to", "can", "could", "will", "would", "shall", "should", "may", "might", "must", "do", "does", "did", "don't", "doesn't", "didn't", "can't", "cannot",
    "couldn't", "won't", "wouldn't", "shouldn't", "mustn't", "please", "let's", "never", "always", "i", "you", "we", "they", "i'll", "you'll", "we'll", "they'll", "it'll",
];
const BEFORE_NOUN: &[&str] = &["the", "a", "an", "this", "that", "these", "those", "my", "your", "our", "his", "her", "its", "their", "each", "every", "any", "no", "some", "of"];
const BEFORE_PAST: &[&str] = &["have", "has", "had", "been", "was", "were", "is", "are", "be", "being", "i've", "you've", "we've", "they've", "haven't", "hasn't", "hadn't"];
/// What follows an order at the start of a sentence: "Record the incident".
const AFTER_ORDER: &[&str] = &["the", "a", "an", "this", "that", "these", "those", "my", "your", "our", "his", "her", "its", "their", "each", "every", "any", "all", "it", "them"];

pub(crate) fn role(list: &[Token], i: usize) -> Role {
    let word_at = |i: Option<usize>| match i.and_then(|i| list.get(i)) {
        Some(Token::Word(w)) => Some(w.to_lowercase()),
        _ => None,
    };
    let Some(word) = word_at(Some(i)) else { return Role::Other };
    let (before, after) = (word_at(i.checked_sub(1)), word_at(Some(i + 1)));
    if word == "a" {
        // "Option A", but "A course" and "is a course".
        let capital = matches!(&list[i], Token::Word(w) if w == "A");
        return if after.is_none() || (capital && before.is_some()) { Role::Letter } else { Role::Other };
    }
    let is = |w: &Option<String>, set: &[&str]| w.as_deref().is_some_and(|w| set.contains(&w));
    if word == "used" {
        return if is(&before, BEFORE_PAST) { Role::Other } else { Role::Past };
    }
    if is(&before, BEFORE_VERB) || (before.is_none() && is(&after, AFTER_ORDER)) {
        Role::Verb
    } else if is(&before, BEFORE_NOUN) {
        Role::Noun
    } else if is(&before, BEFORE_PAST) {
        Role::Past
    } else {
        Role::Other
    }
}

/// Tidy a sentence before it is cut at its punctuation: one kind of
/// apostrophe, spaced dashes as a pause, "e.g." without its dots, and the dot
/// in a web address said.
pub(crate) fn prepare(sentence: &str) -> String {
    let s = sentence.replace(['\u{2018}', '\u{2019}', '\u{02bc}'], "'").replace([' ', '\u{202f}'], " ").replace(" - ", " \u{2014} ").replace(" \u{2013} ", " \u{2014} ");
    let mut out = String::with_capacity(s.len());
    for (i, word) in s.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&dots(word));
    }
    out
}

fn dots(word: &str) -> String {
    let core = word.trim_end_matches(|c: char| !c.is_alphanumeric());
    let core_start = core.trim_start_matches(|c: char| !c.is_alphanumeric());
    let lead = &core[..core.len() - core_start.len()];
    let tail = &word[core.len()..];
    match (core_start.to_lowercase().as_str(), tail.strip_prefix('.')) {
        ("e.g", t) => return format!("{lead}for example{}", t.unwrap_or(tail)),
        ("i.e", t) => return format!("{lead}that is{}", t.unwrap_or(tail)),
        ("etc", Some(t)) => return format!("{lead}et cetera.{t}"),
        ("mr", Some(t)) => return format!("{lead}mister{t}"),
        ("mrs", Some(t)) => return format!("{lead}missus{t}"),
        ("ms", Some(t)) => return format!("{lead}miz{t}"),
        ("dr", Some(t)) => return format!("{lead}doctor{t}"),
        ("prof", Some(t)) => return format!("{lead}professor{t}"),
        ("approx", Some(t)) => return format!("{lead}approximately{t}"),
        _ => {}
    }
    let parts: Vec<&str> = core_start.split('.').collect();
    if parts.len() < 2 || parts.iter().any(|p| p.is_empty()) || core_start.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return word.to_owned();
    }
    if parts.iter().all(|p| p.chars().count() == 1 && p.chars().all(char::is_alphabetic)) {
        // "U.S." is its letters; the last dot only ends a sentence, which is
        // known already.
        return format!("{lead}{}{tail}", parts.concat().to_uppercase(), tail = tail.strip_prefix('.').unwrap_or(tail));
    }
    if core_start.starts_with(['$', '£', '€']) || core_start.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return word.to_owned();
    }
    format!("{lead}{}{tail}", parts.join(" dot "))
}

/// The words and pauses in a run of text without sentence punctuation.
pub(crate) fn tokens(run: &str) -> Vec<Token> {
    let mut out = Vec::new();
    for raw in run.split_whitespace() {
        for word in expand(raw) {
            out.push(Token::Word(word));
        }
    }
    out
}

/// Units and keys, as they are said.
fn short_for(word: &str) -> Option<&'static str> {
    Some(match word {
        "kg" | "kgs" => "kilograms",
        "mg" => "milligrams",
        "lb" | "lbs" => "pounds",
        "km" => "kilometers",
        "cm" => "centimeters",
        "mm" => "millimeters",
        "ft" => "feet",
        "ml" | "mL" => "milliliters",
        "hrs" => "hours",
        "mins" => "minutes",
        "secs" => "seconds",
        "Ctrl" | "ctrl" => "control",
        _ => return None,
    })
}

fn expand(raw: &str) -> Vec<String> {
    let word = raw.trim_matches(|c: char| !(c.is_alphanumeric() || "$£€%&+@#=°'<>-*×".contains(c)));
    let word = word.trim_start_matches('\'').trim_end_matches(['-', '*']).trim_start_matches('*');
    let symbol = match word {
        "&" => "and",
        "+" => "plus",
        "@" => "at",
        "=" => "equals",
        "%" => "percent",
        "<" => "less than",
        ">" => "greater than",
        "×" => "times",
        _ => "",
    };
    if !symbol.is_empty() {
        return symbol.split(' ').map(str::to_owned).collect();
    }
    if let Some(said) = numbers::say(word) {
        return said;
    }
    if let Some(said) = short_for(word) {
        return vec![said.into()];
    }
    if word.chars().all(|c| c.is_alphabetic() || c == '\'') {
        return if word.chars().any(char::is_alphabetic) { vec![word.to_owned()] } else { vec![] };
    }
    // Mixed: cut it at what isn't a letter, and letters from digits.
    let mut out = Vec::new();
    let mut part = String::new();
    let flush = |part: &mut String, out: &mut Vec<String>| {
        if !part.is_empty() {
            match numbers::say(part) {
                Some(said) => out.extend(said),
                None => out.push(short_for(part).map_or_else(|| part.clone(), str::to_owned)),
            }
            part.clear();
        }
    };
    for c in word.chars() {
        let digit = c.is_ascii_digit();
        let split = part.chars().last().is_some_and(|p| p.is_ascii_digit() != digit && !".,:".contains(p) && !".,:".contains(c));
        if c.is_alphanumeric() || "',.:".contains(c) {
            if split {
                flush(&mut part, &mut out);
            }
            part.push(c);
            continue;
        }
        flush(&mut part, &mut out);
        match c {
            '&' => out.push("and".into()),
            '+' => out.push("plus".into()),
            '@' => out.push("at".into()),
            '=' => out.push("equals".into()),
            '%' => out.push("percent".into()),
            '°' => out.push("degrees".into()),
            _ => {}
        }
    }
    flush(&mut part, &mut out);
    out.retain(|w| w.chars().any(char::is_alphabetic));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(s: &str) -> String {
        tokens(&prepare(s)).into_iter().map(|t| match t {
            Token::Word(w) => w,
            Token::Mark(m) => m.to_string(),
        }).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn symbols_and_hyphens_are_words() {
        assert_eq!(said("health & safety"), "health and safety");
        assert_eq!(said("read/write"), "read write");
        assert_eq!(said("well-known R&D"), "well known R and D");
        assert_eq!(said("COVID-19 MP4 10am"), "COVID nineteen MP four ten am");
        assert_eq!(said("25kg or 10 ft"), "twenty five kilograms or ten feet");
        assert_eq!(said("'quoted' don't"), "quoted' don't");
    }

    #[test]
    fn dotted_shorthand() {
        assert_eq!(prepare("e.g. the U.S. team"), "for example the US team");
        assert_eq!(prepare("Dr. Smith"), "doctor Smith");
        assert_eq!(prepare("Go to scormcraft.com."), "Go to scormcraft dot com.");
        assert_eq!(prepare("It costs 3.50."), "It costs 3.50.");
        assert_eq!(prepare("wait - no"), "wait \u{2014} no");
    }
}
