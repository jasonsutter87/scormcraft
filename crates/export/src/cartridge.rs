//! A Common Cartridge (IMS, version 1.1): the course as content an LMS has
//! of its own, not a package it plays. Each slide becomes a web page with its
//! words, pictures, sound and video, each scene a module, and the questions
//! of a scene a quiz (QTI 1.2, as the cartridge profile narrows it).
//!
//! The profile knows three kinds of question we need: one answer, several
//! answers, and a typed answer. Matching, dragging and ordering become one
//! question per pair, item or step. It can't draw questions at random, so a
//! pool's questions are all asked. What moves, waits or branches stays behind.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::LazyLock;

use scormcraft_core::schema::{Block, BlockKind, ButtonActionType, Course, Localized, LocalizedString, Question, QuestionKind, Slide, SlideKind, SlideLayer, VideoProvider};
use scormcraft_core::{Id, MediaSrc};
use scormcraft_i18n::{fill, lookup_player, Lang};

use crate::manifest::{escape, href};
use crate::review_doc::{clean, escape_html, Cx, Labels};
use crate::{ExportError, Files, SOURCE_MEDIA_DIR};

/// Stands before a path in a quiz's words: the folder the quiz's file is in.
const FILE_BASE: &str = "$IMS-CC-FILEBASE$";
/// From a page or a quiz, each in a folder of its own, to the root.
const UP: &str = "../";
/// The most a question can weigh in a cartridge, which takes whole numbers.
const MAX_WEIGHT: f64 = 99.0;
/// About what the format needs around one answer to pick from, in bytes.
const AROUND_CHOICE: usize = 400;
/// The most bytes of questions in a cartridge. One question can become 50, each
/// with all the answers and what the slide says, so a course far from large
/// could make a file no LMS would take. Counted before they are made, and again
/// as they are written.
const MOST_ASKED: usize = 32 * 1024 * 1024;

/// The cartridge's files, the manifest among them. `link` is where an LMS
/// opens the course itself by LTI, if it can.
pub(crate) fn build(course: &Course, media: &dyn Fn(&MediaSrc) -> Option<Vec<u8>>, link: Option<&str>) -> Result<Vec<(String, Vec<u8>)>, ExportError> {
    let labels = Labels::default();
    let language = course.metadata.language.as_str();
    let mut c = Cartridge {
        cx: Cx::new(course, language, &labels),
        course,
        lang: Lang::nearest(language).unwrap_or_default(),
        media,
        files: Files(Vec::new(), HashMap::new()),
        packed: HashMap::new(),
        resources: String::new(),
        pages: 0,
        asked: 0,
        written: 0,
    };
    c.cx.start_again();
    let title = Some(c.cx.text(&course.metadata.title)).filter(|t| !t.is_empty()).unwrap_or_else(|| "Course".into());

    let mut modules = String::new();
    if let Some(url) = link {
        let item = c.link(&title, url);
        let _ = write!(modules, "        <item identifier=\"module_0\">\n          <title>{}</title>\n{item}        </item>\n", escape(&title));
    }
    let mut quizzes = 0;
    let mut pools = HashSet::new();
    for (n, scene) in course.scenes.iter().enumerate() {
        // The quiz goes where the scene first asks something.
        let mut quiz_at = None;
        let mut items: Vec<String> = Vec::new();
        let mut quiz = Quiz::default();
        for slide in &scene.slides {
            let name = clean(&slide.base.name);
            let before = quiz.items.len();
            match &slide.kind {
                SlideKind::Results { .. } => continue,
                SlideKind::Quiz { question } => c.question(&mut quiz, &name, question, Some(slide)),
                SlideKind::QuizPool { pool_id } => {
                    items.extend(c.page(slide, &name));
                    // Many slides can ask from one pool; it is asked once.
                    if let Some(pool) = course.question_pools.iter().find(|p| &p.id == pool_id).filter(|p| pools.insert(p.id.clone())) {
                        for (i, q) in pool.questions.iter().enumerate() {
                            c.question(&mut quiz, &format!("{} {}", clean(&pool.name), i + 1), q, None);
                        }
                    }
                }
                SlideKind::Content => items.extend(c.page(slide, &name)),
            }
            if before == 0 && !quiz.items.is_empty() {
                quiz_at = Some(items.len());
            }
        }
        if c.asked > MOST_ASKED {
            return Err(ExportError::TooLarge);
        }
        let name = Some(clean(&scene.name)).filter(|n| !n.is_empty()).unwrap_or_else(|| title.clone());
        if let Some(at) = quiz_at {
            quizzes += 1;
            items.insert(at, c.quiz(quizzes, &format!("{name} – Quiz"), quiz)?);
        }
        if !items.is_empty() {
            let _ = write!(modules, "        <item identifier=\"module_{}\">\n          <title>{}</title>\n{}        </item>\n", n + 1, escape(&name), items.concat());
        }
    }

    let about = course.metadata.description.as_ref().map(|d| c.cx.text(d)).filter(|d| !d.is_empty());
    let lang = escape(language);
    let about = about.map(|d| format!("<lomimscc:description><lomimscc:string language=\"{lang}\">{}</lomimscc:string></lomimscc:description>", escape(&d))).unwrap_or_default();
    let manifest = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest identifier="cartridge_{}" xmlns="http://www.imsglobal.org/xsd/imsccv1p1/imscp_v1p1" xmlns:lomimscc="http://ltsc.ieee.org/xsd/imsccv1p1/LOM/manifest" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:schemaLocation="http://www.imsglobal.org/xsd/imsccv1p1/imscp_v1p1 http://www.imsglobal.org/profile/cc/ccv1p1/ccv1p1_imscp_v1p2_v1p0.xsd http://ltsc.ieee.org/xsd/imsccv1p1/LOM/manifest http://www.imsglobal.org/profile/cc/ccv1p1/LOM/ccv1p1_lommanifest_v1p0.xsd">
  <metadata>
    <schema>IMS Common Cartridge</schema>
    <schemaversion>1.1.0</schemaversion>
    <lomimscc:lom><lomimscc:general><lomimscc:title><lomimscc:string language="{lang}">{}</lomimscc:string></lomimscc:title>{about}</lomimscc:general></lomimscc:lom>
  </metadata>
  <organizations>
    <organization identifier="organization" structure="rooted-hierarchy">
      <item identifier="root">
{modules}      </item>
    </organization>
  </organizations>
  <resources>
{}  </resources>
</manifest>
"#,
        escape(course.id.as_str()),
        escape(&title),
        c.resources
    );
    let mut files = c.files.0;
    // First, where readers expect it.
    files.insert(0, (crate::manifest::PATH.to_owned(), manifest.into_bytes()));
    Ok(files)
}

