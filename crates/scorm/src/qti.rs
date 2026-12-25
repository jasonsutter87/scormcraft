//! IMS QTI items found in SCORM packages (QTI 1.2 and 2.x).
//!
//! Supported: single and multiple choice, true/false, text entry (fill in
//! the blank), inline choice, matching and (2.x) ordering. Anything else
//! (hotspots, free-text essays, ...) is skipped with a note rather than
//! guessed at. An item without a recoverable correct answer is skipped too,
//! since a quiz question that cannot be graded would be worse than none.

use std::collections::{HashMap, HashSet};

use scormcraft_core::schema::Question;
use roxmltree::Node;

use crate::archive::Package;
use crate::model::{self, Choice, Stem};
use crate::notes::Notes;
use crate::xml;

/// Test files may list item files, but never nest deeper than this.
const MAX_DEPTH: usize = 2;
/// Elements nested deeper than this contribute no text.
const MAX_TEXT_DEPTH: usize = 128;
/// Most items read from one resource.
const MAX_ITEMS: usize = 500;
/// Most steps of an ordering question.
const MAX_STEPS: usize = 50;
/// Most choices, and accepted answers, a question may have.
const MAX_CHOICES: usize = 50;
/// Most bytes kept of one text: more than any part of a question may have.
const MAX_TEXT: usize = 24_000;
/// Most bytes read for it (white space is folded), an element counting as 16.
const MAX_TEXT_READ: usize = 1_000_000;
/// Most values read from an answer key.
const MAX_VALUES: usize = 1_000;
/// Most pairs looked at in a matching question's key.
const MAX_PAIRS: usize = 50;

/// A converted question and the name of the slide it goes on.
pub struct Named {
    pub name: String,
    pub question: Question,
}

#[derive(Default)]
pub struct Parsed {
    pub questions: Vec<Named>,
    pub notes: Notes,
    /// Bytes of the files read, counted each time one is.
    pub bytes: u64,
    /// Bytes that may still be read.
    left: u64,
}

/// Read the QTI file at `href` (and any item files it lists), up to `budget`
/// bytes: a list can name the same file any number of times.
pub fn load(pkg: &Package, href: &str, locale: &str, budget: u64) -> Parsed {
    let mut out = Parsed { left: budget, ..Parsed::default() };
    load_file(pkg, href, locale, 0, &mut out);
    out
}

