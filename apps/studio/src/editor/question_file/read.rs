//! Reading questions from a spreadsheet saved as CSV. One row is one
//! question; the first row names the columns, in any order. A row that can't
//! be a question is reported by its row number, as the spreadsheet counts
//! them, and the others are read all the same.

use scormcraft_core::limits::{MAX_ITEMS, MAX_NAME};
use scormcraft_core::schema::{AcceptedAnswer, AnswerChoice, Localized, LocalizedString, MatchPair, Question, QuestionBase, QuestionFeedback, QuestionKind, SequenceStep};
use scormcraft_core::{Id, Validate};

use crate::i18n::tr;
use crate::trf;

/// The columns, as the example file names them. `Answer 1`, `Answer 2`… go
/// up as far as a question needs.
pub const EXAMPLE: &str = "Question,Type,Correct,Answer 1,Answer 2,Answer 3,Answer 4,Points,If right,If wrong\r\n\
What should you do first in a fire?,Multiple choice,2,Finish your work,Raise the alarm,Open the windows,,10,\"Yes: people first, then everything else.\",Look at the fire safety slide again.\r\n\
Which of these are personal protective equipment?,Multiple choice,\"1, 3\",Safety glasses,A coffee mug,Gloves,A desk lamp,10,,\r\n\
Wet floors should be marked with a sign.,True or false,True,,,,,5,,\r\n\
What does PASS start with?,Fill in the blank,,Pull,Pull the pin,,,10,,\r\n\
Match each sign to its meaning.,Matching,,Yellow triangle = Warning,Blue circle = You must,Red circle = You must not,,15,,\r\n\
Put the steps for using a fire extinguisher in order.,Sequence,,Pull the pin,Aim at the base,Squeeze the handle,Sweep from side to side,10,,\r\n";

#[derive(Debug, Default, PartialEq)]
pub struct Read {
    pub questions: Vec<Question>,
    /// What was wrong with the rows left out.
    pub problems: Vec<String>,
}

/// The text of a file: UTF-8, or else what Excel writes on Windows.
pub fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.trim_start_matches('\u{feff}').to_owned(),
        Err(_) => bytes.iter().map(|&b| windows_1252(b)).collect(),
    }
}

fn windows_1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•',
        '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    if (0x80..0xa0).contains(&b) { HIGH[usize::from(b - 0x80)] } else { char::from(b) }
}

/// Which character separates the cells: the commonest outside quotes in the
/// first row. Excel uses `;` where the decimal sign is a comma.
fn separator(text: &str) -> char {
    let mut quoted = false;
    let head: String = text.chars().take_while(|&c| { if c == '"' { quoted = !quoted } quoted || c != '\n' }).collect();
    let mut quoted = false;
    let outside: Vec<char> = head.chars().filter(|&c| { if c == '"' { quoted = !quoted } !quoted }).collect();
    [',', ';', '\t'].into_iter().rev().max_by_key(|s| outside.iter().filter(|c| *c == s).count()).unwrap_or(',')
}

