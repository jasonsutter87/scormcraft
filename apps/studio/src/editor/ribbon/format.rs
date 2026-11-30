//! The contextual Format tab: fill, outline, size, position and rotation of
//! the selected blocks, plus the full Format pane.

use dioxus::prelude::*;
use scormcraft_core::schema::BlockKind;
use scormcraft_core::{Color, MediaSrc};

use super::home::ArrangeGroup;
use super::{Big, BigUpload, ColorPick, Group, NumberBox, Stack};
use crate::editor::actions;
use crate::editor::ui::Ui;
use crate::editor::Doc;

/// Border width and radius bounds, as `scormcraft-core` validates them.
const MAX_BORDER_WIDTH: f64 = 100.0;
const MAX_BORDER_RADIUS: f64 = 1000.0;

#[component]
pub fn FormatTab() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let blocks = actions::selected_blocks(doc);
    let Some(b) = blocks.first().cloned() else { return rsx! {} };
    let fill = b.base.fill.clone().or_else(|| b.kind.default_fill()).map(|c| c.to_string()).unwrap_or_default();
    let border = b.base.border.clone().unwrap_or_default();
    let is_picture = matches!(b.kind, BlockKind::Image { .. });
    let pane = (ui.format_pane)();
    rsx! {
        if is_picture {
            Group { label: "Adjust",
                BigUpload { icon: "picture", label: "Change Picture", accept: "image/*", on_pick: move |e| replace_picture(doc, e) }
            }
        }
        Group { label: "Styles",
            Stack {
                ColorPick { icon: "fill", label: "Fill", value: fill,
                    on_pick: move |hex: String| if let Ok(c) = Color::try_from(hex) { actions::patch_selected(doc, "fill", move |x| x.base.fill = Some(c.clone())) } }
                ColorPick { icon: "border", label: "Outline", value: border.color.to_string(),
                    on_pick: move |hex: String| if let Ok(c) = Color::try_from(hex) { actions::patch_selected(doc, "border.color", move |x| x.base.border.get_or_insert_with(Default::default).color = c.clone()) } }
            }
            Stack {
                NumberBox { label: "Outline", unit: "px", value: border.width,
                    on_change: move |v: f64| actions::patch_selected(doc, "border.width", move |x| x.base.border.get_or_insert_with(Default::default).width = v.clamp(0.0, MAX_BORDER_WIDTH)) }
                NumberBox { label: "Corners", unit: "px", value: border.radius,
                    on_change: move |v: f64| actions::patch_selected(doc, "border.radius", move |x| x.base.border.get_or_insert_with(Default::default).radius = v.clamp(0.0, MAX_BORDER_RADIUS)) }
                NumberBox { label: "Opacity", unit: "%", value: b.base.opacity * 100.0,
                    on_change: move |v: f64| actions::patch_selected(doc, "opacity", move |x| x.base.opacity = (v / 100.0).clamp(0.0, 1.0)) }
            }
        }
        ArrangeGroup {}
        Group { label: "Size and Position",
            Stack {
                NumberBox { label: "Width", unit: "px", value: b.base.size.width,
                    on_change: move |v: f64| actions::patch_selected(doc, "size.width", move |x| x.base.size.width = v.max(1.0)) }
                NumberBox { label: "Height", unit: "px", value: b.base.size.height,
                    on_change: move |v: f64| actions::patch_selected(doc, "size.height", move |x| x.base.size.height = v.max(1.0)) }
                NumberBox { label: "Rotate", unit: "°", value: b.base.rotation,
                    on_change: move |v: f64| actions::patch_selected(doc, "rotation", move |x| x.base.rotation = v.rem_euclid(360.0)) }
            }
            Stack {
                NumberBox { label: "Left", unit: "px", value: b.base.position.x,
                    on_change: move |v: f64| actions::patch_selected(doc, "position.x", move |x| x.base.position.x = v) }
                NumberBox { label: "Top", unit: "px", value: b.base.position.y,
                    on_change: move |v: f64| actions::patch_selected(doc, "position.y", move |x| x.base.position.y = v) }
            }
        }
        Group { label: "Pane",
            Big { icon: "format-pane", label: "Format Pane", active: pane, title: "Every setting for the selection", onclick: move |_| ui.format_pane.toggle() }
        }
    }
}

/// Upload a new file and point the selected picture at it.
pub(super) async fn replace_picture(doc: Doc, e: FormEvent) {
    let Some(file) = e.files().into_iter().next() else { return };
    let mime = file.content_type().unwrap_or_else(|| "application/octet-stream".into());
    let Ok(bytes) = file.read_bytes().await else { return };
    let tenant = doc.tenant.peek().clone();
    match crate::api::upload_asset(&tenant, &file.name(), &mime, bytes.to_vec()).await {
        Ok(asset) => {
            let Ok(src) = MediaSrc::try_from(asset.path.to_string()) else { return };
            actions::patch_selected_once(doc, "src", move |x| if let BlockKind::Image { src: s, .. } = &mut x.kind { *s = src.clone() });
        }
        Err(err) => {
            let mut last_error = doc.last_error;
            last_error.set(Some(format!("Upload failed: {}", err.describe())))
        }
    }
}
