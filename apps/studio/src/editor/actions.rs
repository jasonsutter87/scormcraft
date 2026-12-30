//! Editing actions shared by the ribbon, the keyboard and the panes. Each is
//! one undoable `Op` (several changes travel as a `Batch`).

use dioxus::prelude::*;
use scormcraft_core::schema::{
    Block, BlockKind, ButtonAction, ButtonActionType, Component, ContainerLayout, Course, Easing, Localized, Position, ShapeKind, Size,
    Slide, SlideTransition, TextStyle, TransitionType,
};
use scormcraft_core::{Id, MediaSrc};
use super::interactions::Interaction;
use scormcraft_edit::{find_block, locate, slide_with_fresh_ids, with_fresh_ids, Op, Parent};

use super::flow;
use super::layers;
use super::ui::Ui;
use super::Doc;
use crate::i18n::{mark, tr};
use crate::trf;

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

/// A slider bound to no variable yet: 0 to 100. (Insert > Interactive.)
pub fn new_slider(locale: &str) -> BlockKind {
    kind_from(serde_json::json!({ "type": "slider", "label": { locale: "Value" } }))
}

/// A dial: one full turn, 0 to 360.
pub fn new_dial() -> BlockKind {
    kind_from(serde_json::json!({ "type": "dial" }))
}

/// An info marker: an icon that opens a short pop-up.
pub fn new_marker(locale: &str) -> BlockKind {
    kind_from(serde_json::json!({ "type": "marker", "label": { locale: "More info" }, "content": { locale: "<p>Add the detail here.</p>" } }))
}

/// An embed: HTML from another site (a form, a map, a video player).
pub fn new_embed() -> BlockKind {
    kind_from(serde_json::json!({ "type": "embed", "html": "<p>Paste the embed code in the Format pane.</p>" }))
}

/// A chart with numbers to type over.
pub fn new_chart(locale: &str) -> BlockKind {
    let row = |n: u32, v: f64| serde_json::json!({ "label": { locale: format!("Row {n}") }, "values": [v] });
    kind_from(serde_json::json!({ "type": "chart", "title": { locale: "Chart title" }, "series": [{ "label": { locale: "Series 1" } }],
        "rows": [row(1, 40.0), row(2, 65.0), row(3, 25.0), row(4, 50.0)] }))
}

/// A block kind from its course JSON, for kinds whose defaults live there.
fn kind_from(v: serde_json::Value) -> BlockKind {
    serde_json::from_value(v).expect("a valid block kind")
}

pub const SLIDER_SIZE: Size = Size { width: 360.0, height: 64.0 };
pub const DIAL_SIZE: Size = Size { width: 160.0, height: 160.0 };
pub const MARKER_SIZE: Size = Size { width: 44.0, height: 44.0 };
pub const CHART_SIZE: Size = Size { width: 560.0, height: 320.0 };
pub const EMBED_SIZE: Size = Size { width: 560.0, height: 315.0 };

/// The block kind for an uploaded file, by its media type.
pub fn media_kind(mime: &str, src: MediaSrc) -> BlockKind {
    if mime.starts_with("video/") {
        BlockKind::Video { src, provider: Default::default(), autoplay: false, captions: None, chapters: Vec::new(), panorama: None }
    } else if mime.starts_with("audio/") {
        BlockKind::Audio { src, autoplay: false, voiceover: None, captions: None, show_on_canvas: Some(true) }
    } else {
        BlockKind::Image { src, alt: Localized::default(), fit: Default::default(), filter: None, crop: None, panorama: None }
    }
}

/// Insert a block of `size`, centred on the current slide, and select it.
pub fn insert_block(doc: Doc, mut kind: BlockKind, size: Size) {
    let Some(slide) = doc.current_slide() else { return };
    // Black words on a dark slide can't be seen.
    if let BlockKind::Text { style, .. } = &mut kind {
        if let Some(color) = scormcraft_a11y::text_color_on(&doc.course.peek(), &slide, &style.color) {
            style.color = color;
        }
    }
    let stage = doc.course.peek().stage_size;
    let at = Position {
        x: ((stage.width as f64 - size.width) / 2.0).round(),
        y: ((stage.height as f64 - size.height) / 2.0).round(),
    };
    insert_at(doc, &slide, Block::new(at, size, kind));
}

/// Insert an empty row, column or grid, selected, ready to be filled.
pub fn insert_container(doc: Doc, layout: ContainerLayout) {
    let (kind, size) = flow::new_container(layout);
    insert_block(doc, kind, size);
}

