//! Multiple-choice question slides.
//!
//! A Storyline question slide holds a `multiChoiceIntr` object (the
//! interaction's settings), one `radio` (or checkbox) object per choice, a
//! title text box and a Submit button, plus feedback layers. Podium draws the
//! question itself from a [`Question`], so those objects are replaced by it.

use std::collections::HashSet;

use podium_core::schema::{AnswerChoice, Question, QuestionBase, QuestionFeedback, QuestionKind};
use podium_core::Id;
use roxmltree::Node;

use crate::ctx::Shared;
use crate::text;
use crate::xml::{attr, child, children, descendants, guid, num};

/// A question and the objects on the slide it replaces.
pub struct Built {
    pub question: Question,
    pub exclude: HashSet<String>,
}

const CHOICE_TAGS: [&str; 4] = ["radio", "checkbox", "chkBox", "check"];

pub fn build<'d>(sh: &mut Shared, shapes: &[Node<'d, 'd>], intr: Node<'d, 'd>, feedback_layers: &[Node<'d, 'd>], slide: &str) -> Option<Built> {
    let top = |n: &Node| child(*n, "loc").and_then(|l| num(l, "t")).unwrap_or(0.0);
    let mut nodes: Vec<Node> = shapes.iter().copied().filter(|n| CHOICE_TAGS.contains(&n.tag_name().name())).collect();
    nodes.sort_by(|a, b| top(a).total_cmp(&top(b)));
    let mut choices = Vec::new();
    for n in &nodes {
        let label = text::plain_children(*n).lines().next().unwrap_or_default().trim().to_owned();
        if label.is_empty() {
            continue;
        }
        let correct = child(*n, "scoreData").and_then(|s| s.attribute("correct")) == Some("true");
        choices.push(AnswerChoice { id: Id::with_prefix("choice"), text: sh.localized(label), correct, feedback: None });
    }
    if choices.len() < 2 || choices.len() > 50 || !choices.iter().any(|c| c.correct) {
        sh.notes.count("question slides without 2 to 50 choices and a correct one stayed ordinary slides");
        return None;
    }

    let prompt_node = shapes
        .iter()
        .copied()
        .find(|n| n.tag_name().name() == "textBox" && child(*n, "ph").and_then(|p| attr(p, "type")) == Some("title"))
        .filter(|n| text_plain(*n).is_some());
    let prompt = prompt_node.and_then(text_plain).unwrap_or_else(|| slide.to_owned());

    let props = child(intr, "intrProps");
    let points = props.and_then(|p| num(p, "corPts")).filter(|p| (0.0..=10_000.0).contains(p)).unwrap_or(10.0);
    let incorrect_points = props.and_then(|p| num(p, "incPts")).filter(|p| (-10_000.0..=10_000.0).contains(p)).unwrap_or(0.0);
    let max_attempts = props.and_then(|p| match p.attribute("attempts")? {
        "unlimited" => Some(0),
        n => n.parse::<u32>().ok().filter(|n| *n <= 1000),
    });
    let feedback_for = |key: &str| {
        let g = props.and_then(|p| guid(p, key))?;
        let layer = feedback_layers.iter().find(|l| l.attribute("g") == Some(g))?;
        // The layer's narration script is the message ("That's correct. ...").
        let script = descendants(*layer, "aisound").find_map(|s| sh.media.get(guid(s, "assetG")?).and_then(|m| m.tts.as_ref()).map(|t| t.text.trim().to_owned()));
        script.filter(|t| !t.is_empty())
    };
    let (correct, incorrect) = (feedback_for("corFbG"), feedback_for("incFbG"));
    let feedback = (correct.is_some() || incorrect.is_some()).then(|| QuestionFeedback {
        correct: correct.map(|t| sh.localized(t)),
        incorrect: incorrect.map(|t| sh.localized(t)),
    });

    let allow_multiple = nodes.iter().any(|n| n.tag_name().name() != "radio");
    let question = Question {
        base: QuestionBase { id: Id::with_prefix("question"), prompt: sh.localized(prompt), points, max_attempts, incorrect_points, feedback, remediation: None },
        kind: QuestionKind::MultipleChoice { choices, allow_multiple },
    };

    let mut exclude: HashSet<String> = HashSet::new();
    let owned = |n: &Node| n.attribute("g").map(str::to_owned);
    exclude.extend(owned(&intr));
    exclude.extend(nodes.iter().filter_map(owned));
    exclude.extend(prompt_node.iter().filter_map(owned));
    // The Submit button: a button that submits the interaction.
    for b in shapes.iter().filter(|n| n.tag_name().name() == "btn") {
        let submits = child(*b, "trigLst")
            .is_some_and(|l| children(l, "trig").any(|t| child(t, "data").is_some_and(|d| d.attribute("action") == Some("submitInteraction"))));
        if submits {
            exclude.extend(owned(b));
        }
    }
    Some(Built { question, exclude })
}

