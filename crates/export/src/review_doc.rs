//! The review document: what a reviewer or subject expert reads and marks
//! up, as a PDF handout or a Word file.
//!
//! [`build`] turns a course into one plain list of [`Block`]s (headings,
//! pictures, paragraphs, lists). Both writers (the PDF page in
//! [`to_html`] and the Word file in `scormcraft-docx`) only draw that list,
//! so what the two say can't drift apart.
//!
//! A course is untrusted: everything that goes into the document is cleaned
//! on the way in (characters XML 1.0 forbids and ones that reorder text are
//! removed), slide text is cut down to paragraphs, lists, bold and italic,
//! and the writers escape what they write.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use scormcraft_core::schema::{
    Block as CourseBlock, BlockKind, ComparisonOperator, Course, Question, QuestionKind, ScalarValue, Slide, SlideKind, SlideLayer, Trigger,
    TriggerAction, TriggerEvent,
};
use scormcraft_core::Id;

/// Which parts of each slide go into the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parts {
    /// A picture of the slide.
    pub pictures: bool,
    /// The words on the slide.
    pub text: bool,
    pub notes: bool,
    /// The narration script (what the voice says).
    pub narration: bool,
    /// What pictures show, in words.
    pub alt_text: bool,
    /// What happens when learners click, hover and so on, in words.
    pub triggers: bool,
    /// Each layer of a slide, as its own picture and text.
    pub layers: bool,
    /// Quiz questions, with the answers and feedback.
    pub questions: bool,
}

impl Default for Parts {
    fn default() -> Self {
        Self { pictures: true, text: true, notes: true, narration: true, alt_text: true, triggers: true, layers: true, questions: true }
    }
}

impl Parts {
    /// The names a part goes by, in the order [`Parts::parse`] lists them.
    pub const NAMES: [&'static str; 8] = ["pictures", "text", "notes", "narration", "alt-text", "triggers", "layers", "questions"];

    fn flags(&mut self) -> [&mut bool; 8] {
        [&mut self.pictures, &mut self.text, &mut self.notes, &mut self.narration, &mut self.alt_text, &mut self.triggers, &mut self.layers, &mut self.questions]
    }

    /// Parts from a comma-separated list of [`Parts::NAMES`] (`all` for
    /// every part). `Err` names the first word that isn't one.
    pub fn parse(list: &str) -> Result<Self, String> {
        let mut parts = Parts { pictures: false, text: false, notes: false, narration: false, alt_text: false, triggers: false, layers: false, questions: false };
        for word in list.split(',').map(str::trim).filter(|w| !w.is_empty()) {
            if word == "all" {
                return Ok(Parts::default());
            }
            let Some(i) = Self::NAMES.iter().position(|n| *n == word) else {
                return Err(format!("{word:?} isn't a part of the document: use {} or all", Self::NAMES.join(", ")));
            };
            *parts.flags()[i] = true;
        }
        Ok(parts)
    }

    /// The names of the parts that are on.
    pub fn names(&self) -> Vec<&'static str> {
        let mut copy = *self;
        Self::NAMES.iter().zip(copy.flags()).filter(|(_, on)| **on).map(|(n, _)| *n).collect()
    }
}

/// The words the document uses around the course's own text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Labels {
    pub notes: &'static str,
    pub narration: &'static str,
    pub alt_text: &'static str,
    pub triggers: &'static str,
    pub on_slide: &'static str,
    pub question: &'static str,
    pub answers: &'static str,
    pub feedback: &'static str,
    pub layer: &'static str,
    pub slide: &'static str,
}

impl Default for Labels {
    fn default() -> Self {
        Self {
            notes: "Notes",
            narration: "Narration script",
            alt_text: "Alt text",
            triggers: "What happens",
            on_slide: "On the slide",
            question: "Question",
            answers: "Answers",
            feedback: "Feedback",
            layer: "Layer",
            slide: "Slide",
        }
    }
}

/// A piece of text in one style.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
}

impl Run {
    pub fn plain(text: impl Into<String>) -> Self {
        Run { text: text.into(), bold: false, italic: false }
    }
    pub fn bold(text: impl Into<String>) -> Self {
        Run { text: text.into(), bold: true, italic: false }
    }
}

/// Which picture: a slide, or a slide with one of its layers shown.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PictureKey {
    pub slide: Id,
    pub layer: Option<Id>,
}

/// One thing in the document, in reading order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// The course's title, once, at the top.
    Title(String),
    /// Level 1 is a scene, 2 a slide, 3 a layer or a part of a slide.
    /// `new_page` starts it on a page of its own.
    Heading { level: u8, text: String, new_page: bool },
    /// A picture of a slide, with a line under it. Without a picture file
    /// (none was taken) a writer leaves it out.
    Picture { key: PictureKey, caption: String },
    /// A small bold heading above the paragraphs of a part.
    Label(String),
    /// Runs of text. A `\n` inside is a line break.
    Paragraph(Vec<Run>),
    List { ordered: bool, items: Vec<Vec<Run>> },
}

impl Block {
    /// About how much it holds, in characters.
    fn length(&self) -> usize {
        let runs = |r: &[Run]| r.iter().map(|r| PER_COPY + r.text.len()).sum::<usize>();
        PER_COPY
            + match self {
                Block::Title(t) | Block::Label(t) | Block::Heading { text: t, .. } | Block::Picture { caption: t, .. } => t.len(),
                Block::Paragraph(r) => runs(r),
                Block::List { items, .. } => items.iter().map(|i| runs(i)).sum(),
            }
    }
}

/// The document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewDocument {
    pub title: String,
    /// The language the course's text was read in.
    pub language: String,
    pub blocks: Vec<Block>,
}

impl ReviewDocument {
    /// The pictures the document asks for, in order, each once.
    pub fn pictures(&self) -> Vec<PictureKey> {
        let mut seen = HashSet::new();
        self.blocks
            .iter()
            .filter_map(|b| match b {
                Block::Picture { key, .. } => Some(key.clone()),
                _ => None,
            })
            .filter(|k| seen.insert(k.clone()))
            .collect()
    }
}

/// Most blocks of a course walked for one slide, components included, so a
/// course that repeats a component thousands of times can't make a huge page.
const MAX_WALK: usize = 5_000;
/// Most that the copies of components may add up to in the whole document,
/// in characters, with [`PER_COPY`] for each object: a small file can hold a
/// huge number of copies.
const MAX_COPIED: usize = 20_000_000;
const PER_COPY: usize = 20;
/// Most characters the whole document holds, whatever they come from. No
/// real course is near it. It is looked at after each slide, so what one
/// slide writes still has to be about as long as the slide.
const MAX_DOCUMENT: usize = 40_000_000;
/// Longest a name for an object may be, in characters, when it is quoted.
const NAME_LEN: usize = 60;
/// Deepest the HTML of a text block is followed.
const HTML_DEPTH: usize = 40;
/// Most characters of one text block that are kept.
const MAX_TEXT_CHARS: usize = 20_000;

/// Make the document for `course`. `language` is the locale to read text in
/// (the course's own when `None`); a text the course has no version of in
/// that language falls back to the course's language, then to any.
pub fn build(course: &Course, parts: &Parts, language: Option<&str>, labels: &Labels) -> ReviewDocument {
    let language = language.unwrap_or(course.metadata.language.as_str()).to_owned();
    let cx = Cx::new(course, &language, labels);
    let title = cx.text(&course.metadata.title);
    // Finding the names walked the copies as well; the document starts afresh.
    cx.start_again();
    let mut blocks = vec![Block::Title(if title.is_empty() { "Untitled course".into() } else { title.clone() })];
    let mut number = 0usize;
    let mut written = 0usize;
    'course: for scene in &course.scenes {
        blocks.push(Block::Heading { level: 1, text: clean(&scene.name), new_page: false });
        for slide in &scene.slides {
            if written > MAX_DOCUMENT {
                let note = "This course is too long for one document, which stops here.";
                blocks.push(Block::Paragraph(vec![Run::italic_note(note)]));
                break 'course;
            }
            number += 1;
            let from = blocks.len();
            cx.slide(&mut blocks, slide, number, parts);
            written += blocks[from..].iter().map(Block::length).sum::<usize>();
        }
    }
    if cx.copies.get() == 0 {
        let note = "This course repeats its components so many times that some of the copies are left out of this document.";
        blocks.insert(1, Block::Paragraph(vec![Run::italic_note(note)]));
    }
    ReviewDocument { title: if title.is_empty() { "Untitled course".into() } else { title }, language, blocks }
}

