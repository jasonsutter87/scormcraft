//! Home: clipboard, slides, font, paragraph, drawing, arrange, editing.

use dioxus::prelude::*;
use podium_core::schema::{FontStyle, FontWeight, ShapeKind, TextAlign, TextDecoration, VerticalAlign};
use podium_core::Color;

use super::{Big, ColorPick, Group, Row, Small, Stack};
use crate::editor::actions::{self, Arrange, Layout};
use crate::editor::ui::Ui;
use crate::editor::Doc;

/// Fonts offered in the font box: widely installed system faces.
pub const FONTS: [&str; 10] = [
    "Inter", "Arial", "Calibri", "Segoe UI", "Verdana", "Tahoma", "Georgia", "Times New Roman", "Trebuchet MS", "Courier New",
];

/// Point sizes offered in the size box, as in Office.
pub const SIZES: [u32; 16] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 32, 36, 48, 60, 72];

#[component]
pub fn HomeTab() -> Element {
    let doc = use_context::<Doc>();
    rsx! {
        ClipboardGroup {}
        SlidesGroup {}
        FontGroup {}
        ParagraphGroup {}
        DrawingGroup {}
        ArrangeGroup {}
        Group { label: "Editing",
            Stack {
                Small { icon: "select", label: "Select All", onclick: move |_| actions::select_all(doc) }
            }
        }
    }
}

#[component]
fn ClipboardGroup() -> Element {
    let ui = use_context::<Ui>();
    let doc = use_context::<Doc>();
    let selected = !doc.selection.read().is_empty();
    let can_paste = !ui.clipboard.read().is_empty();
    rsx! {
        Group { label: "Clipboard",
            Big { icon: "paste", label: "Paste", disabled: !can_paste, title: "Paste (⌘V)", onclick: move |_| actions::paste(ui, doc) }
            Stack {
                Small { icon: "cut", label: "Cut", disabled: !selected, title: "Cut (⌘X)", onclick: move |_| actions::cut(ui, doc) }
                Small { icon: "copy", label: "Copy", disabled: !selected, title: "Copy (⌘C)", onclick: move |_| actions::copy(ui, doc) }
                Small { icon: "duplicate", label: "Duplicate", disabled: !selected, title: "Duplicate (⌘D)", onclick: move |_| actions::duplicate(doc) }
            }
        }
    }
}

#[component]
pub fn SlidesGroup() -> Element {
    let doc = use_context::<Doc>();
    rsx! {
        Group { label: "Slides",
            NewSlideButton {}
            Stack {
                Small { icon: "duplicate", label: "Duplicate Slide", onclick: move |_| actions::duplicate_slide(doc) }
                Small { icon: "delete", label: "Delete Slide", onclick: move |_| actions::delete_slide(doc) }
                Small { icon: "scene", label: "New Scene", onclick: move |_| crate::editor::thumbnails::add_scene(doc) }
            }
        }
    }
}

