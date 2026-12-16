//! The Assets page: every picture, video, sound, font and document the
//! organisation has uploaded, with the courses and themes that use each. A
//! file still in use can't be deleted (the server refuses, naming what uses
//! it), so deleting never leaves a hole in a course or a theme.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use scormcraft_api::{AssetInfo, AssetUsage};
use scormcraft_core::access::Permission;
use scormcraft_core::schema::AssetType;
use scormcraft_core::Id;

use crate::i18n::{mark, tr};
use crate::trf;
use crate::{api, Route, Session};

/// The kinds the page filters by, with their names.
const KINDS: [(Option<AssetType>, &str); 6] = [
    (None, mark("All")),
    (Some(AssetType::Image), mark("Pictures")),
    (Some(AssetType::Video), mark("Video")),
    (Some(AssetType::Audio), mark("Sound")),
    (Some(AssetType::Font), mark("Fonts")),
    (Some(AssetType::Document), mark("Documents")),
];

/// "1.2 MB" and the like.
pub fn file_size(bytes: u64) -> String {
    match bytes {
        b if b >= 1_000_000 => format!("{:.1} MB", b as f64 / 1_000_000.0),
        b if b >= 1_000 => format!("{} KB", b / 1_000),
        b => trf!("{count} bytes", count = b),
    }
}

/// What a kind of file is called in its row.
fn kind_name(k: AssetType) -> &'static str {
    match k {
        AssetType::Image => tr("Picture"),
        AssetType::Video => tr("Video"),
        AssetType::Audio => tr("Sound"),
        AssetType::Font => tr("Font"),
        AssetType::Document => tr("Document"),
        AssetType::Other => tr("File"),
    }
}

/// The assets, and what uses each.
type Library = (Vec<AssetInfo>, BTreeMap<Id, AssetUsage>);