pub(crate) struct Cx<'a> {
    course: &'a Course,
    lang: &'a str,
    labels: &'a Labels,
    fallback: &'a str,
    /// What to call each object, layer, slide and variable when a trigger
    /// refers to it.
    names: Names,
    /// What is left of [`MAX_COPIED`].
    copies: Cell<usize>,
    /// The question pools written so far, and the slide each is under.
    pools: RefCell<HashMap<Id, usize>>,
}

#[derive(Default)]
struct Names {
    blocks: HashMap<Id, String>,
    layers: HashMap<Id, String>,
    slides: HashMap<Id, String>,
    scenes: HashMap<Id, String>,
    variables: HashMap<Id, String>,
}

impl<'a> Cx<'a> {
    pub(crate) fn new(course: &'a Course, lang: &'a str, labels: &'a Labels) -> Self {
        let mut cx = Cx { course, lang, labels, fallback: course.metadata.language.as_str(), names: Names::default(), copies: Cell::new(MAX_COPIED), pools: RefCell::default() };
        let mut names = Names::default();
        for scene in &course.scenes {
            names.scenes.insert(scene.id.clone(), clean(&scene.name));
            for slide in &scene.slides {
                names.slides.insert(slide.id().clone(), clean(&slide.base.name));
                for layer in &slide.base.layers {
                    names.layers.insert(layer.id.clone(), clean(&layer.name));
                }
                for block in slide.base.blocks.iter().chain(slide.base.layers.iter().flat_map(|l| &l.blocks)) {
                    let mut left = MAX_WALK;
                    cx.walk(block, None, 0, &mut left, &mut |b, _| {
                        names.blocks.insert(b.base.id.clone(), cx.object_name(b));
                    });
                }
            }
        }
        for v in &course.variables {
            names.variables.insert(v.id.clone(), clean(&v.name));
        }
        cx.names = names;
        cx
    }

    pub(crate) fn text<const N: usize>(&self, t: &scormcraft_core::schema::Localized<N>) -> String {
        t.resolve(self.lang, self.fallback).map(clean).unwrap_or_default()
    }

    fn html<const N: usize>(&self, t: &scormcraft_core::schema::Localized<N>) -> Vec<Block> {
        t.resolve(self.lang, self.fallback).map(rich_text).unwrap_or_default()
    }

    /// Visit `block` and what it holds. A component instance is followed into
    /// its component, with the changes this copy makes. `f` gets the block
    /// as the copy shows it.
    fn walk(&self, block: &CourseBlock, changes: Option<&HashMap<Id, &scormcraft_core::schema::CopyOverride>>, depth: usize, left: &mut usize, f: &mut dyn FnMut(&CourseBlock, usize)) {
        if *left == 0 || depth > scormcraft_core::limits::MAX_COMPONENT_DEPTH + scormcraft_core::limits::MAX_GROUP_DEPTH {
            return;
        }
        *left -= 1;
        let mut shown = Cow::Borrowed(block);
        if let Some(c) = changes.and_then(|c| c.get(&block.base.id)) {
            apply(&mut shown, c);
        }
        if changes.is_some() {
            // Part of a copy.
            let after = self.copies.get().saturating_sub(PER_COPY + self.length(&shown));
            self.copies.set(after);
            if after == 0 {
                return;
            }
        }
        f(&shown, depth);
        match &shown.kind {
            BlockKind::ComponentInstance { component_id, changes: own } => {
                if let Some(component) = self.course.components.iter().find(|c| &c.id == component_id) {
                    let map: HashMap<Id, &scormcraft_core::schema::CopyOverride> = own.iter().map(|(k, v)| (k.clone(), v)).collect();
                    for inner in &component.blocks {
                        self.walk(inner, Some(&map), depth + 1, left, f);
                    }
                }
            }
            _ => {
                for child in shown.kind.children() {
                    self.walk(child, changes, depth + 1, left, f);
                }
            }
        }
    }

    /// Give the copies of components their full room again: finding the names
    /// walked them as well.
    pub(crate) fn start_again(&self) {
        self.copies.set(MAX_COPIED);
    }