struct Cartridge<'a> {
    cx: Cx<'a>,
    course: &'a Course,
    lang: Lang,
    media: &'a dyn Fn(&MediaSrc) -> Option<Vec<u8>>,
    files: Files,
    /// Each file asked for: its number and path in the cartridge, or `None`
    /// when there is no such file.
    packed: HashMap<String, Option<(usize, String)>>,
    resources: String,
    pages: usize,
    /// Bytes of questions so far, about, and as written.
    asked: usize,
    written: usize,
}

/// Words and pictures as HTML, and the numbers of the files they show.
#[derive(Default)]
struct Html {
    out: String,
    uses: BTreeSet<usize>,
}

#[derive(Default)]
struct Quiz {
    items: Vec<Item>,
    uses: BTreeSet<usize>,
}

/// One question of a quiz, as the profile has it.
struct Item {
    title: String,
    /// `cc.<profile>.v0p1`.
    profile: &'static str,
    prompt: String,
    /// What to pick from; none when the answer is typed.
    choices: Vec<Choice>,
    /// What is right when it is typed.
    accepted: Vec<String>,
    case_sensitive: bool,
    points: f64,
    right: Option<String>,
    wrong: Option<String>,
}

struct Choice {
    text: String,
    correct: bool,
    feedback: Option<String>,
}