/// Wrap the selected blocks in a new row or column, ordered by where they
/// are now, and select it.
pub fn wrap_selection(doc: Doc, layout: ContainerLayout) {
    let ids = doc.selection.peek().clone();
    let Some(op) = flow::wrap_op(&doc.course.peek(), &ids, layout) else { return };
    let stack = match &op {
        Op::Batch { ops } => ops.iter().find_map(|o| match o {
            Op::InsertBlock { block, .. } => Some(block.id().clone()),
            _ => None,
        }),
        _ => None,
    };
    if doc.edit(op, None) {
        doc.select(stack.into_iter().collect());
    }
}

/// Group the selected blocks (⌘G), and select the group.
pub fn group_selected(doc: Doc) {
    let Some((op, id)) = super::group::group_op(&doc.course.peek(), &doc.selection.peek()) else { return };
    if doc.edit(op, None) {
        doc.seal();
        doc.select(vec![id]);
    }
}

/// Take the selected group apart (⇧⌘G), and select what was in it.
pub fn ungroup_selected(doc: Doc) {
    let course = doc.course.peek().clone();
    let Some(group) = super::group::selected_group(&course, &doc.selection.peek()) else { return };
    let Some((op, ids)) = super::group::ungroup_op(&course, &group) else { return };
    if doc.edit(op, None) {
        doc.seal();
        doc.select(ids);
    }
}

/// Make the selection a component, with an instance in its place.
pub fn make_component(doc: Doc) {
    let Some((op, id)) = super::components::make_op(&doc.course.peek(), &doc.selection.peek()) else { return };
    if doc.edit(op, None) {
        doc.seal();
        doc.select(vec![id]);
    }
}

/// Turn the selected component instance into a group of its own.
pub fn detach_component(doc: Doc) {
    let selection = doc.selection.peek().clone();
    let [id] = selection.as_slice() else { return };
    let Some((op, id)) = super::components::detach_op(&doc.course.peek(), id) else { return };
    if doc.edit(op, None) {
        doc.seal();
        doc.select(vec![id]);
    }
}

/// Add an instance of component `id` to the slide.
pub fn insert_component(doc: Doc, id: &Id) {
    let Some(slide) = doc.current_slide() else { return };
    let Some(c) = doc.course.peek().components.iter().find(|c| &c.id == id).cloned() else { return };
    insert_at(doc, &slide, super::components::instance(&c, Position { x: 80.0, y: 80.0 }));
}

/// The edit that brings `new` components into the course, its text in the
/// course's language. `None` when it has them all.
fn bring_components(course: &Course, new: &[Component]) -> Option<Op> {
    let locale = course.metadata.language.to_string();
    let mut components = course.components.clone();
    components.extend(new.iter().filter(|n| course.components.iter().all(|c| c.id != n.id)).map(|c| scormcraft_theme_packs::in_locale(c, &locale)));
    (components.len() > course.components.len()).then_some(Op::SetComponents { components })
}

/// Add a copy of a theme's component to the slide, with the components it is
/// made of.
pub fn insert_pack_component(doc: Doc, pack: &scormcraft_theme_packs::ThemePack, id: &Id) {
    let Some(slide) = doc.current_slide() else { return };
    let Some(c) = pack.components.iter().find(|c| &c.id == id) else { return };
    let block = super::components::instance(c, Position { x: 80.0, y: 80.0 });
    let first = bring_components(&doc.course.peek(), &pack.components_in([&block]));
    insert_after(doc, &slide, first, block);
}

/// Remove component `id`, if nothing uses it.
pub fn delete_component(doc: Doc, id: &Id) {
    let Some(op) = super::components::delete_op(&doc.course.peek(), id) else { return };
    doc.edit(op, None);
    doc.seal();
}

/// The blocks new ones are added to: the active layer's, else the slide's.
fn edit_target(doc: Doc, slide: &Slide) -> (Parent, usize) {
    let active = doc.active_layer();
    (layers::parent_of(slide.id(), active.as_ref()), layers::edit_blocks(slide, active.as_ref()).len())
}

fn insert_at(doc: Doc, slide: &Slide, block: Block) {
    insert_after(doc, slide, None, block);
}