    /// The objects `blocks` come down to, in order: groups opened, and each
    /// copy of a component as it shows.
    pub(crate) fn single_blocks<'b>(&self, blocks: impl IntoIterator<Item = &'b CourseBlock>) -> Vec<CourseBlock> {
        let mut out = Vec::new();
        let mut left = MAX_WALK;
        for top in blocks {
            self.walk(top, None, 0, &mut left, &mut |b, _| {
                if !matches!(b.kind, BlockKind::ComponentInstance { .. }) && b.kind.children().is_empty() {
                    out.push(b.clone());
                }
            });
        }
        out
    }

    /// How long the words of an object are.
    fn length(&self, b: &CourseBlock) -> usize {
        fn of<const N: usize>(cx: &Cx, t: Option<&scormcraft_core::schema::Localized<N>>) -> usize {
            t.and_then(|t| t.resolve(cx.lang, cx.fallback)).map_or(0, str::len)
        }
        /// What a click does is a sentence: some words, and a name or an address.
        const SENTENCE: usize = 400;
        let alt = of(self, b.base.a11y.as_ref().and_then(|a| a.alt_text.as_ref()));
        let click = match &b.kind {
            BlockKind::Button { action: Some(a), .. } => SENTENCE + a.target.as_ref().map_or(0, String::len),
            BlockKind::Hotspot { action: Some(a), .. } => SENTENCE + a.target.as_ref().map_or(0, String::len),
            _ => 0,
        };
        alt + click + b.base.name.as_ref().map_or(0, String::len) + match &b.kind {
            BlockKind::Text { content, .. } => of(self, Some(content)),
            BlockKind::Marker { label, content, .. } => of(self, Some(label)) + of(self, Some(content)),
            BlockKind::Button { label, .. } => of(self, Some(label)),
            BlockKind::Image { alt, .. } => of(self, Some(alt)),
            BlockKind::Hotspot { feedback, .. } => of(self, feedback.as_ref()),
            BlockKind::Chart { title, .. } => of(self, title.as_ref()),
            BlockKind::Slider { label, .. } | BlockKind::Dial { label, .. } => of(self, label.as_ref()),
            _ => 0,
        }
    }

    /// A short name for an object, to point at it in words.
    fn object_name(&self, b: &CourseBlock) -> String {
        let words = |t: String| {
            let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
            if t.chars().count() > NAME_LEN { format!("{}…", t.chars().take(NAME_LEN).collect::<String>()) } else { t }
        };
        let kind = b.kind.type_name().replace('-', " ");
        let said = match b.base.name.as_deref().map(clean).filter(|n| !n.is_empty()) {
            Some(n) => words(n),
            None => match &b.kind {
                BlockKind::Text { content, .. } => words(plain(&content.resolve(self.lang, self.fallback).map(rich_text).unwrap_or_default())),
                BlockKind::Button { label, .. } => words(self.text(label)),
                BlockKind::Marker { label, .. } => words(self.text(label)),
                _ => String::new(),
            },
        };
        if said.is_empty() { format!("the {kind}") } else { format!("the {kind} “{said}”") }
    }

    /// What a button or hotspot does when clicked, in words.
    fn click_actions<'b>(&self, blocks: impl Iterator<Item = &'b CourseBlock>) -> Vec<String> {
        use scormcraft_core::schema::{ButtonActionType, HotspotActionType};
        let mut out = Vec::new();
        let mut left = MAX_WALK;
        let slide = |t: &Option<String>| t.as_deref().and_then(|t| Id::try_from(t).ok()).map(|id| self.slide_name(&id)).unwrap_or_else(|| "a slide that is no longer there".into());
        for top in blocks {
            self.walk(top, None, 0, &mut left, &mut |b, _| {
                let what = match &b.kind {
                    BlockKind::Button { action: Some(a), .. } => Some(match a.kind {
                        ButtonActionType::GoToSlide => format!("go to {}", slide(&a.target)),
                        ButtonActionType::OpenUrl => format!("open the web address {}", clean(a.target.as_deref().unwrap_or(""))),
                        ButtonActionType::NextSlide => "go to the next slide".into(),
                        ButtonActionType::PrevSlide => "go back a slide".into(),
                        ButtonActionType::Submit => "submit the answer".into(),
                    }),
                    BlockKind::Hotspot { action: Some(a), .. } => Some(match a.kind {
                        HotspotActionType::GoToSlide => format!("go to {}", slide(&a.target)),
                        HotspotActionType::ShowLayer => format!("show {}", a.target.as_deref().and_then(|t| Id::try_from(t).ok()).map_or("a layer that is no longer there".into(), |id| self.layer_name(&id))),
                        HotspotActionType::ShowFeedback => "show its message".into(),
                    }),
                    _ => None,
                };
                if let Some(what) = what {
                    out.push(format!("When the learner clicks {}, then {what}.", self.object_name(b)));
                }
            });
        }
        out
    }

    fn slide(&self, out: &mut Vec<Block>, slide: &Slide, number: usize, parts: &Parts) {
        let l = self.labels;
        let kind = match &slide.kind {
            SlideKind::Content => "",
            SlideKind::Quiz { .. } => " (question)",
            SlideKind::QuizPool { .. } => " (question pool)",
            SlideKind::Results { .. } => " (results)",
        };
        let name = clean(&slide.base.name);
        out.push(Block::Heading { level: 2, text: format!("{} {number}: {name}{kind}", l.slide), new_page: true });
        if parts.pictures {
            out.push(Block::Picture { key: PictureKey { slide: slide.id().clone(), layer: None }, caption: format!("{} {number}", l.slide) });
        }
        if parts.text {
            let mut found = Vec::new();
            self.texts(slide.base.blocks.iter(), &mut found);
            self.part(out, l.on_slide, found);
        }
        if parts.alt_text {
            let alts = self.alt_texts(slide.base.blocks.iter());
            self.list_part(out, l.alt_text, alts);
        }
        if parts.notes {
            if let Some(n) = slide.base.notes.as_deref().map(clean).filter(|n| !n.is_empty()) {
                out.push(Block::Label(l.notes.into()));
                out.extend(paragraphs(&n));
            }
        }
        if parts.narration {
            if let Some(script) = self.narration(slide) {
                out.push(Block::Label(l.narration.into()));
                out.extend(paragraphs(&script));
            }
        }
        if parts.triggers {
            let mut sentences = self.click_actions(slide.base.blocks.iter());
            sentences.extend(slide.base.triggers.iter().map(|t| self.trigger(t)));
            self.list_part(out, l.triggers, sentences);
        }
        if parts.questions {
            match &slide.kind {
                SlideKind::Quiz { question } => self.question(out, question, None),
                SlideKind::QuizPool { pool_id } => {
                    if let Some(pool) = self.course.question_pools.iter().find(|p| &p.id == pool_id) {
                        out.push(Block::Label(format!("{} “{}”: asks {} of {}", pool.name_label(), clean(&pool.name), pool.draw_count, pool.questions.len())));
                        // Many slides can ask from one pool; its questions are written once.
                        let first = *self.pools.borrow_mut().entry(pool.id.clone()).or_insert(number);
                        if first == number {
                            for (i, q) in pool.questions.iter().enumerate() {
                                self.question(out, q, Some(i + 1));
                            }
                        } else {
                            out.push(Block::Paragraph(vec![Run::plain(format!("Its questions are under {} {first}.", l.slide.to_lowercase()))]));
                        }
                    }
                }
                SlideKind::Results { passing_score, show_score, show_pass_fail, .. } => {
                    let mut line = format!("Passing score {}%.", clean_number(*passing_score));
                    if !show_score {
                        line.push_str(" The score is not shown.");
                    }
                    if !show_pass_fail {
                        line.push_str(" Pass or fail is not shown.");
                    }
                    out.push(Block::Paragraph(vec![Run::plain(line)]));
                }
                SlideKind::Content => {}
            }
        }
        if parts.layers {
            for layer in &slide.base.layers {
                self.layer(out, slide, layer, number, parts);
            }
        }
    }

    fn layer(&self, out: &mut Vec<Block>, slide: &Slide, layer: &SlideLayer, number: usize, parts: &Parts) {
        let l = self.labels;
        let name = clean(&layer.name);
        let mut how = Vec::new();
        if layer.visible {
            how.push("shown when the slide opens");
        }
        if layer.is_dialog {
            how.push("a pop-up that dims the slide");
        }
        let suffix = if how.is_empty() { String::new() } else { format!(" ({})", how.join(", ")) };
        out.push(Block::Heading { level: 3, text: format!("{} “{name}” of {} {number}{suffix}", l.layer, l.slide.to_lowercase()), new_page: false });
        if parts.pictures {
            out.push(Block::Picture { key: PictureKey { slide: slide.id().clone(), layer: Some(layer.id.clone()) }, caption: format!("{} {number} with the layer “{name}”", l.slide) });
        }
        if parts.text {
            let mut found = Vec::new();
            self.texts(layer.blocks.iter(), &mut found);
            self.part(out, l.on_slide, found);
        }
        if parts.alt_text {
            let alts = self.alt_texts(layer.blocks.iter());
            self.list_part(out, l.alt_text, alts);
        }
        if parts.triggers {
            let clicks = self.click_actions(layer.blocks.iter());
            self.list_part(out, l.triggers, clicks);
        }
    }

    /// A labelled part of a slide, if it has anything.
    fn part(&self, out: &mut Vec<Block>, label: &str, blocks: Vec<Block>) {
        if !blocks.is_empty() {
            out.push(Block::Label(label.into()));
            out.extend(blocks);
        }
    }

    fn list_part(&self, out: &mut Vec<Block>, label: &str, items: Vec<String>) {
        if !items.is_empty() {
            out.push(Block::Label(label.into()));
            out.push(Block::List { ordered: false, items: items.into_iter().map(|s| vec![Run::plain(s)]).collect() });
        }
    }

    /// The words of the blocks, as paragraphs and lists.
    fn texts<'b>(&self, blocks: impl Iterator<Item = &'b CourseBlock>, out: &mut Vec<Block>) {
        let mut left = MAX_WALK;
        for top in blocks {
            self.walk(top, None, 0, &mut left, &mut |b, _| match &b.kind {
                BlockKind::Text { content, .. } => out.extend(self.html(content)),
                BlockKind::Button { label, .. } => {
                    let t = self.text(label);
                    if !t.is_empty() {
                        out.push(Block::Paragraph(vec![Run::bold("Button: "), Run::plain(t)]));
                    }
                }
                BlockKind::Marker { label, content, .. } => {
                    let mut body = self.html(content);
                    let title = self.text(label);
                    if !title.is_empty() || !body.is_empty() {
                        out.push(Block::Paragraph(vec![Run::bold("Marker: "), Run::plain(title)]));
                        out.append(&mut body);
                    }
                }
                BlockKind::Hotspot { feedback: Some(f), .. } => {
                    let mut body = self.html(f);
                    if !body.is_empty() {
                        out.push(Block::Paragraph(vec![Run::bold("Hotspot message:")]));
                        out.append(&mut body);
                    }
                }
                BlockKind::Chart { title: Some(t), .. } => {
                    let t = self.text(t);
                    if !t.is_empty() {
                        out.push(Block::Paragraph(vec![Run::bold("Chart: "), Run::plain(t)]));
                    }
                }
                BlockKind::Slider { label: Some(t), .. } | BlockKind::Dial { label: Some(t), .. } => {
                    let t = self.text(t);
                    if !t.is_empty() {
                        out.push(Block::Paragraph(vec![Run::bold(format!("{}: ", b.kind.type_name())), Run::plain(t)]));
                    }
                }
                _ => {}
            });
        }
    }

    fn alt_texts<'b>(&self, blocks: impl Iterator<Item = &'b CourseBlock>) -> Vec<String> {
        let mut out = Vec::new();
        let mut left = MAX_WALK;
        for top in blocks {
            self.walk(top, None, 0, &mut left, &mut |b, _| {
                let a11y = b.base.a11y.as_ref();
                let own = a11y.and_then(|a| a.alt_text.as_ref()).map(|t| self.text(t)).filter(|t| !t.is_empty());
                let shown = match &b.kind {
                    BlockKind::Image { alt, .. } => own.or_else(|| Some(self.text(alt)).filter(|t| !t.is_empty())),
                    _ => own,
                };
                let name = self.object_name(b);
                match shown {
                    Some(t) => out.push(format!("{}: {t}", capitalize(&name))),
                    None if matches!(b.kind, BlockKind::Image { .. }) => {
                        let how = if a11y.is_some_and(|a| a.decorative) { "marked decorative, so it has no alt text" } else { "has no alt text" };
                        out.push(format!("{} {how}", capitalize(&name)));
                    }
                    None => {}
                }
            });
        }
        out
    }

    /// The script the voice reads: what a generated voice was given, else the
    /// slide's speech text, else its subtitles.
    pub(crate) fn narration(&self, slide: &Slide) -> Option<String> {
        let from_audio = slide.base.audio.as_ref().and_then(|a| {
            let by_locale = |lang: &str| a.generated.iter().find(|(k, _)| k.as_str() == lang).map(|(_, g)| clean(&g.text));
            by_locale(self.lang).or_else(|| by_locale(self.fallback)).filter(|t| !t.is_empty()).or_else(|| {
                let cues = |lang: &str| a.captions.iter().find(|(k, _)| k.as_str() == lang).map(|(_, c)| c.iter().map(|c| clean(&c.text)).collect::<Vec<_>>().join(" "));
                cues(self.lang).or_else(|| cues(self.fallback)).filter(|t| !t.is_empty())
            })
        });
        from_audio.or_else(|| {
            let tts = slide.base.tts.as_ref().filter(|t| t.enabled)?;
            let text = tts.text.as_deref().map(clean).filter(|t| !t.is_empty());
            text.or_else(|| tts.use_notes.then(|| slide.base.notes.as_deref().map(clean)).flatten().filter(|t| !t.is_empty()))
        })
    }

    fn question(&self, out: &mut Vec<Block>, q: &Question, number: Option<usize>) {
        let l = self.labels;
        let heading = match number {
            Some(n) => format!("{} {n}", l.question),
            None => l.question.to_owned(),
        };
        let mut head = vec![Run::bold(format!("{heading}: ")), Run::plain(self.text(&q.base.prompt))];
        let kind = match &q.kind {
            QuestionKind::MultipleChoice { allow_multiple: true, .. } => "choose all that apply",
            QuestionKind::MultipleChoice { .. } => "choose one",
            QuestionKind::TrueFalse { .. } => "true or false",
            QuestionKind::Matching { .. } => "match each pair",
            QuestionKind::FillInBlank { .. } => "type the answer",
            QuestionKind::DragDrop { .. } => "drag each item to its place",
            QuestionKind::Sequence { .. } => "put in order",
        };
        head.push(Run::plain(format!(" ({kind}; {} points)", clean_number(q.base.points))));
        out.push(Block::Paragraph(head));
        let correct = |text: String, ok: bool, feedback: Option<String>| {
            let mut runs = vec![if ok { Run::bold("Correct: ") } else { Run::plain("") }, Run::plain(text)];
            if let Some(f) = feedback.filter(|f| !f.is_empty()) {
                runs.push(Run { text: format!(" — feedback: {f}"), bold: false, italic: true });
            }
            runs
        };
        let fb = |t: &Option<scormcraft_core::schema::LocalizedString>| t.as_ref().map(|t| self.text(t));
        let mut items: Vec<Vec<Run>> = Vec::new();
        let mut ordered = false;
        match &q.kind {
            QuestionKind::MultipleChoice { choices, .. } => {
                items.extend(choices.iter().map(|c| correct(self.text(&c.text), c.correct, fb(&c.feedback))));
            }
            QuestionKind::TrueFalse { correct_answer } => {
                items.push(vec![Run::bold("Correct answer: "), Run::plain(if *correct_answer { "True" } else { "False" })]);
            }
            QuestionKind::Matching { pairs } => {
                items.extend(pairs.iter().map(|p| correct(format!("{} → {}", self.text(&p.prompt), self.text(&p.matches)), true, fb(&p.feedback))));
            }
            QuestionKind::FillInBlank { accepted_answers, case_sensitive } => {
                items.extend(accepted_answers.iter().map(|a| correct(clean(&a.value), true, fb(&a.feedback))));
                if *case_sensitive {
                    items.push(vec![Run::italic_note("Capital letters must match.")]);
                }
            }
            QuestionKind::DragDrop { items: drags, zones } => {
                // By zone, each item once: nothing keeps two zones from sharing an id.
                let mut held: HashMap<&str, Vec<String>> = HashMap::new();
                for d in drags {
                    held.entry(d.zone.as_str()).or_default().push(self.text(&d.label));
                }
                for z in zones {
                    let inside = held.remove(z.id.as_str()).unwrap_or_default();
                    items.push(correct(format!("{}: {}", self.text(&z.label), inside.join(", ")), true, fb(&z.feedback)));
                }
            }
            QuestionKind::Sequence { steps } => {
                ordered = true;
                items.extend(steps.iter().map(|s| vec![Run::plain(self.text(&s.text))]));
            }
        }
        if !items.is_empty() {
            out.push(Block::Label(if ordered { "Right order".into() } else { l.answers.to_owned() }));
            out.push(Block::List { ordered, items });
        }
        if let Some(f) = &q.base.feedback {
            let mut lines = Vec::new();
            if let Some(t) = f.correct.as_ref().map(|t| self.text(t)).filter(|t| !t.is_empty()) {
                lines.push(vec![Run::bold("When right: "), Run::plain(t)]);
            }
            if let Some(t) = f.incorrect.as_ref().map(|t| self.text(t)).filter(|t| !t.is_empty()) {
                lines.push(vec![Run::bold("When wrong: "), Run::plain(t)]);
            }
            for (id, when) in [(&f.correct_layer, "right"), (&f.incorrect_layer, "wrong"), (&f.try_again_layer, "wrong with tries left")] {
                if let Some(name) = id.as_ref().and_then(|id| self.names.layers.get(id)) {
                    lines.push(vec![Run::bold(format!("When {when}: ")), Run::plain(format!("shows the layer “{name}”"))]);
                }
            }
            if !lines.is_empty() {
                out.push(Block::Label(l.feedback.into()));
                out.push(Block::List { ordered: false, items: lines });
            }
        }
    }

    // ---- triggers in words ----

    fn object(&self, id: &Id) -> String {
        self.names.blocks.get(id).cloned().unwrap_or_else(|| "an object that is no longer there".into())
    }
    fn layer_name(&self, id: &Id) -> String {
        self.names.layers.get(id).map_or("a layer that is no longer there".into(), |n| format!("the layer “{n}”"))
    }
    fn slide_name(&self, id: &Id) -> String {
        self.names.slides.get(id).map_or("a slide that is no longer there".into(), |n| format!("the slide “{n}”"))
    }
    fn variable(&self, id: &Id) -> String {
        self.names.variables.get(id).map_or("a variable that is no longer there".into(), |n| format!("“{n}”"))
    }

    fn trigger(&self, t: &Trigger) -> String {
        let mut s = String::new();
        if let Some(n) = t.name.as_deref().map(clean).filter(|n| !n.is_empty()) {
            let _ = write!(s, "{n}: ");
        }
        let _ = write!(s, "When {}", self.event(&t.event));
        let mut conds: Vec<String> = Vec::new();
        for (i, c) in t.conditions.iter().enumerate() {
            let against = match &c.compare_variable_id {
                Some(v) => self.variable(v),
                None => value(&c.value),
            };
            let joiner = if i == 0 { "" } else if c.logic_operator == Some(scormcraft_core::schema::LogicOperator::Or) { "or " } else { "and " };
            conds.push(format!("{joiner}{} {} {against}", self.variable(&c.variable_id), operator(c.operator)));
        }
        for c in &t.state_conditions {
            let joiner = if conds.is_empty() { "" } else { "and " };
            conds.push(format!("{joiner}{} {} the state “{}”", self.object(&c.target_id), if c.negate { "is not in" } else { "is in" }, clean(&c.state)));
        }
        if !conds.is_empty() {
            let _ = write!(s, ", and {}", conds.join(" "));
        }
        let actions: Vec<String> = t.actions.iter().map(|a| self.action(a)).collect();
        let _ = write!(s, ", then {}.", actions.join(", then "));
        if t.once {
            s.push_str(" Only once each time the slide is opened.");
        }
        if !t.enabled {
            s.push_str(" (Turned off.)");
        }
        s
    }

    fn event(&self, e: &TriggerEvent) -> String {
        use scormcraft_core::schema::SwipeDirection;
        match e {
            TriggerEvent::Click { target_id } => format!("the learner clicks {}", self.object(target_id)),
            TriggerEvent::Hover { target_id } => format!("the learner points at {}", self.object(target_id)),
            TriggerEvent::SlideStart => "the slide starts".into(),
            TriggerEvent::SlideEnd => "the slide ends".into(),
            TriggerEvent::TimelineEnd => "the timeline ends".into(),
            TriggerEvent::TimelineReach { cue_point_id, time, layer_id } => {
                let at = match (time, cue_point_id) {
                    (Some(ms), _) => format!("{} seconds", clean_number(ms / 1000.0)),
                    (None, Some(_)) => "a marked point".into(),
                    (None, None) => "a point".into(),
                };
                match layer_id {
                    Some(l) => format!("the timeline of {} reaches {at}", self.layer_name(l)),
                    None => format!("the timeline reaches {at}"),
                }
            }
            TriggerEvent::LayerStart { layer_id } => format!("{} is shown", self.layer_name(layer_id)),
            TriggerEvent::StateChange { target_id, state } => match state {
                Some(s) => format!("{} changes to the state “{}”", self.object(target_id), clean(s)),
                None => format!("{} changes state", self.object(target_id)),
            },
            TriggerEvent::NextButton => "the learner presses Next".into(),
            TriggerEvent::PrevButton => "the learner presses Previous".into(),
            TriggerEvent::VariableChange { variable_id } => format!("the variable {} changes", self.variable(variable_id)),
            TriggerEvent::MediaComplete { object_id } => format!("{} finishes playing", self.object(object_id)),
            TriggerEvent::MotionComplete { .. } => "a motion path finishes".into(),
            TriggerEvent::DragDrop { source_id, target_id } => format!("{} is dropped on {}", self.object(source_id), self.object(target_id)),
            TriggerEvent::KeyPress { key } => format!("the learner presses the {} key", clean(key)),
            TriggerEvent::Swipe { direction } => format!(
                "the learner swipes {}",
                match direction {
                    SwipeDirection::Left => "left",
                    SwipeDirection::Right => "right",
                    SwipeDirection::Up => "up",
                    SwipeDirection::Down => "down",
                }
            ),
            TriggerEvent::QuizPass { .. } => "the learner answers the question right".into(),
            TriggerEvent::QuizFail { .. } => "the learner answers the question wrong".into(),
        }
    }

    fn action(&self, a: &TriggerAction) -> String {
        use scormcraft_core::schema::{FeedbackStyle, NavDirection, SetOperator};
        let nav = |d: &NavDirection| match d {
            NavDirection::Next => "Next",
            NavDirection::Prev => "Previous",
            NavDirection::Both => "Next and Previous",
        };
        match a {
            TriggerAction::GoToSlide { slide_id } => format!("go to {}", self.slide_name(slide_id)),
            TriggerAction::GoToScene { scene_id } => format!("go to the scene {}", self.names.scenes.get(scene_id).map_or("that is no longer there".into(), |n| format!("“{n}”"))),
            TriggerAction::NextSlide => "go to the next slide".into(),
            TriggerAction::PrevSlide => "go back a slide".into(),
            TriggerAction::ShowLayer { layer_id } => format!("show {}", self.layer_name(layer_id)),
            TriggerAction::HideLayer { layer_id } => format!("hide {}", self.layer_name(layer_id)),
            TriggerAction::ToggleLayer { layer_id } => format!("show or hide {}", self.layer_name(layer_id)),
            TriggerAction::SetVariable { variable_id, value: v, operator } => {
                let name = self.variable(variable_id);
                match operator {
                    SetOperator::Set => format!("set {name} to {}", value(v)),
                    SetOperator::Add => format!("add {} to {name}", value(v)),
                    SetOperator::Subtract => format!("subtract {} from {name}", value(v)),
                    SetOperator::Multiply => format!("multiply {name} by {}", value(v)),
                    SetOperator::Toggle => format!("switch {name} between true and false"),
                }
            }
            TriggerAction::SubmitResults => "send the results".into(),
            TriggerAction::PlayMedia { object_id } => format!("play {}", self.object(object_id)),
            TriggerAction::PauseMedia { object_id } => format!("pause {}", self.object(object_id)),
            TriggerAction::PauseTimeline => "pause the timeline".into(),
            TriggerAction::ResumeTimeline => "resume the timeline".into(),
            TriggerAction::RestartTimeline => "restart the timeline".into(),
            TriggerAction::OpenUrl { url, .. } => format!("open the web address {}", clean(url)),
            TriggerAction::PlayAudio { src } => format!("play the sound {}", clean(src.as_str())),
            TriggerAction::ShowFeedback { message, style } => format!(
                "show the {} message “{}”",
                match style {
                    FeedbackStyle::Success => "success",
                    FeedbackStyle::Error => "error",
                    FeedbackStyle::Info => "information",
                },
                self.text(message)
            ),
            TriggerAction::AddClass { target_id, class_name } => format!("give {} the style class “{}”", self.object(target_id), clean(class_name)),
            TriggerAction::SetState { target_id, state } => format!("change {} to the state “{}”", self.object(target_id), clean(state)),
            TriggerAction::LockNavigation { direction } => format!("turn off the {} button", nav(direction)),
            TriggerAction::UnlockNavigation { direction } => format!("turn on the {} button", nav(direction)),
            TriggerAction::ExitCourse => "end the course".into(),
            TriggerAction::MoveAlongPath { .. } => "move the object along its path".into(),
            TriggerAction::OpenLightbox { slide_id } => format!("open {} in a pop-up", self.slide_name(slide_id)),
            TriggerAction::RestartCourse => "start the course over".into(),
            TriggerAction::RunJavaScript { .. } => "run JavaScript".into(),
        }
    }
}

