//! The Appearance dialog: pick a skin from live previews, switch the layout,
//! edit its colours, corners and font, save your own, import and export
//! `.scormskin` files. Changes apply as you make them; "Undo changes" goes
//! back to how things were when the dialog opened.

use dioxus::prelude::*;

use super::store::{self, SKINS};
use super::{builtins, clean_font, files, parse, parse_color, parse_px, Layout, Skin, COLORS, FONTS, MAX_RADIUS};
use crate::editor::Dialog;

/// The dialog, wherever the studio's menus asked for it.
#[component]
pub fn AppearanceHost() -> Element {
    if !*store::APPEARANCE.read() {
        return rsx! {};
    }
    rsx! { AppearanceDialog { on_close: move |_| *store::APPEARANCE.write() = false } }
}

/// A small picture of the studio in `skin`'s colours.
#[component]
fn Preview(skin: Skin) -> Element {
    let v = |k: &str| skin.color(k).to_owned();
    let style = format!(
        "--pv-bg:{};--pv-surface:{};--pv-ink:{};--pv-muted:{};--pv-line:{};--pv-accent:{};--pv-on:{};--pv-r:{}px",
        v("bg"), v("surface"), v("ink"), v("muted"), v("line"), v("accent"), v("accent-ink"), skin.radius.min(12)
    );
    rsx! {
        div { class: "skin-pv", "data-layout": skin.layout.as_str(), style: "{style}", "aria-hidden": "true",
            div { class: "skin-pv-top", span { class: "skin-pv-dot" } span { class: "skin-pv-line" } span { class: "skin-pv-btn" } }
            div { class: "skin-pv-tools",
                if skin.layout == Layout::Ribbon {
                    div { class: "skin-pv-tabs", span { class: "on" } span {} span {} }
                }
                div { class: "skin-pv-bar", span {} span {} span {} }
            }
            div { class: "skin-pv-canvas", div { class: "skin-pv-slide", span {} span {} } }
        }
    }
}