impl Cartridge<'_> {
    /// Pack a file of the course, once. Its address from a page or quiz, or
    /// `None` when it can't be shown.
    fn file(&mut self, src: &str, base: &str, uses: &mut BTreeSet<usize>) -> Option<String> {
        if src.starts_with("https://") {
            return Some(src.to_owned());
        }
        if !self.packed.contains_key(src) {
            let bytes = MediaSrc::try_from(src).ok().filter(|_| src.starts_with(SOURCE_MEDIA_DIR)).and_then(|s| (self.media)(&s));
            let entry = bytes.map(|bytes| {
                let number = self.packed.len() + 1;
                self.files.add(src, bytes);
                self.resource(&format!("file_{number}"), "webcontent", src, &BTreeSet::new());
                (number, src.to_owned())
            });
            self.packed.insert(src.to_owned(), entry);
        }
        let (number, path) = self.packed.get(src)?.as_ref()?;
        uses.insert(*number);
        Some(format!("{base}{}", href(path)))
    }

    fn resource(&mut self, id: &str, kind: &str, path: &str, uses: &BTreeSet<usize>) {
        let path = escape(&href(path));
        // Only a web page has an address of its own; a quiz's file is read.
        let at = if kind == "webcontent" { format!(" href=\"{path}\"") } else { String::new() };
        let _ = write!(self.resources, "    <resource identifier=\"{id}\" type=\"{kind}\"{at}>\n      <file href=\"{path}\"/>\n");
        for n in uses {
            let _ = writeln!(self.resources, "      <dependency identifierref=\"file_{n}\"/>");
        }
        self.resources.push_str("    </resource>\n");
    }

    /// A link the LMS opens with the tool it has for `url`, and its place in
    /// the module.
    fn link(&mut self, title: &str, url: &str) -> String {
        const XSD: &str = "http://www.imsglobal.org/xsd";
        // An address is in one of the two places, by whether it is secure.
        let launch = if url.starts_with("https:") { "secure_launch_url" } else { "launch_url" };
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<cartridge_basiclti_link xmlns="{XSD}/imslticc_v1p0" xmlns:blti="{XSD}/imsbasiclti_v1p0" xmlns:lticm="{XSD}/imslticm_v1p0" xmlns:lticp="{XSD}/imslticp_v1p0" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:schemaLocation="{XSD}/imslticc_v1p0 {XSD}/lti/ltiv1p0/imslticc_v1p0.xsd {XSD}/imsbasiclti_v1p0 {XSD}/lti/ltiv1p0/imsbasiclti_v1p0.xsd {XSD}/imslticm_v1p0 {XSD}/lti/ltiv1p0/imslticm_v1p0.xsd {XSD}/imslticp_v1p0 {XSD}/lti/ltiv1p0/imslticp_v1p0.xsd">
  <blti:title>{}</blti:title>
  <blti:{launch}>{}</blti:{launch}>
  <blti:vendor>
    <lticp:code>scormcraft</lticp:code>
    <lticp:name>SCORMCraft</lticp:name>
  </blti:vendor>
</cartridge_basiclti_link>
"#,
            escape(title),
            escape(url)
        );
        let path = "link/course.xml";
        self.files.add(path, xml.into_bytes());
        self.resource("link_course", "imsbasiclti_xmlv1p0", path, &BTreeSet::new());
        leaf("link_course", title)
    }

    /// The page of a slide and its place in the module, unless it is empty.
    fn page(&mut self, slide: &Slide, name: &str) -> Option<String> {
        let mut html = Html::default();
        self.slide(&mut html, slide, UP, true);
        // Layers that answer a question belong to the quiz.
        let feedback: HashSet<&Id> = match &slide.kind {
            SlideKind::QuizPool { pool_id } => self.course.question_pools.iter().filter(|p| &p.id == pool_id).flat_map(|p| &p.questions).flat_map(|q| q.feedback_layers()).collect(),
            _ => HashSet::new(),
        };
        for layer in slide.base.layers.iter().filter(|l| !feedback.contains(&l.id)) {
            self.layer(&mut html, layer);
        }
        if html.out.is_empty() {
            return None;
        }
        self.pages += 1;
        let n = self.pages;
        let path = format!("pages/{n:03}.html");
        let title = escape_html(name);
        let page = format!(
            "<!DOCTYPE html>\n<html lang=\"{}\">\n<head><meta charset=\"utf-8\"><title>{title}</title></head>\n<body>\n<h1>{title}</h1>\n{}</body>\n</html>\n",
            escape_html(self.course.metadata.language.as_str()),
            html.out
        );
        self.files.add(path.clone(), page.into_bytes());
        self.resource(&format!("page_{n}"), "webcontent", &path, &html.uses);
        Some(leaf(&format!("page_{n}"), name))
    }

    fn layer(&mut self, html: &mut Html, layer: &SlideLayer) {
        let mut inside = Html::default();
        self.blocks(&mut inside, &layer.blocks, UP, true);
        if !inside.out.is_empty() {
            let _ = writeln!(html.out, "<h2>{}</h2>", escape_html(&layer.name));
            html.out.push_str(&inside.out);
            html.uses.append(&mut inside.uses);
        }
    }

    /// What a slide shows, and its narration.
    fn slide(&mut self, html: &mut Html, slide: &Slide, base: &str, words: bool) {
        self.blocks(html, &slide.base.blocks, base, words);
        let Some(audio) = &slide.base.audio else { return };
        let own = self.course.metadata.language.as_str();
        let src = audio.src.iter().find(|(l, _)| l.as_str() == own).or_else(|| audio.src.iter().next()).map(|(_, s)| s.as_str().to_owned());
        if let Some(at) = src.and_then(|s| self.file(&s, base, &mut html.uses)) {
            self.playable(html, base, &at, "audio", "");
        }
        if let Some(script) = self.cx.narration(slide) {
            let title = lookup_player(self.lang, "Transcript");
            let _ = write!(html.out, "<details><summary>{}</summary>\n{}</details>\n", escape_html(title), paragraphs(&script));
        }
    }

    /// Sound or video, with its controls.
    fn playable(&self, html: &mut Html, base: &str, at: &str, tag: &str, tracks: &str) {
        let at = escape_html(at);
        let player = format!("<{tag} controls src=\"{at}\" style=\"max-width:100%\">{tracks}</{tag}>");
        let link = format!("<a href=\"{at}\" target=\"_blank\">{}</a>", escape_html(lookup_player(self.lang, "Play")));
        // In a quiz, Moodle finds the files of links and pictures only: a
        // player stays silent there, while it makes one of a link. A video
        // has its player too, for the captions.
        let _ = match (base.starts_with(FILE_BASE), tag) {
            (true, "audio") => writeln!(html.out, "<p>{link}</p>"),
            (true, _) => writeln!(html.out, "<p>{player}<br>{link}</p>"),
            _ => writeln!(html.out, "<p>{player}</p>"),
        };
    }

    /// Objects in the order a screen reader takes them. Without `words`, only
    /// what is seen or heard.
    fn blocks(&mut self, html: &mut Html, blocks: &[Block], base: &str, words: bool) {
        let mut ordered: Vec<&Block> = blocks.iter().collect();
        ordered.sort_by_key(|b| b.base.a11y.as_ref().and_then(|a| a.focus_order).unwrap_or(u32::MAX));
        for block in self.cx.single_blocks(ordered) {
            self.block(html, &block, base, words);
        }
    }

    fn block(&mut self, html: &mut Html, block: &Block, base: &str, words: bool) {
        match &block.kind {
            BlockKind::Image { src, alt, .. } => {
                let a11y = block.base.a11y.as_ref();
                let decorative = a11y.is_some_and(|a| a.decorative);
                let own = a11y.and_then(|a| a.alt_text.as_ref()).map(|t| self.cx.text(t)).filter(|t| !t.is_empty());
                let alt = if decorative { String::new() } else { own.unwrap_or_else(|| self.cx.text(alt)) };
                // Beside a question laid out on its slide, only what says something.
                if !words && alt.is_empty() {
                    return;
                }
                if let Some(at) = self.file(src.as_str(), base, &mut html.uses) {
                    let _ = writeln!(html.out, "<p><img src=\"{}\" alt=\"{}\" style=\"max-width:100%\"></p>", escape_html(&at), escape_html(&alt));
                }
            }
            BlockKind::Video { src, provider, captions, .. } => {
                let Some(at) = self.file(src.as_str(), base, &mut html.uses) else { return };
                if *provider != VideoProvider::SelfHosted {
                    // An LMS may drop a frame from another site; a link stays.
                    let at = escape_html(&at);
                    let _ = writeln!(html.out, "<p><a href=\"{at}\" target=\"_blank\" rel=\"noopener noreferrer\">{at}</a></p>");
                    return;
                }
                let mut tracks = String::new();
                for (lang, src) in captions.iter().flatten() {
                    if let Some(at) = self.file(src.as_str(), base, &mut html.uses) {
                        let lang = escape_html(lang.as_str());
                        let _ = write!(tracks, "<track kind=\"captions\" src=\"{}\" srclang=\"{lang}\" label=\"{lang}\">", escape_html(&at));
                    }
                }
                self.playable(html, base, &at, "video", &tracks);
            }
            BlockKind::Audio { src, voiceover, .. } => {
                let own = self.course.metadata.language.as_str();
                let src = voiceover.iter().flatten().find(|(l, _)| l.as_str() == own).map_or(src, |(_, s)| s).clone();
                if let Some(at) = self.file(src.as_str(), base, &mut html.uses) {
                    self.playable(html, base, &at, "audio", "");
                }
            }
            _ if !words => {}
            BlockKind::Text { content, .. } => html.words(&self.rich(content)),
            BlockKind::Hotspot { feedback: Some(f), .. } => html.words(&self.rich(f)),
            BlockKind::Marker { label, content, .. } => {
                let label = self.cx.text(label);
                if !label.is_empty() {
                    let _ = writeln!(html.out, "<h3>{}</h3>", escape_html(&label));
                }
                html.words(&self.rich(content));
            }
            // Only a button that opens a web page still has something to do.
            BlockKind::Button { label, action: Some(a), .. } if a.kind == ButtonActionType::OpenUrl => {
                let label = self.cx.text(label);
                if let Some(to) = a.target.as_deref().filter(|t| t.starts_with("https://") || t.starts_with("mailto:")) {
                    let shown = if label.is_empty() { to } else { &label };
                    let _ = writeln!(html.out, "<p><a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">{}</a></p>", escape_html(to), escape_html(shown));
                }
            }
            BlockKind::Chart { title, series, rows, prefix, suffix, .. } => {
                html.out.push_str("<table border=\"1\">\n");
                if let Some(t) = title.as_ref().map(|t| self.cx.text(t)).filter(|t| !t.is_empty()) {
                    let _ = writeln!(html.out, "<caption>{}</caption>", escape_html(&t));
                }
                html.out.push_str("<tr><td></td>");
                for s in series {
                    let _ = write!(html.out, "<th scope=\"col\">{}</th>", escape_html(&self.cx.text(&s.label)));
                }
                html.out.push_str("</tr>\n");
                for r in rows {
                    let _ = write!(html.out, "<tr><th scope=\"row\">{}</th>", escape_html(&self.cx.text(&r.label)));
                    for v in &r.values {
                        let v = v.map(|v| escape_html(&format!("{prefix}{v}{suffix}"))).unwrap_or_default();
                        let _ = write!(html.out, "<td>{v}</td>");
                    }
                    html.out.push_str("</tr>\n");
                }
                html.out.push_str("</table>\n");
            }
            _ => {}
        }
    }

    fn rich<const N: usize>(&self, t: &Localized<N>) -> String {
        let own = self.course.metadata.language.as_str();
        t.resolve(own, own).map(rich).unwrap_or_default()
    }

    /// Feedback in words: what was written, else what its layer shows.
    fn feedback(&mut self, quiz: &mut Quiz, slide: Option<&Slide>, text: Option<&LocalizedString>, layer: Option<&Id>) -> Option<String> {
        if let Some(t) = text.map(|t| self.cx.text(t)).filter(|t| !t.is_empty()) {
            return Some(paragraphs(&t));
        }
        let layer = slide?.base.layers.iter().find(|l| Some(&l.id) == layer)?;
        let mut html = Html::default();
        self.blocks(&mut html, &layer.blocks, &format!("{FILE_BASE}{UP}"), true);
        quiz.uses.append(&mut html.uses);
        Some(html.out).filter(|h| !h.is_empty())
    }

    /// Add a question, as as many as the cartridge needs to ask it.
    fn question(&mut self, quiz: &mut Quiz, name: &str, q: &Question, slide: Option<&Slide>) {
        let mut stem = Html::default();
        if let Some(slide) = slide {
            // A question laid out on its slide has its own words there again.
            let words = q.base.placement.is_none();
            self.slide(&mut stem, slide, &format!("{FILE_BASE}{UP}"), words);
            let feedback: HashSet<&Id> = q.feedback_layers().collect();
            for layer in slide.base.layers.iter().filter(|l| !feedback.contains(&l.id)) {
                let mut inside = Html::default();
                self.blocks(&mut inside, &layer.blocks, &format!("{FILE_BASE}{UP}"), words);
                stem.out.push_str(&inside.out);
                stem.uses.append(&mut inside.uses);
            }
        }
        quiz.uses.append(&mut stem.uses);
        let own = q.base.feedback.as_deref();
        let right = self.feedback(quiz, slide, own.and_then(|f| f.correct.as_ref()), own.and_then(|f| f.correct_layer.as_ref()));
        let wrong = self.feedback(quiz, slide, own.and_then(|f| f.incorrect.as_ref()), own.and_then(|f| f.incorrect_layer.as_ref()));
        let prompt = self.cx.text(&q.base.prompt);
        let all = |texts: Vec<&LocalizedString>| texts.into_iter().map(|t| self.cx.text(t).len()).sum::<usize>();
        // How many are made of it, and what each has to pick from: how many, and their words.
        let (parts, picks, answers) = match &q.kind {
            QuestionKind::Matching { pairs } => (pairs.len(), pairs.len(), all(pairs.iter().map(|p| &p.matches).collect())),
            QuestionKind::DragDrop { items, zones } => (items.len(), zones.len(), all(zones.iter().map(|z| &z.label).collect())),
            QuestionKind::Sequence { steps } => (steps.len(), steps.len(), all(steps.iter().map(|s| &s.text).collect())),
            _ => (1, 0, 0),
        };
        let each = stem.out.len() + prompt.len() + answers + (picks + 1) * AROUND_CHOICE + [&right, &wrong].into_iter().flatten().map(String::len).sum::<usize>();
        self.asked = self.asked.saturating_add(parts.saturating_mul(each));
        if self.asked > MOST_ASKED {
            return;
        }
        let item = |title: String, profile, prompt: &str, choices, points| Item {
            title,
            profile,
            prompt: format!("{}{}", stem.out, paragraphs(prompt)),
            choices,
            accepted: Vec::new(),
            case_sensitive: false,
            points,
            right: right.clone(),
            wrong: wrong.clone(),
        };
        // One question of several: which of `answers` goes with this part.
        let part = |i: usize, of: usize, about: &str, answers: &BTreeMap<String, ()>, answer: &str, feedback: Option<String>| {
            let choices = answers.keys().map(|t| Choice { text: t.clone(), correct: t == answer, feedback: None }).collect();
            let prompt = [prompt.as_str(), about].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\n\n");
            let mut one = item(format!("{name} ({}/{of})", i + 1), "multiple_choice", &prompt, choices, q.base.points / of as f64);
            one.wrong = feedback.or(one.wrong);
            one
        };
        let text = |t: &LocalizedString| self.cx.text(t);
        let said = |t: &Option<LocalizedString>| t.as_ref().map(text).filter(|t| !t.is_empty()).map(|t| paragraphs(&t));
        // By their words, so neither the order nor a repeat gives any away.
        let distinct = |all: Vec<String>| all.into_iter().map(|t| (t, ())).collect::<BTreeMap<_, _>>();
        let items: Vec<Item> = match &q.kind {
            QuestionKind::MultipleChoice { choices, allow_multiple } => {
                let mut out = Vec::new();
                for c in choices {
                    // Many answers can show the same layer, with all that is on it.
                    let feedback = self.feedback(quiz, slide, c.feedback.as_ref(), c.feedback_layer.as_ref());
                    self.asked += AROUND_CHOICE + feedback.as_ref().map_or(0, String::len);
                    if self.asked > MOST_ASKED {
                        return;
                    }
                    out.push(Choice { text: self.cx.text(&c.text), correct: c.correct, feedback });
                }
                vec![item(name.to_owned(), if *allow_multiple { "multiple_response" } else { "multiple_choice" }, &prompt, out, q.base.points)]
            }
            QuestionKind::TrueFalse { correct_answer } => {
                let choices = [(true, "True"), (false, "False")].map(|(is, word)| Choice { text: lookup_player(self.lang, word).to_owned(), correct: is == *correct_answer, feedback: None });
                vec![item(name.to_owned(), "true_false", &prompt, choices.into(), q.base.points)]
            }
            QuestionKind::FillInBlank { accepted_answers, case_sensitive } => {
                let accepted: Vec<String> = accepted_answers.iter().map(|a| clean(&a.value)).collect();
                // The plain typed question never minds capitals.
                let mut one = item(name.to_owned(), if *case_sensitive { "pattern_match" } else { "fib" }, &prompt, Vec::new(), q.base.points);
                one.accepted = accepted;
                one.case_sensitive = *case_sensitive;
                vec![one]
            }
            QuestionKind::Matching { pairs } => {
                let answers = distinct(pairs.iter().map(|p| text(&p.matches)).collect());
                pairs.iter().enumerate().map(|(i, p)| part(i, pairs.len(), &text(&p.prompt), &answers, &text(&p.matches), said(&p.feedback))).collect()
            }
            QuestionKind::DragDrop { items, zones } => {
                let answers = distinct(zones.iter().map(|z| text(&z.label)).collect());
                let zone = |id: &str| zones.iter().find(|z| z.id == id);
                items.iter().enumerate().map(|(i, d)| part(i, items.len(), &text(&d.label), &answers, &zone(&d.zone).map(|z| text(&z.label)).unwrap_or_default(), None)).collect()
            }
            QuestionKind::Sequence { steps } => {
                let answers = distinct(steps.iter().map(|s| text(&s.text)).collect());
                let step = lookup_player(self.lang, "Step {n}");
                steps.iter().enumerate().map(|(i, s)| part(i, steps.len(), &fill(step, &[("n", &(i + 1))]), &answers, &text(&s.text), None)).collect()
            }
        };
        quiz.items.extend(items);
    }

    /// Write a quiz's file. Its place in the module.
    fn quiz(&mut self, n: usize, title: &str, quiz: Quiz) -> Result<String, ExportError> {
        let weights = weights(&quiz.items.iter().map(|i| i.points).collect::<Vec<_>>());
        let attempts = match self.course.scoring.max_attempts {
            n @ 1..=5 => n.to_string(),
            _ => "unlimited".into(),
        };
        let mut out = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<questestinterop xmlns="http://www.imsglobal.org/xsd/ims_qtiasiv1p2" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:schemaLocation="http://www.imsglobal.org/xsd/ims_qtiasiv1p2 http://www.imsglobal.org/profile/cc/ccv1p1/ccv1p1_qtiasiv1p2p1_v1p0.xsd">
  <assessment ident="quiz_{n}" title="{}">
    <qtimetadata>{}{}{}{}</qtimetadata>
    <section ident="section_{n}">
"#,
            escape(title),
            field("cc_profile", "cc.exam.v0p1"),
            field("qmd_assessmenttype", "Examination"),
            field("qmd_scoretype", "Percentage"),
            field("cc_maxattempts", &attempts),
        );
        for (i, (item, weight)) in quiz.items.iter().zip(weights).enumerate() {
            item.write(&mut out, &format!("quiz_{n}_question_{}", i + 1), weight);
            if self.written + out.len() > MOST_ASKED {
                return Err(ExportError::TooLarge);
            }
        }
        self.written += out.len();
        out.push_str("    </section>\n  </assessment>\n</questestinterop>\n");
        let path = format!("quiz{n}/assessment.xml");
        self.files.add(path.clone(), out.into_bytes());
        let id = format!("quiz_{n}");
        self.resource(&id, "imsqti_xmlv1p2/imscc_xmlv1p1/assessment", &path, &quiz.uses);
        Ok(leaf(&id, title))
    }
}

