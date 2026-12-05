//! Slide designs: the same slide content laid out in many ways, as
//! werbos.design does for website sections.
//!
//! The idea is that content and design are separate. A slide's text, images
//! and buttons are read into a [`Content`] model by role: eyebrow, title,
//! lead, items (each a mark, a title and a body), buttons, media and a footer.
//! A design builds a flow-layout slide from that model. Changing design
//! never loses a word:
//!
//! - **Content blocks keep their ids.** Every text, image, button and media
//!   block is kept (same id, same content), restyled and moved into the new
//!   layout, so animations and triggers on them still work. Only containers
//!   and decoration shapes are rebuilt. Animations of dropped decoration go
//!   with it. If a trigger or interaction names a container or decoration,
//!   the slide is refused rather than broken.
//! - **Blocks are named by role** (`Title`, `Item 2 body`, ...), and the
//!   page container by its design (`Design: cards`). A designed slide reads
//!   back exactly, so switching between designs, and back, is lossless.
//! - **Theme terms only.** Colours are `var(--pd-…)` and fonts are the
//!   theme's, and the theme's text styles are then applied by role
//!   (`scormcraft_theme_packs::restyle_slide`). A design looks native in any
//!   theme, and flow layout makes it reflow on phones.
//!
//! Designs come in two families, like werbos' hero and features sections:
//! [`Family::Title`] for title and section-opening slides, and
//! [`Family::Content`] for slides built around a set of items.

mod build;
mod content;
mod readable;
pub mod layout;

use scormcraft_core::schema::{Slide, StageSize, Theme};

pub use content::{Content, Item};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Title,
    Content,
}

impl Family {
    pub fn label(self) -> &'static str {
        match self {
            Family::Title => mark("Title slides"),
            Family::Content => mark("Content slides"),
        }
    }
}

/// One design: its id (recorded on the slide), the name shown, its family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Design {
    pub id: &'static str,
    pub label: &'static str,
    pub family: Family,
}

/// English shown in the studio, which translates it where it is shown
/// (`crates/i18n` collects every `mark("…")`).
const fn mark(en: &'static str) -> &'static str {
    en
}

const fn d(id: &'static str, label: &'static str, family: Family) -> Design {
    Design { id, label, family }
}

/// Every design, in gallery order.
pub const DESIGNS: &[Design] = &[
    d("split", mark("Split + list"), Family::Title),
    d("center", mark("Centred"), Family::Title),
    d("minimal", mark("Minimal"), Family::Title),
    d("card", mark("Colour card"), Family::Title),
    d("reverse", mark("Reversed split"), Family::Title),
    d("panel", mark("Ink panel"), Family::Title),
    d("strip", mark("Stacked + strip"), Family::Title),
    d("editorial", mark("Editorial"), Family::Title),
    d("grid", mark("Numbered grid"), Family::Content),
    d("cards", mark("Cards"), Family::Content),
    d("list", mark("Numbered list"), Family::Content),
    d("check", mark("Checklist"), Family::Content),
    d("bento", mark("Bento"), Family::Content),
    d("big", mark("One big + small"), Family::Content),
    d("steps", mark("Steps"), Family::Content),
    d("bands", mark("Full-width bands"), Family::Content),
];

/// Why a slide can't take a design.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    UnknownDesign,
    /// Nothing to lay out: the slide has no text.
    NoContent,
    /// A trigger or interaction names a container or decoration that a
    /// design would replace.
    Interactions,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Refusal::UnknownDesign => "there is no such design",
            Refusal::NoContent => "the slide has no text to lay out",
            Refusal::Interactions => "a trigger on this slide points at its layout, so it can't be redesigned without breaking it",
        })
    }
}

/// The design a slide was last given, if it came from here.
pub fn current(slide: &Slide) -> Option<&'static str> {
    let name = slide.base.blocks.iter().find_map(|b| b.base.name.as_deref()?.strip_prefix(build::DESIGN_PREFIX))?;
    DESIGNS.iter().find(|d| d.id == name).map(|d| d.id)
}

/// The family that suits a slide: content designs for one built around
/// items, title designs for one led by a big title.
pub fn suggested(slide: &Slide) -> Family {
    match content::read(slide) {
        Ok(c) if c.items.len() >= 2 && c.title.as_ref().is_none_or(|t| content::size(t) < 52.0) => Family::Content,
        _ => Family::Title,
    }
}

/// `slide` laid out as `design`, in `theme`, on a stage of `stage`. Layers,
/// notes, audio, timing and everything else about the slide stay.
pub fn redesign(slide: &Slide, theme: &Theme, stage: StageSize, design: &str) -> Result<Slide, Refusal> {
    let design = DESIGNS.iter().find(|d| d.id == design).ok_or(Refusal::UnknownDesign)?;
    let content = content::read(slide)?;
    let built = readable::accents(build::build(slide, &content, design, stage)?, theme);
    Ok(scormcraft_theme_packs::restyle_slide(&built, theme, theme))
}

/// A slide built from `content` (each entry a block as JSON) laid out as
/// `design`, in `theme`. `slide` gives its id, name and everything else
/// about it; its own blocks are replaced. For tools that write a slide's
/// words and let a design do the layout.
pub fn compose(slide: &Slide, content: &Content, theme: &Theme, stage: StageSize, design: &str) -> Result<Slide, Refusal> {
    let design = DESIGNS.iter().find(|d| d.id == design).ok_or(Refusal::UnknownDesign)?;
    if content.title.is_none() && content.lead.is_none() && content.items.is_empty() && content.extras.is_empty() {
        return Err(Refusal::NoContent);
    }
    let built = readable::accents(build::build(slide, content, design, stage)?, theme);
    Ok(scormcraft_theme_packs::restyle_slide(&built, theme, theme))
}

#[cfg(test)]
mod tests;
