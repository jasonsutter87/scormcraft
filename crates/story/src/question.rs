//! Multiple-choice question slides.
//!
//! A Storyline question slide holds a `multiChoiceIntr` object (the
//! interaction's settings), one `radio` (or checkbox) object per choice, a
//! title text box and a Submit button, plus feedback layers. The choices
//! become a [`Question`] placed where they were drawn, in their look; the
//! title and the Submit button stay on the slide as they are.

use std::collections::{HashMap, HashSet};

use scormcraft_core::schema::{AnswerChoice, PlacedBox, Position, Question, QuestionBase, QuestionFeedback, QuestionKind, QuestionPlacement, Size, SlideLayer};
use scormcraft_core::Id;
use roxmltree::Node;

use crate::ctx::Shared;
use crate::shapes;
use crate::text;
use crate::xml::{attr, child, children, descendants, guid, num};

/// A question and the objects on the slide it replaces.
pub struct Built {
    pub question: Question,
    pub exclude: HashSet<String>,
}

const CHOICE_TAGS: [&str; 4] = ["radio", "checkbox", "chkBox", "check"];

/// Tries allowed, 0 for no limit. Storyline writes the number as a word.
fn attempts(props: Node) -> Option<u32> {
    const WORDS: [&str; 11] = ["unlimited", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    let n = props.attribute("attempts")?;
    let word = WORDS.iter().position(|w| *w == n).map(|i| i as u32);
    word.or_else(|| n.parse().ok()).filter(|n| *n <= 1000)
}

/// Whether each answer has feedback of its own.
fn by_choice(props: Node) -> bool {
    props.attribute("feedbk") == Some("choice")
}

/// The feedback layer a choice shows.
fn choice_feedback<'a>(choice: Node<'a, '_>) -> Option<&'a str> {
    let score = child(choice, "scoreData").filter(|s| s.attribute("showFeedBk") != Some("false"))?;
    guid(score, "feedBkG")
}

/// The feedback layers a question can show: right, wrong, and wrong with
/// tries left. Storyline files hold more (thanks for a survey, the review).
pub fn feedback_shown<'d>(shapes: &[Node<'d, 'd>], intr: Node<'d, 'd>, layers: &[Node<'d, 'd>]) -> Vec<Node<'d, 'd>> {
    let Some(props) = child(intr, "intrProps") else { return Vec::new() };
    let wanted: HashSet<&str> = if by_choice(props) {
        shapes.iter().filter(|n| CHOICE_TAGS.contains(&n.tag_name().name())).filter_map(|n| choice_feedback(*n)).collect()
    } else {
        ["corFbG", "incFbG", "tryFbG"].into_iter().filter(|k| *k != "tryFbG" || attempts(props) != Some(1)).filter_map(|k| guid(props, k)).collect()
    };
    // Each once, and no more than a slide may have: a file can list one any number of times.
    let mut seen = HashSet::new();
    layers.iter().copied().filter(|l| attr(*l, "g").is_some_and(|g| wanted.contains(&g) && seen.insert(g))).take(crate::slide::MAX_LAYERS).collect()
}