impl Html {
    fn words(&mut self, html: &str) {
        if !html.trim().is_empty() {
            let _ = writeln!(self.out, "<div>{html}</div>");
        }
    }
}

impl Item {
    fn write(&self, out: &mut String, id: &str, weight: u32) {
        let _ = write!(
            out,
            "      <item ident=\"{id}\" title=\"{}\">\n        <itemmetadata><qtimetadata>{}{}</qtimetadata></itemmetadata>\n        <presentation>\n          {}\n",
            escape(&self.title),
            field("cc_profile", &format!("cc.{}.v0p1", self.profile)),
            field("cc_weighting", &weight.to_string()),
            material("text/html", &self.prompt),
        );
        // Moodle goes by these names, and refuses the cartridge without them.
        let name = |i: usize| match (self.profile, i) {
            ("true_false", 0) => "true".to_owned(),
            ("true_false", _) => "false".to_owned(),
            _ => format!("answer_{}", i + 1),
        };
        if self.choices.is_empty() {
            out.push_str("          <response_str ident=\"response_1\" rcardinality=\"Single\"><render_fib/></response_str>\n");
        } else {
            let how = if self.profile == "multiple_response" { "Multiple" } else { "Single" };
            let _ = writeln!(out, "          <response_lid ident=\"response_1\" rcardinality=\"{how}\"><render_choice>");
            for (i, c) in self.choices.iter().enumerate() {
                let _ = writeln!(out, "            <response_label ident=\"{}\">{}</response_label>", name(i), material("text/plain", &c.text));
            }
            out.push_str("          </render_choice></response_lid>\n");
        }
        out.push_str("        </presentation>\n        <resprocessing>\n          <outcomes><decvar varname=\"SCORE\" vartype=\"Decimal\" minvalue=\"0\" maxvalue=\"100\"/></outcomes>\n");
        let equal = |i: usize| format!("<varequal respident=\"response_1\">{}</varequal>", name(i));
        let several = self.profile == "multiple_response";
        let mut feedback = String::new();
        let mut say = |id: &str, html: &str| {
            // Moodle finds the words only inside a `flow_mat`.
            let _ = writeln!(feedback, "        <itemfeedback ident=\"{id}\"><flow_mat>{}</flow_mat></itemfeedback>", material("text/html", html));
            format!("<displayfeedback feedbacktype=\"Response\" linkrefid=\"{id}\"/>")
        };
        const RIGHT: &str = "<setvar action=\"Set\" varname=\"SCORE\">100</setvar>";
        let mut rule = |goes_on: &str, when: &str, then: &str| {
            let _ = writeln!(out, "          <respcondition continue=\"{goes_on}\"><conditionvar>{when}</conditionvar>{then}</respcondition>");
        };
        let praise = self.right.as_ref().map(|f| say("correct_fb", f)).unwrap_or_default();
        let general = self.wrong.as_ref().map(|f| say("general_incorrect_fb", f)).unwrap_or_default();
        if !self.choices.is_empty() && !several {
            // A rule for each answer, with all there is to say to it: its own
            // feedback, else the question's, as the player has it. Moodle
            // looks no further than the rule that names the answer.
            for (i, c) in self.choices.iter().enumerate() {
                let own = c.feedback.as_ref().map(|f| say(&format!("answer_{}_fb", i + 1), f));
                match (c.correct, own) {
                    (true, own) => rule("No", &equal(i), &format!("{RIGHT}{}", own.as_ref().unwrap_or(&praise))),
                    (false, Some(own)) => rule("No", &equal(i), &own),
                    (false, None) if !general.is_empty() => rule("No", &equal(i), &general),
                    (false, None) => {}
                }
            }
        } else {
            // The order is the profile's: each answer's own feedback, then
            // what is right.
            for (i, c) in self.choices.iter().enumerate() {
                if let Some(f) = &c.feedback {
                    rule("Yes", &equal(i), &say(&format!("answer_{}_fb", i + 1), f));
                }
            }
            let right = if several {
                // `case`, as Moodle knows the right answers by it.
                let each = self.choices.iter().enumerate().map(|(i, c)| if c.correct { equal(i).replacen('>', " case=\"Yes\">", 1) } else { format!("<not>{}</not>", equal(i)) });
                format!("<and>{}</and>", each.collect::<String>())
            } else {
                let case = if self.case_sensitive { "Yes" } else { "No" };
                self.accepted.iter().map(|a| format!("<varequal respident=\"response_1\" case=\"{case}\">{}</varequal>", escape(a))).collect::<String>()
            };
            rule("No", &right, &format!("{RIGHT}{praise}"));
        }
        if !general.is_empty() {
            rule("No", "<other/>", &general);
        }
        let _ = write!(out, "        </resprocessing>\n{feedback}      </item>\n");
    }
}

