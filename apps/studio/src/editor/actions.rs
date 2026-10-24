//! Editing actions shared by the ribbon, the keyboard and the panes. Each is
//! one undoable `Op` (several changes travel as a `Batch`).

use dioxus::prelude::*;
use podium_core::schema::{
    AnimationType, Block, BlockKind, ButtonAction, ButtonActionType, Easing, Localized, Position, ShapeKind, Size,
    Slide, SlideTransition, TextStyle, Timeline, TimelineEntry, TransitionType,
};
use podium_core::{Id, MediaSrc};
use podium_edit::{find_block, locate, slide_with_fresh_ids, with_fresh_ids, Op, Parent};

use super::layers;
use super::ui::Ui;
use super::Doc;

// ---------------------------------------------------------------------------
// Blocks
// ---------------------------------------------------------------------------

// Default sizes for inserted blocks, in stage pixels.
pub const TEXT_SIZE: Size = Size { width: 400.0, height: 80.0 };
pub const TEXT_FONT_SIZE: f64 = 24.0;
pub const SHAPE_SIZE: Size = Size { width: 200.0, height: 120.0 };
pub const BUTTON_SIZE: Size = Size { width: 180.0, height: 48.0 };
pub const HOTSPOT_SIZE: Size = Size { width: 120.0, height: 120.0 };
pub const MEDIA_SIZE: Size = Size { width: 480.0, height: 270.0 };
/// Used when the server doesn't report an image's dimensions (it doesn't yet).
pub const IMAGE_SIZE: Size = Size { width: 400.0, height: 300.0 };
/// Larger images are inserted at most this big.
pub const IMAGE_MAX: Size = Size { width: 800.0, height: 600.0 };
/// How far a pasted copy sits from its original.
const PASTE_OFFSET: f64 = 16.0;

pub fn new_text(locale: &str, html: &str, font_size: f64) -> BlockKind {
    BlockKind::Text { content: Localized::single(locale, html), style: TextStyle { font_size, ..Default::default() } }
}

pub fn new_shape(shape: ShapeKind) -> BlockKind {
    BlockKind::Shape { shape, icon_id: None, color: None }
}

pub fn new_button(locale: &str) -> BlockKind {
    BlockKind::Button {
        label: Localized::single(locale, "Continue"),
        style: None,
        action: Some(ButtonAction { kind: ButtonActionType::NextSlide, target: None }),
    }
}

pub fn new_hotspot() -> BlockKind {
    BlockKind::Hotspot { shape: Default::default(), points: None, feedback: None, action: None }
}

/// The block kind for an uploaded file, by its media type.
pub fn media_kind(mime: &str, src: MediaSrc) -> BlockKind {
    if mime.starts_with("video/") {
        BlockKind::Video { src, provider: Default::default(), autoplay: false, captions: None }
    } else if mime.starts_with("audio/") {
        BlockKind::Audio { src, autoplay: false, voiceover: None, captions: None, show_on_canvas: Some(true) }
    } else {
        BlockKind::Image { src, alt: Localized::default(), fit: Default::default(), filter: None }
    }
}

/// Insert a block of `size`, centred on the current slide, and select it.
pub fn insert_block(doc: Doc, kind: BlockKind, size: Size) {
    let Some(slide) = doc.current_slide() else { return };
    let stage = doc.course.peek().stage_size;
    let at = Position {
        x: ((stage.width as f64 - size.width) / 2.0).round(),
        y: ((stage.height as f64 - size.height) / 2.0).round(),
    };
    insert_at(doc, &slide, Block::new(at, size, kind));
}

/// The blocks new ones are added to: the active layer's, else the slide's.
fn edit_target(doc: Doc, slide: &Slide) -> (Parent, usize) {
    let active = doc.active_layer();
    (layers::parent_of(slide.id(), active.as_ref()), layers::edit_blocks(slide, active.as_ref()).len())
}

