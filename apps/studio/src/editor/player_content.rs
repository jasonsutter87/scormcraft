//! What the player's Glossary and Resources panels hold, edited on the
//! File backstage's Player page (`player_page`).

use dioxus::prelude::*;
use scormcraft_core::schema::{GlossaryEntry, Resource, ResourceType};
use scormcraft_core::{Id, MediaSrc};

use super::inspector::AssetPicker;
use super::player_page::update_config;
use super::Doc;
use crate::i18n::tr;
use crate::trf;

/// Put the glossary in alphabetical order, capitals or not.
fn sort(entries: &mut [GlossaryEntry]) {
    entries.sort_by_key(|e| e.term.to_lowercase());
}

/// What kind of resource an address is: an uploaded file, or a link.
fn kind_of(src: &MediaSrc) -> ResourceType {
    let s = src.as_str();
    if !s.starts_with("media/") {
        ResourceType::Link
    } else if s.ends_with(".mp4") || s.ends_with(".webm") {
        ResourceType::Video
    } else {
        ResourceType::File
    }
}

/// An address as typed: a site without its `https://` gets one.
fn address(typed: &str) -> Option<MediaSrc> {
    let t = typed.trim();
    let full = if t.contains("://") || t.starts_with("media/") { t.to_owned() } else { format!("https://{t}") };
    (!t.is_empty() && !t.contains(char::is_whitespace) && (t.starts_with("media/") || full.contains('.'))).then(|| MediaSrc::try_from(full).ok()).flatten()
}

