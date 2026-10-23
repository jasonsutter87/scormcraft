//! Insert: slides, text, pictures and shapes, media, interactive elements.

use dioxus::prelude::*;
use podium_core::schema::Size;
use podium_core::MediaSrc;

use super::home::{NewSlideButton, SHAPES};
use super::{Big, BigUpload, Group, Small};
use crate::editor::actions::{self, Layout};
use crate::editor::Doc;

/// Upload the chosen file and insert it as an image, video or audio block
/// (by its media type), at its own size capped for images.
pub async fn upload_and_insert(doc: Doc, e: FormEvent) {
    let Some(file) = e.files().into_iter().next() else { return };
    let mime = file.content_type().unwrap_or_else(|| "application/octet-stream".into());
    let Ok(bytes) = file.read_bytes().await else { return };
    let tenant = doc.tenant.peek().clone();
    match crate::api::upload_asset(&tenant, &file.name(), &mime, bytes.to_vec()).await {
        Ok(asset) => {
            let Ok(src) = MediaSrc::try_from(asset.path.to_string()) else { return };
            let size = if mime.starts_with("image/") {
                let (w, h) = asset.dimensions.map(|d| (d.width, d.height)).unwrap_or((actions::IMAGE_SIZE.width, actions::IMAGE_SIZE.height));
                Size { width: w.min(actions::IMAGE_MAX.width), height: h.min(actions::IMAGE_MAX.height) }
            } else {
                actions::MEDIA_SIZE
            };
            actions::insert_block(doc, actions::media_kind(&mime, src), size);
        }
        Err(err) => {
            let mut last_error = doc.last_error;
            last_error.set(Some(format!("Upload failed: {}", err.describe())))
        }
    }
}

#[component]
pub fn InsertTab() -> Element {
    let doc = use_context::<Doc>();
    let locale = doc.course.read().metadata.language.to_string();
    let (l1, l2) = (locale.clone(), locale);
    rsx! {
        Group { label: "Slides", NewSlideButton {} }
        Group { label: "Text",
            Big { icon: "text", label: "Text Box", onclick: move |_| actions::insert_block(doc, actions::new_text(&l1, "<p>New text</p>", actions::TEXT_FONT_SIZE), actions::TEXT_SIZE) }
            Big { icon: "button", label: "Button", onclick: move |_| actions::insert_block(doc, actions::new_button(&l2), actions::BUTTON_SIZE) }
        }
        Group { label: "Images",
            BigUpload { icon: "picture", label: "Picture", accept: "image/*", on_pick: move |e| upload_and_insert(doc, e) }
            div { class: "ribbon-gallery tall",
                for (kind, icon, label) in SHAPES {
                    Small { key: "{icon}", icon: icon, title: "Insert {label}", onclick: move |_| actions::insert_block(doc, actions::new_shape(kind), actions::SHAPE_SIZE) }
                }
            }
        }
        Group { label: "Media",
            BigUpload { icon: "video", label: "Video", accept: "video/*", on_pick: move |e| upload_and_insert(doc, e) }
            BigUpload { icon: "audio", label: "Audio", accept: "audio/*", on_pick: move |e| upload_and_insert(doc, e) }
        }
        Group { label: "Interactive",
            Big { icon: "hotspot", label: "Hotspot", title: "A clickable area for triggers", onclick: move |_| actions::insert_block(doc, actions::new_hotspot(), actions::HOTSPOT_SIZE) }
            Big { icon: "question", label: "Question", title: "New multiple-choice question slide", onclick: move |_| actions::new_slide(doc, Layout::MultipleChoice) }
            Big { icon: "question", label: "True / False", onclick: move |_| actions::new_slide(doc, Layout::TrueFalse) }
        }
    }
}