impl Run {
    fn italic_note(text: &str) -> Run {
        Run { text: text.into(), bold: false, italic: true }
    }
}

trait PoolLabel {
    fn name_label(&self) -> &'static str;
}
impl PoolLabel for scormcraft_core::schema::QuestionPool {
    fn name_label(&self) -> &'static str {
        "Question pool"
    }
}

/// The block as a copy shows it. Only a block whose words change is cloned.
fn apply(b: &mut Cow<CourseBlock>, c: &scormcraft_core::schema::CopyOverride) {
    if c.visible == Some(false) || !matches!(b.kind, BlockKind::Text { .. } | BlockKind::Marker { .. } | BlockKind::Button { .. } | BlockKind::Image { .. }) {
        return;
    }
    match &mut b.to_mut().kind {
        BlockKind::Text { content, .. } => {
            if let Some(x) = &c.content {
                *content = x.clone();
            }
        }
        BlockKind::Marker { content, label, .. } => {
            if let Some(x) = &c.content {
                *content = x.clone();
            }
            if let Some(x) = &c.label {
                *label = x.clone();
            }
        }
        BlockKind::Button { label, .. } => {
            if let Some(x) = &c.label {
                *label = x.clone();
            }
        }
        BlockKind::Image { alt, .. } => {
            if let Some(x) = &c.alt {
                *alt = x.clone();
            }
        }
        _ => {}
    }
}

