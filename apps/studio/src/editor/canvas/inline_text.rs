//! Edit a text block in place: a rich-text box over the block that saves
//! when it loses focus, through the same sanitizing and content setter the
//! Format pane uses.

use dioxus::document::eval;
use dioxus::prelude::*;
use podium_core::schema::{Block, BlockKind};
use podium_core::{Id, LocaleKey};
use podium_edit::{find_block, Op};
use podium_render::css;
use podium_render::html::sanitize;

use crate::editor::Doc;

/// `block` with its text for `locale` set to `html`, cleaned as the player
/// would clean it. `None` when that changes nothing.
pub fn with_text(block: &Block, locale: &str, html: &str) -> Option<Block> {
    let clean = sanitize(html);
    let BlockKind::Text { content, .. } = &block.kind else { return None };
    if content.get(locale) == Some(clean.as_str()) {
        return None;
    }
    let key = LocaleKey::try_from(locale).ok()?;
    let mut next = block.clone();
    if let BlockKind::Text { content, .. } = &mut next.kind {
        content.0.insert(key, clean);
    }
    Some(next)
}

/// The id of the editable element for `block`.
fn dom_id(block: &Id) -> String {
    format!("inline-text-{block}")
}

/// Read the box's HTML and save it, then close.
async fn save(doc: Doc, block: Id, locale: String, on_done: EventHandler<()>) {
    let mut ev = eval(&format!(r#"const el = document.getElementById("{}"); dioxus.send(el ? el.innerHTML : null);"#, dom_id(&block)));
    if let Ok(Some(html)) = ev.recv::<Option<String>>().await {
        let current = find_block(&doc.course.peek(), &block).cloned();
        if let Some(next) = current.and_then(|b| with_text(&b, &locale, &html)) {
            doc.edit(Op::ReplaceBlock { block: next }, None);
            doc.seal();
        }
    }
    on_done.call(());
}

#[component]
pub fn InlineText(block: Block, on_done: EventHandler<()>) -> Element {
    let doc = use_context::<Doc>();
    let locale = doc.course.read().metadata.language.to_string();
    let fallback = locale.clone();
    let BlockKind::Text { content, style } = &block.kind else { return rsx! {} };
    let html = sanitize(content.resolve(&locale, &fallback).unwrap_or_default());
    let b = &block.base;
    let id = dom_id(block.id());
    let frame = format!(
        "left:{}px;top:{}px;width:{}px;height:{}px;transform:rotate({}deg);",
        b.position.x, b.position.y, b.size.width, b.size.height, b.rotation
    );
    let block_id = block.id().clone();
    let focus = format!(
        r#"const el = document.getElementById("{id}"); if (el) {{ el.focus(); const r = document.createRange(); r.selectNodeContents(el); const s = getSelection(); s.removeAllRanges(); s.addRange(r); }}"#
    );
    let blur = format!(r#"document.getElementById("{id}")?.blur();"#);
    rsx! {
        div { class: "canvas-inline", style: "{frame}",
            onpointerdown: move |e| e.stop_propagation(),
            ondoubleclick: move |e| e.stop_propagation(),
            oncontextmenu: move |e| e.stop_propagation(),
            div {
                id: "{id}",
                class: "canvas-inline-text",
                style: "{css::text(style)}",
                contenteditable: "true",
                spellcheck: "true",
                dangerous_inner_html: "{html}",
                onmounted: move |_| {
                    eval(&focus);
                },
                // Typing never reaches the canvas's shortcuts; Escape ends the edit.
                onkeydown: move |e: KeyboardEvent| {
                    e.stop_propagation();
                    if e.key() == Key::Escape {
                        eval(&blur);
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
    use podium_core::schema::{Position, Size};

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
    fn unchanged_text_is_not_an_edit() {
        let b = text("<p>same</p>");
        assert!(with_text(&b, "en", "<p>same</p>").is_none());
    }

    #[test]
    fn other_blocks_are_left_alone() {
        let shape = Block::new(Position { x: 0.0, y: 0.0 }, Size { width: 1.0, height: 1.0 }, crate::editor::actions::new_shape(podium_core::schema::ShapeKind::Circle));
        assert!(with_text(&shape, "en", "<p>x</p>").is_none());
    }
}