#[component]
fn AppearanceDialog(on_close: EventHandler<()>) -> Element {
    let before = use_hook(|| SKINS.peek().active.clone());
    let mut message = use_signal(String::new);
    let mut notes = use_signal(Vec::<String>::new);
    let mut name = use_signal(String::new);
    // The name the skin had before it was edited.
    let skins = SKINS.read().clone();
    let active = skins.active.clone();
    let all: Vec<Skin> = builtins().into_iter().chain(skins.mine.iter().cloned()).collect();
    let described = all.iter().find(|s| s.id == active.id).cloned().unwrap_or_else(|| active.clone());
    let font_preset = FONTS.iter().find(|(_, f)| *f == active.font).map(|(n, _)| (*n).to_owned()).unwrap_or_else(|| "Custom".into());
    let contrast = active.contrast_notes();
    let mine_active = skins.mine.iter().any(|m| m.id == active.id);

    let edit = move |f: &dyn Fn(&mut Skin)| {
        let mut s = SKINS.peek().active.clone();
        let from = s.name.trim_end_matches(" (edited)").to_owned();
        f(&mut s);
        if s.id != "custom" {
            s.id = "custom".into();
            s.blurb = format!("Your changes to {from}.");
        }
        s.name = format!("{from} (edited)");
        store::set_active(s);
        let mut m = message;
        m.set(String::new());
    };

    rsx! {
        Dialog { title: "Appearance", wide: true, on_close: move |_| on_close.call(()),
            p { class: "studio-muted", "How SCORMCraft itself looks. Your courses' slides keep their own themes." }
            div { class: "skin-grid", role: "radiogroup", "aria-label": "Skins",
                for s in all.clone() {
                    button {
                        key: "{s.id}",
                        r#type: "button",
                        role: "radio",
                        class: if s.id == active.id { "skin-tile on" } else { "skin-tile" },
                        "aria-checked": if s.id == active.id { "true" } else { "false" },
                        onclick: { let s = s.clone(); move |_| { store::set_active(s.clone()); message.set(String::new()); notes.set(Vec::new()); } },
                        Preview { skin: s.clone() }
                        span { class: "skin-tile-name", "{s.name}" if s.id == "classic" { span { class: "skin-tag", "Default" } } }
                    }
                }
                if active.id == "custom" {
                    button { r#type: "button", role: "radio", class: "skin-tile on", "aria-checked": "true",
                        Preview { skin: active.clone() }
                        span { class: "skin-tile-name", "{active.name}" }
                    }
                }
            }
            p { class: "skin-blurb", "{described.blurb}" }

            div { class: "skin-cols",
                section { class: "skin-col", "aria-label": "Layout",
                    h3 { "Layout" }
                    label { class: "skin-radio",
                        input { r#type: "radio", name: "skin-layout", checked: active.layout == Layout::Ribbon, onchange: move |_| edit(&|s| s.layout = Layout::Ribbon) }
                        span { strong { "Ribbon" } span { class: "studio-muted", " A docked toolbar with tabs, as in Office." } }
                    }
                    label { class: "skin-radio",
                        input { r#type: "radio", name: "skin-layout", checked: active.layout == Layout::Floating, onchange: move |_| edit(&|s| s.layout = Layout::Floating) }
                        span { strong { "Floating" } span { class: "studio-muted", " SCORMCraft's own: one slim toolbar over the canvas." } }
                    }
                    h3 { "Corners and font" }
                    label { class: "skin-row",
                        span { "Corner radius ({active.radius}px)" }
                        input { r#type: "range", min: "0", max: "{MAX_RADIUS}", value: "{active.radius}", "aria-label": "Corner radius",
                            oninput: move |e| if let Some(n) = parse_px(&e.value()) { edit(&|s| s.radius = n.min(MAX_RADIUS)) } }
                    }
                    label { class: "skin-row",
                        span { "Font" }
                        select { "aria-label": "Font",
                            onchange: move |e| {
                                let v = e.value();
                                if let Some((_, f)) = FONTS.iter().find(|(n, _)| *n == v) { edit(&|s| s.font = (*f).to_owned()) }
                            },
                            for (n, _) in FONTS {
                                option { value: "{n}", selected: font_preset == n, "{n}" }
                            }
                            option { value: "Custom", selected: font_preset == "Custom", disabled: true, "Custom" }
                        }
                    }
                    label { class: "skin-row",
                        span { "Font list" }
                        input { r#type: "text", value: "{active.font}", "aria-label": "Font list", spellcheck: "false", maxlength: "200",
                            onchange: move |e| match clean_font(&e.value()) {
                                Some(f) => edit(&|s| s.font = f.clone()),
                                None => message.set("That isn't a plain list of font names (letters, digits, spaces and hyphens, separated by commas).".into()),
                            } }
                    }
                }
                section { class: "skin-col", "aria-label": "Colours",
                    h3 { "Colours" }
                    for (k, label) in COLORS {
                        div { key: "{k}", class: "skin-row",
                            span { "{label}" }
                            input { r#type: "color", value: "{active.color(k)}", "aria-label": "{label} colour",
                                oninput: move |e| edit(&|s| s.set_color(k, &e.value())) }
                            input { r#type: "text", class: "skin-hex", value: "{active.color(k)}", "aria-label": "{label} as a hex code", spellcheck: "false", maxlength: "40",
                                onchange: move |e| if parse_color(&e.value()).is_some() { edit(&|s| s.set_color(k, &e.value())) } else { message.set(format!("{label}: use a plain colour such as #1e6fd9.")) } }
                        }
                    }
                }
            }

            if !contrast.is_empty() {
                ul { class: "skin-warn", role: "status",
                    for c in contrast { li { "{c}" } }
                }
            }
            if !message().is_empty() {
                p { class: "studio-notice", role: "status", "{message}" }
            }
            if !notes().is_empty() {
                ul { class: "studio-notice skin-notes", role: "status",
                    for n in notes() { li { "{n}" } }
                }
            }

            div { class: "skin-actions",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| { store::set_active(before.clone()); message.set("Back to how it was.".into()); }, "Undo changes" }
                input { r#type: "text", class: "skin-name", placeholder: "Name for your skin", "aria-label": "Name for your skin", maxlength: "40", value: "{name}", oninput: move |e| name.set(e.value()) }
                button { r#type: "button", class: "studio-button",
                    onclick: move |_| {
                        let mut s = SKINS.peek().active.clone();
                        let n = name().trim().to_owned();
                        s.name = if n.is_empty() { s.name.trim_end_matches(" (edited)").to_owned() } else { n };
                        s.id = super::user_id(&s.name);
                        let msg = if cfg!(feature = "desktop") && files::save(&s) { "Saved in Documents/SCORMCraft/Skins." } else { "Saved." };
                        store::save_mine(s);
                        name.set(String::new());
                        message.set(msg.into());
                    }, "Save as mine" }
                button { r#type: "button", class: "studio-button ghost",
                    onclick: move |_| {
                        let s = SKINS.peek().active.clone();
                        let file = format!("{}.scormskin", s.name.trim_end_matches(" (edited)").replace(['/', '\\', ':'], "-"));
                        async move {
                            let ok = crate::page::save_file(&file, "application/json", s.to_file().into_bytes()).await;
                            message.set(if ok { format!("Exported {file}.") } else { "Not exported.".into() });
                        }
                    }, "Export…" }
                label { class: "studio-button ghost studio-file",
                    "Import…"
                    input { r#type: "file", accept: ".scormskin,application/json", "aria-label": "Import a skin file",
                        onchange: move |e| async move {
                            let Some(file) = e.files().into_iter().next() else { return };
                            let bytes = match file.read_bytes().await {
                                Ok(b) => b,
                                Err(err) => { message.set(format!("Couldn't read {}: {err}", file.name())); return }
                            };
                            let text = String::from_utf8_lossy(&bytes[..bytes.len().min(super::MAX_FILE + 1)]).into_owned();
                            match parse(&text) {
                                Ok(p) => {
                                    if cfg!(feature = "desktop") { files::save(&p.skin); }
                                    message.set(format!("Imported \"{}\".", p.skin.name));
                                    notes.set(p.notes);
                                    store::save_mine(p.skin);
                                }
                                Err(why) => { message.set(why); notes.set(Vec::new()); }
                            }
                        } }
                }
                if mine_active {
                    button { r#type: "button", class: "studio-button ghost danger-text",
                        onclick: move |_| { let s = SKINS.peek().active.clone(); files::remove(&s); store::delete_mine(&s.id); message.set("Deleted.".into()); },
                        "Delete this skin" }
                }
            }
            if cfg!(feature = "desktop") {
                p { class: "studio-muted skin-where", "Your skins are kept in Documents/SCORMCraft/Skins as .scormskin files." }
            }
        }
    }
}
