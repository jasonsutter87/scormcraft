//! The subtitles of a video on a slide: made from what is said in it, or
//! brought in from a file. They are a WebVTT file of their own in the course,
//! one for each language.

use dioxus::prelude::*;
use scormcraft_core::schema::{Block, BlockKind, CaptionCue, VideoProvider};
use scormcraft_core::{CaptionSrc, LocaleKey};

use super::super::voiceover::{parse_subtitles, to_vtt, MakeSubtitles};
use super::super::Doc;
use super::block::patch;
use crate::api;
use crate::editor::icons::Icon;
use crate::i18n::tr;
use crate::trf;

/// Only a video file in the course: a provider's video has its own, and one
/// from elsewhere on the web can't be listened to.
pub(super) fn can_have(b: &Block) -> bool {
    matches!(&b.kind, BlockKind::Video { src, provider: VideoProvider::SelfHosted, .. } if !src.as_str().is_empty() && !src.as_str().contains("://"))
}

fn set(doc: Doc, block: &Block, locale: &LocaleKey, to: Option<CaptionSrc>) {
    doc.seal();
    patch(doc, block, "captions", |b| {
        let BlockKind::Video { captions, .. } = &mut b.kind else { return };
        let all = captions.get_or_insert_default();
        match to {
            Some(src) => all.insert(locale.clone(), src),
            None => all.remove(locale),
        };
        if all.is_empty() {
            *captions = None;
        }
    });
    doc.seal();
}

/// Keep `cues` as a file in the course and give it to the video.
async fn keep(doc: Doc, block: &Block, locale: &LocaleKey, cues: &[CaptionCue]) -> Result<(), String> {
    let tenant = doc.tenant.peek().clone();
    let kept = api::upload_asset(&tenant, &format!("subtitles-{locale}.vtt"), "text/vtt", to_vtt(cues).into_bytes()).await.map_err(|e| e.describe())?;
    let src = CaptionSrc::try_from(kept.path.to_string()).map_err(|e| e.to_string())?;
    set(doc, block, locale, Some(src));
    Ok(())
}

#[component]
pub(super) fn VideoSubtitles(block: Block, locale: String) -> Element {
    let doc = use_context::<Doc>();
    let mut error = use_signal(|| None::<String>);
    let Ok(locale) = LocaleKey::try_from(locale) else { return rsx! {} };
    let BlockKind::Video { src, captions, .. } = &block.kind else { return rsx! {} };
    let media = api::media_base(&doc.tenant.peek());
    let has = captions.as_ref().and_then(|c| c.get(&locale)).map(|c| format!("{media}/{c}"));
    let language = scormcraft_translate::language_name(locale.as_str()).map_or_else(|| locale.to_string(), str::to_owned);

    let (b1, l1) = (block.clone(), locale.clone());
    let heard = move |cues: Vec<CaptionCue>| {
        let (b, l) = (b1.clone(), l1.clone());
        spawn(async move { error.set(keep(doc, &b, &l, &cues).await.err()) });
    };
    let (b2, l2) = (block.clone(), locale.clone());
    let import = move |e: FormEvent| {
        let (b, l) = (b2.clone(), l2.clone());
        async move {
            let Some(file) = e.files().into_iter().next() else { return };
            let Ok(text) = file.read_string().await else { return error.set(Some(tr("That file couldn't be read.").into())) };
            let cues = parse_subtitles(&text, f64::INFINITY);
            if cues.is_empty() {
                return error.set(Some(tr("No subtitles found in that file. SCORMCraft reads .srt and .vtt files.").into()));
            }
            error.set(keep(doc, &b, &l, &cues).await.err());
        }
    };
    let (b3, l3) = (block.clone(), locale.clone());

    rsx! {
        section { class: "studio-section",
            h3 { {tr("Subtitles")} }
            p { class: "studio-muted",
                if has.is_some() { {trf!("This video has subtitles in {language}. To change the words, save the file, edit it and import it again.", language = language)} }
                else { {trf!("This video has no subtitles in {language} yet.", language = language)} }
            }
            MakeSubtitles { url: "{media}/{src}", language: "{locale}", existing: has.is_some(), on_cues: heard }
            div { class: "vo-listen",
                label { class: "studio-button ghost small studio-file", title: tr("Use an .srt or .vtt file"),
                    Icon { name: "upload", size: 14 } {tr("Import")}
                    input { r#type: "file", accept: ".srt,.vtt,text/vtt", "aria-label": tr("Import subtitles"), onchange: import }
                }
                if let Some(url) = has {
                    button { r#type: "button", class: "studio-button ghost small",
                        onclick: move |_| {
                            let url = url.clone();
                            async move {
                                match crate::http::send(crate::http::Req::new("GET", url)).await {
                                    Ok(r) if (200..300).contains(&r.status) => { crate::page::save_file("subtitles.vtt", "text/vtt", r.body).await; }
                                    _ => error.set(Some(tr("The subtitles couldn't be loaded.").into())),
                                }
                            }
                        },
                        Icon { name: "download", size: 14 } {tr("Save as a file")}
                    }
                    button { r#type: "button", class: "studio-button ghost small", onclick: move |_| set(doc, &b3, &l3, None), {tr("Remove")} }
                }
            }
            if let Some(e) = error() { p { class: "studio-error", role: "alert", "{e}" } }
        }
    }
}