fn operator(o: ComparisonOperator) -> &'static str {
    match o {
        ComparisonOperator::Eq => "is",
        ComparisonOperator::Ne => "is not",
        ComparisonOperator::Gt => "is more than",
        ComparisonOperator::Lt => "is less than",
        ComparisonOperator::Ge => "is at least",
        ComparisonOperator::Le => "is at most",
    }
}

fn value(v: &ScalarValue) -> String {
    match v {
        ScalarValue::Bool(b) => b.to_string(),
        ScalarValue::Number(n) => clean_number(*n),
        ScalarValue::String(s) => format!("“{}”", clean(s)),
    }
}

fn clean_number(n: f64) -> String {
    if !n.is_finite() {
        return "0".into();
    }
    if n.fract() == 0.0 { format!("{n:.0}") } else { format!("{n:.2}").trim_end_matches('0').trim_end_matches('.').to_owned() }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Text with the characters removed that an XML 1.0 file can't hold (most
/// control characters, `U+FFFE` and `U+FFFF`), and ones that reorder or hide
/// text. Line ends become `\n`. Nothing is escaped: the writers do that.
pub fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\n' | '\t' => out.push(c),
            c if is_xml_char(c) && !is_reordering(c) => out.push(c),
            _ => {}
        }
    }
    out
}

