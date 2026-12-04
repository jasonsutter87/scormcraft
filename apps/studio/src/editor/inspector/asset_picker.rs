//! Choosing a media file: pick one of the tenant's uploaded assets, or
//! upload a new one, which is then picked.

use dioxus::prelude::*;
use scormcraft_api::AssetInfo;
use scormcraft_core::{Id, MediaSrc};

use super::super::Doc;
use crate::api;
use crate::i18n::tr;
use crate::trf;

/// Choose an uploaded asset, or upload a new one.
#[component]
pub(crate) fn AssetPicker(value: String, accept: String, on_pick: EventHandler<MediaSrc>) -> Element {
    let doc = use_context::<Doc>();
    let tenant = doc.tenant.read().clone();
    let t = tenant.clone();
    let mut assets = use_resource(move || {
        let t = t.clone();
        async move { api::list_assets(&t).await.unwrap_or_default() }
    });
    let list = matching(assets.read().clone().unwrap_or_default(), &accept);

    rsx! {
        label { class: "studio-field wide",
            span { {tr("File")} }
            select {
                onchange: move |e: FormEvent| if let Ok(src) = MediaSrc::try_from(e.value()) { on_pick.call(src) },
                option { value: "", {tr("Choose…")} }
                for a in list {
                    option { key: "{a.id}", value: "{a.path}", selected: a.path.as_str() == value, "{a.name}" }
                }
            }
        }
        UploadButton {
            tenant,
            accept,
            on_uploaded: move |asset: AssetInfo| {
                assets.restart();
                if let Ok(src) = MediaSrc::try_from(asset.path.to_string()) { on_pick.call(src) }
            },
        }
    }
}

/// Assets whose major media type (`image`, `video`, ...) appears in
/// `accept`; every asset if `accept` starts with no type.
fn matching(assets: Vec<AssetInfo>, accept: &str) -> Vec<AssetInfo> {
    let prefix = accept.split(['/', ',']).next().unwrap_or("");
    assets
        .into_iter()
        .filter(|a| accept.contains(a.mime_type.as_str().split('/').next().unwrap_or("")) || prefix.is_empty())
        .collect()
}

/// A file input that uploads the chosen file and reports progress or the
/// error below itself.
#[component]
pub(crate) fn UploadButton(tenant: Id, accept: String, on_uploaded: EventHandler<AssetInfo>) -> Element {
    let mut status = use_signal(|| None::<String>);
    rsx! {
        label { class: "studio-button small ghost studio-file",
            {tr("Upload…")}
            input {
                r#type: "file",
                accept: "{accept}",
                onchange: move |e: FormEvent| {
                    let tenant = tenant.clone();
                    async move {
                        let Some(file) = e.files().into_iter().next() else { return };
                        let mime = file.content_type().unwrap_or_else(|| "application/octet-stream".into());
                        status.set(Some(trf!("Uploading {file}…", file = file.name())));
                        let bytes = match file.read_bytes().await { Ok(b) => b.to_vec(), Err(err) => return status.set(Some(err.to_string())) };
                        match api::upload_asset(&tenant, &file.name(), &mime, bytes).await {
                            Ok(asset) => {
                                status.set(None);
                                on_uploaded.call(asset);
                            }
                            Err(err) => status.set(Some(err.describe())),
                        }
                    }
                },
            }
        }
        if let Some(s) = status() {
            p { class: "studio-muted", "{s}" }
        }
    }
}