/// A line of a module.
fn leaf(id: &str, title: &str) -> String {
    format!("          <item identifier=\"item_{id}\" identifierref=\"{id}\"><title>{}</title></item>\n", escape(title))
}

fn field(label: &str, entry: &str) -> String {
    format!("<qtimetadatafield><fieldlabel>{label}</fieldlabel><fieldentry>{}</fieldentry></qtimetadatafield>", escape(entry))
}

fn material(kind: &str, text: &str) -> String {
    // The profile wants the words in CDATA, which one thing can end early.
    format!("<material><mattext texttype=\"{kind}\"><![CDATA[{}]]></mattext></material>", clean(text).replace("]]>", "]]]]><![CDATA[>"))
}

/// Plain words as paragraphs, a blank line between two.
fn paragraphs(text: &str) -> String {
    text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()).map(|p| format!("<p>{}</p>\n", escape_html(p).replace('\n', "<br>"))).collect()
}

/// The points as the whole numbers a cartridge takes. A quiz is scored in
/// percent, so what counts is their proportion: it is kept exactly when some
/// multiple of the points is whole, else as closely as the numbers allow.
fn weights(points: &[f64]) -> Vec<u32> {
    let most = points.iter().copied().fold(0.0, f64::max);
    if most <= 0.0 {
        return vec![0; points.len()];
    }
    let whole = |by: f64| points.iter().all(|p| (p * by - (p * by).round()).abs() < 1e-6);
    let by = (1..=99).map(f64::from).take_while(|by| most * by <= MAX_WEIGHT).find(|by| whole(*by)).unwrap_or(MAX_WEIGHT / most);
    points.iter().map(|p| if *p > 0.0 { (p * by).round().max(1.0) as u32 } else { 0 }).collect()
}