fn insert_at(doc: Doc, slide: &Slide, block: Block) {
    let id = block.id().clone();
    let (parent, index) = edit_target(doc, slide);
    let op = Op::InsertBlock { parent, index, block };
    if doc.edit(op, None) {
        doc.select(vec![id]);
    }
}

/// The selected blocks, as they are now. Called while rendering, it
/// subscribes the caller to the selection and the course, so ribbon groups
/// refresh as the selection changes.
pub fn selected_blocks(doc: Doc) -> Vec<Block> {
    let course = doc.course.read();
    doc.selection.read().iter().filter_map(|i| find_block(&course, i).cloned()).collect()
}

pub fn delete_selected(doc: Doc) {
    let ops: Vec<Op> = doc.selection.peek().iter().map(|id| Op::RemoveBlock { id: id.clone() }).collect();
    if !ops.is_empty() && doc.edit(Op::Batch { ops }, None) {
        doc.select(vec![]);
    }
}

pub fn copy(mut ui: Ui, doc: Doc) {
    let blocks = selected_blocks(doc);
    if !blocks.is_empty() {
        ui.clipboard.set(blocks);
    }
}

pub fn cut(ui: Ui, doc: Doc) {
    copy(ui, doc);
    delete_selected(doc);
}

pub fn paste(ui: Ui, doc: Doc) {
    paste_blocks(doc, &ui.clipboard.peek());
}

pub fn duplicate(doc: Doc) {
    paste_blocks(doc, &selected_blocks(doc));
}

/// Insert copies of `blocks` with fresh ids, offset so they don't sit
/// exactly on top, and select them.
fn paste_blocks(doc: Doc, blocks: &[Block]) {
    let Some(slide) = doc.current_slide() else { return };
    if blocks.is_empty() {
        return;
    }
    let (parent, count) = edit_target(doc, &slide);
    let copies: Vec<Block> = blocks.iter().map(|b| moved(&with_fresh_ids(b), PASTE_OFFSET, PASTE_OFFSET)).collect();
    let ids = copies.iter().map(|b| b.id().clone()).collect();
    let ops = copies
        .into_iter()
        .enumerate()
        .map(|(i, block)| Op::InsertBlock { parent: parent.clone(), index: count + i, block })
        .collect();
    if doc.edit(Op::Batch { ops }, None) {
        doc.select(ids);
    }
}

pub fn moved(b: &Block, dx: f64, dy: f64) -> Block {
    let mut b = b.clone();
    b.base.position = Position { x: (b.base.position.x + dx).round(), y: (b.base.position.y + dy).round() };
    b
}

pub fn select_all(doc: Doc) {
    if let Some(s) = doc.current_slide() {
        doc.select(layers::edit_blocks(&s, doc.active_layer().as_ref()).iter().map(|b| b.id().clone()).collect());
    }
}

/// Where to move a block in its parent's stacking order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrange {
    Front,
    Forward,
    Backward,
    Back,
}

/// Restack the single selected block.
pub fn arrange(doc: Doc, how: Arrange) {
    let selection = doc.selection.peek().clone();
    let [id] = selection.as_slice() else { return };
    let course = doc.course.peek().clone();
    let Some((parent, index)) = locate(&course, id) else { return };
    let Some(count) = layers::block_count(&course, &parent) else { return };
    let to = match how {
        Arrange::Front => count - 1,
        Arrange::Forward => (index + 1).min(count - 1),
        Arrange::Backward => index.saturating_sub(1),
        Arrange::Back => 0,
    };
    if to != index {
        doc.edit(Op::MoveBlock { id: id.clone(), parent, index: to }, None);
    }
}

/// Apply `f` to every selected block it changes. Edits to the same `field`
/// of the same selection merge into one undo step until [`Doc::seal`], so a
/// number box typed into is one step; a button should call
/// [`patch_selected_once`] instead.
pub fn patch_selected(doc: Doc, field: &str, f: impl Fn(&mut Block)) {
    let ops: Vec<Op> = selected_blocks(doc)
        .into_iter()
        .filter_map(|b| {
            let mut next = b.clone();
            f(&mut next);
            (next != b).then_some(Op::ReplaceBlock { block: next })
        })
        .collect();
    if ops.is_empty() {
        return;
    }
    let ids: Vec<String> = doc.selection.peek().iter().map(|i| i.to_string()).collect();
    doc.edit(Op::Batch { ops }, Some(&format!("{}:{field}", ids.join(","))));
}

