//! Cutting text into the pieces Kokoro speaks: sentences, then the words
//! and punctuation marks inside each one.

/// Marks Kokoro uses for pauses and intonation.
pub(crate) const MARKS: &str = ",.!?;:\u{2014}\u{2026}";

const SENTENCE_END: &str = ".!?\u{2026}";
const CLOSERS: &str = "\"')]}\u{201d}\u{2019}";
/// Words whose trailing full stop doesn't end a sentence.
const ABBREVIATIONS: &[&str] = &["mr", "mrs", "ms", "dr", "prof", "st", "vs", "etc", "e.g", "i.e", "no", "approx"];

/// A word run or a punctuation mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Piece {
    Words(String),
    Mark(char),
}

/// The text's sentences, trimmed, in order. A line break ends a sentence
/// too, so a list or a heading isn't run into the line after it.
pub(crate) fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        split_line(line.trim(), &mut out);
    }
    out
}

fn split_line(line: &str, out: &mut Vec<String>) {
    let chars: Vec<char> = line.chars().collect();
    let mut start = 0;
    let mut i = 0;
    while i < chars.len() {
        if !SENTENCE_END.contains(chars[i]) {
            i += 1;
            continue;
        }
        let mut end = i + 1;
        while end < chars.len() && (SENTENCE_END.contains(chars[end]) || CLOSERS.contains(chars[end])) {
            end += 1;
        }
        let at_boundary = end == chars.len() || chars[end].is_whitespace();
        if at_boundary && !(chars[i] == '.' && is_abbreviation(&chars[start..i])) {
            push(&chars[start..end], out);
            start = end;
        }
        i = end;
    }
    push(&chars[start..], out);
}

fn push(chars: &[char], out: &mut Vec<String>) {
    let s: String = chars.iter().collect();
    let s = s.trim();
    if s.chars().any(char::is_alphanumeric) {
        out.push(s.to_owned());
    }
}

/// Whether the word right before a full stop is an abbreviation or a lone
/// initial, as in "Dr. Smith" or "J. Smith".
fn is_abbreviation(before: &[char]) -> bool {
    let word: String = before.iter().rev().take_while(|c| !c.is_whitespace()).collect::<Vec<_>>().into_iter().rev().collect();
    let word = word.trim_start_matches(|c: char| !c.is_alphanumeric());
    let lower = word.to_lowercase();
    ABBREVIATIONS.contains(&lower.as_str()) || (word.chars().count() == 1 && word.chars().all(|c| c.is_uppercase()))
}

/// A sentence as words and marks. A mark between two digits ("3.5",
/// "1,000", "10:30") belongs to the number, and a run of dots is one
/// ellipsis. Quotes and brackets are dropped; they aren't spoken.
pub(crate) fn pieces(sentence: &str) -> Vec<Piece> {
    let chars: Vec<char> = sentence.chars().collect();
    let mut out = Vec::new();
    let mut words = String::new();
    let flush = |words: &mut String, out: &mut Vec<Piece>| {
        let w = words.trim();
        if w.chars().any(char::is_alphanumeric) {
            out.push(Piece::Words(w.to_owned()));
        }
        words.clear();
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let digit_before = i > 0 && chars[i - 1].is_ascii_digit();
        let digit_after = chars.get(i + 1).is_some_and(char::is_ascii_digit);
        match c {
            ',' | '.' | ':' if digit_before && digit_after => words.push(c),
            '.' if chars.get(i + 1) == Some(&'.') => {
                while chars.get(i + 1) == Some(&'.') {
                    i += 1;
                }
                flush(&mut words, &mut out);
                out.push(Piece::Mark('\u{2026}'));
            }
            c if MARKS.contains(c) => {
                flush(&mut words, &mut out);
                out.push(Piece::Mark(c));
            }
            '"' | '(' | ')' | '[' | ']' | '\u{201c}' | '\u{201d}' => words.push(' '),
            c => words.push(c),
        }
        i += 1;
    }
    flush(&mut words, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Piece {
        Piece::Words(s.into())
    }

    #[test]
    fn splits_on_sentence_ends() {
        assert_eq!(sentences("Hello there. How are you? Fine!"), ["Hello there.", "How are you?", "Fine!"]);
    }

    #[test]
    fn keeps_closing_quotes_with_their_sentence() {
        assert_eq!(sentences("She said \"go.\" Then left."), ["She said \"go.\"", "Then left."]);
    }

    #[test]
    fn does_not_split_numbers_or_abbreviations() {
        assert_eq!(sentences("Pi is 3.14 today. Dr. Smith agrees."), ["Pi is 3.14 today.", "Dr. Smith agrees."]);
        assert_eq!(sentences("Ask J. Smith about it."), ["Ask J. Smith about it."]);
    }

    #[test]
    fn a_line_break_ends_a_sentence_and_blank_lines_vanish() {
        assert_eq!(sentences("Title\n\nFirst point\nSecond point."), ["Title", "First point", "Second point."]);
    }

    #[test]
    fn text_without_words_has_no_sentences() {
        assert!(sentences("  ...  \n -- ").is_empty());
        assert!(sentences("").is_empty());
    }

    #[test]
    fn a_long_sentence_without_a_stop_is_one_sentence() {
        assert_eq!(sentences("no stop here"), ["no stop here"]);
    }

    #[test]
    fn pieces_keep_the_marks() {
        assert_eq!(
            pieces("Well, hello there!"),
            [words("Well"), Piece::Mark(','), words("hello there"), Piece::Mark('!')]
        );
    }

    #[test]
    fn numbers_keep_their_separators() {
        assert_eq!(pieces("At 10:30, 1,000 pay 3.5."), [words("At 10:30"), Piece::Mark(','), words("1,000 pay 3.5"), Piece::Mark('.')]);
    }

    #[test]
    fn dots_become_one_ellipsis_and_quotes_go() {
        assert_eq!(pieces("\"Hmm...\" she said"), [words("Hmm"), Piece::Mark('\u{2026}'), words("she said")]);
    }
}
