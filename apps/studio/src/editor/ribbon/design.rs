//! Design: slide size, backgrounds, theme colours and fonts.

use dioxus::prelude::*;
use scormcraft_core::schema::{Background, BlockKind, StageSize};
use scormcraft_core::Color;
use scormcraft_edit::Op;

use super::home::FONTS;
use super::{Big, ColorPick, Group, Row, Small, Stack};
use crate::editor::actions;
use crate::editor::themes::{ColorwayPicker, ThemeLibrary};
use crate::editor::Doc;
use crate::i18n::{mark, tr};

/// Slide sizes offered, as in PowerPoint's Slide Size menu.
const SLIDE_SIZES: [(&str, StageSize); 3] = [
    (mark("Widescreen (16:9)"), StageSize { width: 1280, height: 720 }),
    (mark("Standard (4:3)"), StageSize { width: 1024, height: 768 }),
    ("16:10", StageSize { width: 1280, height: 800 }),
];

#[component]
pub fn DesignTab() -> Element {
    let doc = use_context::<Doc>();
    let course = doc.course.read().clone();
    let stage = course.stage_size;
    let theme = course.theme.clone();
    let slide_bg = doc.current_slide().and_then(|s| s.base.background.and_then(|b| b.color)).map(|c| c.to_string()).unwrap_or_default();
    let ui = use_context::<crate::editor::ui::Ui>();
    rsx! {
        Group { label: mark("Slide Design"),
            Big { icon: "layout", label: tr("Designs"), title: tr("This slide's content in other layouts"), onclick: move |_| crate::editor::designs::open(ui) }
        }
        Group { label: mark("Theme Library"), ThemeLibrary {} }
        Group { label: mark("Colourway"), ColorwayPicker {} }
        Group { label: mark("Slide Size"),
            for (label, size) in SLIDE_SIZES {
                Big {
                    key: "{label}",
                    icon: "size",
                    label: tr(label),
                    active: stage == size,
                    title: tr("Blocks keep their position and size"),
                    onclick: move |_| { doc.edit(Op::SetStageSize { size }, None); },
                }
            }
        }
        Group { label: mark("Background"),
            Stack {
                ColorPick {
                    icon: "background",
                    label: tr("Every slide"),
                    value: theme.colors.background.to_string(),
                    on_pick: {
                        let theme = theme.clone();
                        move |hex: String| if let Ok(c) = Color::try_from(hex) {
                            let mut t = theme.clone();
                            t.colors.background = c;
                            doc.edit(Op::SetTheme { theme: t }, Some("theme.colors.background"));
                        }
                    },
                }
                ColorPick {
                    icon: "slide",
                    label: tr("This slide"),
                    value: slide_bg,
                    on_pick: move |hex: String| if let Ok(c) = Color::try_from(hex) {
                        actions::patch_slide(doc, "background.color", |s| s.base.background.get_or_insert_with(Background::default).color = Some(c));
                    },
                }
                Small { icon: "apply-all", label: tr("Reset to theme"), title: tr("Remove this slide's own background"),
                    onclick: move |_| { actions::patch_slide(doc, "background", |s| s.base.background = None); doc.seal(); } }
            }
        }
        Group { label: mark("Theme Colours"),
            Stack {
                ColorPick { icon: "theme", label: tr("Accent"), value: theme.colors.primary.to_string(),
                    on_pick: { let theme = theme.clone(); move |hex: String| if let Ok(c) = Color::try_from(hex) {
                        let mut t = theme.clone();
                        t.colors.primary = c;
                        doc.edit(Op::SetTheme { theme: t }, Some("theme.colors.primary"));
                    } } }
                ColorPick { icon: "font-color", label: tr("Text"), value: theme.colors.text.to_string(),
                    on_pick: { let theme = theme.clone(); move |hex: String| if let Ok(c) = Color::try_from(hex) {
                        let mut t = theme.clone();
                        t.colors.text = c;
                        doc.edit(Op::SetTheme { theme: t }, Some("theme.colors.text"));
                    } } }
            }
        }
        Group { label: mark("Fonts"),
            Stack {
                Row {
                    select {
                        class: "ribbon-select font",
                        "aria-label": tr("Font for every text box"),
                        onchange: move |e: FormEvent| apply_font_everywhere(doc, e.value()),
                        option { value: "", {tr("Apply font to all text…")} }
                        for f in FONTS {
                            option { key: "{f}", value: f, style: "font-family:'{f}'", "{f}" }
                        }
                    }
                }
            }
        }
    }
}

/// Set every text block's font in the course, as one undo step.
fn apply_font_everywhere(doc: Doc, family: String) {
    if family.is_empty() {
        return;
    }
    let ops: Vec<Op> = doc
        .course
        .peek()
        .slides()
        .filter_map(|s| {
            let mut next = s.clone();
            for b in next.base.blocks.iter_mut() {
                if let BlockKind::Text { style, .. } = &mut b.kind {
                    style.font_family = family.clone();
                }
            }
            (next != *s).then_some(Op::ReplaceSlide { slide: next })
        })
        .collect();
    if !ops.is_empty() {
        doc.edit(Op::Batch { ops }, None);
    }
}