/// [`patch_selected`] as its own undo step.
pub fn patch_selected_once(doc: Doc, field: &str, f: impl Fn(&mut Block)) {
    patch_selected(doc, field, f);
    doc.seal();
}

/// The text style of a text or button block, creating a button's if needed.
pub fn text_style_mut(b: &mut Block) -> Option<&mut TextStyle> {
    match &mut b.kind {
        BlockKind::Text { style, .. } => Some(style),
        BlockKind::Button { style, .. } => Some(style.get_or_insert_with(TextStyle::default)),
        _ => None,
    }
}

/// The first selected block's text style, for showing the ribbon's state.
pub fn selected_text_style(doc: Doc) -> Option<TextStyle> {
    selected_blocks(doc).into_iter().find_map(|b| match b.kind {
        BlockKind::Text { style, .. } => Some(style),
        BlockKind::Button { style, .. } => Some(style.unwrap_or_default()),
        _ => None,
    })
}

// ---------------------------------------------------------------------------
// Slides
// ---------------------------------------------------------------------------

/// Starting layouts for a new slide, as in PowerPoint's New Slide gallery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Blank,
    Title,
    TitleAndContent,
    Section,
    MultipleChoice,
    TrueFalse,
}

impl Layout {
    pub const ALL: [Layout; 6] =
        [Layout::Title, Layout::TitleAndContent, Layout::Section, Layout::Blank, Layout::MultipleChoice, Layout::TrueFalse];

    pub fn label(self) -> &'static str {
        match self {
            Layout::Blank => "Blank",
            Layout::Title => "Title Slide",
            Layout::TitleAndContent => "Title and Content",
            Layout::Section => "Section Header",
            Layout::MultipleChoice => "Multiple Choice",
            Layout::TrueFalse => "True / False",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Layout::MultipleChoice | Layout::TrueFalse => "question",
            _ => "slide",
        }
    }
}

/// A placeholder text block on a stage `w` pixels wide. Titles are plain
/// paragraphs styled large and bold: a heading tag would scale the block's
/// font size again (an `<h1>` is twice its parent's size).
fn placeholder(locale: &str, html: &str, font: f64, w: f64, y: f64, h: f64) -> Block {
    let margin = 80.0;
    let mut b = Block::new(Position { x: margin, y }, Size { width: w - 2.0 * margin, height: h }, new_text(locale, html, font));
    if let BlockKind::Text { style, .. } = &mut b.kind {
        style.font_weight = if font >= 36.0 { podium_core::schema::FontWeight::W700 } else { Default::default() };
    }
    b
}

