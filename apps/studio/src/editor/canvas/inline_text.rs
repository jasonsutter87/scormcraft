//! Edit a text block in place: a rich-text box over the block that saves
//! when it loses focus, through the same sanitizing and content setter the
//! Format pane uses.

use crate::editor::a11y;
use dioxus::prelude::*;
use scormcraft_core::schema::{Block, BlockKind};
use scormcraft_core::{Id, LocaleKey};
use scormcraft_edit::{find_block, Op};
use scormcraft_render::css;
use scormcraft_render::html::sanitize;
use scormcraft_render::theme::{resolve_colors, theme_vars};

use crate::editor::Doc;
use crate::skin::color::{luminance, parse_color};

/// `block` with its text for `locale` set to `html`, cleaned as the player
/// would clean it. `None` when that changes nothing.
pub fn with_text(block: &Block, locale: &str, html: &str) -> Option<Block> {
    let clean = sanitize(html);
    let BlockKind::Text { content, .. } = &block.kind else { return None };
    if content.get(locale) == Some(clean.as_str()) {
        return None;
    }
    // Not translated yet, and left as another language's words: still not.
    if content.get(locale).is_none() && content.0.values().any(|v| sanitize(v) == clean) {
        return None;
    }
    let key = LocaleKey::try_from(locale).ok()?;
    let mut next = block.clone();
    if let BlockKind::Text { content, .. } = &mut next.kind {
        content.0.insert(key, clean);
    }
    Some(next)
}

/// `block` tall enough for words that need `height`, in slide pixels: text
/// past the bottom of its box is cut off on the slide. Never made shorter.
fn grown(mut block: Block, height: f64) -> Block {
    // Half a pixel is rounding, not a line of text.
    if height.is_finite() && height > block.base.size.height + 1.0 {
        block.base.size.height = height.ceil();
    }
    block
}

/// The paper to type on, white or dark, whichever `ink` can be read on.
fn paper(ink: &str) -> &'static str {
    match parse_color(ink) {
        Some(c) if luminance(c) > 0.4 => "#1f2937",
        _ => "#ffffff",
    }
}

/// The id of the editable element for `block`.
fn dom_id(block: &Id) -> String {
    format!("inline-text-{block}")
}

/// Read the box's HTML and save it, then close.
async fn save(doc: Doc, block: Id, locale: String, on_done: EventHandler<()>) {
    if let Some((html, height)) = a11y::typed(&dom_id(&block)).await {
        let current = find_block(&doc.course.peek(), &block).cloned();
        if let Some(next) = current.and_then(|b| with_text(&b, &locale, &html)) {
            doc.edit(Op::ReplaceBlock { block: grown(next, height) }, None);
            doc.seal();
        }
    }
    on_done.call(());
}