/// Whether XML 1.0 allows `c`: tab, line feed, carriage return and the
/// characters from space up, except the two that aren't characters.
pub fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
        // C1 controls are allowed by XML but are junk in text.
        && !matches!(c, '\u{7F}'..='\u{9F}')
}

fn is_reordering(c: char) -> bool {
    matches!(c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2069 | 0xFEFF | 0xE0000..=0xE007F)
}

/// A plain-text value split into paragraphs at blank lines; single line ends
/// stay as line breaks.
fn paragraphs(text: &str) -> Vec<Block> {
    text.split("\n\n")
        .map(|p| p.trim_matches('\n'))
        .filter(|p| !p.trim().is_empty())
        .map(|p| Block::Paragraph(vec![Run::plain(p.trim_end())]))
        .collect()
}

/// The text of blocks, for naming things.
fn plain(blocks: &[Block]) -> String {
    let mut out = String::new();
    for b in blocks {
        let runs: Vec<&Run> = match b {
            Block::Paragraph(r) => r.iter().collect(),
            Block::List { items, .. } => items.iter().flatten().collect(),
            _ => continue,
        };
        for r in runs {
            out.push_str(&r.text);
        }
        out.push(' ');
    }
    out.trim().to_owned()
}

// ---------------------------------------------------------------------------
// Slide text: HTML down to paragraphs, lists, bold and italic.
// ---------------------------------------------------------------------------

/// Rich text (the HTML of a text block) as paragraphs and lists. Only
/// paragraphs, line breaks, lists, bold and italic are kept; every other tag
/// is dropped but its words stay, and scripts, styles and the like are dropped
/// with their contents. Nothing in the HTML is ever followed or fetched.
pub fn rich_text(html: &str) -> Vec<Block> {
    use scraper::Html;
    if scormcraft_core::html_nests_too_deeply(html) {
        return vec![Block::Paragraph(vec![Run::italic_note("(This text is too deeply nested to show here.)")])];
    }
    let html: String = html.chars().take(MAX_TEXT_CHARS).collect();
    let fragment = Html::parse_fragment(&clean(&html));
    let mut w = Walker { out: Vec::new(), runs: Vec::new(), list: None };
    w.node(fragment.tree.root(), Style::default(), 0);
    w.flush();
    w.out
}

#[derive(Clone, Copy, Default)]
struct Style {
    bold: bool,
    italic: bool,
}

struct Walker {
    out: Vec<Block>,
    runs: Vec<Run>,
    /// The list being read, and its items so far.
    list: Option<(bool, Vec<Vec<Run>>)>,
}

impl Walker {
    fn text(&mut self, text: &str, style: Style) {
        // As a browser sets it: white space runs become one space.
        let mut collapsed = String::with_capacity(text.len());
        let mut space = false;
        for c in text.chars() {
            if c.is_whitespace() {
                space = true;
            } else {
                if space {
                    collapsed.push(' ');
                    space = false;
                }
                collapsed.push(c);
            }
        }
        if space {
            collapsed.push(' ');
        }
        if collapsed.is_empty() {
            return;
        }
        // No space at the start of a line.
        if collapsed.starts_with(' ') && self.runs.last().is_none_or(|r| r.text.is_empty() || r.text.ends_with(['\n', ' '])) {
            collapsed.remove(0);
        }
        if collapsed.is_empty() {
            return;
        }
        match self.runs.last_mut() {
            Some(last) if last.bold == style.bold && last.italic == style.italic => last.text.push_str(&collapsed),
            _ => self.runs.push(Run { text: collapsed, bold: style.bold, italic: style.italic }),
        }
    }

    /// End the paragraph, or list item, being read.
    fn flush(&mut self) {
        let mut runs = std::mem::take(&mut self.runs);
        if let Some(last) = runs.last_mut() {
            last.text = last.text.trim_end().to_owned();
        }
        runs.retain(|r| !r.text.is_empty());
        if runs.is_empty() {
            return;
        }
        match &mut self.list {
            Some((_, items)) => items.push(runs),
            None => self.out.push(Block::Paragraph(runs)),
        }
    }

    fn end_list(&mut self) {
        self.flush();
        if let Some((ordered, items)) = self.list.take() {
            if !items.is_empty() {
                self.out.push(Block::List { ordered, items });
            }
        }
    }

    fn node(&mut self, node: ego_tree::NodeRef<'_, scraper::Node>, style: Style, depth: usize) {
        use scraper::Node;
        if depth > HTML_DEPTH {
            return;
        }
        match node.value() {
            Node::Text(t) => self.text(&t.text, style),
            Node::Element(e) => {
                let name = e.name();
                match name {
                    "script" | "style" | "template" | "noscript" | "iframe" | "object" | "embed" | "svg" | "math" | "head" | "title" | "textarea" | "select" | "audio" | "video" => {}
                    "br" => {
                        if let Some(last) = self.runs.last_mut() {
                            last.text = last.text.trim_end_matches(' ').to_owned();
                            last.text.push('\n');
                        }
                    }
                    "ul" | "ol" => {
                        self.end_list();
                        self.list = Some((name == "ol", Vec::new()));
                        self.children(node, style, depth);
                        self.end_list();
                    }
                    "li" => {
                        self.flush();
                        if self.list.is_none() {
                            self.list = Some((false, Vec::new()));
                            self.children(node, style, depth);
                            self.end_list();
                        } else {
                            self.children(node, style, depth);
                            self.flush();
                        }
                    }
                    "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" | "section" | "article" | "header" | "footer" | "tr" | "pre" | "table" | "figure" | "figcaption" | "dd" | "dt" => {
                        self.flush();
                        let heading = name.len() == 2 && name.starts_with('h');
                        self.children(node, Style { bold: style.bold || heading, ..style }, depth);
                        self.flush();
                    }
                    "b" | "strong" => self.children(node, Style { bold: true, ..style }, depth),
                    "i" | "em" | "cite" | "dfn" => self.children(node, Style { italic: true, ..style }, depth),
                    "td" | "th" => {
                        self.children(node, style, depth);
                        self.text(" ", style);
                    }
                    _ => self.children(node, style, depth),
                }
            }
            Node::Document | Node::Fragment => self.children(node, style, depth),
            _ => {}
        }
    }

    fn children(&mut self, node: ego_tree::NodeRef<'_, scraper::Node>, style: Style, depth: usize) {
        for child in node.children() {
            self.node(child, style, depth + 1);
        }
    }
}

// ---------------------------------------------------------------------------
// HTML, for the PDF.
// ---------------------------------------------------------------------------

