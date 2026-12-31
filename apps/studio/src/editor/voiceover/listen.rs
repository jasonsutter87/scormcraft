//! Subtitles from what is said in a recording. The studio decodes the
//! recording and sends it to be listened to in parts, one after the other,
//! so the author sees how far it is and can stop.

use dioxus::prelude::*;
use scormcraft_api::{LISTEN_RATE, LISTEN_SECONDS};
use scormcraft_core::schema::CaptionCue;
use scormcraft_core::Id;

use super::{audio, model};
use crate::api;
use crate::editor::icons::Icon;
use crate::i18n::tr;
use crate::trf;

/// The part of a recording from `from_ms`, as the server wants it: 16-bit
/// samples, [`LISTEN_RATE`] a second, at most [`LISTEN_SECONDS`]. And
/// whether the recording ends in it.
fn part(mono: &[f32], rate: f64, from_ms: f64) -> (Vec<u8>, bool) {
    /// Zero crossings of the filter on each side.
    const REACH: f64 = 8.0;
    let step = rate / f64::from(LISTEN_RATE);
    // What the lower rate can't hold is filtered out, or it would sound as
    // something else.
    let wide = step.max(1.0);
    let first = from_ms / 1000.0 * rate;
    let left = ((mono.len() as f64 - first) / step).ceil().max(0.0) as usize;
    let most = (LISTEN_RATE * LISTEN_SECONDS) as usize;
    let mut out = Vec::with_capacity(left.min(most) * 2);
    for i in 0..left.min(most) {
        let at = first + i as f64 * step;
        let lo = (at - REACH * wide).ceil().max(0.0) as usize;
        let hi = ((at + REACH * wide).floor() as usize + 1).min(mono.len());
        let (mut sum, mut weights) = (0.0, 0.0);
        for (j, s) in mono.iter().enumerate().take(hi).skip(lo) {
            let x = (j as f64 - at) / wide;
            let sinc = if x == 0.0 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
            let w = sinc * (0.5 + 0.5 * (std::f64::consts::PI * x / REACH).cos());
            sum += w * f64::from(*s);
            weights += w;
        }
        let s = if weights.abs() > 1e-9 { sum / weights } else { 0.0 };
        out.extend(((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    (out, left <= most)
}

/// Listen to the recording at `url`, telling `progress` how much of it is
/// done, from 0 to 1.
async fn hear(tenant: &Id, url: &str, language: &str, mut progress: impl FnMut(f64)) -> Result<Vec<CaptionCue>, String> {
    let (mono, rate) = audio::fetch_samples(url).await?;
    let rate = f64::from(rate);
    let duration = mono.len() as f64 * 1000.0 / rate;
    let mut lines = Vec::new();
    let mut from = 0.0;
    while from < duration {
        let (pcm, last) = part(&mono, rate, from);
        if pcm.is_empty() {
            break;
        }
        let heard = api::listen(tenant, language, last, pcm).await.map_err(|e| e.describe())?;
        lines.extend(heard.lines.into_iter().map(|l| (l.text, from + l.start_ms as f64, from + l.end_ms as f64)));
        if last {
            break;
        }
        // Always onwards, whatever the answer.
        from += (heard.until_ms as f64).max(1000.0);
        progress((from / duration).min(1.0));
    }
    Ok(model::cues_from_heard(lines, duration))
}

/// The button that makes subtitles from the recording at `url`, spoken in
/// `language`; with its question before `existing` ones are replaced, how
/// far it is, and Cancel. Listening stops when this leaves the screen.
#[component]
pub fn MakeSubtitles(url: String, language: String, existing: bool, on_cues: EventHandler<Vec<CaptionCue>>) -> Element {
    let doc = use_context::<crate::editor::Doc>();
    let mut done = use_signal(|| None::<f64>);
    let mut task = use_signal(|| None::<dioxus::core::Task>);
    let mut asking = use_signal(|| false);
    let mut download = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let mut info = use_resource(move || {
        let tenant = doc.tenant.peek().clone();
        async move { api::listen_info(&tenant).await.is_ok_and(|i| i.available) }
    });
    let available = info() == Some(true);
    let can_download = cfg!(feature = "desktop");

    let start = use_callback(move |()| {
        asking.set(false);
        error.set(None);
        done.set(Some(0.0));
        let (url, language) = (url.clone(), language.clone());
        task.set(Some(spawn(async move {
            let tenant = doc.tenant.peek().clone();
            let heard = hear(&tenant, &url, &language, move |p| done.set(Some(p))).await;
            done.set(None);
            task.set(None);
            match heard {
                Ok(cues) if cues.is_empty() => error.set(Some(tr("No speech was heard in the recording.").into())),
                Ok(cues) => on_cues.call(cues),
                Err(e) => error.set(Some(e)),
            }
        })));
    });
    let press = move |_| {
        if !available {
            download.set(true);
        } else if existing {
            asking.set(true);
        } else {
            start.call(());
        }
    };
    let why = if info().is_none() || available || can_download {
        tr("Listens to the recording and writes down what is said, with the times. Check the words: it can mishear.")
    } else if cfg!(feature = "try") {
        tr("Making subtitles from a recording needs the SCORMCraft app.")
    } else {
        tr("This server has no Whisper model. Set SCORMCRAFT_WHISPER_DIR to the folder with one and restart it.")
    };

    rsx! {
        div { class: "vo-listen",
            if let Some(p) = done() {
                progress { max: "1", value: "{p}", "aria-label": tr("Listening to the recording") }
                span { class: "vo-busy", role: "status", {trf!("Listening to the recording: {percent}%", percent = (p * 100.0).round())} }
                button { r#type: "button", class: "studio-button ghost small",
                    onclick: move |_| {
                        if let Some(t) = task.take() {
                            t.cancel();
                        }
                        done.set(None);
                    },
                    {tr("Cancel")}
                }
            } else if asking() {
                span { role: "alert", {tr("Replace the subtitles that are there? Undo brings them back.")} }
                button { r#type: "button", class: "studio-button small", onclick: move |_| start.call(()), {tr("Replace")} }
                button { r#type: "button", class: "studio-button ghost small", onclick: move |_| asking.set(false), {tr("Cancel")} }
            } else if download() && !available {
                crate::ListenerDownload { on_ready: move |_| { download.set(false); info.restart(); } }
            } else {
                button { r#type: "button", class: "studio-button ghost small", disabled: info().is_none() || !(available || can_download), title: why, onclick: press,
                    Icon { name: "mic", size: 14 } {tr("Make subtitles from the recording")}
                }
                if info().is_some() && !available && !can_download { small { class: "studio-muted", "{why}" } }
            }
            if let Some(e) = error() { p { class: "studio-error", role: "alert", "{e}" } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: f64, hz: f64, seconds: f64) -> Vec<f32> {
        (0..(rate * seconds) as usize).map(|i| (i as f64 / rate * hz * std::f64::consts::TAU).sin() as f32 * 0.5).collect()
    }

    fn samples(bytes: &[u8]) -> Vec<f64> {
        bytes.as_chunks::<2>().0.iter().map(|b| f64::from(i16::from_le_bytes(*b)) / 32767.0).collect()
    }

    #[test]
    fn sound_of_any_rate_becomes_the_rate_whisper_hears() {
        for rate in [8000.0, 16_000.0, 44_100.0, 48_000.0] {
            let (bytes, last) = part(&tone(rate, 440.0, 1.0), rate, 250.0);
            let got = samples(&bytes);
            assert!(last && (got.len() as i64 - 12_000).abs() <= 1, "{rate}: {}", got.len());
            for (i, s) in got.iter().enumerate().skip(50).take(11_800) {
                let want = ((0.25 + i as f64 / 16_000.0) * 440.0 * std::f64::consts::TAU).sin() * 0.5;
                assert!((s - want).abs() < 0.02, "{rate} at {i}: {s} for {want}");
            }
        }
        // Too high for the new rate: gone, not a wrong tone.
        let (bytes, _) = part(&tone(48_000.0, 12_000.0, 1.0), 48_000.0, 0.0);
        assert!(samples(&bytes)[100..15_000].iter().all(|s| s.abs() < 0.03));
    }

    #[test]
    fn a_long_recording_goes_in_parts() {
        let mono = vec![0.1; 16_000 * 40];
        let (bytes, last) = part(&mono, 16_000.0, 0.0);
        assert_eq!((bytes.len(), last), (960_000, false));
        let (bytes, last) = part(&mono, 16_000.0, 30_000.0);
        assert_eq!((bytes.len(), last), (320_000, true));
        assert!(part(&mono, 16_000.0, 40_000.0).0.is_empty());
    }
}