pub fn layout_slide(layout: Layout, locale: &str, stage: podium_core::schema::StageSize) -> Slide {
    let (w, h) = (stage.width as f64, stage.height as f64);
    let question = |kind: serde_json::Value| -> Slide {
        let mut q = serde_json::json!({ "id": Id::new().to_string(), "prompt": { (locale): "New question" } });
        q.as_object_mut().unwrap().extend(kind.as_object().unwrap().clone());
        serde_json::from_value(serde_json::json!({ "id": Id::new().to_string(), "name": "Question", "type": "quiz", "question": q }))
            .expect("question template")
    };
    match layout {
        Layout::MultipleChoice => question(serde_json::json!({ "type": "multiple-choice", "choices": [
            { "id": Id::new().to_string(), "text": { (locale): "Correct answer" }, "correct": true },
            { "id": Id::new().to_string(), "text": { (locale): "Wrong answer" } }
        ]})),
        Layout::TrueFalse => question(serde_json::json!({ "type": "true-false", "correctAnswer": true })),
        _ => {
            let mut s: Slide = serde_json::from_value(serde_json::json!({ "id": Id::new().to_string(), "name": layout.label(), "type": "content" }))
                .expect("slide template");
            s.base.blocks = match layout {
                Layout::Title => vec![
                    placeholder(locale, "<p>Click to add title</p>", 48.0, w, h * 0.30, 120.0),
                    placeholder(locale, "<p>Click to add subtitle</p>", 24.0, w, h * 0.30 + 140.0, 80.0),
                ],
                Layout::TitleAndContent => vec![
                    placeholder(locale, "<p>Click to add title</p>", 40.0, w, 48.0, 90.0),
                    placeholder(locale, "<ul><li>Click to add text</li></ul>", 24.0, w, 170.0, h - 240.0),
                ],
                Layout::Section => vec![placeholder(locale, "<p>Section title</p>", 44.0, w, h * 0.40, 110.0)],
                _ => vec![],
            };
            if let Some(first) = s.base.blocks.first_mut() {
                if let BlockKind::Text { style, .. } = &mut first.kind {
                    style.text_align = if layout == Layout::TitleAndContent { Default::default() } else { podium_core::schema::TextAlign::Center };
                }
            }
            s
        }
    }
}

/// (scene id, index) just after the selected slide.
fn after_current(doc: Doc) -> Option<(Id, usize)> {
    let course = doc.course.peek();
    let current = doc.slide.peek();
    course.scenes.iter().find_map(|s| s.slides.iter().position(|sl| sl.id() == &*current).map(|i| (s.id.clone(), i + 1)))
}

/// Insert a new slide after the selected one and open it.
pub fn new_slide(mut doc: Doc, layout: Layout) {
    let (locale, stage) = {
        let c = doc.course.peek();
        (c.metadata.language.to_string(), c.stage_size)
    };
    let slide = layout_slide(layout, &locale, stage);
    let Some((scene, index)) = after_current(doc) else { return };
    let id = slide.id().clone();
    if doc.edit(Op::InsertSlide { scene, index, slide }, None) {
        doc.slide.set(id);
        doc.select(vec![]);
    }
}

pub fn duplicate_slide(mut doc: Doc) {
    let Some(slide) = doc.current_slide() else { return };
    let Some((scene, index)) = after_current(doc) else { return };
    let mut copy = slide_with_fresh_ids(&slide);
    copy.base.name = format!("{} copy", slide.base.name);
    let id = copy.id().clone();
    if doc.edit(Op::InsertSlide { scene, index, slide: copy }, None) {
        doc.slide.set(id);
    }
}

/// Delete the selected slide, unless it is its scene's only one.
pub fn delete_slide(doc: Doc) {
    let id = doc.slide.peek().clone();
    let alone = doc.course.peek().scenes.iter().any(|s| s.slides.len() == 1 && s.slides[0].id() == &id);
    if !alone && doc.edit(Op::RemoveSlide { id }, None) {
        doc.fix_selection();
    }
}

/// Replace the current slide with `f` applied, merging edits to `field`.
pub fn patch_slide(doc: Doc, field: &str, f: impl FnOnce(&mut Slide)) {
    let Some(current) = doc.current_slide() else { return };
    let mut s = current.clone();
    f(&mut s);
    if s != current {
        doc.edit(Op::ReplaceSlide { slide: s }, Some(&format!("{}:{field}", current.id())));
    }
}

// ---------------------------------------------------------------------------
// Transitions and animations
// ---------------------------------------------------------------------------

/// Default transition length, in ms.
pub const TRANSITION_MS: f64 = 500.0;

pub fn set_transition(doc: Doc, kind: TransitionType) {
    patch_slide(doc, "transition", |s| {
        s.base.transition = (kind != TransitionType::None).then(|| SlideTransition {
            kind,
            duration: s.base.transition.as_ref().map(|t| t.duration).unwrap_or(TRANSITION_MS),
            easing: Easing::Ease,
        });
    });
    doc.seal();
}

