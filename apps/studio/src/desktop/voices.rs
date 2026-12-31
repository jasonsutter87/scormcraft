//! The voices in the desktop app: downloading the speech model into the data
//! folder when the author asks for it, and taking it out again. Nothing is
//! fetched before the button is pressed.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use dioxus::prelude::*;
use scormcraft_tts::download::{self, Pack};

use crate::assets::file_size;
use crate::editor::icons::Icon;
use crate::i18n::{mark, tr};
use crate::trf;

/// Where a download goes.
pub fn dir() -> PathBuf {
    super::server::data_dir().join("models/kokoro")
}

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Absent,
    Working { done: u64, total: u64 },
    Failed(String),
    Ready,
}

/// One kind of model, and how far its download is.
pub struct Fetcher {
    /// Whether a working one is on the disk.
    installed: fn() -> bool,
    /// Read once from the disk, then kept by what happens here.
    state: Mutex<Option<State>>,
    stop: AtomicBool,
}

impl Fetcher {
    pub const fn new(installed: fn() -> bool) -> Self {
        Self { installed, state: Mutex::new(None), stop: AtomicBool::new(false) }
    }

    fn now(&self) -> State {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.get_or_insert_with(|| if (self.installed)() { State::Ready } else { State::Absent }).clone()
    }

    fn set(&self, to: State) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = Some(to);
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Start the download on its own thread, so it goes on when the panel closes.
    pub fn start(&'static self, pack: Pack, dir: PathBuf) {
        let total = download::total_bytes(pack);
        {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(*s, Some(State::Working { .. })) {
                return;
            }
            *s = Some(State::Working { done: 0, total });
        }
        self.stop.store(false, Ordering::Relaxed);
        std::thread::spawn(move || {
            let made = super::private::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()));
            let result = made.and_then(|()| match download::download(pack, &dir, &self.stop, &mut |done| self.set(State::Working { done, total })) {
                Err(download::DownloadError::Stopped) => Ok(false),
                Err(e) => Err(e.to_string()),
                Ok(()) => Ok(true),
            });
            self.set(match result {
                Ok(true) => State::Ready,
                Ok(false) => State::Absent,
                Err(e) => State::Failed(e),
            });
        });
    }

    /// Take what is in `dirs` out again.
    pub fn remove(&self, dirs: &[(Pack, PathBuf)]) -> Result<(), String> {
        let result = dirs.iter().filter(|(_, d)| d.exists()).try_for_each(|(pack, d)| download::remove(*pack, d)).map_err(|e| e.to_string());
        self.set(if (self.installed)() { State::Ready } else { State::Absent });
        result
    }

    /// Follows the download for the interface.
    pub fn follow(&'static self) -> Signal<State> {
        let mut shown = use_signal(|| self.now());
        use_future(move || async move {
            loop {
                scormcraft_platform::sleep(300).await;
                let now = self.now();
                if *shown.peek() != now {
                    shown.set(now);
                }
            }
        });
        shown
    }
}

static VOICES: Fetcher = Fetcher::new(|| dir().join("model.onnx").is_file());

/// Calls `on_ready` once, when `state` is ready.
pub fn use_ready(state: Signal<State>, on_ready: EventHandler<()>) {
    let mut told = use_signal(|| false);
    use_effect(move || {
        if *state.read() == State::Ready && !*told.peek() {
            told.set(true);
            on_ready.call(());
        }
    });
}

/// In the voiceover panel when there are no voices: what they are, the
/// button, and how far the download is. `on_ready` is called once they work.
#[component]
pub fn VoiceDownload(on_ready: EventHandler<()>) -> Element {
    let state = VOICES.follow();
    use_ready(state, on_ready);
    rsx! { Download { state: state() } }
}

#[component]
fn Download(state: State) -> Element {
    let (working, error) = match &state {
        State::Working { done, total } => (Some((*done, *total)), None),
        State::Failed(e) => (None, Some(e.clone())),
        _ => (None, None),
    };
    rsx! {
        div { class: "vo-download",
            if let Some((done, total)) = working {
                progress { max: "{total}", value: "{done}", "aria-label": tr("Downloading the voices") }
                span { class: "vo-busy", {trf!("Downloading the voices: {done} of {total}", done = file_size(done), total = file_size(total))} }
                button { r#type: "button", class: "studio-button ghost small", onclick: move |_| VOICES.stop(), {tr("Stop")} }
            } else if state != State::Ready {
                p { class: "studio-muted", {tr("Voices read your script aloud and time the subtitles for you. They run on this computer: your text is never sent anywhere. The voices are Kokoro, free to use, and come from Hugging Face and GitHub.")} }
                button { r#type: "button", class: "studio-button", onclick: move |_| VOICES.start(Pack::Voices, dir()),
                    Icon { name: "download", size: 15 }
                    {trf!("Download voices ({size})", size = file_size(download::total_bytes(Pack::Voices)))}
                }
                if let Some(e) = error {
                    p { class: "studio-error", role: "alert", {trf!("The download didn't finish: {error}. What has arrived is kept, so trying again carries on from there.", error = e.trim_end_matches('.'))} }
                }
            }
        }
    }
}

/// Voices in File > Settings: download, or remove to get the space back.
#[component]
pub fn VoiceSettings() -> Element {
    let state = VOICES.follow();
    let mut asking = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let remove = move |_| {
        asking.set(false);
        error.set(VOICES.remove(&[(Pack::Voices, dir())]).err());
    };
    let text = if state() == State::Ready { mark("The voices are on this computer.") } else { mark("Spoken voiceover needs its voices, which aren't on this computer yet.") };
    if super::server::voices_dir() != dir() {
        return rsx! {
            h2 { {tr("Voices")} }
            p { class: "studio-muted", {tr("The voices came with this copy of SCORMCraft.")} }
        };
    }
    rsx! {
        h2 { {tr("Voices")} }
        p { class: "studio-muted", {tr(text)} }
        if state() == State::Ready {
            if asking() {
                p { {tr("Remove the voices? Recordings already in your courses stay. You can download the voices again.")} }
                button { r#type: "button", class: "studio-button", onclick: remove, {tr("Remove")} }
                " "
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| asking.set(false), {tr("Cancel")} }
            } else {
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| asking.set(true), {trf!("Remove the voices (frees {size})", size = file_size(download::total_bytes(Pack::Voices)))} }
            }
        } else {
            Download { state: state() }
        }
        if let Some(e) = error() { p { class: "studio-error", role: "alert", {trf!("Couldn't remove the voices: {error}", error = e)} } }
    }
}