#[component]
pub fn AssetsPage() -> Element {
    let session = use_context::<Session>();
    let nav = navigator();
    let tenant = session.tenant.read().clone();
    let tid = tenant.as_ref().map(|t| t.id.clone());
    let mut list = use_resource(move || {
        let tid = tid.clone();
        async move {
            let Some(t) = tid else { return Err(tr("You aren't a member of any organisation yet.").to_owned()) };
            let assets = api::list_assets(&t).await.map_err(|e| e.describe())?;
            let usage = api::asset_usage(&t).await.map_err(|e| e.describe())?;
            Ok::<Library, String>((assets, usage.into_iter().map(|u| (u.asset_id.clone(), u)).collect()))
        }
    });
    let mut kind = use_signal(|| None::<AssetType>);
    let mut search = use_signal(String::new);
    let mut message = use_signal(|| None::<(bool, String)>);
    // One row at a time asks to confirm a delete.
    let mut confirm = use_signal(|| None::<Id>);

    let Some(tenant) = tenant else {
        return rsx! { div { class: "studio-empty", {tr("You aren't a member of any organisation yet.")} } };
    };
    let can_change = tenant.role.allows(Permission::UploadAssets);
    let base = api::media_base(&tenant.id);

    rsx! {
        main { class: "studio-library assets-page",
            div { class: "studio-library-head",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| { nav.push(Route::Library {}); }, {tr("← Courses")} }
                h1 { {tr("Assets")} }
                if can_change {
                    UploadArea { tenant: tenant.id.clone(), on_uploaded: move |name: String| {
                        message.set(Some((true, trf!("Uploaded {name}.", name = name))));
                        list.restart();
                    } }
                }
            }
            p { class: "studio-muted", {trf!("Every file uploaded in {name}. Courses share them: pick one in a block's Format pane.", name = tenant.name)} }
            div { class: "assets-filters",
                div { class: "assets-kinds", role: "group", "aria-label": tr("Show"),
                    for (k, name) in KINDS {
                        button {
                            key: "{name}",
                            r#type: "button",
                            class: if kind() == k { "assets-kind on" } else { "assets-kind" },
                            "aria-pressed": if kind() == k { "true" } else { "false" },
                            onclick: move |_| kind.set(k),
                            {tr(name)}
                        }
                    }
                }
                input {
                    r#type: "search",
                    class: "assets-search",
                    placeholder: tr("Find by name"),
                    "aria-label": tr("Find by name"),
                    value: "{search}",
                    oninput: move |e| search.set(e.value()),
                }
            }
            if let Some((ok, m)) = message() {
                p { class: if ok { "studio-notice" } else { "studio-error" }, role: "status", "{m}" }
            }
            match &*list.read() {
                None => rsx! { p { class: "studio-muted", {tr("Loading…")} } },
                Some(Err(e)) => rsx! { p { class: "studio-error", "{e}" } },
                Some(Ok((assets, usage))) => {
                    let needle = search().trim().to_lowercase();
                    let shown: Vec<AssetInfo> = assets
                        .iter()
                        .filter(|a| kind().is_none_or(|k| a.kind == k))
                        .filter(|a| needle.is_empty() || a.name.to_lowercase().contains(&needle))
                        .cloned()
                        .collect();
                    rsx! {
                        if shown.is_empty() {
                            p { class: "studio-muted assets-none", if assets.is_empty() { {tr("Nothing uploaded yet.")} } else { {tr("No files match.")} } }
                        }
                        ul { class: "assets-list", "aria-label": tr("Files"),
                            for a in shown {
                                AssetRow {
                                    key: "{a.id}",
                                    asset: a.clone(),
                                    usage: usage.get(&a.id).cloned(),
                                    base: base.clone(),
                                    can_change,
                                    confirm,
                                    on_deleted: move |r: Result<String, String>| {
                                        message.set(Some(match r {
                                            Ok(name) => (true, trf!("Deleted {name}.", name = name)),
                                            Err(e) => (false, e),
                                        }));
                                        confirm.set(None);
                                        list.restart();
                                    },
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn AssetRow(
    asset: AssetInfo,
    usage: Option<AssetUsage>,
    base: String,
    can_change: bool,
    confirm: Signal<Option<Id>>,
    on_deleted: EventHandler<Result<String, String>>,
) -> Element {
    let nav = navigator();
    let session = use_context::<Session>();
    let url = format!("{base}/{}", asset.path);
    let (used_in, themes) = usage.map(|u| (u.courses, u.themes)).unwrap_or_default();
    let used = !used_in.is_empty() || !themes.is_empty();
    let theme_names = themes.join(", ");
    let asking = confirm() == Some(asset.id.clone());
    let delete = {
        let (id, name) = (asset.id.clone(), asset.name.clone());
        move |_| {
            let (id, name) = (id.clone(), name.clone());
            async move {
                let Some(t) = session.tenant.peek().as_ref().map(|t| t.id.clone()) else { return };
                on_deleted.call(api::delete_asset(&t, &id).await.map(|()| name).map_err(|e| e.describe()));
            }
        }
    };
    let dims = asset.dimensions.map(|d| format!(" · {}×{}", d.width.round(), d.height.round())).unwrap_or_default();
    rsx! {
        li { class: "assets-row",
            div { class: "assets-preview", "aria-hidden": "true",
                match asset.kind {
                    AssetType::Image => rsx! { img { src: "{url}", alt: "", loading: "lazy" } },
                    other => rsx! { span { {kind_name(other)} } },
                }
            }
            div { class: "assets-what",
                strong { "{asset.name}" }
                span { class: "studio-muted", {trf!("{kind} · {size}{dims} · added {date}", kind = kind_name(asset.kind), size = file_size(asset.size), dims = dims, date = asset.created_at.format("%-d %b %Y"))} }
                if !themes.is_empty() {
                    span { class: "assets-used", {trf!("Part of the theme {names}", names = theme_names)} }
                }
                if !used_in.is_empty() {
                    span { class: "assets-used",
                        {tr("Used in ")}
                        for (i, c) in used_in.iter().cloned().enumerate() {
                            span { key: "{c.id}",
                                if i > 0 { ", " }
                                button {
                                    r#type: "button",
                                    class: "assets-course",
                                    onclick: move |_| { nav.push(Route::Editor { id: c.id.to_string() }); },
                                    "{c.title}"
                                }
                            }
                        }
                    }
                }
                if !used {
                    span { class: "studio-muted", {tr("Not used in any course")} }
                }
            }
            div { class: "assets-actions",
                a { class: "studio-button ghost small", href: "{url}", target: "_blank", rel: "noopener", {tr("Open")} }
                if can_change && asking {
                    button { r#type: "button", class: "studio-button danger small", onclick: delete, {trf!("Delete {name}", name = asset.name)} }
                    button { r#type: "button", class: "studio-button ghost small", onclick: move |_| confirm.set(None), {tr("Keep")} }
                } else if can_change {
                    button {
                        r#type: "button",
                        class: "studio-button ghost small",
                        disabled: used,
                        title: if used { tr("A course or theme uses this file. Take it out of those to delete it.") } else { tr("Delete this file") },
                        "aria-label": trf!("Delete {name}…", name = asset.name),
                        onclick: {
                            let id = asset.id.clone();
                            move |_| confirm.set(Some(id.clone()))
                        },
                        {tr("Delete…")}
                    }
                }
            }
        }
    }
}

/// Upload any number of files; each becomes an asset.
#[component]
fn UploadArea(tenant: Id, on_uploaded: EventHandler<String>) -> Element {
    rsx! {
        crate::editor::UploadButton {
            tenant,
            accept: "image/*,video/*,audio/*,font/*,.woff,.woff2,.ttf,.otf,application/pdf,.vtt",
            on_uploaded: move |a: AssetInfo| on_uploaded.call(a.name),
        }
    }
}
