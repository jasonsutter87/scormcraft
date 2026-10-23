//! Insert tools, undo/redo, save state and preview.

use dioxus::prelude::*;
use podium_core::schema::{Block, BlockKind, ButtonAction, ButtonActionType, Localized, Position, ShapeKind, Size, TextStyle};
use podium_core::MediaSrc;
use podium_edit::{Op, Parent};

use super::{Doc, SaveState};

fn insert(doc: Doc, kind: BlockKind, size: Size) {
    let Some(slide) = doc.current_slide() else { return };
    let stage = doc.course.peek().stage_size;
    let at = Position {
        x: ((stage.width as f64 - size.width) / 2.0).round(),
        y: ((stage.height as f64 - size.height) / 2.0).round(),
    };
    let block = Block::new(at, size, kind);
    let id = block.id().clone();
    let op = Op::InsertBlock { parent: Parent::Slide(slide.id().clone()), index: slide.base.blocks.len(), block };
    if doc.edit(op, None) {
        doc.select(vec![id]);
    }
}

// Default sizes for inserted blocks, in stage pixels.
const TEXT_SIZE: Size = Size { width: 400.0, height: 80.0 };
const TEXT_FONT_SIZE: f64 = 24.0;
const SHAPE_SIZE: Size = Size { width: 200.0, height: 120.0 };
const BUTTON_SIZE: Size = Size { width: 180.0, height: 48.0 };
/// Used when the server doesn't report an image's dimensions (it doesn't yet).
const IMAGE_SIZE: Size = Size { width: 400.0, height: 300.0 };
/// Larger images are inserted at most this big.
const IMAGE_MAX: Size = Size { width: 800.0, height: 600.0 };

fn new_text(locale: &str) -> BlockKind {
    BlockKind::Text {
        content: Localized::single(locale, "<p>New text</p>"),
        style: TextStyle { font_size: TEXT_FONT_SIZE, ..Default::default() },
    }
}

fn new_shape() -> BlockKind {
    BlockKind::Shape { shape: ShapeKind::Rectangle, icon_id: None, color: None }
}

fn new_button(locale: &str) -> BlockKind {
    BlockKind::Button {
        label: Localized::single(locale, "Continue"),
        style: None,
        action: Some(ButtonAction { kind: ButtonActionType::NextSlide, target: None }),
    }
}

/// Upload the chosen image, then insert it at its own size, capped.
async fn upload_and_insert_image(doc: Doc, e: FormEvent) {
    let Some(file) = e.files().into_iter().next() else { return };
    let mime = file.content_type().unwrap_or_else(|| "application/octet-stream".into());
    let Ok(bytes) = file.read_bytes().await else { return };
    let tenant = doc.tenant.peek().clone();
    match crate::api::upload_asset(&tenant, &file.name(), &mime, bytes.to_vec()).await {
        Ok(asset) => {
            let (w, h) = asset.dimensions.map(|d| (d.width, d.height)).unwrap_or((IMAGE_SIZE.width, IMAGE_SIZE.height));
            let Ok(src) = MediaSrc::try_from(asset.path.to_string()) else { return };
            let kind = BlockKind::Image { src, alt: Localized::default(), fit: Default::default(), filter: None };
            insert(doc, kind, Size { width: w.min(IMAGE_MAX.width), height: h.min(IMAGE_MAX.height) });
        }
        Err(err) => {
            let mut last_error = doc.last_error;
            last_error.set(Some(format!("Upload failed: {}", err.describe())))
        }
    }
}

#[component]
pub fn Toolbar() -> Element {
    let mut doc = use_context::<Doc>();
    let locale = doc.course.read().metadata.language.to_string();
    let history = doc.history.read();
    let (can_undo, can_redo) = (history.can_undo(), history.can_redo());
    drop(history);
    let title = {
        let c = doc.course.read();
        c.metadata.title.resolve(&locale, "en").unwrap_or("Untitled").to_owned()
    };
    let (l1, l2) = (locale.clone(), locale.clone());

    rsx! {
        div { class: "studio-toolbar", role: "toolbar", "aria-label": "Editor",
            strong { class: "studio-doc-title", "{title}" }
            div { class: "studio-group", "aria-label": "Insert",
                button { r#type: "button", class: "studio-tool", onclick: move |_| insert(doc, new_text(&l1), TEXT_SIZE), "Text" }
                button { r#type: "button", class: "studio-tool", onclick: move |_| insert(doc, new_shape(), SHAPE_SIZE), "Shape" }
                button { r#type: "button", class: "studio-tool", onclick: move |_| insert(doc, new_button(&l2), BUTTON_SIZE), "Button" }
                label { class: "studio-tool studio-file", title: "Upload an image and place it",
                    "Image"
                    input { r#type: "file", accept: "image/*", onchange: move |e: FormEvent| upload_and_insert_image(doc, e) }
                }
            }
            div { class: "studio-group",
                button { r#type: "button", class: "studio-tool", title: "Undo (⌘Z)", disabled: !can_undo, onclick: move |_| doc.undo(), "Undo" }
                button { r#type: "button", class: "studio-tool", title: "Redo (⇧⌘Z)", disabled: !can_redo, onclick: move |_| doc.redo(), "Redo" }
            }
            span { class: "studio-spacer" }
            SaveStatus {}
            button { r#type: "button", class: "studio-button small ghost", title: "Save (⌘S)", onclick: move |_| { spawn(doc.save_now()); }, "Save" }
            button { r#type: "button", class: "studio-button small", onclick: move |_| doc.previewing.set(true), "Preview" }
        }
    }
}

/// Where saving stands; a conflict offers to reload the newer revision.
#[component]
fn SaveStatus() -> Element {
    let doc = use_context::<Doc>();
    let save = doc.save.read().clone();
    match save {
        SaveState::Saved => rsx! { span { class: "studio-save ok", "Saved" } },
        SaveState::Unsaved => rsx! { span { class: "studio-save", "Unsaved changes" } },
        SaveState::Saving => rsx! { span { class: "studio-save", "Saving…" } },
        SaveState::Failed(e) => rsx! { span { class: "studio-save bad", title: "{e}", "Save failed" } },
        SaveState::Conflict { current } => rsx! {
            span { class: "studio-save bad", "Someone else saved revision {current}." }
            button { r#type: "button", class: "studio-button small", onclick: move |_| {
                if let Some(w) = web_sys::window() { let _ = w.location().reload(); }
            }, "Reload" }
        },
    }
}
