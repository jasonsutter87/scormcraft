//! A Copy button that says whether the text was copied.

use dioxus::prelude::*;

use crate::i18n::tr;

#[component]
pub fn CopyButton(text: String, class: &'static str) -> Element {
    let mut copied = use_signal(|| None::<bool>);
    rsx! {
        button {
            r#type: "button",
            class,
            onclick: move |_| {
                let copying = crate::page::copy_text(&text);
                spawn(async move { copied.set(Some(copying.await)) });
            },
            match copied() {
                None => tr("Copy"),
                Some(true) => tr("Copied"),
                Some(false) => tr("Couldn't copy"),
            }
        }
    }
}
