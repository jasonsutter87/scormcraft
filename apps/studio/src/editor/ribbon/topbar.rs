//! The top bar: back to the library, the File page, the course title
//! (edited in place), save state, undo and redo, and playing the course.

use dioxus::prelude::*;
use scormcraft_core::LocaleKey;
use scormcraft_edit::Op;

use super::Tool;
use crate::editor::icons::Icon;
use crate::editor::statusbar::SaveText;
use crate::editor::ui::Ui;
use crate::editor::Doc;
use crate::{Route, UserMenu};
use crate::i18n::tr;

#[component]
pub fn TopBar() -> Element {
    let mut doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let h = doc.history.read();
    let (can_undo, can_redo) = (h.can_undo(), h.can_redo());
    drop(h);
    let mut play = move |from_here: bool| {
        ui.preview_from.set(from_here.then(|| doc.slide.peek().clone()));
        doc.previewing.set(true);
    };

    rsx! {
        header { class: "topbar",
            Link { class: "topbar-brand", to: Route::Library {}, title: tr("All courses"),
                span { class: "brand-mark", "aria-hidden": "true" }
                span { "SCORMCraft" }
            }
            button { r#type: "button", class: "topbar-menu", onclick: move |_| ui.backstage.set(true), {tr("File")} }
            TitleField {}
            SaveText {}
            crate::editor::live::PeopleHere {}
            span { class: "studio-spacer" }
            Tool { icon: "undo", title: tr("Undo (⌘Z)"), disabled: !can_undo, onclick: move |_| doc.undo() }
            Tool { icon: "redo", title: tr("Redo (⇧⌘Z)"), disabled: !can_redo, onclick: move |_| doc.redo() }
            crate::editor::review::ReviewButton {}
            button { r#type: "button", class: "studio-button ghost", title: tr("Play from this slide (⇧F5)"), onclick: move |_| play(true),
                Icon { name: "play-here" }
                span { {tr("Preview")} }
            }
            button { r#type: "button", class: "studio-button", title: tr("Play from the beginning (F5)"), onclick: move |_| play(false),
                Icon { name: "play" }
                span { {tr("Present")} }
            }
            if crate::LOCAL {
                Link { class: "studio-button ghost", to: Route::Assets {}, title: tr("Your images, audio and video"), {tr("Assets")} }
            } else {
                UserMenu {}
            }
        }
    }
}

/// The course title, edited in place. Typing merges into one undo step.
#[component]
pub(super) fn TitleField() -> Element {
    let doc = use_context::<Doc>();
    let meta = doc.course.read().metadata.clone();
    let locale = meta.language.to_string();
    let title = meta.title.get(&locale).unwrap_or_default().to_owned();
    rsx! {
        input {
            class: "topbar-title",
            "aria-label": tr("Course title"),
            placeholder: tr("Untitled course"),
            value: "{title}",
            oninput: move |e| {
                let mut m = meta.clone();
                if let Ok(k) = LocaleKey::try_from(locale.as_str()) {
                    m.title.0.insert(k, e.value());
                }
                doc.edit(Op::SetMetadata { metadata: m }, Some("course:metadata.title"));
            },
            onblur: move |_| doc.seal(),
            onkeydown: move |e| e.stop_propagation(),
        }
    }
}
