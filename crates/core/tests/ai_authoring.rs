//! The slides in `docs/ai-authoring.md` are the first thing a model copies,
//! so each one must decode and validate. Fenced blocks tagged `json slide`
//! are whole slides; `json block` are single blocks.

use scormcraft_core::schema::{Block, Slide};
use scormcraft_core::Validate;

const GUIDE: &str = include_str!("../../../docs/ai-authoring.md");

/// The fenced code blocks with this info string, in order.
fn fences(info: &str) -> Vec<&'static str> {
    let open = format!("```{info}\n");
    GUIDE.split(open.as_str()).skip(1).map(|rest| rest.split("\n```").next().unwrap()).collect()
}

#[test]
fn every_example_slide_is_valid() {
    let slides = fences("json slide");
    assert!(slides.len() >= 5, "the guide should show a two-column slide, a step row, a card grid, a header and footer, and a decoration");
    for raw in slides {
        let slide: Slide = serde_json::from_str(raw).unwrap_or_else(|e| panic!("{e}\n{raw}"));
        slide.check().unwrap_or_else(|e| panic!("{} is invalid: {e:?}", slide.base.name));
        // Round-trips: nothing in the example is dropped on the way in.
        let back: Slide = serde_json::from_value(serde_json::to_value(&slide).unwrap()).unwrap();
        assert_eq!(back, slide);
    }
}

#[test]
fn every_example_block_is_valid() {
    let blocks = fences("json block");
    assert!(!blocks.is_empty());
    for raw in blocks {
        let block: Block = serde_json::from_str(raw).unwrap_or_else(|e| panic!("{e}\n{raw}"));
        block.check().unwrap_or_else(|e| panic!("{raw} is invalid: {e:?}"));
    }
}