/// Insert `block` once `first` is applied, as one undo step.
fn insert_after(doc: Doc, slide: &Slide, first: Option<Op>, mut block: Block) {
    let id = block.id().clone();
    // With a row, column or grid selected, the new block goes inside it.
    let inside = flow::insert_target(&doc.course.peek(), &doc.selection.peek());
    if inside.is_some() && block.base.flow.is_none() {
        block.base.flow = Some(flow::new_child_sizing(&block.kind));
    }
    let (parent, index) = inside.unwrap_or_else(|| edit_target(doc, slide));
    let op = Op::InsertBlock { parent, index, block };
    let op = match first {
        Some(first) => Op::Batch { ops: vec![first, op] },
        None => op,
    };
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

/// Delete the selected blocks, and with them everything that pointed at
/// them (triggers, timeline entries, interactions), as one undo step.
pub fn delete_selected(doc: Doc) {
    let ids = doc.selection.peek().clone();
    if ids.is_empty() {
        return;
    }
    let op = scormcraft_edit::remove_blocks(&doc.course.peek(), &ids);
    if doc.edit(op, None) {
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
    Matching,
    FillInBlank,
    DragDrop,
    Sequence,
    Interaction(Interaction),
}

impl Layout {
    pub const ALL: [Layout; 14] = [
        Layout::Title,
        Layout::TitleAndContent,
        Layout::Section,
        Layout::Blank,
        Layout::MultipleChoice,
        Layout::TrueFalse,
        Layout::Matching,
        Layout::FillInBlank,
        Layout::DragDrop,
        Layout::Sequence,
        Layout::Interaction(Interaction::RevealOne),
        Layout::Interaction(Interaction::RevealMany),
        Layout::Interaction(Interaction::ButtonBar),
        Layout::Interaction(Interaction::Carousel),
    ];

    pub fn label(self) -> &'static str {
        match self {
            Layout::Blank => mark("Blank"),
            Layout::Title => mark("Title Slide"),
            Layout::TitleAndContent => mark("Title and Content"),
            Layout::Section => mark("Section Header"),
            Layout::MultipleChoice => mark("Multiple Choice"),
            Layout::TrueFalse => mark("True / False"),
            Layout::Matching => mark("Matching"),
            Layout::FillInBlank => mark("Fill in the Blank"),
            Layout::DragDrop => mark("Drag and Drop"),
            Layout::Sequence => mark("Sequence"),
            Layout::Interaction(Interaction::RevealOne) => mark("Reveal, One at a Time"),
            Layout::Interaction(Interaction::RevealMany) => mark("Reveal, Several Open"),
            Layout::Interaction(Interaction::ButtonBar) => mark("Button Bar"),
            Layout::Interaction(Interaction::Carousel) => mark("Carousel"),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Layout::MultipleChoice | Layout::TrueFalse | Layout::Matching | Layout::FillInBlank | Layout::DragDrop | Layout::Sequence => "question",
            Layout::Interaction(Interaction::ButtonBar) => "button",
            Layout::Interaction(Interaction::Carousel) => "layout-row",
            Layout::Interaction(_) => "layers",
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
        style.font_weight = if font >= 36.0 { scormcraft_core::schema::FontWeight::W700 } else { Default::default() };
    }
    b
}

pub fn layout_slide(layout: Layout, locale: &str, stage: scormcraft_core::schema::StageSize) -> Slide {
    let (w, h) = (stage.width as f64, stage.height as f64);
    let question = |kind: serde_json::Value| -> Slide {
        let mut q = serde_json::json!({ "id": Id::new().to_string(), "prompt": { (locale): "New question" } });
        q.as_object_mut().unwrap().extend(kind.as_object().unwrap().clone());
        serde_json::from_value(serde_json::json!({ "id": Id::new().to_string(), "name": "Question", "type": "quiz", "question": q }))
            .expect("question template")
    };
    match layout {
        Layout::Interaction(what) => super::interactions::slide(what, layout.label(), locale, stage),
        Layout::MultipleChoice => question(serde_json::json!({ "type": "multiple-choice", "choices": [
            { "id": Id::new().to_string(), "text": { (locale): "Correct answer" }, "correct": true },
            { "id": Id::new().to_string(), "text": { (locale): "Wrong answer" } }
        ]})),
        Layout::TrueFalse => question(serde_json::json!({ "type": "true-false", "correctAnswer": true })),
        Layout::Matching => question(serde_json::json!({ "type": "matching", "pairs": [
            { "id": Id::new().to_string(), "prompt": { (locale): "First term" }, "match": { (locale): "Its match" } },
            { "id": Id::new().to_string(), "prompt": { (locale): "Second term" }, "match": { (locale): "Its match" } }
        ]})),
        Layout::FillInBlank => question(serde_json::json!({ "type": "fill-in-blank", "acceptedAnswers": [{ "value": "answer" }] })),
        Layout::DragDrop => question(serde_json::json!({ "type": "drag-drop",
            "zones": [{ "id": "zone-1", "label": { (locale): "First group" } }, { "id": "zone-2", "label": { (locale): "Second group" } }],
            "items": [
                { "id": Id::new().to_string(), "label": { (locale): "Belongs in the first" }, "zone": "zone-1" },
                { "id": Id::new().to_string(), "label": { (locale): "Belongs in the second" }, "zone": "zone-2" }
            ]
        })),
        Layout::Sequence => question(serde_json::json!({ "type": "sequence", "steps": [
            { "id": Id::new().to_string(), "text": { (locale): "First step" } },
            { "id": Id::new().to_string(), "text": { (locale): "Second step" } },
            { "id": Id::new().to_string(), "text": { (locale): "Third step" } }
        ]})),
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
                    style.text_align = if layout == Layout::TitleAndContent { Default::default() } else { scormcraft_core::schema::TextAlign::Center };
                }
            }
            s
        }
    }
}