/// A text block's HTML, cut down to what any LMS page may hold. The looks
/// are left to the LMS.
fn rich(html: &str) -> String {
    static SANITIZER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| {
        let mut b = ammonia::Builder::empty();
        b.tags(HashSet::from([
            "p", "br", "span", "div", "strong", "b", "em", "i", "u", "s", "sub", "sup", "small", "mark", "a", "ul", "ol", "li", "h1", "h2", "h3", "h4", "h5", "h6",
            "blockquote", "code", "pre", "hr",
        ]))
        .tag_attributes(HashMap::from([("a", HashSet::from(["href"]))]))
        .url_schemes(HashSet::from(["https", "mailto"]))
        .url_relative(ammonia::UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer"))
        .clean_content_tags(HashSet::from(["script", "style"]));
        b
    });
    if scormcraft_core::html_nests_too_deeply(html) {
        return ammonia::clean_text(html);
    }
    let made = SANITIZER.clean(&clean(html)).to_string();
    // A box with no words in it says nothing.
    let bare = ammonia::Builder::empty().clean(&made).to_string();
    if bare.replace("&nbsp;", " ").trim().is_empty() { String::new() } else { made }
}

#[cfg(test)]
mod tests {
    use scormcraft_core::schema::QuestionKind;
    use serde_json::{json, Value};

    use super::*;