pub fn build<'d>(sh: &mut Shared, shapes: &[Node<'d, 'd>], intr: Node<'d, 'd>, feedback_layers: &[Node<'d, 'd>], layer_ids: &HashMap<String, Id>, slide: &str) -> Option<Built> {
    let top = |n: &Node| child(*n, "loc").and_then(|l| num(l, "t")).unwrap_or(0.0);
    let mut nodes: Vec<Node> = shapes.iter().copied().filter(|n| CHOICE_TAGS.contains(&n.tag_name().name())).collect();
    nodes.sort_by(|a, b| top(a).total_cmp(&top(b)));
    let mut choices = Vec::new();
    let mut boxes = Vec::new();
    let mut chosen: Vec<Option<&str>> = Vec::new();
    for n in &nodes {
        let label = text::plain_children(*n).lines().next().unwrap_or_default().trim().to_owned();
        if label.is_empty() {
            continue;
        }
        let correct = child(*n, "scoreData").and_then(|s| s.attribute("correct")) == Some("true");
        choices.push(AnswerChoice { id: Id::with_prefix("choice"), text: sh.localized(label), correct, feedback: None, feedback_layer: None });
        chosen.push(child(intr, "intrProps").filter(|p| by_choice(*p)).and_then(|_| choice_feedback(*n)));
        boxes.push(box_of(*n));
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
    let max_attempts = props.and_then(attempts);
    let said = |g: &str| {
        let layer = feedback_layers.iter().find(|l| l.attribute("g") == Some(g))?;
        // The layer's narration script is the message ("That's correct. ...").
        let script = descendants(*layer, "aisound").find_map(|s| sh.media.get(guid(s, "assetG")?).and_then(|m| m.tts.as_ref()).map(|t| t.text.trim().to_owned()));
        script.filter(|t| !t.is_empty())
    };
    // Either each answer has its feedback or the question does.
    let own = props.filter(|p| !by_choice(*p));
    let feedback_for = |key: &str| own.and_then(|p| guid(p, key)).and_then(said);
    let (correct, incorrect) = (feedback_for("corFbG"), feedback_for("incFbG"));
    let layer_for = |key: &str| own.and_then(|p| guid(p, key)).and_then(|g| layer_ids.get(g)).cloned();
    let told: Vec<(Option<String>, Option<Id>)> = chosen.iter().map(|g| g.map_or((None, None), |g| (said(g), layer_ids.get(g).cloned()))).collect();
    for (c, (words, layer)) in choices.iter_mut().zip(told) {
        c.feedback = words.map(|t| sh.localized(t));
        c.feedback_layer = layer;
    }
    let feedback = QuestionFeedback {
        correct: correct.map(|t| sh.localized(t)),
        incorrect: incorrect.map(|t| sh.localized(t)),
        correct_layer: layer_for("corFbG"),
        incorrect_layer: layer_for("incFbG"),
        try_again_layer: layer_for("tryFbG"),
    };
    let feedback = (feedback != QuestionFeedback::default()).then(|| Box::new(feedback));

    let allow_multiple = nodes.iter().any(|n| n.tag_name().name() != "radio");
    let question = Question {
        base: QuestionBase {
            id: Id::with_prefix("question"),
            prompt: sh.localized(prompt),
            points,
            max_attempts,
            incorrect_points,
            feedback,
            remediation: None,
            placement: boxes.iter().all(Option::is_some).then(|| Box::new(QuestionPlacement {
                choices: boxes.into_iter().flatten().collect(),
                style: nodes.first().and_then(|n| face(*n)).and_then(|f| Some(shapes::text_style(&shapes::text_of(f, None)?.look, f))),
                accent: nodes.first().and_then(|n| face(*n)).and_then(|f| child(child(f, "btnBg")?, "foreClr")).and_then(shapes::color_in).and_then(|c| c.as_str().try_into().ok()),
            })),
        },
        kind: QuestionKind::MultipleChoice { choices, allow_multiple },
    };

    // The choices are the question's now; the title and Submit stay. The
    // question draws them where they were only when every one had a box.
    let placed = question.base.placement.is_some();
    let mut exclude: HashSet<String> = HashSet::new();
    let owned = |n: &Node| n.attribute("g").map(str::to_owned);
    exclude.extend(owned(&intr));
    exclude.extend(nodes.iter().filter_map(owned));
    if !placed {
        exclude.extend(prompt_node.iter().filter_map(owned));
        for b in shapes.iter().filter(|n| n.tag_name().name() == "btn") {
            let submits = child(*b, "trigLst")
                .is_some_and(|l| children(l, "trig").any(|t| child(t, "data").is_some_and(|d| d.attribute("action") == Some("submitInteraction"))));
            if submits {
                exclude.extend(owned(b));
            }
        }
    }
    Some(Built { question, exclude })
}

/// Where a choice is drawn on the slide.
fn box_of(n: Node) -> Option<PlacedBox> {
    let loc = child(n, "loc")?;
    let (l, t, r, b) = (num(loc, "l")?, num(loc, "t")?, num(loc, "r")?, num(loc, "b")?);
    let (w, h) = ((r - l).abs(), (b - t).abs());
    (w > 0.0 && h > 0.0 && [l, t, w, h].iter().all(|v| v.is_finite() && v.abs() < 100_000.0))
        .then(|| PlacedBox { position: Position { x: l.min(r), y: t.min(b) }, size: Size { width: w, height: h } })
}

/// A choice's look at rest: its Normal state's drawing.
fn face<'d>(n: Node<'d, 'd>) -> Option<Node<'d, 'd>> {
    child(n, "stateLst")?
        .children()
        .filter(|s| s.is_element())
        .find(|s| s.attribute("name").is_some_and(|name| name.eq_ignore_ascii_case("normal")))
        .and_then(|s| child(s, "shapeLst"))
        .and_then(|l| l.children().find(|c| c.is_element()))
}

fn text_plain(n: Node) -> Option<String> {
    let get = |name: &str| child(n, name).and_then(|t| t.text()).unwrap_or_default();
    let plain = get("plain").trim();
    text::convert(&text::Sources { raw: get("text"), fmt: get("fmtText"), plain }, None, &|_| None, usize::MAX)
        .map(|t| t.plain)
        .or_else(|| (!plain.is_empty()).then(|| plain.to_owned()))
}