/// (scene id, index) just after the selected slide.
pub fn after_current(doc: Doc) -> Option<(Id, usize)> {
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
    // A slide that starts with a layer showing opens on it: what there is to
    // fill in is there.
    let first = slide.base.layers.iter().find(|l| l.visible).map(|l| l.id.clone());
    if doc.edit(Op::InsertSlide { scene, index, slide }, None) {
        doc.slide.set(id);
        doc.edit_layer(first);
    }
}

/// Insert a copy of a pack's template slide after the selected one and open
/// it. Like a duplicated slide it gets fresh ids for the slide, its blocks,
/// layers, question, triggers and timeline, with the references between them
/// following; its English text is filed under the course's language.
pub fn insert_template(mut doc: Doc, template: &Slide, components: &[Component]) {
    let Some((scene, index)) = after_current(doc) else { return };
    let locale = doc.course.peek().metadata.language.to_string();
    let copy = slide_with_fresh_ids(&scormcraft_theme_packs::in_locale(template, &locale));
    let id = copy.id().clone();
    let insert = Op::InsertSlide { scene, index, slide: copy };
    // Bound first: the read of the course must end before the edit.
    let first = bring_components(&doc.course.peek(), components);
    let op = match first {
        Some(first) => Op::Batch { ops: vec![first, insert] },
        None => insert,
    };
    if doc.edit(op, None) {
        doc.slide.set(id);
        doc.select(vec![]);
    }
}

pub fn duplicate_slide(mut doc: Doc) {
    let Some(slide) = doc.current_slide() else { return };
    let Some((scene, index)) = after_current(doc) else { return };
    let mut copy = slide_with_fresh_ids(&slide);
    copy.base.name = trf!("{name} copy", name = slide.base.name);
    let id = copy.id().clone();
    if doc.edit(Op::InsertSlide { scene, index, slide: copy }, None) {
        doc.slide.set(id);
    }
}

/// Delete the selected slide, unless it is its scene's only one, and fix
/// what pointed at it (triggers, buttons, branches) in the same undo step.
pub fn delete_slide(doc: Doc) {
    let id = doc.slide.peek().clone();
    let alone = doc.course.peek().scenes.iter().any(|s| s.slides.len() == 1 && s.slides[0].id() == &id);
    if alone {
        let mut last_error = doc.last_error;
        last_error.set(Some(tr("A scene needs at least one slide. Delete the scene instead, in Story View.").into()));
        return;
    }
    // Built before the edit: reading the course inside `doc.edit(..)` would
    // still hold it while the edit writes it, and the studio would crash.
    let op = scormcraft_edit::remove_slide(&doc.course.peek(), &id);
    if doc.edit(op, None) {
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
            reverse_on_back: s.base.transition.as_ref().is_some_and(|t| t.reverse_on_back),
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

/// Default animation length, in ms.
pub const ANIMATION_MS: f64 = 500.0;

#[cfg(test)]
mod tests {
    use super::*;
    use scormcraft_core::schema::Block;
    use scormcraft_core::Validate;

    #[test]
    fn the_more_blocks_make_a_valid_course() {
        let mut c = crate::library::blank_course("T", "en");
        for (kind, size) in [
            (new_slider("en"), SLIDER_SIZE),
            (new_dial(), DIAL_SIZE),
            (new_marker("en"), MARKER_SIZE),
            (new_embed(), EMBED_SIZE),
            (new_chart("en"), CHART_SIZE),
        ] {
            c.scenes[0].slides[0].base.blocks.push(Block::new(Position { x: 0.0, y: 0.0 }, size, kind));
        }
        assert!(c.check().is_ok(), "{:?}", c.check().err());
    }

    #[test]
    fn every_layout_makes_a_valid_slide() {
        let mut c = crate::library::blank_course("T", "en");
        let stage = c.stage_size;
        for layout in Layout::ALL {
            c.scenes[0].slides.push(layout_slide(layout, "en", stage));
        }
        assert!(c.check().is_ok(), "{:?}", c.check().err());
    }
}