    fn example(name: &str) -> Value {
        let path = format!("{}/../../examples/courses/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn slide(name: &str, kind: Value, blocks: Value) -> Value {
        let mut v = json!({ "id": Id::new().to_string(), "name": name, "blocks": blocks });
        v.as_object_mut().unwrap().extend(kind.as_object().unwrap().clone());
        v
    }

    fn block(kind: Value) -> Value {
        let id = format!("{}-{}", kind["type"].as_str().unwrap(), Id::new());
        let mut v = json!({ "id": id, "position": { "x": 0, "y": 0 }, "size": { "width": 50, "height": 20 } });
        v.as_object_mut().unwrap().extend(kind.as_object().unwrap().clone());
        v
    }

    fn text(html: &str) -> Value {
        block(json!({ "type": "text", "content": { "es": html } }))
    }

    /// A Spanish course with a page, a layer, and a question of every kind.
    fn busy() -> Course {
        let id = || Id::new().to_string();
        let quiz = |name: &str, points: f64, q: Value| {
            let mut question = json!({ "id": id(), "prompt": { "es": format!("{name}?") }, "points": points });
            question.as_object_mut().unwrap().extend(q.as_object().unwrap().clone());
            slide(name, json!({ "type": "quiz", "question": question }), json!([]))
        };
        let choice = |t: &str, correct: bool| json!({ "id": id(), "text": { "es": t }, "correct": correct });
        let mut first = slide("Intro <b> & \"co\"", json!({ "type": "content" }), json!([
            text("<h2>Hola</h2><p>Lee <a href=\"https://example.com/a?b=1&c=2\">esto</a><script>alert(1)</script><a href=\"javascript:alert(1)\">no</a></p>"),
            block(json!({ "type": "image", "src": "media/a b.png", "alt": { "es": "Un \"gato\"" } })),
            block(json!({ "type": "image", "src": "media/gone.png", "alt": { "es": "Falta" } })),
            block(json!({ "type": "video", "src": "https://youtu.be/abc", "provider": "youtube" })),
            text("<p></p>"),
        ]));
        first["layers"] = json!([{ "id": id(), "name": "Más", "visible": false, "blocks": [text("<p>Escondido</p>")] }]);
        let layer = id();
        let mut one = quiz("Una", 10.0, json!({ "type": "multiple-choice", "choices": [choice("Sí ]]> <i>", true), choice("No", false)],
            "feedback": { "correctLayer": layer, "incorrect": { "es": "Casi" } } }));
        one["question"]["choices"][1]["feedback"] = json!({ "es": "Mira otra vez" });
        one["blocks"] = json!([block(json!({ "type": "image", "src": "media/a b.png", "alt": { "es": "Mapa" } }))]);
        one["layers"] = json!([{ "id": layer, "name": "Bien", "visible": false, "blocks": [text("<p>Muy bien</p>")] }]);
        let pool = id();
        let mut v = example("phishing-awareness");
        v["metadata"]["language"] = json!("es");
        v["metadata"]["supportedLocales"] = json!(["es"]);
        v["metadata"]["title"] = json!({ "es": "Curso & más" });
        v["variables"] = json!([]);
        v["questionPools"] = json!([{ "id": pool, "name": "Banco", "drawCount": 1, "questions": [
            { "id": id(), "type": "true-false", "prompt": { "es": "Uno" }, "correctAnswer": true },
            { "id": id(), "type": "true-false", "prompt": { "es": "Dos" }, "correctAnswer": false } ] }]);
        v["scenes"] = json!([
            { "id": id(), "name": "Parte 1", "slides": [
                first, one,
                quiz("Varias", 10.0, json!({ "type": "multiple-choice", "allowMultiple": true, "choices": [choice("A", true), choice("B", false), choice("C", true)] })),
                quiz("Escribe", 10.0, json!({ "type": "fill-in-blank", "acceptedAnswers": [{ "value": "París" }, { "value": "Paris & co" }] })),
                quiz("Exacto", 10.0, json!({ "type": "fill-in-blank", "caseSensitive": true, "acceptedAnswers": [{ "value": "ABC" }] })),
                quiz("Une", 10.0, json!({ "type": "matching", "pairs": [
                    { "id": id(), "prompt": { "es": "Gato" }, "match": { "es": "Miau" } }, { "id": id(), "prompt": { "es": "Perro" }, "match": { "es": "Guau" } } ] })),
                quiz("Arrastra", 10.0, json!({ "type": "drag-drop", "items": [{ "id": id(), "label": { "es": "Pan" }, "zone": "z2" }],
                    "zones": [{ "id": "z1", "label": { "es": "Frío" } }, { "id": "z2", "label": { "es": "Seco" } }] })),
                quiz("Ordena", 10.0, json!({ "type": "sequence", "steps": [{ "id": id(), "text": { "es": "Zeta" } }, { "id": id(), "text": { "es": "Alfa" } }] })),
            ] },
            { "id": id(), "name": "Parte 2", "slides": [
                slide("Sorteo", json!({ "type": "quiz-pool", "poolId": pool }), json!([])),
                slide("Sorteo otra vez", json!({ "type": "quiz-pool", "poolId": pool }), json!([])),
                slide("Fin", json!({ "type": "content" }), json!([text("<p>Adiós</p>")])),
            ] }
        ]);
        Course::decode(v).expect("valid")
    }

    fn media(src: &MediaSrc) -> Option<Vec<u8>> {
        (src.as_str() == "media/a b.png").then(|| b"\x89PNG".to_vec())
    }

    fn made(course: &Course) -> HashMap<String, String> {
        build(course, &media, None).unwrap().into_iter().map(|(p, b)| (p, String::from_utf8_lossy(&b).into_owned())).collect()
    }

    #[test]
    fn a_slide_becomes_a_page_with_what_it_says() {
        let files = made(&busy());
        let page = &files["pages/001.html"];
        assert!(page.contains("<title>Intro &lt;b&gt; &amp; &quot;co&quot;</title>") && page.contains("<html lang=\"es\">"));
        assert!(page.contains("<h2>Hola</h2>") && page.contains("href=\"https://example.com/a?b=1&amp;c=2\""), "{page}");
        assert!(!page.contains("script") && !page.contains("javascript"));
        assert!(page.contains("<img src=\"../media/a%20b.png\" alt=\"Un &quot;gato&quot;\""));
        assert!(!page.contains("gone.png"), "a missing file isn't shown");
        assert!(page.contains("<a href=\"https://youtu.be/abc\""));
        assert!(page.contains("<h2>Más</h2>") && page.contains("Escondido"), "what a layer shows is kept");
        assert!(files.contains_key("media/a b.png") && !files.contains_key("index.html"));
    }

    #[test]
    fn the_manifest_names_every_file_once_and_only_what_is_there() {
        let list = build(&busy(), &media, None).unwrap();
        assert_eq!(list[0].0, "imsmanifest.xml");
        let files: HashSet<String> = list.iter().skip(1).map(|(p, _)| p.replace(' ', "%20")).collect();
        let xml = String::from_utf8(list[0].1.clone()).unwrap();
        let doc = roxmltree::Document::parse(&xml).unwrap();
        let of = |tag: &'static str, attr: &'static str| doc.descendants().filter(|n| n.tag_name().name() == tag).filter_map(|n| n.attribute(attr)).collect::<Vec<_>>();
        let named = of("file", "href");
        assert_eq!(named.len(), files.len());
        assert!(named.iter().all(|f| files.contains(*f)), "{named:?} {files:?}");
        let ids: HashSet<&str> = of("resource", "identifier").into_iter().collect();
        assert!(of("item", "identifierref").into_iter().chain(of("dependency", "identifierref")).all(|r| ids.contains(r)));
        let titles: Vec<_> = doc.descendants().filter(|n| n.tag_name().name() == "title" && n.parent().unwrap().tag_name().name() == "item").filter_map(|n| n.text()).collect();
        assert_eq!(titles, ["Parte 1", "Intro <b> & \"co\"", "Parte 1 – Quiz", "Parte 2", "Parte 2 – Quiz", "Fin"]);
    }

    #[test]
    fn a_course_an_lms_can_open_is_linked_first() {
        let url = "https://sc.example/lti/course/1?a=1&b=2";
        let made = |url| build(&busy(), &media, Some(url)).unwrap();
        let files: HashMap<String, String> = made(url).into_iter().map(|(p, b)| (p, String::from_utf8_lossy(&b).into_owned())).collect();
        let link = roxmltree::Document::parse(&files["link/course.xml"]).unwrap();
        let text = |name: &str| link.descendants().find(|n| n.tag_name().name() == name).and_then(|n| n.text());
        assert_eq!((text("secure_launch_url"), text("launch_url"), text("code")), (Some(url), None, Some("scormcraft")));
        let manifest = roxmltree::Document::parse(&files["imsmanifest.xml"]).unwrap();
        let first = manifest.descendants().find(|n| n.attribute("identifierref").is_some()).unwrap();
        let resource = manifest.descendants().find(|n| n.attribute("identifier") == first.attribute("identifierref") && n.tag_name().name() == "resource").unwrap();
        assert_eq!((resource.attribute("type"), resource.attribute("href")), (Some("imsbasiclti_xmlv1p0"), None));
        assert_eq!(resource.children().find(|n| n.is_element()).unwrap().attribute("href"), Some("link/course.xml"));
        assert!(made("http://127.0.0.1/x").iter().any(|(_, b)| String::from_utf8_lossy(b).contains("<blti:launch_url>http://127")));

        // Brought back into SCORMCraft it is the same course as without it.
        let slides = |files| scormcraft_scorm::import(&crate::zip_files(files).unwrap()).unwrap().course.slides().map(|s| s.base.name.clone()).collect::<Vec<_>>();
        assert_eq!(slides(&made(url)), slides(&build(&busy(), &media, None).unwrap()));
    }

    #[test]
    fn a_quiz_reads_back_with_the_same_answers() {
        let files = made(&busy());
        let quiz = &files["quiz1/assessment.xml"];
        let doc = roxmltree::Document::parse(quiz).unwrap();
        let items: Vec<_> = doc.descendants().filter(|n| n.tag_name().name() == "item").collect();
        // One each for the first four, two pairs, one thing to drag, two steps.
        assert_eq!(items.len(), 9);
        let entries = |label: &str| -> Vec<String> {
            doc.descendants().filter(|n| n.tag_name().name() == "fieldlabel" && n.text() == Some(label)).filter_map(|n| n.next_sibling()?.text().map(str::to_owned)).collect()
        };
        assert_eq!(entries("cc_weighting"), ["10", "10", "10", "10", "5", "5", "10", "5", "5"]);
        assert!(quiz.contains("$IMS-CC-FILEBASE$../media/a%20b.png"));
        for (what, id) in [("Muy bien", "correct_fb"), ("Casi", "general_incorrect_fb"), ("Mira otra vez", "answer_2_fb")] {
            let f = items[0].descendants().find(|n| n.attribute("ident") == Some(id)).unwrap_or_else(|| panic!("no {id}"));
            assert!(f.descendants().filter_map(|n| n.text()).any(|t| t.contains(what)));
            assert!(items[0].descendants().any(|n| n.attribute("linkrefid") == Some(id)));
        }
        assert!(items[7].descendants().any(|n| n.text().is_some_and(|t| t.contains("Paso 1"))));

        // What Moodle reads a quiz by (its backup/cc/entity11.quiz.class.php).
        let named = |item: usize, tag: &'static str| items[item].descendants().filter(move |n| n.tag_name().name() == tag);
        assert!(doc.descendants().filter(|n| n.tag_name().name() == "itemfeedback").all(|f| f.first_element_child().unwrap().tag_name().name() == "flow_mat"));
        assert_eq!(named(0, "respcondition").map(|r| r.attribute("continue").unwrap()).collect::<Vec<_>>(), ["No", "No", "No"]);
        assert_eq!(named(0, "respcondition").map(|r| r.descendants().filter_map(|n| n.attribute("linkrefid")).collect::<Vec<_>>()).collect::<Vec<_>>(),
            [["correct_fb"], ["answer_2_fb"], ["general_incorrect_fb"]]);
        assert_eq!(named(1, "varequal").filter(|v| v.attribute("case") == Some("Yes")).filter_map(|v| v.text()).collect::<Vec<_>>(), ["answer_1", "answer_3"]);
        let second = roxmltree::Document::parse(&files["quiz2/assessment.xml"]).unwrap();
        let told: Vec<_> = second.descendants().filter(|n| n.tag_name().name() == "item").filter(|i| i.descendants().any(|n| n.text() == Some("cc.true_false.v0p1"))).collect();
        assert!(!told.is_empty());
        for i in told {
            assert_eq!(i.descendants().filter(|n| n.tag_name().name() == "response_label").filter_map(|n| n.attribute("ident")).collect::<Vec<_>>(), ["true", "false"]);
        }

        // SCORMCraft's own reader finds the same questions and answers.
        let zip = crate::zip_files(&build(&busy(), &media, None).unwrap()).unwrap();
        let back = scormcraft_scorm::import(&zip).unwrap();
        let questions: Vec<&Question> = back.course.slides().filter_map(|s| match &s.kind { SlideKind::Quiz { question } => Some(question), _ => None }).collect();
        assert_eq!(questions.len(), 11, "{:?}", back.course.slides().map(|s| &s.base.name).collect::<Vec<_>>());
        let right = |q: &Question| -> Vec<String> {
            match &q.kind {
                QuestionKind::MultipleChoice { choices, .. } => choices.iter().filter(|c| c.correct).filter_map(|c| c.text.resolve("es", "en").map(str::to_owned)).collect(),
                QuestionKind::FillInBlank { accepted_answers, .. } => accepted_answers.iter().map(|a| a.value.clone()).collect(),
                QuestionKind::TrueFalse { correct_answer } => vec![correct_answer.to_string()],
                _ => panic!("not a kind a cartridge has"),
            }
        };
        let answers: Vec<Vec<String>> = questions.iter().map(|q| right(q)).collect();
        assert_eq!(answers[..9], [vec!["Sí ]]> <i>"], vec!["A", "C"], vec!["París", "Paris & co"], vec!["ABC"], vec!["Miau"], vec!["Guau"], vec!["Seco"], vec!["Zeta"], vec!["Alfa"]]);
    }

    #[test]
    fn answers_are_not_given_away_by_their_order() {
        let files = made(&busy());
        let doc = roxmltree::Document::parse(&files["quiz1/assessment.xml"]).unwrap();
        let last = doc.descendants().rfind(|n| n.tag_name().name() == "item").unwrap();
        let labels: Vec<_> = last.descendants().filter(|n| n.tag_name().name() == "response_label").map(|n| n.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect::<String>()).collect();
        assert_eq!(labels, ["Alfa", "Zeta"]);
    }

    #[test]
    fn weights_keep_the_proportions() {
        assert_eq!(weights(&[10.0, 20.0]), [10, 20]);
        assert_eq!(weights(&[2.5, 10.0]), [5, 20]);
        assert_eq!(weights(&[100.0, 300.0]), [33, 99]);
        assert_eq!(weights(&[0.0, 0.001, 500.0]), [0, 1, 99]);
        assert_eq!(weights(&[0.0, 0.0]), [0, 0]);
        assert!(weights(&[]).is_empty());
    }

    /// Writes cartridges for the official schemas to judge:
    /// `CARTRIDGES=dir cargo test -p scormcraft-export cartridge -- --ignored`.
    #[test]
    #[ignore = "writes files for an outside check"]
    fn write_samples() {
        let dir = std::path::PathBuf::from(std::env::var("CARTRIDGES").expect("a folder"));
        let mut courses = vec![("busy".to_owned(), busy())];
        for name in ["phishing-awareness", "customer-service", "hiking-safety", "workplace-safety"] {
            courses.push((name.to_owned(), Course::decode(example(name)).unwrap()));
        }
        for (name, course) in courses {
            for (path, bytes) in build(&course, &|_| Some(b"x".to_vec()), None).unwrap() {
                let to = dir.join(&name).join(path);
                std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                std::fs::write(to, bytes).unwrap();
            }
        }
    }

    #[test]
    fn questions_that_multiply_without_end_are_refused() {
        let mut v = serde_json::to_value(busy()).unwrap();
        let long = "x".repeat(4_000);
        let pairs = |n: usize| (0..n).map(|i| json!({ "id": Id::new().to_string(), "prompt": { "es": "?" }, "match": { "es": format!("{i} {long}") } })).collect::<Vec<_>>();
        let ask = |n: usize| (0..n).map(|_| json!({ "id": Id::new().to_string(), "type": "matching", "prompt": { "es": "Une" }, "pairs": pairs(50) })).collect::<Vec<_>>();
        v["questionPools"][0]["questions"] = json!(ask(2));
        assert!(build(&Course::decode(v.clone()).unwrap(), &media, None).is_ok());
        let refused = |v: Value| matches!(build(&Course::decode(v).unwrap(), &media, None), Err(ExportError::TooLarge));
        v["questionPools"][0]["questions"] = json!(ask(4));
        assert!(refused(v));

        // Short answers, whose surroundings are what multiplies.
        let mut v = serde_json::to_value(busy()).unwrap();
        let pairs: Vec<_> = (0..50).map(|i| json!({ "id": Id::new().to_string(), "prompt": { "es": "?" }, "match": { "es": i.to_string() } })).collect();
        v["questionPools"][0]["questions"] = (0..40).map(|_| json!({ "id": Id::new().to_string(), "type": "matching", "prompt": { "es": "Une" }, "pairs": pairs })).collect();
        assert!(refused(v));

        // A layer that every answer shows.
        let mut v = serde_json::to_value(busy()).unwrap();
        let one = &mut v["scenes"][0]["slides"][1];
        let layer = one["layers"][0]["id"].clone();
        one["layers"][0]["blocks"] = (0..180).map(|_| text(&format!("<p>{}</p>", "x".repeat(4_900)))).collect();
        one["question"]["choices"] = (0..50).map(|i| json!({ "id": Id::new().to_string(), "text": { "es": i.to_string() }, "correct": i == 0, "feedbackLayer": layer })).collect();
        assert!(refused(v));
    }
}