/// The rows of a CSV file, empty ones included.
fn rows(text: &str) -> Vec<Vec<String>> {
    let sep = separator(text);
    let (mut out, mut row, mut cell) = (Vec::new(), Vec::new(), String::new());
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            // A quote opens a cell only at its start: `6" nails` is text.
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            c if c == sep && !quoted => row.push(std::mem::take(&mut cell)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                out.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        out.push(row);
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Column {
    Question,
    Type,
    Correct,
    Answer,
    Points,
    Right,
    Wrong,
}

fn column(name: &str) -> Option<Column> {
    let n = name.trim().to_lowercase();
    Some(match n.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ' || c == '.') {
        "question" | "prompt" => Column::Question,
        "type" | "question type" => Column::Type,
        "correct" | "correct answer" | "correct answers" => Column::Correct,
        "answer" | "answers" | "choice" | "option" => Column::Answer,
        "points" | "score" => Column::Points,
        "if right" | "correct feedback" | "right feedback" => Column::Right,
        "if wrong" | "incorrect feedback" | "wrong feedback" => Column::Wrong,
        _ => return None,
    })
}

/// The questions in `text`, written in the course's language `locale`.
pub fn read(text: &str, locale: &str) -> Read {
    let mut out = Read::default();
    let rows = rows(text);
    let Some(head) = rows.first() else { return out };
    let columns: Vec<Option<Column>> = head.iter().map(|h| column(h)).collect();
    if !columns.contains(&Some(Column::Question)) {
        out.problems.push(tr("The first row must name the columns, and one of them must be “Question”. Save the example file to see how.").to_owned());
        return out;
    }
    for (i, row) in rows.iter().enumerate().skip(1) {
        if row.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        if out.questions.len() >= MAX_ITEMS {
            out.problems.push(trf!("Only the first {count} questions were read.", count = MAX_ITEMS));
            break;
        }
        match question(row, &columns, locale) {
            Ok(q) => out.questions.push(q),
            Err(why) => out.problems.push(trf!("Row {n}: {why}", n = i + 1, why = why)),
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Choice,
    TrueFalse,
    Blank,
    Matching,
    Sequence,
}

/// What kind of question the Type cell asks for.
fn kind(text: &str) -> Option<Kind> {
    let t: String = text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    Some(match t.as_str() {
        "multiplechoice" | "mc" | "choice" | "multipleresponse" | "multipleanswer" | "singlechoice" => Kind::Choice,
        "trueorfalse" | "truefalse" | "tf" => Kind::TrueFalse,
        "fillintheblank" | "fillinblank" | "blank" | "text" | "shortanswer" => Kind::Blank,
        "matching" | "match" => Kind::Matching,
        "sequence" | "sequencing" | "ordering" | "order" | "ranking" => Kind::Sequence,
        _ => return None,
    })
}

fn truth(text: &str) -> Option<bool> {
    match text.trim().to_lowercase().as_str() {
        "true" | "t" | "yes" | "y" | "1" => Some(true),
        "false" | "f" | "no" | "n" | "0" => Some(false),
        _ => None,
    }
}

fn question(row: &[String], columns: &[Option<Column>], locale: &str) -> Result<Question, String> {
    let cells = |want: Column| columns.iter().zip(row).filter(move |(c, _)| **c == Some(want)).map(|(_, v)| v.trim());
    let cell = |want: Column| cells(want).find(|v| !v.is_empty()).unwrap_or_default();
    let prompt = cell(Column::Question);
    if prompt.is_empty() {
        return Err(tr("there is no question.").to_owned());
    }
    // Empty cells keep their place, so "3" is always Answer 3.
    let answers: Vec<&str> = cells(Column::Answer).collect();
    let given: Vec<&str> = answers.iter().copied().filter(|a| !a.is_empty()).collect();
    let correct = cell(Column::Correct);
    let typed = cell(Column::Type);
    let kind = match kind(typed) {
        Some(k) => k,
        None if !typed.is_empty() => return Err(trf!("“{kind}” isn't a type of question this can read.", kind = typed)),
        // Told by what the row has.
        None if given.is_empty() && truth(correct).is_some() => Kind::TrueFalse,
        None if given.len() > 1 && given.iter().all(|a| a.contains('=')) && correct.is_empty() => Kind::Matching,
        None if given.len() > 1 => Kind::Choice,
        None => Kind::Blank,
    };
    let text = |s: &str| -> LocalizedString { Localized::single(locale, s) };
    let kind = match kind {
        Kind::TrueFalse => {
            let correct_answer = truth(correct).ok_or_else(|| tr("the Correct column must say True or False.").to_owned())?;
            QuestionKind::TrueFalse { correct_answer }
        }
        Kind::Blank => {
            let mut accepted: Vec<&str> = given.clone();
            if !correct.is_empty() && !accepted.contains(&correct) {
                accepted.insert(0, correct);
            }
            if accepted.is_empty() {
                return Err(tr("there is no answer to accept.").to_owned());
            }
            if accepted.iter().any(|a| a.len() > MAX_NAME) {
                return Err(trf!("an accepted answer is longer than {count} characters.", count = MAX_NAME));
            }
            let accepted_answers = accepted.into_iter().map(|a| AcceptedAnswer { value: a.to_owned(), feedback: None }).collect();
            QuestionKind::FillInBlank { accepted_answers, case_sensitive: false }
        }
        Kind::Matching => {
            let pairs: Option<Vec<MatchPair>> = given
                .iter()
                .map(|a| a.split_once('='))
                .map(|p| p.map(|(a, b)| (a.trim(), b.trim())).filter(|(a, b)| !a.is_empty() && !b.is_empty()))
                .map(|p| p.map(|(a, b)| MatchPair { id: Id::new(), prompt: text(a), matches: text(b), feedback: None }))
                .collect();
            match pairs {
                Some(pairs) if pairs.len() > 1 => QuestionKind::Matching { pairs },
                _ => return Err(tr("a matching question needs at least two answers written as “term = its match”.").to_owned()),
            }
        }
        Kind::Sequence => {
            if given.len() < 2 {
                return Err(tr("a sequence question needs at least two steps, in the right order.").to_owned());
            }
            QuestionKind::Sequence { steps: given.iter().map(|a| SequenceStep { id: Id::new(), text: text(a) }).collect() }
        }
        Kind::Choice => {
            if given.len() < 2 {
                return Err(tr("a multiple-choice question needs at least two answers.").to_owned());
            }
            let right = marked(&answers, correct)?;
            let choices: Vec<AnswerChoice> = answers
                .iter()
                .enumerate()
                .filter(|(_, a)| !a.is_empty())
                .map(|(i, a)| AnswerChoice { id: Id::new(), text: text(a), correct: right.contains(&i), feedback: None, feedback_layer: None })
                .collect();
            QuestionKind::MultipleChoice { allow_multiple: right.len() > 1, choices }
        }
    };
    let points = match cell(Column::Points) {
        "" => 10.0,
        p => p.replace(',', ".").parse::<f64>().ok().filter(|p| (0.0..=10_000.0).contains(p)).ok_or_else(|| trf!("“{points}” isn't a number of points.", points = p))?,
    };
    let told = |c: Column| Some(cell(c)).filter(|t| !t.is_empty()).map(text);
    let feedback = QuestionFeedback { correct: told(Column::Right), incorrect: told(Column::Wrong), ..Default::default() };
    let q = Question {
        base: QuestionBase {
            id: Id::new(),
            prompt: text(prompt),
            points,
            max_attempts: None,
            incorrect_points: 0.0,
            feedback: (feedback != QuestionFeedback::default()).then(|| Box::new(feedback)),
            remediation: None,
            placement: None,
        },
        kind,
    };
    // Whatever else the course format won't take, such as 60 choices.
    q.check().map_err(|e| e.to_string())?;
    Ok(q)
}

/// Which answers the Correct cell names: one written out in full, or several
/// by number or letter.
fn marked(answers: &[&str], correct: &str) -> Result<Vec<usize>, String> {
    if correct.is_empty() {
        return Err(tr("the Correct column doesn't say which answer is right.").to_owned());
    }
    let place = |s: &str| -> Option<usize> {
        let s = s.trim();
        let i = match s.parse::<usize>() {
            Ok(n) => n.checked_sub(1)?,
            Err(_) => {
                let mut cs = s.chars();
                match (cs.next(), cs.next()) {
                    (Some(c), None) if c.is_ascii_alphabetic() => usize::from(c.to_ascii_lowercase() as u8 - b'a'),
                    _ => return None,
                }
            }
        };
        answers.get(i).filter(|a| !a.is_empty()).map(|_| i)
    };
    let written = |s: &str| answers.iter().position(|a| !a.is_empty() && a.to_lowercase() == s.trim().to_lowercase());
    if let Some(w) = written(correct) {
        return match place(correct) {
            // Answers that are numbers: "3" could be the third, or the one that says 3.
            Some(p) if p != w => Err(trf!("“{correct}” could mean the answer that says so or the one in that place. Use a letter, such as B.", correct = correct)),
            _ => Ok(vec![w]),
        };
    }
    let parts: Vec<&str> = correct.split([',', ';', '|', '&']).map(str::trim).filter(|s| !s.is_empty()).collect();
    let mut found = Vec::new();
    for part in parts {
        let i = place(part).or_else(|| written(part)).ok_or_else(|| trf!("the Correct column says “{correct}”, which isn't one of the answers.", correct = part))?;
        if !found.contains(&i) {
            found.push(i);
        }
    }
    if found.is_empty() { Err(tr("the Correct column doesn't say which answer is right.").to_owned()) } else { Ok(found) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(rest: &str) -> Result<Question, String> {
        let r = read(&format!("Question,Type,Correct,Answer 1,Answer 2,Answer 3,Points\n{rest}"), "en");
        r.questions.into_iter().next().ok_or_else(|| r.problems.join("\n"))
    }

    fn right(q: &Question) -> Vec<bool> {
        let QuestionKind::MultipleChoice { choices, .. } = &q.kind else { panic!("{q:?}") };
        choices.iter().map(|c| c.correct).collect()
    }

    #[test]
    fn the_example_reads_whole() {
        let r = read(EXAMPLE, "en");
        assert_eq!(r.problems, Vec::<String>::new());
        assert_eq!(r.questions.len(), 6);
        assert_eq!(right(&r.questions[0]), [false, true, false]);
        assert_eq!(right(&r.questions[1]), [true, false, true, false]);
        assert!(matches!(r.questions[1].kind, QuestionKind::MultipleChoice { allow_multiple: true, .. }));
        assert!(matches!(r.questions[2].kind, QuestionKind::TrueFalse { correct_answer: true }));
        assert_eq!(r.questions[2].base.points, 5.0);
        let QuestionKind::FillInBlank { accepted_answers, .. } = &r.questions[3].kind else { panic!() };
        assert_eq!(accepted_answers.len(), 2);
        let QuestionKind::Matching { pairs } = &r.questions[4].kind else { panic!() };
        assert_eq!((pairs.len(), pairs[0].matches.get("en")), (3, Some("Warning")));
        let QuestionKind::Sequence { steps } = &r.questions[5].kind else { panic!() };
        assert_eq!((steps.len(), steps[0].text.get("en")), (4, Some("Pull the pin")));
        assert!(one("Order these,sequence,,only one,,").is_err());
        let told = r.questions[0].base.feedback.as_ref().unwrap();
        assert_eq!(told.correct.as_ref().unwrap().get("en"), Some("Yes: people first, then everything else."));
    }

    #[test]
    fn the_right_answer_by_number_letter_or_words() {
        assert_eq!(right(&one("Q?,,2,a red one,a blue one,").unwrap()), [false, true]);
        assert_eq!(right(&one("Q?,,b,a red one,a blue one,").unwrap()), [false, true]);
        assert_eq!(right(&one("Q?,,A Blue One,a red one,a blue one,").unwrap()), [false, true]);
        assert_eq!(right(&one("Q?,,\"A, C\",x1,x2,x3").unwrap()), [true, false, true]);
        // An empty cell between answers doesn't shift the numbers.
        assert_eq!(right(&one("Q?,,3,x1,,x3").unwrap()), [false, true]);
        // An answer with a comma in it, written out.
        assert_eq!(right(&one("Q?,,\"stop, then look\",go,\"stop, then look\",").unwrap()), [false, true]);
        // 2 + 2: the answers are numbers themselves.
        assert!(one("2 + 2?,,3,4,5,3").is_ok(), "third, and says 3");
        assert!(one("2 + 1?,,3,3,4,5").unwrap_err().contains("letter"));
        assert_eq!(right(&one("2 + 1?,,A,3,4,5").unwrap()), [true, false, false]);
    }

    #[test]
    fn a_row_without_a_type_is_told_by_what_it_has() {
        assert!(matches!(one("Sky is blue,,true,,,").unwrap().kind, QuestionKind::TrueFalse { correct_answer: true }));
        assert!(matches!(one("Capital of France?,,Paris,,,").unwrap().kind, QuestionKind::FillInBlank { .. }));
        assert!(matches!(one("Match,,,a=1,b=2,").unwrap().kind, QuestionKind::Matching { .. }));
    }

    #[test]
    fn bad_rows_are_named_and_the_rest_are_read() {
        let r = read("Question,Type,Correct,Answer 1,Answer 2,Points\nA?,,,x,y,\n,,1,x,y,\n\nB?,,9,x,y,\nC?,essay,,,,\nD?,,1,x,y,lots\nE?,tf,maybe,,,\nF?,,1,x,y,2\n", "en");
        assert_eq!(r.questions.len(), 1);
        let rows: Vec<&str> = r.problems.iter().map(|p| p.split(':').next().unwrap()).collect();
        assert_eq!(rows, ["Row 2", "Row 3", "Row 5", "Row 6", "Row 7", "Row 8"]);
        assert!(read("a,b\n1,2\n", "en").problems[0].contains("Question"));
        assert_eq!(read("", "en"), Read::default());
    }

    #[test]
    fn files_as_spreadsheets_write_them() {
        // A byte order mark, semicolons, a comma for decimals, a line break and quotes inside a cell.
        let t = decode("\u{feff}Question;Correct;Answer 1;Answer 2;Points\r\n\"Say \"\"hi\"\"\nnow, or later?\";1;6\" nails;Té;2,5\r\n".as_bytes());
        let r = read(&t, "es");
        assert_eq!(r.problems, Vec::<String>::new());
        assert_eq!(r.questions[0].base.prompt.get("es"), Some("Say \"hi\"\nnow, or later?"));
        assert_eq!(r.questions[0].base.points, 2.5);
        let QuestionKind::MultipleChoice { choices, .. } = &r.questions[0].kind else { panic!() };
        assert_eq!(choices[0].text.get("es"), Some("6\" nails"));
        // What Excel on Windows saves as plain CSV, and tabs pasted from a sheet.
        assert_eq!(decode(b"caf\xe9 \x93x\x94"), "café “x”");
        assert_eq!(read("Question\tCorrect\nIs it, though?\tfalse", "en").questions.len(), 1);
    }
}