/// New Slide, with PowerPoint's layout gallery under the arrow.
#[component]
pub fn NewSlideButton() -> Element {
    let doc = use_context::<Doc>();
    let mut open = use_signal(|| false);
    rsx! {
        div { class: "ribbon-split",
            Big { icon: "slide", label: "New Slide", title: "New slide with the Title and Content layout", onclick: move |_| actions::new_slide(doc, Layout::TitleAndContent) }
            button {
                r#type: "button",
                class: "ribbon-split-arrow",
                "aria-label": "Choose a layout",
                "aria-expanded": if open() { "true" } else { "false" },
                onclick: move |_| open.toggle(),
                "▾"
            }
            if open() {
                div { class: "ribbon-menu", role: "menu", onmouseleave: move |_| open.set(false),
                    div { class: "ribbon-menu-title", "Layouts" }
                    for layout in Layout::ALL {
                        button {
                            key: "{layout.label()}",
                            r#type: "button",
                            role: "menuitem",
                            class: "ribbon-menu-item",
                            onclick: move |_| {
                                open.set(false);
                                actions::new_slide(doc, layout);
                            },
                            super::super::icons::Icon { name: layout.icon(), size: 32 }
                            span { "{layout.label()}" }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn FontGroup() -> Element {
    let doc = use_context::<Doc>();
    let style = actions::selected_text_style(doc);
    let off = style.is_none();
    let style = style.unwrap_or_default();
    let bold = style.font_weight >= FontWeight::W600;
    let italic = style.font_style == FontStyle::Italic;
    let underline = style.text_decoration == TextDecoration::Underline;
    let size = style.font_size.round() as u32;
    let set = move |field: &'static str, f: fn(&mut podium_core::schema::TextStyle)| {
        actions::patch_selected_once(doc, field, move |b| if let Some(s) = actions::text_style_mut(b) { f(s) })
    };
    rsx! {
        Group { label: "Font",
            Stack {
                Row {
                    select {
                        class: "ribbon-select font",
                        "aria-label": "Font",
                        disabled: off,
                        onchange: move |e: FormEvent| {
                            let family = e.value();
                            actions::patch_selected_once(doc, "style.fontFamily", move |b| if let Some(s) = actions::text_style_mut(b) { s.font_family = family.clone() })
                        },
                        if !FONTS.contains(&style.font_family.as_str()) {
                            option { value: "{style.font_family}", selected: true, "{style.font_family}" }
                        }
                        for f in FONTS {
                            option { key: "{f}", value: f, selected: style.font_family == f, style: "font-family:'{f}'", "{f}" }
                        }
                    }
                    select {
                        class: "ribbon-select size",
                        "aria-label": "Font size",
                        disabled: off,
                        onchange: move |e: FormEvent| if let Ok(n) = e.value().parse::<f64>() {
                            actions::patch_selected_once(doc, "style.fontSize", move |b| if let Some(s) = actions::text_style_mut(b) { s.font_size = n })
                        },
                        if !SIZES.contains(&size) {
                            option { value: "{size}", selected: true, "{size}" }
                        }
                        for n in SIZES {
                            option { key: "{n}", value: "{n}", selected: n == size, "{n}" }
                        }
                    }
                }
                Row {
                    Small { icon: "bold", title: "Bold", active: bold, disabled: off, onclick: move |_| {
                        if bold { set("style.fontWeight", |s| s.font_weight = FontWeight::W400) } else { set("style.fontWeight", |s| s.font_weight = FontWeight::W700) }
                    } }
                    Small { icon: "italic", title: "Italic", active: italic, disabled: off, onclick: move |_| {
                        if italic { set("style.fontStyle", |s| s.font_style = FontStyle::Normal) } else { set("style.fontStyle", |s| s.font_style = FontStyle::Italic) }
                    } }
                    Small { icon: "underline", title: "Underline", active: underline, disabled: off, onclick: move |_| {
                        if underline { set("style.textDecoration", |s| s.text_decoration = TextDecoration::None) } else { set("style.textDecoration", |s| s.text_decoration = TextDecoration::Underline) }
                    } }
                    Small { icon: "grow-font", title: "Grow font", disabled: off, onclick: move |_| set("style.fontSize", |s| s.font_size = grow(s.font_size, true)) }
                    Small { icon: "shrink-font", title: "Shrink font", disabled: off, onclick: move |_| set("style.fontSize", |s| s.font_size = grow(s.font_size, false)) }
                    ColorPick {
                        icon: "font-color",
                        label: "Font colour",
                        value: style.color.to_string(),
                        disabled: off,
                        on_pick: move |hex: String| if let Ok(c) = Color::try_from(hex) {
                            actions::patch_selected(doc, "style.color", move |b| if let Some(s) = actions::text_style_mut(b) { s.color = c.clone() })
                        },
                    }
                }
            }
        }
    }
}

/// The next size up or down in the size list.
fn grow(size: f64, up: bool) -> f64 {
    let now = size.round() as u32;
    let next = if up {
        SIZES.iter().copied().find(|&s| s > now).unwrap_or(now + 12)
    } else {
        SIZES.iter().rev().copied().find(|&s| s < now).unwrap_or(SIZES[0])
    };
    next as f64
}

#[component]
fn ParagraphGroup() -> Element {
    let doc = use_context::<Doc>();
    let style = actions::selected_text_style(doc);
    let off = style.is_none();
    let style = style.unwrap_or_default();
    let align = move |a: TextAlign| actions::patch_selected_once(doc, "style.textAlign", move |b| if let Some(s) = actions::text_style_mut(b) { s.text_align = a });
    let valign = move |a: VerticalAlign| actions::patch_selected_once(doc, "style.verticalAlign", move |b| if let Some(s) = actions::text_style_mut(b) { s.vertical_align = a });
    rsx! {
        Group { label: "Paragraph",
            Stack {
                Row {
                    Small { icon: "align-left", title: "Align left", active: style.text_align == TextAlign::Left, disabled: off, onclick: move |_| align(TextAlign::Left) }
                    Small { icon: "align-center", title: "Centre", active: style.text_align == TextAlign::Center, disabled: off, onclick: move |_| align(TextAlign::Center) }
                    Small { icon: "align-right", title: "Align right", active: style.text_align == TextAlign::Right, disabled: off, onclick: move |_| align(TextAlign::Right) }
                    Small { icon: "align-justify", title: "Justify", active: style.text_align == TextAlign::Justify, disabled: off, onclick: move |_| align(TextAlign::Justify) }
                }
                Row {
                    select {
                        class: "ribbon-select",
                        "aria-label": "Vertical alignment",
                        disabled: off,
                        onchange: move |e: FormEvent| valign(match e.value().as_str() {
                            "center" => VerticalAlign::Center,
                            "bottom" => VerticalAlign::Bottom,
                            _ => VerticalAlign::Top,
                        }),
                        option { value: "top", selected: style.vertical_align == VerticalAlign::Top, "Align top" }
                        option { value: "center", selected: style.vertical_align == VerticalAlign::Center, "Align middle" }
                        option { value: "bottom", selected: style.vertical_align == VerticalAlign::Bottom, "Align bottom" }
                    }
                }
            }
        }
    }
}

/// Shapes in the Drawing and Insert galleries.
pub const SHAPES: [(ShapeKind, &str, &str); 6] = [
    (ShapeKind::Rectangle, "rectangle", "Rectangle"),
    (ShapeKind::Circle, "circle", "Oval"),
    (ShapeKind::Triangle, "triangle", "Triangle"),
    (ShapeKind::Line, "line", "Line"),
    (ShapeKind::Arrow, "arrow", "Arrow"),
    (ShapeKind::Star, "star", "Star"),
];

#[component]
fn DrawingGroup() -> Element {
    let doc = use_context::<Doc>();
    let blocks = actions::selected_blocks(doc);
    let off = blocks.is_empty();
    let first = blocks.first();
    let fill = first.and_then(|b| b.base.fill.clone().or_else(|| b.kind.default_fill())).map(|c| c.to_string()).unwrap_or_default();
    let line = first.and_then(|b| b.base.border.as_ref().map(|x| x.color.to_string())).unwrap_or_default();
    rsx! {
        Group { label: "Drawing",
            div { class: "ribbon-gallery",
                for (kind, icon, label) in SHAPES {
                    Small { key: "{icon}", icon: icon, title: "Insert {label}", onclick: move |_| actions::insert_block(doc, actions::new_shape(kind), actions::SHAPE_SIZE) }
                }
            }
            Stack {
                ColorPick { icon: "fill", label: "Shape fill", value: fill, disabled: off,
                    on_pick: move |hex: String| if let Ok(c) = Color::try_from(hex) { actions::patch_selected(doc, "fill", move |b| b.base.fill = Some(c.clone())) } }
                ColorPick { icon: "border", label: "Shape outline", value: line, disabled: off,
                    on_pick: move |hex: String| if let Ok(c) = Color::try_from(hex) {
                        actions::patch_selected(doc, "border.color", move |b| {
                            let border = b.base.border.get_or_insert_with(Default::default);
                            border.color = c.clone();
                            if border.width == 0.0 { border.width = 2.0 }
                        })
                    } }
            }
        }
    }
}

#[component]
pub fn ArrangeGroup() -> Element {
    let doc = use_context::<Doc>();
    let one = doc.selection.read().len() == 1;
    rsx! {
        Group { label: "Arrange",
            Big { icon: "front", label: "Bring to Front", disabled: !one, onclick: move |_| actions::arrange(doc, Arrange::Front) }
            Big { icon: "back", label: "Send to Back", disabled: !one, onclick: move |_| actions::arrange(doc, Arrange::Back) }
            Stack {
                Small { icon: "front", label: "Bring Forward", disabled: !one, onclick: move |_| actions::arrange(doc, Arrange::Forward) }
                Small { icon: "back", label: "Send Backward", disabled: !one, onclick: move |_| actions::arrange(doc, Arrange::Backward) }
            }
        }
    }
}