fn load_file(pkg: &Package, path: &str, locale: &str, depth: usize, out: &mut Parsed) {
    let Some(bytes) = pkg.get(path) else {
        // Looking costs as much as a small file, so a long list of missing ones ends too.
        out.left = out.left.saturating_sub(1024);
        out.notes.push(format!("QTI file {path} is missing from the package."));
        return;
    };
    // At least 1 KB each, so many tiny files are bounded too.
    let cost = (bytes.len() as u64).max(1024);
    if cost > out.left {
        if out.left > 0 {
            out.notes.push(format!("QTI file {path} and what follows it were left out: the package is very large."));
        }
        out.left = 0;
        return;
    }
    out.left -= cost;
    out.bytes += cost;
    let text = xml::decode(bytes);
    let Ok(doc) = xml::parse(&text) else {
        out.notes.push(format!("QTI file {path} is not well-formed XML."));
        return;
    };
    // Attributes and namespaces take time that the size of a file does not show.
    let extra = (scormcraft_core::xml_guard::xml_extra(&text) as u64).saturating_mul(32);
    out.left = out.left.saturating_sub(extra);
    out.bytes = out.bytes.saturating_add(extra);
    let root = doc.root_element();
    match xml::name(root) {
        "assessmentItem" => item_2x(root, locale, out),
        "assessmentTest" if depth < MAX_DEPTH => {
            for r in xml::descendants(root, "assessmentItemRef") {
                if out.left == 0 {
                    break;
                }
                if out.questions.len() >= MAX_ITEMS {
                    out.notes.push(format!("Only the first {MAX_ITEMS} QTI items were imported."));
                    break;
                }
                match xml::attr(r, "href").and_then(|h| Package::resolve_ref(path, h)) {
                    Some(p) => load_file(pkg, &p, locale, depth + 1, out),
                    None => out.notes.push("A QTI item reference could not be resolved."),
                }
            }
        }
        "questestinterop" => {
            for item in outermost(root, "item").take(MAX_ITEMS) {
                item_12(item, locale, out);
            }
        }
        other => out.notes.push(format!("QTI file {path} has an unsupported root element <{other}>.")),
    }
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

fn is_block(name: &str) -> bool {
    matches!(name, "p" | "div" | "br" | "li" | "ul" | "ol" | "tr" | "table" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" | "prompt")
}

/// Text under `n`, with white space folded and block elements as word breaks.
/// `skip` can drop an element or replace it with a fixed string. It is cut
/// where it is made: the same text can be asked for many times.
fn flat_text(n: Node, skip: &dyn Fn(Node) -> Option<&'static str>) -> String {
    struct Out {
        text: String,
        gap: bool,
        left: usize,
    }
    impl Out {
        fn push(&mut self, s: &str) {
            for c in s.chars() {
                if self.left == 0 || self.text.len() >= MAX_TEXT {
                    self.left = 0;
                    return;
                }
                self.left -= 1;
                if c.is_whitespace() {
                    self.gap = !self.text.is_empty();
                } else {
                    if std::mem::take(&mut self.gap) {
                        self.text.push(' ');
                    }
                    self.text.push(c);
                }
            }
        }
    }
    fn walk(n: Node, skip: &dyn Fn(Node) -> Option<&'static str>, out: &mut Out, depth: usize) {
        if depth >= MAX_TEXT_DEPTH {
            return;
        }
        for c in n.children() {
            scormcraft_core::deadline::check();
            if out.left == 0 {
                return;
            }
            if c.is_text() {
                out.push(c.text().unwrap_or(""));
            } else if c.is_element() {
                out.left = out.left.saturating_sub(16);
                if let Some(rep) = skip(c) {
                    out.push(rep);
                    continue;
                }
                let block = is_block(xml::name(c));
                if block {
                    out.push(" ");
                }
                walk(c, skip, out, depth + 1);
                if block {
                    out.push(" ");
                }
            }
        }
    }
    let mut out = Out { text: String::new(), gap: false, left: MAX_TEXT_READ };
    walk(n, skip, &mut out, 0);
    out.text
}

/// A value of an answer key, cut like any text.
fn value(n: Node) -> String {
    n.descendants().filter_map(|d| d.is_text().then(|| d.text()).flatten()).flat_map(str::chars).take(MAX_TEXT).collect::<String>().trim().to_owned()
}

/// The elements of a kind under `n` that are not inside another of it: the
/// text of those would be read once for each around them.
fn outermost<'a, 'b>(n: Node<'a, 'b>, wanted: &'a str) -> impl Iterator<Item = Node<'a, 'b>> {
    xml::descendants(n, wanted).filter(move |c| !c.ancestors().skip(1).take_while(|a| *a != n).any(|a| xml::is(a, wanted)))
}

fn plain(n: Node) -> String {
    flat_text(n, &|_| None)
}

fn is_true_false(texts: &[&str]) -> Option<usize> {
    if texts.len() != 2 {
        return None;
    }
    let lower: Vec<String> = texts.iter().map(|t| t.trim().to_lowercase()).collect();
    let t = lower.iter().position(|t| t == "true" || t == "t")?;
    let f = lower.iter().position(|t| t == "false" || t == "f")?;
    (t != f).then_some(t)
}

/// Build the right question for a choice list: true/false when it is
/// exactly that, otherwise multiple choice.
fn choice_question(stem: &Stem, choices: Vec<Choice>, multiple: bool) -> Option<Question> {
    if !choices.iter().any(|c| c.correct) {
        return None;
    }
    if !multiple {
        let texts: Vec<&str> = choices.iter().map(|c| c.text.as_str()).collect();
        if let Some(true_idx) = is_true_false(&texts) {
            let correct_is_true = choices[true_idx].correct;
            return Some(model::true_false(stem, correct_is_true));
        }
    }
    Some(model::multiple_choice(stem, choices, multiple))
}

fn push(out: &mut Parsed, name: &str, question: Option<Question>, why_not: impl FnOnce() -> String) {
    match question {
        Some(question) => out.questions.push(Named { name: model::slide_name(name), question }),
        None => out.notes.push(why_not()),
    }
}

// ---------------------------------------------------------------------------
// QTI 2.x
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Decl {
    multiple: bool,
    correct: Vec<String>,
    mapped: Vec<String>,
}

fn declaration(root: Node, id: &str) -> Decl {
    let Some(d) = xml::children(root, "responseDeclaration").find(|d| xml::attr(*d, "identifier") == Some(id)) else {
        return Decl::default();
    };
    let card = xml::attr(d, "cardinality").unwrap_or("single");
    Decl {
        multiple: card.eq_ignore_ascii_case("multiple") || card.eq_ignore_ascii_case("ordered"),
        correct: xml::child(d, "correctResponse").map(|c| xml::children(c, "value").take(MAX_VALUES).map(value).collect()).unwrap_or_default(),
        mapped: xml::descendants(d, "mapEntry").filter_map(|e| xml::attr(e, "mapKey").map(str::to_owned)).take(MAX_VALUES).collect(),
    }
}

const INTERACTIONS: [&str; 6] = [
    "choiceInteraction",
    "inlineChoiceInteraction",
    "textEntryInteraction",
    "matchInteraction",
    "orderInteraction",
    "extendedTextInteraction",
];

fn is_interaction(n: Node) -> bool {
    n.is_element() && (INTERACTIONS.contains(&xml::name(n)) || xml::name(n).ends_with("Interaction"))
}

fn item_2x(root: Node, locale: &str, out: &mut Parsed) {
    let name = xml::attr(root, "title").or_else(|| xml::attr(root, "identifier")).unwrap_or("Question").to_owned();
    let Some(body) = xml::child(root, "itemBody") else {
        out.notes.push(format!("QTI item \"{}\" has no body.", model::clip(&name, 60)));
        return;
    };
    let Some(inter) = body.descendants().find(|n| is_interaction(*n)) else {
        out.notes.push(format!("QTI item \"{}\" has no interaction and was skipped.", model::clip(&name, 60)));
        return;
    };
    let kind = xml::name(inter);
    let decl = declaration(root, xml::attr(inter, "responseIdentifier").unwrap_or(""));
    let inline = matches!(kind, "inlineChoiceInteraction" | "textEntryInteraction");

    let mut prompt = match xml::child(inter, "prompt") {
        Some(p) if !inline => plain(p),
        _ => flat_text(body, &|n| {
            if is_interaction(n) {
                Some(if matches!(n.tag_name().name(), "choiceInteraction" | "matchInteraction" | "orderInteraction") { " " } else { " ____ " })
            } else if xml::is(n, "feedbackInline") || xml::is(n, "feedbackBlock") || xml::is(n, "modalFeedback") {
                Some("")
            } else {
                None
            }
        }),
    };
    if prompt.is_empty() {
        prompt = name.clone();
    }
    let stem = Stem { locale, prompt: &prompt, correct_feedback: None, incorrect_feedback: None };

    let question = match kind {
        "choiceInteraction" | "inlineChoiceInteraction" => {
            let right: HashSet<&str> = decl.correct.iter().map(String::as_str).collect();
            let tag = if kind == "choiceInteraction" { "simpleChoice" } else { "inlineChoice" };
            let choices: Vec<Choice> = outermost(inter, tag)
                .map(|c| Choice {
                    text: flat_text(c, &|n| (xml::is(n, "feedbackInline") || xml::is(n, "feedbackBlock")).then_some("")),
                    correct: xml::attr(c, "identifier").is_some_and(|id| right.contains(id)),
                    feedback: outermost(c, "feedbackInline").map(plain).find(|t| !t.is_empty()),
                })
                .filter(|c| !c.text.is_empty())
                .take(MAX_CHOICES + 1)
                .collect();
            let max = xml::attr(inter, "maxChoices").and_then(|m| m.parse::<u32>().ok()).unwrap_or(1);
            let multiple = kind == "choiceInteraction" && (decl.multiple || max != 1);
            if !(2..=MAX_CHOICES).contains(&choices.len()) {
                None
            } else {
                choice_question(&stem, choices, multiple)
            }
        }
        "textEntryInteraction" => {
            let mut answers = decl.correct.clone();
            answers.extend(decl.mapped.iter().cloned());
            answers.retain(|a| !a.trim().is_empty());
            answers.dedup();
            answers.truncate(MAX_CHOICES);
            (!answers.is_empty()).then(|| model::fill_in_blank(&stem, &answers, false))
        }
        "matchInteraction" => {
            let mut terms: HashMap<&str, Node> = HashMap::new();
            for c in xml::children(inter, "simpleMatchSet").flat_map(|s| s.children()).filter(Node::is_element) {
                if let Some(id) = xml::attr(c, "identifier") {
                    terms.entry(id).or_insert(c);
                }
            }
            let mut texts: HashMap<&str, String> = HashMap::new();
            let mut label = |id: &str| {
                let (id, term) = terms.get_key_value(id)?;
                Some(texts.entry(*id).or_insert_with(|| plain(*term)).clone())
            };
            let pairs: Vec<(String, String)> = decl
                .correct
                .iter()
                .take(MAX_PAIRS + 1)
                .filter_map(|v| {
                    let (a, b) = v.split_once(char::is_whitespace)?;
                    Some((label(a)?, label(b.trim())?))
                })
                .filter(|(a, b)| !a.is_empty() && !b.is_empty())
                .collect();
            (2..=MAX_PAIRS).contains(&pairs.len()).then(|| model::matching(&stem, &pairs))
        }
        "orderInteraction" => {
            // One more than a question may have is enough to refuse it.
            let choices: Vec<(&str, String)> = outermost(inter, "simpleChoice")
                .filter_map(|c| Some((xml::attr(c, "identifier")?, flat_text(c, &|n| (xml::is(n, "feedbackInline") || xml::is(n, "feedbackBlock")).then_some("")))))
                .filter(|(_, t)| !t.is_empty())
                .take(MAX_STEPS + 1)
                .collect();
            let steps: Vec<String> = decl.correct.iter().take(MAX_STEPS + 1).filter_map(|v| choices.iter().find(|(id, _)| id == v).map(|(_, t)| t.clone())).collect();
            let distinct = decl.correct.iter().take(MAX_STEPS + 1).collect::<HashSet<_>>().len();
            // Only some of them in order, or a key that misses one, is another question.
            (distinct == steps.len() && (2..=MAX_STEPS).contains(&steps.len()) && steps.len() == choices.len() && steps.len() == decl.correct.len()).then(|| model::sequence(&stem, &steps))
        }
        other => {
            out.notes.push(format!("QTI item \"{}\" uses <{other}>, which is not supported.", model::clip(&name, 60)));
            return;
        }
    };
    push(out, &name, question, || format!("QTI item \"{}\" has no usable answer key, or too many choices, and was skipped.", model::clip(&name, 60)));
}

// ---------------------------------------------------------------------------
// QTI 1.2
// ---------------------------------------------------------------------------

/// Values a `respcondition` rewards: its `varequal`s, when it sets a
/// positive score. Conditions under `not` are ignored.
fn rewarded(item: Node) -> Vec<String> {
    /// Each element is looked at once, however they are nested. The parser
    /// keeps the depth small.
    fn walk(n: Node, rewards: bool, vals: &mut Vec<String>) {
        for c in n.children().filter(Node::is_element) {
            if vals.len() >= MAX_VALUES {
                return;
            }
            match xml::name(c) {
                "not" => {}
                "varequal" if rewards => vals.push(value(c)),
                "respcondition" => {
                    let positive = xml::children(c, "setvar").any(|s| {
                        value(s).parse::<f64>().is_ok_and(|v| v > 0.0) && !xml::attr(s, "action").is_some_and(|a| a.eq_ignore_ascii_case("subtract"))
                    });
                    walk(c, positive, vals);
                }
                _ => walk(c, rewards, vals),
            }
        }
    }
    let mut vals = Vec::new();
    walk(item, false, &mut vals);
    vals
}

fn item_12(item: Node, locale: &str, out: &mut Parsed) {
    let name = xml::attr(item, "title").or_else(|| xml::attr(item, "ident")).unwrap_or("Question").to_owned();
    let Some(pres) = xml::child(item, "presentation") else {
        out.notes.push(format!("QTI item \"{}\" has no presentation.", model::clip(&name, 60)));
        return;
    };
    let correct = rewarded(item);
    let response = pres.descendants().find(|n| matches!(xml::name(*n), "response_lid" | "response_str" | "response_grp" | "response_xy" | "response_num"));
    let Some(response) = response else {
        out.notes.push(format!("QTI item \"{}\" has no answer area and was skipped.", model::clip(&name, 60)));
        return;
    };
    // The prompt is the material around the answer area, not the labels in it.
    let mut prompt = flat_text(pres, &|n| match xml::name(n) {
        "response_lid" | "response_grp" => Some(" "),
        "response_str" => Some(" ____ "),
        _ => None,
    });
    if prompt.is_empty() {
        prompt = name.clone();
    }
    let stem = Stem { locale, prompt: &prompt, correct_feedback: None, incorrect_feedback: None };

    let question = match xml::name(response) {
        "response_lid" => {
            let multiple = xml::attr(response, "rcardinality").is_some_and(|c| c.eq_ignore_ascii_case("multiple"));
            let right: HashSet<&str> = correct.iter().map(String::as_str).collect();
            let choices: Vec<Choice> = outermost(response, "response_label")
                .map(|l| Choice { text: plain(l), correct: xml::attr(l, "ident").is_some_and(|id| right.contains(id)), feedback: None })
                .filter(|c| !c.text.is_empty())
                .take(MAX_CHOICES + 1)
                .collect();
            if !(2..=MAX_CHOICES).contains(&choices.len()) {
                None
            } else {
                choice_question(&stem, choices, multiple)
            }
        }
        "response_str" => {
            let answers: Vec<String> = correct.into_iter().filter(|a| !a.trim().is_empty()).take(MAX_CHOICES).collect();
            (!answers.is_empty()).then(|| model::fill_in_blank(&stem, &answers, false))
        }
        other => {
            out.notes.push(format!("QTI item \"{}\" uses <{other}>, which is not supported.", model::clip(&name, 60)));
            return;
        }
    };
    push(out, &name, question, || format!("QTI item \"{}\" has no usable answer key, or too many choices, and was skipped.", model::clip(&name, 60)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::testing::zip_of;
    use scormcraft_core::schema::QuestionKind;

    fn parse(files: &[(&str, &str)], href: &str) -> Parsed {
        let owned: Vec<(&str, &[u8])> = files.iter().map(|(n, c)| (*n, c.as_bytes())).collect();
        load(&Package::read(&zip_of(&owned)).unwrap(), href, "en", u64::MAX)
    }

    const CHOICE: &str = r#"<assessmentItem xmlns="http://www.imsglobal.org/xsd/imsqti_v2p1" identifier="q1" title="Capital">
 <responseDeclaration identifier="R" cardinality="single" baseType="identifier"><correctResponse><value>B</value></correctResponse></responseDeclaration>
 <itemBody><p>Intro text.</p><choiceInteraction responseIdentifier="R" maxChoices="1"><prompt>Capital of France?</prompt>
  <simpleChoice identifier="A">Rome</simpleChoice><simpleChoice identifier="B">Paris<feedbackInline>Right</feedbackInline></simpleChoice></choiceInteraction></itemBody></assessmentItem>"#;

    #[test]
    fn qti2_choice_with_feedback() {
        let p = parse(&[("q.xml", CHOICE)], "q.xml");
        assert_eq!(p.questions.len(), 1, "{:?}", p.notes);
        match &p.questions[0].question.kind {
            QuestionKind::MultipleChoice { choices, allow_multiple } => {
                assert!(!allow_multiple);
                assert_eq!(choices.len(), 2);
                assert!(choices[1].correct && !choices[0].correct);
                assert!(choices[1].feedback.is_some());
            }
            _ => panic!("expected multiple choice"),
        }
    }

    #[test]
    fn qti2_true_false_text_entry_match_and_test_file() {
        let tf = r#"<assessmentItem identifier="t"><responseDeclaration identifier="R" cardinality="single"><correctResponse><value>F</value></correctResponse></responseDeclaration>
          <itemBody><p>The sky is green.</p><choiceInteraction responseIdentifier="R"><simpleChoice identifier="T">True</simpleChoice><simpleChoice identifier="F">False</simpleChoice></choiceInteraction></itemBody></assessmentItem>"#;
        let te = r#"<assessmentItem identifier="e"><responseDeclaration identifier="R"><correctResponse><value>Paris</value></correctResponse></responseDeclaration>
          <itemBody><p>The capital is <textEntryInteraction responseIdentifier="R"/>.</p></itemBody></assessmentItem>"#;
        let mt = r#"<assessmentItem identifier="m"><responseDeclaration identifier="R" cardinality="multiple"><correctResponse><value>a1 b1</value><value>a2 b2</value></correctResponse></responseDeclaration>
          <itemBody><matchInteraction responseIdentifier="R"><prompt>Match</prompt><simpleMatchSet><simpleAssociableChoice identifier="a1">Cat</simpleAssociableChoice><simpleAssociableChoice identifier="a2">Dog</simpleAssociableChoice></simpleMatchSet>
          <simpleMatchSet><simpleAssociableChoice identifier="b1">Meow</simpleAssociableChoice><simpleAssociableChoice identifier="b2">Woof</simpleAssociableChoice></simpleMatchSet></matchInteraction></itemBody></assessmentItem>"#;
        let test = r#"<assessmentTest><testPart><assessmentSection><assessmentItemRef href="items/tf.xml"/><assessmentItemRef href="items/te.xml"/><assessmentItemRef href="items/mt.xml"/><assessmentItemRef href="../../escape.xml"/></assessmentSection></testPart></assessmentTest>"#;
        let p = parse(&[("t.xml", test), ("items/tf.xml", tf), ("items/te.xml", te), ("items/mt.xml", mt)], "t.xml");
        assert_eq!(p.questions.len(), 3, "{:?}", p.notes);
        assert!(matches!(p.questions[0].question.kind, QuestionKind::TrueFalse { correct_answer: false }));
        match &p.questions[1].question.kind {
            QuestionKind::FillInBlank { accepted_answers, .. } => assert_eq!(accepted_answers[0].value, "Paris"),
            _ => panic!("expected fill in blank"),
        }
        assert!(matches!(&p.questions[2].question.kind, QuestionKind::Matching { pairs } if pairs.len() == 2));
        assert!(!p.notes.is_empty(), "unresolvable ref is reported");
    }

    #[test]
    fn qti2_ordering_is_a_sequence() {
        let item = |key: &str| format!(r#"<assessmentItem identifier="o"><responseDeclaration identifier="R" cardinality="ordered"><correctResponse>{key}</correctResponse></responseDeclaration>
          <itemBody><orderInteraction responseIdentifier="R"><prompt>Put in order</prompt><simpleChoice identifier="A">Aim</simpleChoice><simpleChoice identifier="B">Pull</simpleChoice><simpleChoice identifier="C">Sweep</simpleChoice></orderInteraction></itemBody></assessmentItem>"#);
        let p = parse(&[("o.xml", &item("<value>B</value><value>A</value><value>C</value>"))], "o.xml");
        let q = &p.questions[0].question;
        assert_eq!(q.base.prompt.get("en"), Some("Put in order"));
        let QuestionKind::Sequence { steps } = &q.kind else { panic!("expected a sequence") };
        assert_eq!(steps.iter().filter_map(|s| s.text.get("en")).collect::<Vec<_>>(), ["Pull", "Aim", "Sweep"]);
        // A key that leaves a step out can't be graded.
        let p = parse(&[("o.xml", &item("<value>B</value><value>A</value>"))], "o.xml");
        assert!(p.questions.is_empty() && p.notes.len() == 1);
        // Nor can one that names a step twice.
        let p = parse(&[("o.xml", &item("<value>B</value><value>B</value><value>C</value>"))], "o.xml");
        assert!(p.questions.is_empty() && p.notes.len() == 1);
    }

    #[test]
    fn a_long_text_is_cut_before_it_is_copied() {
        let long = "word ".repeat(1_000_000);
        let key = "<value>a b</value>".repeat(900);
        let item = format!(r#"<assessmentItem identifier="m"><responseDeclaration identifier="R" cardinality="multiple"><correctResponse>{key}</correctResponse></responseDeclaration>
          <itemBody><matchInteraction responseIdentifier="R"><prompt>Match</prompt><simpleMatchSet><simpleAssociableChoice identifier="a">{long}</simpleAssociableChoice></simpleMatchSet>
          <simpleMatchSet><simpleAssociableChoice identifier="b">{long}</simpleAssociableChoice></simpleMatchSet></matchInteraction></itemBody></assessmentItem>"#);
        let start = std::time::Instant::now();
        let p = parse(&[("m.xml", &item)], "m.xml");
        assert!(p.questions.is_empty() && p.notes.len() == 1, "{:?}", p.notes);
        // Choices inside each other each hold the text of those within.
        let nested = format!(r#"{}{long}{}"#, r#"<simpleChoice identifier="A">x "#.repeat(60), "</simpleChoice>".repeat(60));
        let p = parse(&[("c.xml", &CHOICE.replace("</choiceInteraction>", &format!("{nested}</choiceInteraction>")))], "c.xml");
        let QuestionKind::MultipleChoice { choices, .. } = &p.questions[0].question.kind else { panic!("expected multiple choice") };
        assert_eq!(choices.len(), 3, "the outermost of them is one choice");
        assert!(start.elapsed().as_secs() < 20, "took {:?}", start.elapsed());

        let doc = roxmltree::Document::parse("<a>  one\n two<p>three</p><b>fo</b>ur &#160; <br/> </a>").unwrap();
        assert_eq!(plain(doc.root_element()), "one two three four");
        let doc = format!("<a>{long}</a>");
        assert!(plain(roxmltree::Document::parse(&doc).unwrap().root_element()).len() <= MAX_TEXT + 4);
    }

    #[test]
    fn an_ordering_item_with_far_too_many_steps_is_skipped_at_once() {
        let choices: String = (0..40_000).map(|i| format!(r#"<simpleChoice identifier="c{i}">s</simpleChoice>"#)).collect();
        let key = "<value>c39999</value>".repeat(40_000);
        let item = format!(r#"<assessmentItem identifier="o"><responseDeclaration identifier="R" cardinality="ordered"><correctResponse>{key}</correctResponse></responseDeclaration>
          <itemBody><orderInteraction responseIdentifier="R">{choices}</orderInteraction></itemBody></assessmentItem>"#);
        for kind in ["order", "choice", "match"] {
            let item = item.replace("orderInteraction", &format!("{kind}Interaction"));
            let start = std::time::Instant::now();
            let p = parse(&[("o.xml", &item)], "o.xml");
            assert!(kind == "choice" || p.questions.is_empty() && p.notes.len() == 1);
            assert!(start.elapsed().as_secs() < 20, "{kind} took {:?}", start.elapsed());
        }
    }

    #[test]
    fn a_long_list_of_missing_files_ends_and_adds_few_notes() {
        let refs: String = (0..60_000).map(|i| format!(r#"<assessmentItemRef href="gone{i}.xml"/>"#)).collect();
        let inner = format!("<assessmentTest>{refs}</assessmentTest>");
        let outer = format!("<assessmentTest>{}</assessmentTest>", r#"<assessmentItemRef href="in.xml"/>"#.repeat(100));
        let files: [(&str, &[u8]); 2] = [("t.xml", outer.as_bytes()), ("in.xml", inner.as_bytes())];
        let p = load(&Package::read(&zip_of(&files)).unwrap(), "t.xml", "en", 4 * 1024 * 1024);
        assert_eq!(p.left, 0);
        assert!(p.notes.into_vec().len() < 400);
    }

    #[test]
    fn unsupported_and_unkeyed_items_are_skipped_with_notes() {
        let essay = r#"<assessmentItem identifier="x"><itemBody><extendedTextInteraction responseIdentifier="R"/></itemBody></assessmentItem>"#;
        let nokey = r#"<assessmentItem identifier="y"><responseDeclaration identifier="R"/><itemBody><choiceInteraction responseIdentifier="R"><simpleChoice identifier="A">a</simpleChoice><simpleChoice identifier="B">b</simpleChoice></choiceInteraction></itemBody></assessmentItem>"#;
        assert!(parse(&[("e.xml", essay)], "e.xml").questions.is_empty());
        let p = parse(&[("n.xml", nokey)], "n.xml");
        assert!(p.questions.is_empty() && p.notes.len() == 1);
        assert!(!parse(&[], "gone.xml").notes.is_empty());
    }

    #[test]
    fn conditions_inside_each_other_are_read_once() {
        let deep = 60;
        let src = format!(
            "<questestinterop><item title=\"i\"><presentation><response_str ident=\"S\"/></presentation><resprocessing><not>{}{}{}</not><respcondition><varequal>yes</varequal><setvar>1</setvar></respcondition></resprocessing></item></questestinterop>",
            "<respcondition><setvar>1</setvar>".repeat(deep), "<varequal/>".repeat(150_000), "</respcondition>".repeat(deep));
        let before = std::time::Instant::now();
        let p = parse(&[("q.xml", &src)], "q.xml");
        assert!(matches!(&p.questions[0].question.kind, QuestionKind::FillInBlank { accepted_answers, .. } if accepted_answers.len() == 1), "{:?}", p.notes);
        assert!(before.elapsed() < std::time::Duration::from_secs(10), "{:?}", before.elapsed());
    }

    #[test]
    fn qti12_choice_and_fill() {
        let src = r#"<questestinterop><assessment><section>
          <item ident="i1" title="Colour"><presentation><material><mattext>Pick red</mattext></material>
            <response_lid ident="L" rcardinality="Single"><render_choice><response_label ident="a"><material><mattext>Red</mattext></material></response_label><response_label ident="b"><material><mattext>Blue</mattext></material></response_label></render_choice></response_lid></presentation>
            <resprocessing><respcondition><conditionvar><varequal respident="L">a</varequal></conditionvar><setvar action="Set">100</setvar></respcondition></resprocessing></item>
          <item ident="i2" title="Fill"><presentation><material><mattext>Type yes</mattext></material><response_str ident="S"><render_fib/></response_str></presentation>
            <resprocessing><respcondition><conditionvar><varequal respident="S">yes</varequal></conditionvar><setvar action="Set">1</setvar></respcondition></resprocessing></item>
        </section></assessment></questestinterop>"#;
        let p = parse(&[("q.xml", src)], "q.xml");
        assert_eq!(p.questions.len(), 2, "{:?}", p.notes);
        assert!(matches!(&p.questions[0].question.kind, QuestionKind::MultipleChoice { choices, .. } if choices[0].correct && !choices[1].correct));
        assert!(matches!(p.questions[1].question.kind, QuestionKind::FillInBlank { .. }));
    }
}