/// Give every slide the current slide's transition.
pub fn transition_to_all(doc: Doc) {
    let Some(current) = doc.current_slide() else { return };
    let ops: Vec<Op> = doc
        .course
        .peek()
        .slides()
        .filter(|s| s.base.transition != current.base.transition)
        .map(|s| {
            let mut s = s.clone();
            s.base.transition = current.base.transition.clone();
            Op::ReplaceSlide { slide: s }
        })
        .collect();
    if !ops.is_empty() {
        doc.edit(Op::Batch { ops }, None);
    }
}

/// Whether an animation takes a block out (vs. entrance or emphasis).
pub fn is_exit(a: AnimationType) -> bool {
    use AnimationType::*;
    matches!(a, FadeOut | ZoomOut | BounceOut | Shrink)
}

/// Default animation length, in ms.
pub const ANIMATION_MS: f64 = 500.0;

/// The entrance (or, with `exit`, the exit) animation entry of `block`.
pub fn animation_of(slide: &Slide, block: &Id, exit: bool) -> Option<TimelineEntry> {
    slide.base.timeline.as_ref()?.entries.iter().find(|e| &e.object_id == block && if exit { is_exit(e.animation) } else { !is_exit(e.animation) }).cloned()
}

/// Set (or with `AnimationType::None`, remove) the selected blocks'
/// entrance or exit animation. An entrance starts when the block appears;
/// an exit ends when it leaves.
pub fn set_animation(doc: Doc, animation: AnimationType, exit: bool) {
    let blocks = selected_blocks(doc);
    if blocks.is_empty() {
        return;
    }
    patch_slide(doc, if exit { "timeline.exit" } else { "timeline.entrance" }, |s| {
        let timeline = s.base.timeline.get_or_insert_with(Timeline::default);
        for b in &blocks {
            let old = timeline.entries.iter().position(|e| &e.object_id == b.id() && is_exit(e.animation) == exit);
            let previous = old.map(|i| timeline.entries.remove(i));
            if animation == AnimationType::None {
                continue;
            }
            let duration = previous.as_ref().map(|p| p.duration).unwrap_or(ANIMATION_MS);
            let appear = b.base.start_sec.unwrap_or(0.0) * 1000.0;
            let start_time = match (exit, b.base.duration_sec) {
                (true, Some(d)) => (appear + d * 1000.0 - duration).max(appear),
                (true, None) => previous.map(|p| p.start_time).unwrap_or(appear + 2000.0),
                (false, _) => appear,
            };
            timeline.entries.push(TimelineEntry { object_id: b.id().clone(), start_time, duration, animation, easing: Easing::Ease, properties: None });
        }
    });
    doc.seal();
}

/// Make the selected blocks appear `secs` seconds into the slide, moving
/// their animations by the same amount so an entrance still starts as the
/// block appears.
pub fn set_appear_time(doc: Doc, secs: f64) {
    let blocks = selected_blocks(doc);
    let secs = secs.clamp(0.0, 86_400.0);
    patch_slide(doc, "startSec", |s| {
        for b in &blocks {
            let before = b.base.start_sec.unwrap_or(0.0);
            if let Some(block) = s.base.blocks.iter_mut().find(|x| x.id() == b.id()) {
                block.base.start_sec = (secs > 0.0).then_some(secs);
            }
            if let Some(t) = &mut s.base.timeline {
                for e in t.entries.iter_mut().filter(|e| &e.object_id == b.id()) {
                    e.start_time = (e.start_time + (secs - before) * 1000.0).max(0.0);
                }
            }
        }
    });
}

/// Change the length of the selected blocks' animations.
pub fn set_animation_duration(doc: Doc, ms: f64) {
    let ids: Vec<Id> = doc.selection.peek().clone();
    patch_slide(doc, "timeline.duration", |s| {
        if let Some(t) = &mut s.base.timeline {
            for e in t.entries.iter_mut().filter(|e| ids.contains(&e.object_id)) {
                e.duration = ms.clamp(0.0, 60_000.0);
            }
        }
    });
}
