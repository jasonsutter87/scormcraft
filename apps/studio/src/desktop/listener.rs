//! The Whisper model in the desktop app, which makes subtitles from a
//! recording: downloading it into the data folder when the author asks, in
//! one of two sizes, and taking it out again.

use std::path::PathBuf;

use dioxus::prelude::*;
use scormcraft_tts::can_listen;
use scormcraft_tts::download::{self, Pack};

use super::voices::{use_ready, Fetcher, State};
use crate::assets::file_size;
use crate::editor::icons::Icon;
use crate::i18n::{mark, tr};
use crate::trf;

/// Holds the models, each in a folder of its own, as the server looks for
/// them.
pub fn dir() -> PathBuf {
    super::server::data_dir().join("models/whisper")
}

fn folders() -> [(Pack, PathBuf); 2] {
    [(Pack::ListenWell, dir().join("small")), (Pack::ListenQuick, dir().join("base"))]
}

fn start(pack: Pack) {
    if let Some((_, to)) = folders().into_iter().find(|(p, _)| *p == pack) {
        WHISPER.start(pack, to);
    }
}

static WHISPER: Fetcher = Fetcher::new(|| folders().iter().any(|(_, d)| can_listen(d)));

/// Where subtitles are made, when there is no model yet. `on_ready` is
/// called once there is.
#[component]
pub fn ListenerDownload(on_ready: EventHandler<()>) -> Element {
    let state = WHISPER.follow();
    use_ready(state, on_ready);
    rsx! { Download { state: state() } }
}

#[component]
fn Download(state: State) -> Element {
    let size = |p| file_size(download::total_bytes(p));
    rsx! {
        div { class: "vo-download",
            if let State::Working { done, total } = state {
                progress { max: "{total}", value: "{done}", "aria-label": tr("Downloading what makes the subtitles") }
                span { class: "vo-busy", {trf!("Downloading what makes the subtitles: {done} of {total}", done = file_size(done), total = file_size(total))} }
                button { r#type: "button", class: "studio-button ghost small", onclick: move |_| WHISPER.stop(), {tr("Stop")} }
            } else if state != State::Ready {
                p { class: "studio-muted", {tr("To make subtitles, SCORMCraft listens to your recordings on this computer: they are never sent anywhere. It uses Whisper, which is free and comes from Hugging Face. The small download is much faster and fine for clear English; the large one makes fewer mistakes, above all in other languages.")} }
                button { r#type: "button", class: "studio-button", onclick: move |_| start(Pack::ListenWell),
                    Icon { name: "download", size: 15 }
                    {trf!("Download, fewer mistakes ({size})", size = size(Pack::ListenWell))}
                }
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| start(Pack::ListenQuick),
                    Icon { name: "download", size: 15 }
                    {trf!("Download, faster ({size})", size = size(Pack::ListenQuick))}
                }
                if let State::Failed(e) = &state {
                    p { class: "studio-error", role: "alert", {trf!("The download didn't finish: {error}. What has arrived is kept, so trying again carries on from there.", error = e.trim_end_matches('.'))} }
                }
            }
        }
    }
}

/// The same in File > Settings, and removing it to get the space back.
#[component]
pub fn ListenerSettings() -> Element {
    let state = WHISPER.follow();
    let mut asking = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let ready = state() == State::Ready;
    let text = if ready { mark("What makes subtitles from a recording is on this computer.") } else { mark("Making subtitles from a recording needs a download, which isn't on this computer yet.") };
    let frees: u64 = folders().iter().filter(|(_, d)| can_listen(d)).map(|(p, _)| download::total_bytes(*p)).sum();
    rsx! {
        h2 { {tr("Subtitles from a recording")} }
        p { class: "studio-muted", {tr(text)} }
        if ready {
            if asking() {
                p { {tr("Remove it? Subtitles already in your courses stay. You can download it again, in either size.")} }
                button { r#type: "button", class: "studio-button", onclick: move |_| { asking.set(false); error.set(WHISPER.remove(&folders()).err()); }, {tr("Remove")} }
                " "
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| asking.set(false), {tr("Cancel")} }
            } else {
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| asking.set(true), {trf!("Remove it (frees {size})", size = file_size(frees))} }
            }
        } else {
            Download { state: state() }
        }
        if let Some(e) = error() { p { class: "studio-error", role: "alert", {trf!("Couldn't remove it: {error}", error = e)} } }
    }
}