/// Escape text for HTML: `&`, `<`, `>`, and both quotes.
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in clean(s).chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// A picture to put in the page: its type and bytes.
#[derive(Debug, Clone)]
pub struct PictureData {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// The page a browser prints as the PDF. It holds its pictures itself (as
/// `data:` addresses) and its policy lets it load nothing else and run no
/// script, so printing it can't reach the network or the computer's files.
pub fn to_html(doc: &ReviewDocument, pictures: &HashMap<PictureKey, PictureData>) -> String {
    use base64::Engine;
    let mut body = String::new();
    let runs = |out: &mut String, runs: &[Run]| {
        for r in runs {
            let text = escape_html(&r.text).replace('\n', "<br>");
            match (r.bold, r.italic) {
                (true, true) => {
                    let _ = write!(out, "<b><i>{text}</i></b>");
                }
                (true, false) => {
                    let _ = write!(out, "<b>{text}</b>");
                }
                (false, true) => {
                    let _ = write!(out, "<i>{text}</i>");
                }
                (false, false) => out.push_str(&text),
            }
        }
    };
    for b in &doc.blocks {
        match b {
            Block::Title(t) => {
                let _ = write!(body, "<h1 class=\"title\">{}</h1>", escape_html(t));
            }
            Block::Heading { level, text, new_page } => {
                let tag = match level {
                    1 => "h2",
                    2 => "h3",
                    _ => "h4",
                };
                let class = if *new_page { " class=\"page\"" } else { "" };
                let _ = write!(body, "<{tag}{class}>{}</{tag}>", escape_html(text));
            }
            Block::Picture { key, caption } => {
                if let Some(p) = pictures.get(key) {
                    let data = base64::engine::general_purpose::STANDARD.encode(&p.bytes);
                    let _ = write!(
                        body,
                        "<figure><img src=\"data:{};base64,{data}\" width=\"{}\" height=\"{}\" alt=\"{}\"><figcaption>{}</figcaption></figure>",
                        p.mime,
                        p.width,
                        p.height,
                        escape_html(caption),
                        escape_html(caption)
                    );
                }
            }
            Block::Label(t) => {
                let _ = write!(body, "<h5>{}</h5>", escape_html(t));
            }
            Block::Paragraph(r) => {
                body.push_str("<p>");
                runs(&mut body, r);
                body.push_str("</p>");
            }
            Block::List { ordered, items } => {
                let tag = if *ordered { "ol" } else { "ul" };
                let _ = write!(body, "<{tag}>");
                for item in items {
                    body.push_str("<li>");
                    runs(&mut body, item);
                    body.push_str("</li>");
                }
                let _ = write!(body, "</{tag}>");
            }
        }
    }
    format!(
        "<!DOCTYPE html><html lang=\"{}\"><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'\">\
         <title>{}</title><style>{STYLE}</style></head><body>{body}</body></html>",
        escape_html(&doc.language),
        escape_html(&doc.title)
    )
}

const STYLE: &str = "@page{size:A4;margin:16mm}\
body{font:11pt/1.4 system-ui,-apple-system,'Segoe UI',Helvetica,Arial,sans-serif;color:#111;margin:0}\
.title{font-size:24pt;margin:0 0 12pt}\
h2{font-size:16pt;margin:18pt 0 6pt;border-bottom:1px solid #999;padding-bottom:3pt}\
h3{font-size:13pt;margin:0 0 8pt}h3.page{break-before:page}\
h4{font-size:11.5pt;margin:12pt 0 6pt}\
h5{font-size:9.5pt;margin:10pt 0 3pt;text-transform:uppercase;letter-spacing:.04em;color:#444}\
p{margin:0 0 5pt}ul,ol{margin:0 0 5pt;padding-left:18pt}li{margin:0 0 2pt}\
figure{margin:0 0 8pt;break-inside:avoid}figure img{display:block;max-width:100%;height:auto;border:1px solid #bbb}\
figcaption{font-size:9pt;color:#555;margin-top:2pt}\
h3,h4,h5{break-after:avoid}li,p{break-inside:avoid}";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn example(name: &str) -> Value {
        let path = format!("{}/../../examples/courses/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// The phishing course with a layer, a trigger, a narration script, alt
    /// text, a variable and hostile words added to its first slide.
    fn busy() -> Course {
        let mut v = example("phishing-awareness");
        let slide = &mut v["scenes"][0]["slides"][0];
        let button = format!("button-{}", Id::new());
        let layer = Id::new().to_string();
        let image = format!("image-{}", Id::new());
        let var = Id::new().to_string();
        let place = json!({ "x": 0, "y": 0 });
        let size = json!({ "width": 50, "height": 20 });
        slide["blocks"].as_array_mut().unwrap().push(json!({ "id": button, "type": "button", "name": "Hint button", "label": { "en": "Need a hint?" }, "position": place, "size": size }));
        slide["blocks"].as_array_mut().unwrap().push(json!({ "id": image, "type": "image", "src": "media/a.png", "alt": { "en": "A fake bank email" }, "position": place, "size": size }));
        slide["blocks"].as_array_mut().unwrap().push(json!({ "id": format!("text-{}", Id::new()), "type": "text", "position": place, "size": size,
            "content": { "en": "<h2>Hi</h2><p>Read <b>this</b> and <i>that</i><script>alert(1)</script> <a href=\"https://evil.example/x\">link</a><img src=\"https://evil.example/p.png\"></p><ul><li>one</li><li>two <b>bold</b></li></ul>" } }));
        slide["layers"] = json!([{ "id": layer, "name": "Hint", "visible": false, "isDialog": true, "blocks": [
            { "id": format!("text-{}", Id::new()), "type": "text", "position": place, "size": size, "content": { "en": "<p>Look at the sender.</p>" } } ] }]);
        slide["triggers"] = json!([{ "id": Id::new().to_string(), "event": { "type": "click", "targetId": button },
            "conditions": [{ "variableId": var, "operator": ">=", "value": 3 }],
            "actions": [{ "type": "showLayer", "layerId": layer }, { "type": "setVariable", "variableId": var, "value": 1, "operator": "add" }], "once": true }]);
        slide["audio"] = json!({ "src": {}, "generated": { "en": { "engine": "kokoro", "voice": "af_heart", "speed": 1.0, "text": "Welcome to the course.\n\nIt is short." } } });
        slide["notes"] = json!("Say hello.\u{0}\u{8}");
        v["variables"] = json!([{ "id": var, "name": "hints", "type": "number", "defaultValue": 0 }]);
        v["metadata"]["title"] = json!({ "en": "Phish <script>alert(1)</script> & \"co\"" });
        Course::decode(v).expect("valid")
    }

    fn texts(doc: &ReviewDocument) -> String {
        let mut out = String::new();
        for b in &doc.blocks {
            match b {
                Block::Title(t) | Block::Label(t) | Block::Heading { text: t, .. } => out.push_str(t),
                Block::Picture { caption, .. } => out.push_str(caption),
                Block::Paragraph(r) => r.iter().for_each(|r| out.push_str(&r.text)),
                Block::List { items, .. } => items.iter().flatten().for_each(|r| out.push_str(&r.text)),
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn a_small_course_cannot_make_a_huge_document() {
        let (component, pool) = (Id::new().to_string(), Id::new().to_string());
        let place = json!({ "x": 0, "y": 0 });
        let size = json!({ "width": 50, "height": 20 });
        let text = json!({ "id": format!("text-{}", Id::new()), "type": "text", "position": place, "size": size, "content": { "en": "word ".repeat(980) } });
        let course = |copies: usize, slides: usize| {
            let mut v = example("phishing-awareness");
            v["components"] = json!([{ "id": component, "name": "C", "width": 50, "height": 20, "blocks": [text] }]);
            v["questionPools"] = json!([{ "id": pool, "name": "P", "drawCount": 1, "questions": [
                { "id": Id::new().to_string(), "type": "true-false", "prompt": { "en": "Only once?" }, "points": 1, "correctAnswer": true }] }]);
            v["scenes"].as_array_mut().unwrap().truncate(1);
            v["scenes"][0]["slides"] = (0..slides)
                .map(|n| {
                    let blocks: Vec<Value> = (0..copies).map(|_| json!({ "id": Id::new().to_string(), "type": "component-instance", "componentId": component, "position": place, "size": size })).collect();
                    json!({ "id": Id::new().to_string(), "name": format!("S{n}"), "type": "quiz-pool", "poolId": pool, "blocks": blocks })
                })
                .collect();
            Course::decode(v).expect("valid")
        };
        let build = |c: &Course| texts(&build(c, &Parts::default(), None, &Labels::default()));
        let few = build(&course(10, 5));
        assert_eq!(few.matches("word").count(), 10 * 5 * 980, "every copy is there");
        assert!(!few.contains("left out of this document"));
        assert_eq!(few.matches("Only once?").count(), 1);
        assert!(few.contains("Its questions are under slide 1."));
        let many = build(&course(500, 8));
        assert!(many.contains("left out of this document") && many.len() < 2 * MAX_COPIED, "{}", many.len());
        assert!(many.contains("Slide 8: S7"), "the slides themselves are all there");
    }

    #[test]
    fn items_are_listed_once_when_zones_share_an_id() {
        let mut v = example("phishing-awareness");
        let zones: Vec<Value> = (0..20).map(|i| json!({ "id": "z", "label": { "en": format!("Zone {i}") } })).collect();
        let items: Vec<Value> = (0..50).map(|i| json!({ "id": Id::new().to_string(), "label": { "en": format!("Item {i}.") }, "zone": "z" })).collect();
        v["scenes"][0]["slides"][0] = json!({ "id": Id::new().to_string(), "name": "Q", "type": "quiz", "question":
            { "id": Id::new().to_string(), "type": "drag-drop", "prompt": { "en": "Sort" }, "points": 1, "items": items, "zones": zones } });
        let c = Course::decode(v).expect("valid");
        let said = texts(&build(&c, &Parts::default(), None, &Labels::default()));
        assert_eq!(said.matches("Item 7.").count(), 1);
        assert!(said.contains("Zone 0: Item 0., Item 1.") && said.contains("Zone 19: "));
    }

    #[test]
    fn slide_text_keeps_paragraphs_lists_bold_and_italic_and_drops_the_rest() {
        let b = rich_text("<h2>Hi</h2><p>Read <b>this</b> and <em>that</em><script>alert(1)</script><style>p{}</style> <a href=\"https://evil.example\">link</a><img src=\"https://evil.example/p.png\"></p><ol><li>one</li><li>two <strong>bold</strong></li></ol>a &lt;b&gt; &amp; c<br>next");
        assert_eq!(b[0], Block::Paragraph(vec![Run::bold("Hi")]));
        assert_eq!(b[1], Block::Paragraph(vec![Run::plain("Read "), Run::bold("this"), Run::plain(" and "), Run { text: "that".into(), bold: false, italic: true }, Run::plain(" link")]));
        let Block::List { ordered, items } = &b[2] else { panic!("{b:?}") };
        assert!(*ordered && items.len() == 2 && items[1][1] == Run::bold("bold"));
        assert_eq!(b[3], Block::Paragraph(vec![Run::plain("a <b> & c\nnext")]));
        let all = format!("{b:?}");
        assert!(!all.contains("alert") && !all.contains("evil") && !all.contains("p{}"));
    }

    #[test]
    fn text_with_nothing_but_markup_makes_no_blocks_and_deep_nesting_is_not_parsed() {
        assert!(rich_text("<div><span></span></div>").is_empty());
        let deep = "<div>".repeat(5_000) + "x";
        assert_eq!(rich_text(&deep).len(), 1);
    }

    #[test]
    fn characters_xml_forbids_are_removed() {
        assert_eq!(clean("a\u{0}b\u{8}c\u{B}d\u{C}e\u{1F}f\u{FFFE}g\u{FFFF}h\u{202E}i\u{200B}j\u{85}k\r\nl\rm\tn"), "abcdefghijk\nl\nm\tn");
        assert_eq!(clean("emoji 😀 and 日本語 stay"), "emoji 😀 and 日本語 stay");
        assert!(!is_xml_char('\u{0}') && !is_xml_char('\u{FFFE}') && is_xml_char('\u{10000}'));
    }

    #[test]
    fn a_slide_has_its_picture_text_notes_narration_alt_text_and_triggers() {
        let course = busy();
        let doc = build(&course, &Parts::default(), None, &Labels::default());
        let all = texts(&doc);
        for want in [
            "Slide 1: Welcome",
            "Need a hint?",
            "Read this and that",
            "one",
            "A fake bank email",
            "Say hello.",
            "Welcome to the course.",
            "It is short.",
            "When the learner clicks the button “Hint button”, and “hints” is at least 3, then show the layer “Hint”, then add 1 to “hints”. Only once each time the slide is opened.",
            "Layer “Hint” of slide 1 (a pop-up that dims the slide)",
            "Look at the sender.",
        ] {
            assert!(all.contains(want), "missing {want:?} in\n{all}");
        }
        // The script in the slide's text is gone, and the control characters in the notes.
        assert!(!all.contains('\u{0}') && !all.contains('\u{8}') && !all.contains("alert(1)</script> link"), "{all}");
        assert!(!all.contains("evil.example"));
        // A picture for the slide and one for its layer, and one per other slide.
        let pictures = doc.pictures();
        let slides = course.slides().count();
        assert_eq!(pictures.len(), slides + 1);
        assert!(pictures.iter().any(|k| k.layer.is_some()));
    }

    #[test]
    fn questions_come_with_answers_and_feedback() {
        let course = busy();
        let doc = build(&course, &Parts::default(), None, &Labels::default());
        let all = texts(&doc);
        assert!(all.contains("Question: "), "{all}");
        assert!(all.contains("Correct: "), "{all}");
        let off = build(&course, &Parts { questions: false, ..Parts::default() }, None, &Labels::default());
        assert!(!texts(&off).contains("Question: ") && !texts(&off).contains("Correct: "));
    }

    #[test]
    fn parts_can_be_chosen() {
        let course = busy();
        let nothing = Parts::parse("text").unwrap();
        assert_eq!(nothing.names(), ["text"]);
        let doc = build(&course, &nothing, None, &Labels::default());
        let all = texts(&doc);
        assert!(doc.pictures().is_empty() && all.contains("Read this") && !all.contains("Say hello.") && !all.contains("Welcome to the course.") && !all.contains("When the learner"));
        assert!(!all.contains("Layer “Hint”"), "layers are their own part");
        assert_eq!(Parts::parse("all").unwrap(), Parts::default());
        assert!(Parts::parse("text, video").unwrap_err().contains("video"));
        assert_eq!(Parts::parse("pictures,layers").unwrap().names(), ["pictures", "layers"]);
    }

    #[test]
    fn text_is_read_in_the_asked_language_and_falls_back() {
        let mut v = example("phishing-awareness");
        v["metadata"]["title"] = json!({ "en": "English", "es": "Español" });
        v["metadata"]["supportedLocales"] = json!(["en", "es"]);
        let course = Course::decode(v).unwrap();
        let es = build(&course, &Parts::default(), Some("es"), &Labels::default());
        assert_eq!(es.title, "Español");
        // Slides that have no Spanish read in the course's language.
        assert!(texts(&es).contains("Slide 1:"));
        assert_eq!(build(&course, &Parts::default(), Some("fr"), &Labels::default()).title, "English");
    }

    #[test]
    fn the_page_escapes_everything_runs_nothing_and_allows_no_fetching() {
        let course = busy();
        let doc = build(&course, &Parts::default(), None, &Labels::default());
        let html = to_html(&doc, &HashMap::new());
        assert!(html.contains("Phish &lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;co&quot;"), "{}", &html[..600.min(html.len())]);
        assert!(!html.contains("<script") && !html.contains("evil.example"));
        assert!(html.contains("default-src 'none'; img-src data:"));
        // Only the page's own pictures are in it.
        let key = doc.pictures().remove(0);
        let mut pics = HashMap::new();
        pics.insert(key, PictureData { mime: "image/png", bytes: b"hi".to_vec(), width: 10, height: 5 });
        let with = to_html(&doc, &pics);
        assert_eq!(with.matches("<img ").count(), 1);
        assert!(with.contains("src=\"data:image/png;base64,aGk=\""));
    }
}
