//! Layouts: pack templates that hold no words of their own.
//!
//! A template whose top-level container is named `Layout: <category>`
//! (`Layout: steps`) is a *layout*. Each of its texts, buttons and media
//! blocks is a slot, named by the role of the content that goes there:
//!
//! | Name | Holds |
//! | --- | --- |
//! | `Eyebrow`, `Title`, `Lead`, `Footer` | That one text. |
//! | `Extra` | Every paragraph that has no other role, one after another. |
//! | `Item 1` | A container or group: one item, repeated for every item the slide has. |
//! | `Item 1 mark`, `Item 1 title`, `Item 1 body` | An item's parts, inside `Item 1`. |
//! | `Item 1 number` | Drawn with the item's number (`1`, or `01` if the layout writes `01`). |
//! | `Item 1 check` | A tick or symbol the layout draws on every item. |
//! | `Button`, `Media` | The slide's buttons, pictures and video, in order. |
//! | `Label` | Words that belong to the look, not the course (a map's grid coordinates): drawn on every slide as written, and never read as content. |
//!
//! Everything else in a layout is decoration: shapes, panels, rules. When a
//! pack is applied, every slide is rebuilt in the pack's layout for its
//! category (`scormcraft_designs::layout`), so changing the theme changes the
//! layout of every slide and never a word of its content. Slots the slide has
//! no content for are left out; content the layout has no slot for goes
//! after the nearest slot, so nothing is lost.

use scormcraft_core::schema::{Block, BlockKind, Slide};
use scormcraft_core::Validator;

use crate::TemplateCategory;

/// A layout's top-level container is named this, then its category.
pub const LAYOUT_PREFIX: &str = "Layout: ";

/// What a named block in a layout is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Eyebrow,
    Title,
    Lead,
    Extra,
    Footer,
    Button,
    Media,
    /// Words the layout draws as written, on every slide.
    Label,
    /// An item's container: `Item <n>`.
    Item(usize),
    /// An item's part: `Item <n> mark|title|body|number|check`.
    Part(usize, Part),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Mark,
    Title,
    Body,
    /// Decoration the layout draws: the item's number.
    Number,
    /// Decoration the layout draws: a tick or symbol.
    Check,
}

impl Part {
    pub fn name(self) -> &'static str {
        match self {
            Part::Mark => "mark",
            Part::Title => "title",
            Part::Body => "body",
            Part::Number => "number",
            Part::Check => "check",
        }
    }
}

impl Slot {
    pub fn parse(name: &str) -> Option<Slot> {
        Some(match name {
            "Eyebrow" => Slot::Eyebrow,
            "Title" => Slot::Title,
            "Lead" => Slot::Lead,
            "Extra" => Slot::Extra,
            "Footer" => Slot::Footer,
            "Button" => Slot::Button,
            "Media" => Slot::Media,
            "Label" => Slot::Label,
            _ => {
                let rest = name.strip_prefix("Item ")?;
                let (n, part) = match rest.split_once(' ') {
                    Some((n, p)) => (n, Some(p)),
                    None => (rest, None),
                };
                let n: usize = n.parse().ok().filter(|n| *n >= 1)?;
                match part {
                    None => Slot::Item(n),
                    Some("mark") => Slot::Part(n, Part::Mark),
                    Some("title") => Slot::Part(n, Part::Title),
                    Some("body") => Slot::Part(n, Part::Body),
                    Some("number") => Slot::Part(n, Part::Number),
                    Some("check") => Slot::Part(n, Part::Check),
                    Some(_) => return None,
                }
            }
        })
    }

    /// The name a block in this slot has.
    pub fn name(self) -> String {
        match self {
            Slot::Eyebrow => "Eyebrow".into(),
            Slot::Title => "Title".into(),
            Slot::Lead => "Lead".into(),
            Slot::Extra => "Extra".into(),
            Slot::Footer => "Footer".into(),
            Slot::Button => "Button".into(),
            Slot::Media => "Media".into(),
            Slot::Label => "Label".into(),
            Slot::Item(n) => format!("Item {n}"),
            Slot::Part(n, p) => format!("Item {n} {}", p.name()),
        }
    }
}

/// The category a layout slide is for, from its top-level container's name.
pub fn layout_category(slide: &Slide) -> Option<TemplateCategory> {
    slide.base.blocks.iter().find_map(|b| category_named(b.base.name.as_deref()?))
}

/// `Layout: steps` → `Steps`.
pub fn category_named(name: &str) -> Option<TemplateCategory> {
    let rest = name.strip_prefix(LAYOUT_PREFIX)?;
    TemplateCategory::ALL.into_iter().find(|c| c.key() == rest)
}

/// A layout's own checks, on top of a template's: it has no words of its
/// own, so every text is a slot, and item parts sit inside their item.
pub(crate) fn check(slide: &Slide, category: TemplateCategory, v: &mut Validator) {
    let Some(found) = layout_category(slide) else { return };
    if found != category {
        v.error("slide/blocks", format!("the layout is named for {}, but the template's category is {}", found.key(), category.key()));
    }
    fn walk(blocks: &[Block], path: &str, item: Option<usize>, v: &mut Validator) {
        for (i, b) in blocks.iter().enumerate() {
            let here = format!("{path}/{i}");
            let slot = b.base.name.as_deref().and_then(Slot::parse);
            match (&b.kind, slot) {
                (BlockKind::Text { .. }, Some(Slot::Item(_) | Slot::Button | Slot::Media)) | (BlockKind::Text { .. }, None) => v.error(
                    &format!("{here}/name"),
                    "a layout's texts hold the course's words, so each is named by role: Eyebrow, Title, Lead, Extra, Footer, or Item 1 mark/title/body/number/check; words of the look itself are named Label",
                ),
                (BlockKind::Button { .. }, s) if s != Some(Slot::Button) => v.error(&format!("{here}/name"), "a layout's button is a slot: name it Button"),
                (_, Some(Slot::Part(n, _))) if item != Some(n) => {
                    v.error(&format!("{here}/name"), format!("Item {n}'s parts go inside the container named Item {n}"))
                }
                _ => {}
            }
            let inner = match slot {
                Some(Slot::Item(n)) => Some(n),
                _ => item,
            };
            let children = b.kind.children();
            if !children.is_empty() {
                let owned: Vec<Block> = children.into_iter().cloned().collect();
                walk(&owned, &format!("{here}/children"), inner, v);
            }
        }
    }
    walk(&slide.base.blocks, "slide/blocks", None, v);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_names_read_back() {
        for s in [Slot::Title, Slot::Extra, Slot::Label, Slot::Item(3), Slot::Part(2, Part::Body), Slot::Part(1, Part::Number), Slot::Media] {
            assert_eq!(Slot::parse(&s.name()), Some(s));
        }
        assert_eq!(Slot::parse("Item 0"), None);
        assert_eq!(Slot::parse("Item 2 caption"), None);
        assert_eq!(Slot::parse("Pill"), None);
        assert_eq!(category_named("Layout: steps"), Some(TemplateCategory::Steps));
        assert_eq!(category_named("Layout: nope"), None);
    }
}