fn text_plain(n: Node) -> Option<String> {
    let get = |name: &str| child(n, name).and_then(|t| t.text()).unwrap_or_default();
    let plain = get("plain").trim();
    text::convert(&text::Sources { raw: get("text"), fmt: get("fmtText"), plain }, None, &|_| None, usize::MAX)
        .map(|t| t.plain)
        .or_else(|| (!plain.is_empty()).then(|| plain.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::Package;
    use crate::ctx::Notes;
    use crate::media::{AssetSink, MediaFiles};
    use crate::story::{MediaItem, MediaKind, Tts};
    use podium_core::Validate;
    use roxmltree::Document;
    use std::collections::HashMap;

    fn radio(g: &str, top: u32, label: &str, correct: bool) -> String {
        format!("<radio g=\"{g}\"><loc l=\"0\" t=\"{top}\" r=\"9\" b=\"9\"/><stateLst><state name=\"Normal\"><shapeLst><radio><plain>{label}</plain></radio></shapeLst></state></stateLst><scoreData correct=\"{correct}\"/></radio>")
    }

    fn slide_xml(choices: &str) -> String {
        format!(
            "<sld><shapeLst>\
             <btn g=\"submit\"><trigLst><trig><data action=\"submitInteraction\"/></trig></trigLst></btn>\
             <btn g=\"other\"/>\
             <multiChoiceIntr g=\"intr\"><intrProps corPts=\"5\" incPts=\"-1\" attempts=\"2\" corFbG=\"fc\" incFbG=\"fi\" tryFbG=\"missing\"/></multiChoiceIntr>\
             <textBox g=\"title\"><ph type=\"title\"/><plain>Which one?</plain></textBox>\
             <textBox g=\"extra\"><plain>Heading</plain></textBox>{choices}</shapeLst>\
             <sldLayerLst>\
               <feedBackLayer g=\"fc\"><shapeLst><aisound assetG=\"tc\"/></shapeLst></feedBackLayer>\
               <feedBackLayer g=\"fi\"><shapeLst><aisound assetG=\"ti\"/></shapeLst></feedBackLayer>\
             </sldLayerLst></sld>"
        )
    }

    fn tts(text: &str) -> MediaItem {
        MediaItem {
            guid: String::new(),
            kind: MediaKind::Audio,
            type_name: "Mp3".into(),
            display_name: String::new(),
            bytes: None,
            file_hint: None,
            tts: Some(Tts { text: text.into(), voice_id: None }),
        }
    }

    fn build_from(xml: &str, items: &[(&str, MediaItem)]) -> (Option<Built>, Vec<String>) {
        let doc = Document::parse(xml).unwrap();
        let root = doc.root_element();
        let shapes: Vec<_> = child(root, "shapeLst").unwrap().children().filter(|c| c.is_element()).collect();
        let layers: Vec<_> = child(root, "sldLayerLst").unwrap().children().filter(|c| c.is_element()).collect();
        let intr = shapes.iter().copied().find(|n| n.tag_name().name() == "multiChoiceIntr").unwrap();
        let (pkg, files) = (Package::default(), MediaFiles::default());
        let mut sh = Shared {
            pkg: &pkg,
            files: &files,
            media: items.iter().map(|(g, m)| (*g, m)).collect::<HashMap<_, _>>(),
            assets: AssetSink::default(),
            notes: Notes::default(),
            locale: podium_core::LocaleKey::try_from("en").unwrap(),
            vars: HashMap::new(),
            slides: HashMap::new(),
            backgrounds: HashMap::new(),
            pass_score: None,
            slide_names: HashMap::new(),
            slide_media: Vec::new(),
            stand_ins: HashMap::new(),
        };
        let built = build(&mut sh, &shapes, intr, &layers, "Question 1");
        (built, sh.notes.finish())
    }

    #[test]
    fn choices_prompt_points_and_feedback() {
        let choices = [radio("r2", 80, "Second", true), radio("r1", 40, "First", false), radio("r3", 120, "Third", false)].concat();
        let items = [("tc", tts("That's correct.\nWell done.")), ("ti", tts("Not quite."))];
        let (built, notes) = build_from(&slide_xml(&choices), &items);
        let b = built.unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        let q = &b.question;
        assert_eq!(q.base.prompt.get("en"), Some("Which one?"));
        assert_eq!((q.base.points, q.base.incorrect_points, q.base.max_attempts), (5.0, -1.0, Some(2)));
        let fb = q.base.feedback.as_ref().unwrap();
        assert_eq!(fb.correct.as_ref().unwrap().get("en"), Some("That's correct.\nWell done."));
        assert_eq!(fb.incorrect.as_ref().unwrap().get("en"), Some("Not quite."));
        let QuestionKind::MultipleChoice { choices, allow_multiple } = &q.kind else { panic!("not multiple choice") };
        let labels: Vec<_> = choices.iter().map(|c| (c.text.get("en").unwrap(), c.correct)).collect();
        assert_eq!(labels, [("First", false), ("Second", true), ("Third", false)], "ordered top to bottom");
        assert!(!allow_multiple);
        let mut gone: Vec<_> = b.exclude.iter().map(String::as_str).collect();
        gone.sort_unstable();
        assert_eq!(gone, ["intr", "r1", "r2", "r3", "submit", "title"], "the heading and the other button stay");
        assert!(q.check().is_ok());
    }

    #[test]
    fn a_question_without_a_correct_choice_stays_an_ordinary_slide() {
        let choices = [radio("r1", 40, "First", false), radio("r2", 80, "Second", false)].concat();
        let (built, notes) = build_from(&slide_xml(&choices), &[]);
        assert!(built.is_none());
        assert_eq!(notes.len(), 1);
    }
}
