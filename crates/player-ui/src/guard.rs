//! The video guard's side of the page: which videos are on screen (so the
//! engine can start their timers), whether the device is a phone, and the
//! "Please wait" dialog. The rules are the engine's (see
//! `scormcraft_player::guard`).

use dioxus::prelude::*;
use scormcraft_core::Id;
use scormcraft_player::Input;

use crate::app::Ctl;
use crate::dialog::Dialog;
use crate::i18n::tr;

/// How often the page is asked which videos are on screen.
const POLL_MS: u32 = 250;

/// Whether the learner is on a phone or tablet.
pub fn mobile_device() -> bool {
    #[cfg(target_arch = "wasm32")]
    return web_sys::window().is_some_and(|w| {
        let n = w.navigator();
        scormcraft_player::guard::is_mobile_agent(&n.user_agent().unwrap_or_default(), n.max_touch_points().max(0) as u32)
    });
    #[cfg(not(target_arch = "wasm32"))]
    false
}

/// What the page knows of a video on the stage.
enum Media {
    /// Its length, in s.
    Length(f64),
    /// Still loading: no length yet, and no error.
    Loading,
    /// It can't play (an error, no source), or has no length to time.
    Broken,
}

/// The videos on the stage, as (block id, what is known of it).
#[cfg(target_arch = "wasm32")]
async fn videos() -> Vec<(Id, Media)> {
    use web_sys::wasm_bindgen::JsCast;
    use web_sys::HtmlMediaElement as M;
    let mut out = Vec::new();
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return out };
    let Ok(list) = doc.query_selector_all(".scormcraft-player .scormcraft-stage video") else { return out };
    for i in 0..list.length() {
        let Some(m) = list.item(i).and_then(|n| n.dyn_into::<M>().ok()) else { continue };
        let length = m.duration();
        let media = if length.is_finite() && length > 0.0 {
            Media::Length(length)
        } else if m.error().is_some() || m.network_state() == M::NETWORK_NO_SOURCE || m.ready_state() >= M::HAVE_METADATA {
            Media::Broken
        } else {
            Media::Loading
        };
        let block = m.closest("[data-id]").ok().flatten().and_then(|b| b.get_attribute("data-id")).and_then(|id| Id::try_from(id).ok());
        if let Some(block) = block {
            out.push((block, media));
        }
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
async fn videos() -> Vec<(Id, Media)> {
    // [id, length (0 if unknown), state: 0 loading, 1 broken]
    let script = "return [...document.querySelectorAll('.scormcraft-player .scormcraft-stage video')].map(v => { const b = v.closest('[data-id]'); const ok = isFinite(v.duration) && v.duration > 0; return [b ? b.dataset.id : '', ok ? v.duration : 0, (ok || (!v.error && v.networkState !== 3 && v.readyState < 1)) ? 0 : 1]; }).filter(x => x[0]);";
    let found = scormcraft_platform::eval::<Vec<(String, f64, u8)>>(script).await.unwrap_or_default();
    found
        .into_iter()
        .filter_map(|(id, length, broken)| {
            let media = if length > 0.0 { Media::Length(length) } else if broken == 1 { Media::Broken } else { Media::Loading };
            Some((Id::try_from(id).ok()?, media))
        })
        .collect()
}

/// Tell the engine about videos as they appear, while its guard is on.
pub fn use_video_guard(ctl: Ctl) {
    use_future(move || async move {
        loop {
            scormcraft_platform::sleep(POLL_MS).await;
            if !ctl.engine.peek().video_guard_on() {
                continue;
            }
            for (block_id, media) in videos().await {
                let engine = ctl.engine.peek();
                if !engine.video_untimed(&block_id) {
                    continue;
                }
                let pending = engine.video_pending(&block_id);
                drop(engine);
                match media {
                    Media::Length(duration_sec) => ctl.send(Input::MediaSeen { block_id, duration_sec }),
                    // Told once: the length is awaited for as long as it loads.
                    Media::Loading if !pending => ctl.send(Input::MediaSeen { block_id, duration_sec: 0.0 }),
                    Media::Loading => {}
                    Media::Broken => ctl.send(Input::MediaBroken { block_id }),
                }
            }
        }
    });
}

/// "Please wait": what the learner is waiting for, counting down.
#[component]
pub fn GuardDialog() -> Element {
    let ctl = use_context::<Ctl>();
    let mut open = ctl.guard_open;
    // A live region only speaks what is put in it after it is on the page.
    let mut mounted = use_signal(|| false);
    use_effect(move || mounted.set(true));
    let Some(wait) = ctl.engine.read().video_guard_wait() else { return rsx! {} };
    let time = scormcraft_player::guard::clock(wait.remaining_ms);
    // A screen reader hears it every ten seconds, not every second.
    let heard = scormcraft_player::guard::clock((wait.remaining_ms / 10_000.0).ceil() * 10_000.0);
    // While a video's length is awaited there may be no time to show yet.
    let counting = wait.remaining_ms > 0.0;
    rsx! {
        div { class: "scormcraft-scrim", onclick: move |_| open.set(false) }
        Dialog { label: tr("Please wait"), class: "scormcraft-modal", described_by: "scormcraft-guard-why", on_close: move |_| open.set(false),
            h2 { {tr("Please wait")} }
            p { id: "scormcraft-guard-why", {tr("To continue the course, wait until the video has finished completely.")} }
            if counting {
                div { "aria-hidden": "true", style: "font-size:48px;font-weight:700;text-align:center;font-variant-numeric:tabular-nums;", "{time}" }
            }
            span {
                role: "status",
                "aria-live": "polite",
                "aria-atomic": "true",
                style: "position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0);white-space:nowrap;",
                if counting && *mounted.read() {
                    {trf!("{time} remaining", time = heard)}
                }
            }
            if wait.total > 1 {
                p { {trf!("Video {n} of {total}", n = wait.index, total = wait.total)} }
            }
            div { class: "scormcraft-modal-actions",
                button { r#type: "button", class: "scormcraft-button", onclick: move |_| open.set(false), {tr("Close")} }
            }
        }
    }
}