/// Four answers' layers are all called "Incorrect" in a file: say whose.
pub fn name_choice_layers(question: &Question, layers: &mut [SlideLayer]) {
    let QuestionKind::MultipleChoice { choices, .. } = &question.kind else { return };
    for c in choices {
        let Some(at) = layers.iter().position(|l| Some(&l.id) == c.feedback_layer.as_ref()) else { continue };
        let Some(label) = c.text.0.iter().next().map(|(_, t)| t.chars().take(40).collect::<String>()) else { continue };
        let name = &layers[at].name;
        if matches!(name.as_str(), "Correct" | "Incorrect") {
            layers[at].name = format!("{name}: {}", label.trim());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::Package;
    use crate::ctx::Notes;
    use crate::media::{AssetSink, MediaFiles};
    use crate::story::{MediaItem, MediaKind, Tts};
    use scormcraft_core::Validate;
    use roxmltree::Document;

    fn radio(g: &str, top: u32, label: &str, correct: bool) -> String {
        format!("<radio g=\"{g}\"><loc l=\"0\" t=\"{top}\" r=\"9\" b=\"{}\"/><stateLst><state name=\"Normal\"><shapeLst><radio><plain>{label}</plain></radio></shapeLst></state></stateLst><scoreData correct=\"{correct}\"/></radio>", top + 20)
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
            locale: scormcraft_core::LocaleKey::try_from("en").unwrap(),
            vars: HashMap::new(),
            score_vars: HashMap::new(),
            slides: HashMap::new(),
            backgrounds: HashMap::new(),
            pass_score: None,
            slide_names: HashMap::new(),
            slide_media: Vec::new(),
            stand_ins: HashMap::new(),
            neighbours: HashMap::new(),
            lightbox_slides: Default::default(),
            layout_budget: crate::ctx::MAX_LAYOUT_COPIES,
            layout_work: crate::ctx::MAX_LAYOUT_WORK,
            layout_weights: Default::default(),
        layout_bytes: crate::ctx::MAX_LAYOUT_BYTES,
        layout_sizes: Default::default(),
        behind: Default::default(),
        };
        let ids = feedback_shown(&shapes, intr, &layers).iter().map(|l| (l.attribute("g").unwrap().to_owned(), Id::with_prefix("layer"))).collect();
        let built = build(&mut sh, &shapes, intr, &layers, &ids, "Question 1");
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
        assert_eq!(gone, ["intr", "r1", "r2", "r3"], "the title and the buttons stay");
        let p = q.base.placement.as_ref().unwrap();
        assert_eq!(p.choices.iter().map(|b| b.position.y).collect::<Vec<_>>(), [40.0, 80.0, 120.0]);
        assert!(q.check().is_ok());
    }

    /// "Feedback by choice": the question's own ids name layers it doesn't
    /// have, and each answer names its layer.
    #[test]
    fn each_answer_can_have_its_own_feedback_layer() {
        let with = |r: String, g: &str, shown: bool| r.replace("<scoreData ", &format!("<scoreData feedBkG=\"{g}\" showFeedBk=\"{shown}\" "));
        let choices = [with(radio("r1", 40, "First", false), "fi", true), with(radio("r2", 80, "Second", true), "fc", true), with(radio("r3", 120, "Third", false), "fi", false)].concat();
        let xml = slide_xml(&choices).replace("attempts=\"2\"", "attempts=\"one\" feedbk=\"choice\"");
        let (built, _) = build_from(&xml, &[("ti", tts("Not that one."))]);
        let q = built.unwrap().question;
        assert_eq!(q.base.max_attempts, Some(1), "written as a word");
        assert_eq!(q.base.feedback, None);
        let QuestionKind::MultipleChoice { choices, .. } = &q.kind else { panic!("not multiple choice") };
        assert_eq!(choices.iter().map(|c| c.feedback_layer.is_some()).collect::<Vec<_>>(), [true, true, false]);
        assert_eq!(choices[0].feedback.as_ref().unwrap().get("en"), Some("Not that one."));
        let layer = |c: &AnswerChoice| SlideLayer { id: c.feedback_layer.clone().unwrap(), ..serde_json::from_value(serde_json::json!({ "id": Id::new(), "name": "Incorrect" })).unwrap() };
        let mut layers = vec![layer(&choices[0])];
        name_choice_layers(&q, &mut layers);
        assert_eq!(layers[0].name, "Incorrect: First");
    }

    #[test]
    fn a_question_without_a_correct_choice_stays_an_ordinary_slide() {
        let choices = [radio("r1", 40, "First", false), radio("r2", 80, "Second", false)].concat();
        let (built, notes) = build_from(&slide_xml(&choices), &[]);
        assert!(built.is_none());
        assert_eq!(notes.len(), 1);
    }
}
