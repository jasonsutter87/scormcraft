//! The course as an MP4 video, in the desktop app: the player plays it start
//! to finish in a browser on this computer, and every frame is kept (see
//! `scormcraft_cli::video`).

use std::collections::HashMap;

use dioxus::prelude::*;
use scormcraft_cli::video::answers::{decisions, Answers, Choices};
use scormcraft_cli::video::{Captions, Options, Size, CANCELLED};
use scormcraft_core::schema::SlideKind;
use scormcraft_core::Id;

use super::Doc;
use crate::desktop::server::{self, VideoJob};
use crate::i18n::tr;
use crate::trf;

/// How often the progress bar is brought up to date, in ms.
const LOOK_MS: u32 = 250;
/// Seconds a slide without narration may be told to stay; 0 is "work it out".
const STAYS: [u32; 6] = [0, 3, 5, 8, 12, 20];

#[component]
pub fn VideoCard() -> Element {
    let doc = use_context::<Doc>();
    let mut size = use_signal(Size::default);
    let mut captions = use_signal(Captions::default);
    let mut stay = use_signal(|| 0u32);
    let mut answers = use_signal(Answers::default);
    let mut picks = use_signal(HashMap::<Id, Id>::new);
    let choices = use_memo(move || decisions(&doc.course.read()));
    let asks = use_memo(move || doc.course.read().slides().any(|s| matches!(s.kind, SlideKind::Quiz { .. } | SlideKind::QuizPool { .. })));
    let locales: Vec<String> = doc.course.read().metadata.supported_locales.iter().map(|l| l.to_string()).collect();
    let mut language = use_signal(|| doc.course.peek().metadata.language.to_string());
    let mut job = use_signal(|| None::<VideoJob>);
    let mut percent = use_signal(|| 0u32);
    let mut message = use_signal(|| None::<(bool, String)>);
    // Leaving the page would leave nothing to stop it with.
    use_drop(move || {
        if let Some(j) = job.peek().as_ref() {
            j.stop();
        }
    });

    let make = move |_| {
        if job.peek().is_some() {
            return;
        }
        let mine = VideoJob::default();
        job.set(Some(mine.clone()));
        percent.set(0);
        message.set(None);
        let options = Options { size: size(), captions: captions(), language: None, seconds: (stay() > 0).then(|| f64::from(stay())), choices: Choices { answers: answers(), picks: picks() } };
        let watched = mine.clone();
        spawn(async move {
            while job.peek().is_some() {
                let now = watched.percent();
                if *percent.peek() != now {
                    percent.set(now);
                }
                scormcraft_platform::sleep(LOOK_MS).await;
            }
        });
        spawn(async move {
            let result = run(doc, options, language(), mine).await;
            message.set(result);
            job.set(None);
        });
    };

    rsx! {
        div { class: "backstage-card",
            h2 { {tr("Video (MP4)")} }
            p { {tr("Play the course from start to finish and keep it as a video, for YouTube, an intranet or an email. Slides, animations, narration, sound and video are all in it. What a click would open stays closed.")} }
            fieldset { class: "backstage-formats",
                legend { {tr("Size")} }
                label {
                    input { r#type: "radio", name: "video-size", checked: size() == Size::Hd1080, onchange: move |_| size.set(Size::Hd1080) }
                    span { strong { "1080p" } small { {tr("Sharp on any screen.")} } }
                }
                label {
                    input { r#type: "radio", name: "video-size", checked: size() == Size::Hd720, onchange: move |_| size.set(Size::Hd720) }
                    span { strong { "720p" } small { {tr("A smaller file, and quicker to make.")} } }
                }
            }
            fieldset { class: "backstage-formats",
                legend { {tr("Subtitles")} }
                label {
                    input { r#type: "radio", name: "video-captions", checked: captions() == Captions::File, onchange: move |_| captions.set(Captions::File) }
                    span { strong { {tr("In a separate file")} } small { {tr("Saved beside the video (.srt). Upload it with the video, and viewers can turn subtitles on.")} } }
                }
                label {
                    input { r#type: "radio", name: "video-captions", checked: captions() == Captions::Burnt, onchange: move |_| captions.set(Captions::Burnt) }
                    span { strong { {tr("On the picture")} } small { {tr("Always showing, wherever the video plays.")} } }
                }
                label {
                    input { r#type: "radio", name: "video-captions", checked: captions() == Captions::Off, onchange: move |_| captions.set(Captions::Off) }
                    span { strong { {tr("None")} } }
                }
            }
            if asks() {
                fieldset { class: "backstage-formats",
                    legend { {tr("Questions")} }
                    label {
                        input { r#type: "radio", name: "video-answers", checked: answers() == Answers::Shown, onchange: move |_| answers.set(Answers::Shown) }
                        span { strong { {tr("Shown, not answered")} } small { {tr("Each stays long enough to read, and the score is left out.")} } }
                    }
                    label {
                        input { r#type: "radio", name: "video-answers", checked: answers() == Answers::Right, onchange: move |_| answers.set(Answers::Right) }
                        span { strong { {tr("Answered right")} } small { {tr("With the feedback a learner gets, and the score at the end.")} } }
                    }
                    label {
                        input { r#type: "radio", name: "video-answers", checked: answers() == Answers::Wrong, onchange: move |_| answers.set(Answers::Wrong) }
                        span { strong { {tr("Answered wrong")} } small { {tr("To show what happens then.")} } }
                    }
                }
            }
            if !choices.read().is_empty() {
                details { class: "video-choices",
                    summary { {tr("Choose the answers and the way through")} }
                    p { class: "backstage-note", {tr("Where the course divides, the video takes one way. Slides on the others are left out.")} }
                    for d in choices() {
                        label { key: "{d.id}", class: "studio-field",
                            span { strong { "{d.slide}" } if let Some(q) = &d.question { " {q}" } }
                            select {
                                onchange: {
                                    let id = d.id.clone();
                                    move |e: FormEvent| match Id::try_from(e.value()) {
                                        Ok(to) => { picks.write().insert(id.clone(), to); }
                                        Err(_) => { picks.write().remove(&id); }
                                    }
                                },
                                option { value: "", selected: !picks.read().contains_key(&d.id),
                                    if d.question.is_some() { {tr("As chosen above")} } else { {tr("Nothing clicked")} }
                                }
                                for (id, label) in d.options.clone() {
                                    option { key: "{id}", value: "{id}", selected: picks.read().get(&d.id) == Some(&id), "{label}" }
                                }
                            }
                        }
                    }
                }
            }
            label { class: "studio-field",
                span { {tr("Slides without narration stay")} }
                select { onchange: move |e| stay.set(e.value().parse().unwrap_or(0)),
                    for s in STAYS {
                        option { key: "{s}", value: "{s}", selected: stay() == s,
                            if s == 0 { {tr("Long enough to read")} } else { {trf!("{n} seconds", n = s)} }
                        }
                    }
                }
            }
            if locales.len() > 1 {
                label { class: "studio-field",
                    span { {tr("Language")} }
                    select { value: "{language}", onchange: move |e| language.set(e.value()),
                        for l in locales.clone() {
                            option { key: "{l}", value: "{l}", lang: "{l}", selected: language() == l, {scormcraft_translate::language_name(&l).map_or_else(|| l.clone(), |n| format!("{n} ({l})"))} }
                        }
                    }
                }
            }
            p { class: "backstage-note", {tr("Unsaved changes are saved first. Needs Chrome, Edge, Brave or Chromium on this computer. Stay on this page while the video is made; a ten-minute course usually takes a few minutes.")} }
            if let Some(j) = job() {
                div { class: "video-making",
                    progress { max: "100", value: "{percent}", "aria-label": tr("Making the video") }
                    span { "{percent}%" }
                    button { r#type: "button", class: "studio-button", onclick: move |_| j.stop(), {tr("Cancel")} }
                }
            } else {
                button { r#type: "button", class: "studio-button", onclick: make, {tr("Make the video")} }
            }
            if let Some((ok, text)) = message() {
                p { class: if ok { "backstage-result" } else { "backstage-result bad" }, role: "status", "{text}" }
            }
        }
    }
}

/// Make it; whether it went well and what to say, or `None` when the person
/// changed their mind before it began.
async fn run(doc: Doc, mut options: Options, language: String, job: VideoJob) -> Option<(bool, String)> {
    if let Err(e) = super::backstage::save_first(doc, tr("the video")).await {
        return Some((false, e));
    }
    let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
    let own = doc.course.peek().metadata.language.to_string();
    let title = doc.course.peek().metadata.title.resolve(&own, &own).unwrap_or_default().to_owned();
    if language != own {
        options.language = Some(language);
    }
    let mut out = crate::page::save_path(&format!("{}.mp4", file_name(&title))).await?;
    if !out.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")) {
        out.as_mut_os_string().push(".mp4");
    }
    let made = match server::course_video(tenant, course, options, out.clone(), job).await {
        Ok(m) => m,
        Err(e) if e == CANCELLED => return Some((true, tr("Stopped. No video was saved.").into())),
        Err(e) => return Some((false, trf!("Not made: {error}", error = e))),
    };
    let name = |p: &std::path::Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut said = match &made.captions {
        Some(c) => trf!("Saved {video}, and its subtitles as {captions}.", video = name(&out), captions = name(c)),
        None => trf!("Saved {name}.", name = name(&out)),
    };
    for w in made.warnings {
        said.push(' ');
        said.push_str(&w);
    }
    Some((true, said))
}

/// The title as a file name: letters and digits, with `-` between words.
fn file_name(title: &str) -> String {
    let words: Vec<String> = title.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect();
    let name: String = words.join("-").chars().take(80).collect();
    if name.is_empty() { "course".into() } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_makes_a_plain_file_name() {
        assert_eq!(file_name("Safety: 101 / intro"), "Safety-101-intro");
        assert_eq!(file_name("Seguridad en el año"), "Seguridad-en-el-año");
        assert_eq!(file_name("../.."), "course");
    }
}