#[component]
pub(super) fn GlossaryCard(message: Signal<Option<String>>) -> Element {
    let doc = use_context::<Doc>();
    let config = doc.course.read().player.clone().unwrap_or_default();
    let mut term = use_signal(String::new);
    let mut definition = use_signal(String::new);
    let ready = !term.read().trim().is_empty() && !definition.read().trim().is_empty();
    let add = move || {
        let entry = GlossaryEntry { term: term.peek().trim().to_owned(), definition: definition.peek().trim().to_owned() };
        if entry.term.is_empty() || entry.definition.is_empty() {
            return;
        }
        if update_config(doc, message, |c| c.glossary.push(entry)) {
            doc.seal();
            term.set(String::new());
            definition.set(String::new());
        }
    };
    rsx! {
        div { class: "backstage-card",
            h2 { {tr("Glossary")} }
            p { class: "studio-muted", {tr("Words learners can look up. They get a Glossary panel, and can point at or press a word on a slide to see what it means.")} }
            if !config.glossary.is_empty() {
                label { class: "player-check",
                    input {
                        r#type: "checkbox",
                        checked: config.glossary_in_text,
                        onchange: move |e| {
                            update_config(doc, message, |c| c.glossary_in_text = e.checked());
                            doc.seal();
                        },
                    }
                    {tr("Mark glossary words in slide text")}
                }
            }
            for (i , g) in config.glossary.iter().cloned().enumerate() {
                div { key: "{i}-{config.glossary.len()}", class: "player-entry",
                    div { class: "player-entry-fields",
                        input {
                            r#type: "text",
                            value: "{g.term}",
                            "aria-label": trf!("Word {n}", n = i + 1),
                            onkeydown: move |e| e.stop_propagation(),
                            onchange: move |e| {
                                let v = e.value().trim().to_owned();
                                update_config(doc, message, |c| if let Some(g) = c.glossary.get_mut(i) { g.term = v });
                                doc.seal();
                            },
                        }
                        textarea {
                            rows: "2",
                            value: "{g.definition}",
                            "aria-label": trf!("What {term} means", term = g.term),
                            onkeydown: move |e| e.stop_propagation(),
                            onchange: move |e| {
                                let v = e.value().trim().to_owned();
                                update_config(doc, message, |c| if let Some(g) = c.glossary.get_mut(i) { g.definition = v });
                                doc.seal();
                            },
                        }
                    }
                    button {
                        r#type: "button",
                        class: "studio-button small ghost",
                        "aria-label": trf!("Remove {name}", name = g.term),
                        onclick: move |_| {
                            update_config(doc, message, |c| if i < c.glossary.len() { c.glossary.remove(i); });
                            doc.seal();
                        },
                        {tr("Remove")}
                    }
                }
            }
            if config.glossary.len() > 1 {
                button {
                    r#type: "button",
                    class: "studio-button small ghost",
                    onclick: move |_| {
                        update_config(doc, message, |c| sort(&mut c.glossary));
                        doc.seal();
                    },
                    {tr("Sort A to Z")}
                }
            }
            form {
                class: "player-entry-new",
                onsubmit: move |e| {
                    e.prevent_default();
                    let mut add = add;
                    add();
                },
                label { class: "player-field",
                    span { {tr("New word")} }
                    input { r#type: "text", value: "{term}", oninput: move |e| term.set(e.value()), onkeydown: move |e| e.stop_propagation() }
                }
                label { class: "player-field",
                    span { {tr("What it means")} }
                    textarea { rows: "2", value: "{definition}", oninput: move |e| definition.set(e.value()), onkeydown: move |e| e.stop_propagation() }
                }
                button { r#type: "submit", class: "studio-button small", disabled: !ready, {tr("Add word")} }
            }
        }
    }
}

#[component]
pub(super) fn ResourcesCard(message: Signal<Option<String>>) -> Element {
    let doc = use_context::<Doc>();
    let resources = doc.course.read().player.clone().unwrap_or_default().resources;
    let mut title = use_signal(String::new);
    let mut url = use_signal(String::new);
    let ready = !title.read().trim().is_empty() && address(&url.read()).is_some();
    let add = move || {
        let Some(src) = address(&url.peek()) else { return };
        let name = title.peek().trim().to_owned();
        if name.is_empty() {
            return;
        }
        let resource = Resource { id: Id::new(), title: name, kind: kind_of(&src), url: Some(src), asset_id: None };
        if update_config(doc, message, |c| c.resources.push(resource)) {
            doc.seal();
            title.set(String::new());
            url.set(String::new());
        }
    };
    rsx! {
        div { class: "backstage-card",
            h2 { {tr("Resources")} }
            p { class: "studio-muted", {tr("Links and files learners can open at any time, from a Resources panel.")} }
            for (i , r) in resources.iter().cloned().enumerate() {
                div { key: "{r.id}", class: "player-entry",
                    div { class: "player-entry-fields",
                        input {
                            r#type: "text",
                            value: "{r.title}",
                            "aria-label": trf!("Title of resource {n}", n = i + 1),
                            onkeydown: move |e| e.stop_propagation(),
                            onchange: move |e| {
                                let v = e.value().trim().to_owned();
                                update_config(doc, message, |c| if let Some(r) = c.resources.get_mut(i) { r.title = v });
                                doc.seal();
                            },
                        }
                        small { class: "studio-muted", {r.url.as_ref().map(|u| u.to_string()).unwrap_or_default()} }
                    }
                    button {
                        r#type: "button",
                        class: "studio-button small ghost",
                        "aria-label": trf!("Remove {name}", name = r.title),
                        onclick: {
                            let id = r.id.clone();
                            move |_| {
                                update_config(doc, message, |c| c.resources.retain(|r| r.id != id));
                                doc.seal();
                            }
                        },
                        {tr("Remove")}
                    }
                }
            }
            form {
                class: "player-entry-new",
                onsubmit: move |e| {
                    e.prevent_default();
                    let mut add = add;
                    add();
                },
                label { class: "player-field",
                    span { {tr("New resource's title")} }
                    input { r#type: "text", value: "{title}", oninput: move |e| title.set(e.value()), onkeydown: move |e| e.stop_propagation() }
                }
                label { class: "player-field",
                    span { {tr("Web address, or pick a file below")} }
                    input { r#type: "text", inputmode: "url", value: "{url}", placeholder: "https://", oninput: move |e| url.set(e.value()), onkeydown: move |e| e.stop_propagation() }
                }
                AssetPicker {
                    value: url(),
                    accept: "application/pdf,image/*,video/*,audio/*",
                    on_pick: move |s: MediaSrc| url.set(s.as_str().to_owned()),
                }
                button { r#type: "submit", class: "studio-button small", disabled: !ready, {tr("Add resource")} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_forgiving_and_kinds_follow_them() {
        let a = |s: &str| address(s).map(|m| (m.as_str().to_owned(), kind_of(&m)));
        assert_eq!(a(" example.com/guide "), Some(("https://example.com/guide".into(), ResourceType::Link)));
        assert_eq!(a("https://example.com"), Some(("https://example.com".into(), ResourceType::Link)));
        assert_eq!(a("media/guide.pdf").map(|x| x.1), Some(ResourceType::File));
        assert_eq!(a("media/tour.mp4").map(|x| x.1), Some(ResourceType::Video));
        for bad in ["", "hello", "two words.com", "javascript://x.y", "http://"] {
            assert_eq!(a(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_glossary_sorts_whatever_the_capitals() {
        let e = |t: &str| GlossaryEntry { term: t.into(), definition: "x".into() };
        let mut g = vec![e("risk"), e("PPE"), e("Hazard")];
        sort(&mut g);
        assert_eq!(g.iter().map(|g| g.term.as_str()).collect::<Vec<_>>(), ["Hazard", "PPE", "risk"]);
    }
}