#[component]
pub fn InlineText(block: Block, on_done: EventHandler<()>) -> Element {
    let doc = use_context::<Doc>();
    let locale = doc.locale();
    let fallback = locale.clone();
    let BlockKind::Text { content, style } = &block.kind else { return rsx! {} };
    let html = sanitize(content.resolve(&locale, &fallback).unwrap_or_default());
    let b = &block.base;
    let id = dom_id(block.id());
    let ink = resolve_colors(style.color.as_str(), &doc.course.read());
    let frame = format!(
        "{}left:{}px;top:{}px;width:{}px;min-height:{}px;transform:rotate({}deg);background:{};",
        // The box is outside the slide, where the theme's colours are set.
        theme_vars(&doc.course.read()),
        b.position.x,
        b.position.y,
        b.size.width,
        b.size.height,
        b.rotation,
        paper(&ink)
    );
    // Grows with the words; as tall as the box at least, so they sit where
    // they will on the slide.
    let words = format!("{}height:auto;min-height:{}px;overflow:visible;", css::text(style), b.size.height);
    let block_id = block.id().clone();
    let (focus_id, blur_id) = (id.clone(), id.clone());
    rsx! {
        div { class: "canvas-inline scormcraft-block-text", style: "{frame}",
            onpointerdown: move |e| e.stop_propagation(),
            ondoubleclick: move |e| e.stop_propagation(),
            oncontextmenu: move |e| e.stop_propagation(),
            div {
                id: "{id}",
                class: "canvas-inline-text",
                style: "{words}",
                contenteditable: "true",
                spellcheck: "true",
                lang: "{locale}",
                // Arabic and Hebrew: the caret and selection run from the right.
                dir: scormcraft_translate::is_rtl(&locale).then_some("rtl"),
                dangerous_inner_html: "{html}",
                onmounted: move |_| a11y::focus_and_select_all(&focus_id),
                // Typing never reaches the canvas's shortcuts; Escape ends the edit.
                onkeydown: move |e: KeyboardEvent| {
                    e.stop_propagation();
                    if e.key() == Key::Escape {
                        a11y::blur(&blur_id);
                    }
                },
                onblur: move |_| {
                    spawn(save(doc, block_id.clone(), locale.clone(), on_done));
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scormcraft_core::schema::{Position, Size};

    fn text(html: &str) -> Block {
        Block::new(Position { x: 0.0, y: 0.0 }, Size { width: 100.0, height: 40.0 }, crate::editor::actions::new_text("en", html, 20.0))
    }

    fn html_of(b: &Block) -> String {
        match &b.kind {
            BlockKind::Text { content, .. } => content.get("en").unwrap_or_default().to_owned(),
            _ => String::new(),
        }
    }

    #[test]
    fn saved_text_is_sanitized() {
        let b = text("<p>old</p>");
        let next = with_text(&b, "en", "<p>new</p><script>alert(1)</script>").unwrap();
        let saved = html_of(&next);
        assert!(saved.contains("new") && !saved.contains("script"));
        assert_eq!(next.id(), b.id());
    }

    #[test]
    fn a_box_grows_to_its_words_and_never_shrinks() {
        let b = text("<p>old</p>");
        assert_eq!(grown(b.clone(), 96.3).base.size.height, 97.0);
        for h in [40.6, 12.0, f64::NAN] {
            assert_eq!(grown(b.clone(), h).base.size.height, 40.0);
        }
        assert_eq!((paper("#ffffff"), paper("#111111"), paper("nonsense")), ("#1f2937", "#ffffff", "#ffffff"));
    }

    #[test]
    fn unchanged_text_is_not_an_edit() {
        let b = text("<p>same</p>");
        assert!(with_text(&b, "en", "<p>same</p>").is_none());
    }

    #[test]
    fn other_blocks_are_left_alone() {
        let shape = Block::new(Position { x: 0.0, y: 0.0 }, Size { width: 1.0, height: 1.0 }, crate::editor::actions::new_shape(scormcraft_core::schema::ShapeKind::Circle));
        assert!(with_text(&shape, "en", "<p>x</p>").is_none());
    }
}

#[cfg(test)]
mod untranslated_tests {
    use super::*;

    #[test]
    fn a_text_left_as_it_was_is_not_taken_for_a_translation() {
        let block: Block = serde_json::from_value(serde_json::json!({
            "id": "00000001-0000-4000-8000-000000000000", "type": "text", "content": { "en": "<p>Hello</p>" },
            "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 40 } }))
        .unwrap();
        assert!(with_text(&block, "es", "<p>Hello</p>").is_none());
        let done = with_text(&block, "es", "<p>Hola</p>").unwrap();
        let BlockKind::Text { content, .. } = &done.kind else { panic!() };
        assert_eq!((content.get("en"), content.get("es")), (Some("<p>Hello</p>"), Some("<p>Hola</p>")));
        // Once translated, the same words as the original can be chosen.
        assert!(with_text(&done, "es", "<p>Hello</p>").is_some());
    }
}
