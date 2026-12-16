//! English text to Kokoro's phonemes without any other program, from the
//! pronunciation dictionaries Kokoro was trained with (hexgrad's misaki,
//! Apache-2.0). The rules here follow misaki's own: look a word up, else take
//! off its ending, else spell an abbreviation. A word none of that knows is
//! read by [`letters`].

mod letters;
mod lexicon;
mod numbers;
mod words;

use std::path::{Path, PathBuf};

pub(crate) use lexicon::Lexicon;

use crate::text::{pieces, Piece};
use words::{tokens, Token};

/// The dictionaries' folder inside the model's.
pub(crate) const FOLDER: &str = "english";

/// The two files one dialect needs.
pub(crate) fn files(dir: &Path, british: bool) -> [PathBuf; 2] {
    let d = if british { "gb" } else { "us" };
    ["gold", "silver"].map(|kind| dir.join(FOLDER).join(format!("{d}_{kind}.json")))
}

/// What is already known of the sound after a word (sentences are read from
/// the end): "the apple" and "the pear" start differently.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Next {
    /// Whether a vowel follows; `None` before a pause or the end.
    pub vowel: Option<bool>,
    /// Whether the next word is "to".
    pub to: bool,
}

/// Phonemes for one sentence, punctuation included. `other` is asked for a
/// word the dictionaries don't have, before the spelling rules are.
pub(crate) fn phonemize(lexicon: &Lexicon, sentence: &str, other: &dyn Fn(&str) -> Option<String>) -> String {
    let mut list: Vec<Token> = Vec::new();
    for piece in pieces(&words::prepare(sentence)) {
        match piece {
            Piece::Words(w) => list.extend(tokens(&w)),
            Piece::Mark(m) => list.push(Token::Mark(m)),
        }
    }
    let shouting = !sentence.chars().any(char::is_lowercase);
    let mut next = Next::default();
    let mut said: Vec<String> = Vec::with_capacity(list.len());
    for i in (0..list.len()).rev() {
        let word = match &list[i] {
            Token::Mark(m) => {
                next = Next::default();
                said.push(m.to_string());
                continue;
            }
            Token::Word(w) => w.as_str(),
        };
        let role = words::role(&list, i);
        let ps = lexicon
            .say(word, role, next, shouting)
            .or_else(|| lexicon.say_parts(word, next))
            .or_else(|| other(word))
            .unwrap_or_else(|| letters::say(word, lexicon.british));
        next = Next { vowel: lexicon::starts_with_vowel(&ps).or(next.vowel), to: word.eq_ignore_ascii_case("to") };
        said.push(ps);
    }
    said.reverse();
    let mut out = String::new();
    for (ps, token) in said.iter().zip(&list) {
        if matches!(token, Token::Word(_)) && !out.is_empty() && !ps.is_empty() {
            out.push(' ');
        }
        out.push_str(ps);
    }
    // This version of the model writes these two sounds as plain letters.
    out.replace('ɾ', "T").replace('ʔ', "t")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A few entries copied from the real dictionaries.
    pub(crate) fn small() -> Lexicon {
        let gold = r#"{
            "the":"ði","a":"A","A":"ˈA","to":"tu","an":"æn","in":"ɪn","and":"ænd","of":"ʌv","I":"ˈI","i":"ˈI","you":"ju","is":"ɪz",
            "course":"kˈɔɹs","apple":"ˈæpᵊl","read":{"DEFAULT":"ɹˈid","VBD":"ɹˈɛd","VBN":"ɹˈɛd"},"have":{"DEFAULT":"hæv","None":"hˈæv"},
            "record":{"DEFAULT":"ɹˈɛkəɹd","VERB":"ɹəkˈɔɹd"},"used":{"DEFAULT":"jˈuzd","VBD":"jˈust"},"use":{"DEFAULT":"jˈuz","NOUN":"jˈus"},
            "click":"klˈɪk","visit":"vˈɪzət","must":"mˈʌst","not":"nˌɑt","it":"ɪt","IT":{"DEFAULT":"ɪt","NOUN":null},"team":"tˈim",
            "London":"lˈʌndən","fire":"fˈIəɹ","wall":"wˈɔl","stop":"stˈɑp","make":"mˈAk","box":"bˈɑks",
            "B":"bˈi","C":"sˈi","E":"ˈi","F":"ˈɛf","L":"ˈɛl","M":"ˈɛm","P":"pˈi","S":"ˈɛs","T":"tˈi","D":"dˈi",
            "two":"tˈu","three":"θɹˈi","five":"fˈIv","twenty":"twˈɛnti","percent":"pəɹsˈɛnt","dollar":"dˈɑləɹ","fifty":"fˈɪfti","cent":"sˈɛnt",
            "option":"ˈɑpʃən","one":"wˈʌn","can":"kæn","your":"jʊɹ","name":"nˈAm","for":"fɔɹ","incident":"ˈɪnsədənt","was":"wʌz","it's":"ɪts"
        }"#;
        Lexicon::from_json(gold, r#"{"blorp":"blˈɔɹp"}"#, false).unwrap()
    }

    fn say(s: &str) -> String {
        phonemize(&small(), s, &|_| None)
    }

    #[test]
    fn small_words_follow_the_sound_after_them() {
        assert_eq!(say("the apple"), "ði ˈæpᵊl");
        assert_eq!(say("the course"), "ðə kˈɔɹs");
        assert_eq!(say("to a course"), "tʊ ɐ kˈɔɹs");
        assert_eq!(say("to visit"), "tə vˈɪzət");
    }

    #[test]
    fn marks_stay_on_the_word_before() {
        assert_eq!(say("Stop, read the course."), "stˈɑp, ɹˈid ðə kˈɔɹs.");
    }

    #[test]
    fn endings_are_added_to_the_word() {
        assert_eq!(say("courses clicks clicked visited making stopped"), "kˈɔɹsᵻz klˈɪks klˈɪkt vˈɪzəTᵻd mˈAkɪŋ stˈɑpt");
        assert_eq!(say("London's"), "lˈʌndənz");
    }

    #[test]
    fn a_word_is_said_by_its_part_in_the_sentence() {
        assert_eq!(say("you can record"), "ju kæn ɹəkˈɔɹd");
        assert_eq!(say("the record"), "ðə ɹˈɛkəɹd");
        assert_eq!(say("Record the incident."), "ɹəkˈɔɹd ði ˈɪnsədənt.");
        assert_eq!(say("you have read it"), "ju hæv ɹˈɛd ɪt");
        assert_eq!(say("the use of it"), "ðə jˈus ʌv ɪt");
        assert_eq!(say("it used to stop"), "ɪt jˈust tə stˈɑp");
    }

    #[test]
    fn abbreviations_are_spelled_and_shouting_is_read() {
        assert_eq!(say("the LMS"), "ði ˌɛlˌɛmˈɛs");
        assert_eq!(say("the PDFs"), "ðə pˌidˌiˈɛfs");
        assert_eq!(say("the IT team"), "ði ˌItˈi tˈim");
        assert_eq!(say("the PM"), "ðə pˌiˈɛm");
        assert_eq!(say("the fmt"), "ði ˌɛfˌɛmtˈi");
        assert_eq!(say("STOP IT"), "stˈɑp ˈɪt");
        assert_eq!(say("it must NOT stop"), "ɪt mˈʌst nˈɑt stˈɑp");
    }

    #[test]
    fn letters_that_are_words_too() {
        assert_eq!(say("a course"), "ɐ kˈɔɹs");
        assert_eq!(say("A course"), "ɐ kˈɔɹs");
        assert_eq!(say("option A."), "ˈɑpʃən ˈA.");
        assert_eq!(say("I stop"), "ˌI stˈɑp");
    }

    #[test]
    fn money_and_percentages() {
        assert_eq!(say("$2.50"), "tˈu dˈɑləɹz ænd fˈɪfti sˈɛnts");
        assert_eq!(say("25%"), "twˈɛnti fˈIv pəɹsˈɛnt");
    }

    #[test]
    fn two_known_words_written_as_one() {
        assert_eq!(say("firewall"), "fˈIəɹwˌɔl");
        assert_eq!(say("FireBox"), "fˈIəɹbˌɑks");
        assert_eq!(say("iBox"), "ˈIbˌɑks");
        assert_eq!(say("restop"), "ɹˌistˈɑp");
    }

    #[test]
    fn an_unknown_word_asks_the_other_first() {
        assert_eq!(phonemize(&small(), "zib", &|w| Some(format!("<{w}>"))), "<zib>");
        assert_eq!(say("zib"), "zˈɪb");
    }
}
