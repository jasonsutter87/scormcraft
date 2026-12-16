//! Properties for the selected block, or for the slide and course when
//! nothing is selected. Each field edit is an op; edits to one field merge
//! into one undo step until the field loses focus. The undo key is the
//! entity's id and the field's course-JSON name (`<id>:border.width`).

mod asset_picker;
pub(crate) use asset_picker::UploadButton;
mod block;
mod completion;
pub(crate) mod fields;
mod question_settings;
mod flow;
mod slide;
mod states;
mod states_model;

use dioxus::prelude::*;
use scormcraft_edit::find_block;

use super::Doc;
use crate::i18n::tr;
use crate::trf;
use block::BlockPanel;
use slide::{CoursePanel, SlidePanel};
pub(crate) use asset_picker::AssetPicker;
pub(crate) use fields::ColorField;
pub(crate) use block::type_label;
pub(crate) use slide::CourseSettings;

#[component]
pub fn Inspector() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<super::ui::Ui>();
    let selection = doc.selection.read().clone();
    let course = doc.course.read().clone();
    let content = match selection.as_slice() {
        [one] => match find_block(&course, one) {
            Some(b) => rsx! { BlockPanel { key: "{one}", block: b.clone() } },
            None => rsx! {},
        },
        [] => match doc.current_slide() {
            Some(s) if doc.source.is_some() => rsx! { super::sources::SourcePanel { kind: doc.source.unwrap_or(super::sources::SourceKind::Component), slide: s } },
            Some(s) => rsx! {
                SlidePanel { key: "{s.id()}", slide: s.clone() }
                CoursePanel {}
            },
            None => rsx! {},
        },
        many => rsx! { p { class: "studio-muted", {trf!("{count} blocks selected. Drag to move them together, or press Delete.", count = many.len())} } },
    };
    rsx! {
        aside { class: "studio-inspector", "aria-label": tr("Format"),
            div { class: "pane-title",
                span { {tr("Format")} }
                if doc.source.is_none() {
                    super::popout::PopOutButton { which: super::ui::Popout::Format }
                    button { r#type: "button", "aria-label": tr("Close the Format pane"), onclick: move |_| ui.format_pane.set(false), "✕" }
                }
            }
            {content}
        }
    }
}
