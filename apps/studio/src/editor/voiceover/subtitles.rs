//! The subtitles under the waveform: each one's words and times, and
//! whole-list tools (fit the script to the recording, import or export a
//! subtitle file, clear).

use dioxus::prelude::*;
use podium_core::schema::CaptionCue;
use podium_core::Id;

use super::model::{self, clock, Edge};
use super::peaks::Peaks;
use super::{audio, edit_cues, Vo};
use crate::editor::icons::Icon;
use crate::editor::ribbon::{MenuItem, Popover};
use crate::editor::Doc;

/// Put the cursor in subtitle `id`'s text once it is on screen.
pub fn focus_text(id: &Id) {
    let el_id = format!("vo-cue-{id}");
    spawn(async move {
        gloo_timers::future::TimeoutFuture::new(0).await;
        let el = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(&el_id));
        if let Some(el) = el.and_then(|e| web_sys::wasm_bindgen::JsCast::dyn_into::<web_sys::HtmlTextAreaElement>(e).ok()) {
            let _ = el.focus();
            el.select();
        }
    });
}

#[component]
pub fn Subtitles(cues: Vec<CaptionCue>, duration: f64, peaks: Peaks) -> Element {
    let doc = use_context::<Doc>();
    let mut vo = use_context::<Vo>();
    let locale = vo.locale.peek().clone();
    let count = cues.len();
    let has_script = !vo.script.read().trim().is_empty();

    let (l1, l2, l3) = (locale.clone(), locale.clone(), locale.clone());
    let fit_peaks = peaks.clone();
    let fit = move |_| {
        let fitted = model::fit_script(&vo.script.peek(), &fit_peaks);
        if fitted.is_empty() {
            vo.fail("There's no speech to fit the script to.");
            return;
        }
        edit_cues(doc, &l1, "cue.fit", |cues| *cues = fitted);
        doc.seal();
    };
    let import = move |e: FormEvent| {
        let loc = l2.clone();
        async move {
            let Some(file) = e.files().into_iter().next() else { return };
            let Ok(text) = file.read_string().await else { return vo.fail("That file couldn't be read.") };
            let read = model::parse_subtitles(&text, duration);
            if read.is_empty() {
                return vo.fail("No subtitles found in that file. Podium reads .srt and .vtt files.");
            }
            edit_cues(doc, &loc, "cue.import", |cues| *cues = read);
            doc.seal();
        }
    };
    let (srt_cues, vtt_cues) = (cues.clone(), cues.clone());
    let name = doc.current_slide().map(|s| s.base.name.clone()).unwrap_or_else(|| "subtitles".into());
    let (srt_name, vtt_name) = (format!("{name}.srt"), format!("{name}.vtt"));

    rsx! {
        div { class: "vo-subs-head",
            h3 { "Subtitles" span { class: "vo-count", "{count}" } }
            span { class: "studio-spacer" }
            button { r#type: "button", class: "studio-button ghost small", disabled: !has_script,
                title: "One subtitle per sentence of the script, lined up with the pauses in the recording. Replaces the subtitles.",
                onclick: fit, Icon { name: "captions", size: 14 } "From script" }
            label { class: "studio-button ghost small studio-file", title: "Replace the subtitles with an .srt or .vtt file",
                Icon { name: "upload", size: 14 } "Import"
                input { r#type: "file", accept: ".srt,.vtt,text/vtt", "aria-label": "Import subtitles", onchange: import }
            }
            Popover { icon: "download", label: "Export", title: "Save the subtitles as a file", disabled: count == 0,
                MenuItem { icon: "download", label: "SubRip (.srt)", onclick: move |_| audio::save_text(&srt_name, "application/x-subrip", &model::to_srt(&srt_cues)) }
                MenuItem { icon: "download", label: "WebVTT (.vtt)", onclick: move |_| audio::save_text(&vtt_name, "text/vtt", &model::to_vtt(&vtt_cues)) }
            }
            button { r#type: "button", class: "studio-button ghost small", disabled: count == 0, title: "Remove every subtitle",
                onclick: move |_| { edit_cues(doc, &l3, "cue.clear", |cues| cues.clear()); doc.seal(); vo.chosen.set(None); },
                "Clear" }
        }
        if cues.is_empty() {
            p { class: "vo-subs-empty", "No subtitles yet. Highlight part of the waveform and press Add subtitle, or make them from the script." }
        } else {
            ol { class: "vo-subs",
                for (i, c) in cues.into_iter().enumerate() {
                    SubtitleRow { key: "{c.id}", n: i + 1, cue: c, duration }
                }
            }
        }
    }
}

#[component]
fn SubtitleRow(n: usize, cue: CaptionCue, duration: f64) -> Element {
    let doc = use_context::<Doc>();
    let mut vo = use_context::<Vo>();
    let ids = use_hook(|| CopyValue::new(cue.id.clone()));
    let locale = vo.locale.peek().clone();
    let chosen = vo.chosen.read().as_ref() == Some(&cue.id);
    let playing_here = {
        let t = (vo.time)();
        (vo.playing)() && cue.start <= t && t < cue.end
    };
    let (start, end) = (cue.start, cue.end);
    let (l1, l2, l3, l4) = (locale.clone(), locale.clone(), locale.clone(), locale);
    let set_time = move |edge: Edge, loc: podium_core::LocaleKey| {
        move |e: FormEvent| {
            let Ok(secs) = e.value().parse::<f64>() else { return };
            let id = ids.cloned();
            edit_cues(doc, &loc, &format!("cue{id}.{edge:?}"), |cues| model::set_edge(cues, &id, edge, secs * 1000.0, duration));
        }
    };
    let class = match (chosen, playing_here) {
        (true, _) => "vo-sub chosen",
        (_, true) => "vo-sub speaking",
        _ => "vo-sub",
    };

    rsx! {
        li { class: "{class}", onclick: move |_| vo.chosen.set(Some(ids.cloned())),
            span { class: "vo-sub-n", "{n}" }
            button { r#type: "button", class: "tool", title: "Play this subtitle", "aria-label": "Play subtitle {n}",
                onclick: move |e| { e.stop_propagation(); vo.chosen.set(Some(ids.cloned())); vo.play(start, Some(end)); },
                Icon { name: "play", size: 12 }
            }
            span { class: "vo-sub-times",
                input { r#type: "number", step: "0.1", min: "0", "aria-label": "Starts at, in seconds", title: "Starts at {clock(start)}",
                    value: "{(start / 100.0).round() / 10.0}", oninput: set_time(Edge::Start, l1), onblur: move |_| doc.seal(),
                    onkeydown: move |e| e.stop_propagation() }
                span { "–" }
                input { r#type: "number", step: "0.1", min: "0", "aria-label": "Ends at, in seconds", title: "Ends at {clock(end)}",
                    value: "{(end / 100.0).round() / 10.0}", oninput: set_time(Edge::End, l2), onblur: move |_| doc.seal(),
                    onkeydown: move |e| e.stop_propagation() }
                em { "s" }
            }
            textarea {
                id: "vo-cue-{cue.id}",
                class: "vo-sub-text",
                rows: "1",
                "aria-label": "Subtitle {n} text",
                maxlength: "5000",
                value: "{cue.text}",
                onfocus: move |_| vo.chosen.set(Some(ids.cloned())),
                oninput: move |e| {
                    let (id, text) = (ids.cloned(), e.value());
                    // An emptied subtitle keeps its last letter until it has new words.
                    if text.trim().is_empty() {
                        return;
                    }
                    edit_cues(doc, &l3, &format!("cue{id}.text"), |cues| if let Some(c) = cues.iter_mut().find(|c| c.id == id) { c.text = text });
                },
                onblur: move |_| doc.seal(),
                onkeydown: move |e| {
                    e.stop_propagation();
                    if e.key() == Key::Enter && !e.modifiers().shift() {
                        e.prevent_default();
                        doc.seal();
                    }
                },
            }
            button { r#type: "button", class: "tool", title: "Delete this subtitle", "aria-label": "Delete subtitle {n}",
                onclick: move |e| {
                    e.stop_propagation();
                    let id = ids.cloned();
                    edit_cues(doc, &l4, "cue.remove", |cues| cues.retain(|c| c.id != id));
                    doc.seal();
                    vo.chosen.set(None);
                },
                Icon { name: "delete", size: 14 }
            }
        }
    }
}
