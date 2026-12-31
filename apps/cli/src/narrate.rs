//! `scormcraft narrate`: give a course a spoken voiceover with subtitles. Kokoro
//! reads a script for each slide; each sentence becomes a subtitle, timed to
//! the recording. The course and its recordings are written as one package
//! that the studio's Import course takes in whole.
//!
//! A narration script is JSON: `{ "voice", "speed", "slides": { id: text } }`.
//! Slides without a script are left as they are.

use crate::terminal::{one_line, say};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use scormcraft_core::schema::{CaptionCue, Course, GeneratedVoice, Slide, SlideAudio, SlideCompletionRule};
use scormcraft_core::{Id, LocaleKey, MediaSrc, Validate};
use serde::Deserialize;

/// Where the package keeps the course and its files (as `scormcraft-scorm`
/// expects them).
const COURSE_PATH: &str = "scormcraft/course.json";
const MEDIA_DIR: &str = "scormcraft/media/";

/// Where Kokoro is looked for when `SCORMCRAFT_KOKORO_DIR` isn't set.
const DEFAULT_KOKORO_DIR: &str = "models/kokoro";

fn default_voice() -> String {
    "af_heart".into()
}

fn one() -> f64 {
    1.0
}

#[derive(Debug, Deserialize)]
pub struct Script {
    #[serde(default = "default_voice")]
    pub voice: String,
    #[serde(default = "one")]
    pub speed: f64,
    pub slides: BTreeMap<Id, String>,
}

/// A slide's recording, as the speech engine timed it.
pub struct Spoken {
    pub duration_ms: u64,
    /// Each sentence and when it is heard, in ms.
    pub sentences: Vec<(String, u64, u64)>,
}

/// Give `slide` the recording at `src`: its subtitles, how it was made,
/// and, if the slide must be watched for a time, at least as long as the
/// recording.
pub fn apply(slide: &mut Slide, locale: &LocaleKey, src: MediaSrc, spoken: &Spoken, voice: &str, speed: f64, text: &str) {
    let captions: Vec<CaptionCue> = spoken
        .sentences
        .iter()
        .filter(|(t, s, e)| !t.trim().is_empty() && e > s)
        .map(|(t, s, e)| CaptionCue { id: Id::new(), start: *s as f64, end: *e as f64, text: t.trim().to_owned() })
        .collect();
    let mut audio = SlideAudio::new([(locale.clone(), src)].into());
    audio.duration_ms = Some(spoken.duration_ms as f64);
    if !captions.is_empty() {
        audio.captions.insert(locale.clone(), captions);
    }
    audio.generated.insert(locale.clone(), GeneratedVoice { engine: "kokoro".into(), voice: voice.into(), speed, text: text.into() });
    slide.base.audio = Some(audio);
    if let Some(SlideCompletionRule::Duration { minimum_ms }) = &mut slide.base.completion_rule {
        *minimum_ms = (*minimum_ms).max(spoken.duration_ms);
    }
}

/// The course and its files as one zip.
pub fn package(course: &Course, files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let json = serde_json::to_vec_pretty(course).map_err(|e| e.to_string())?;
    let mut put = |name: &str, bytes: &[u8]| -> Result<(), String> {
        zip.start_file(name, opts).map_err(|e| e.to_string())?;
        zip.write_all(bytes).map_err(|e| e.to_string())
    };
    put(COURSE_PATH, &json)?;
    for (name, bytes) in files {
        put(name, bytes)?;
    }
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

/// Download the speech model into `dir`, for [`run`] and for a server's
/// `SCORMCRAFT_KOKORO_DIR`.
pub fn download_voices(dir: &str) -> Result<(), String> {
    fetch(scormcraft_tts::download::Pack::Voices, dir)?;
    say(&format!("the voices are in {dir}"));
    Ok(())
}

/// Download a Whisper model into `dir`, for a server's
/// `SCORMCRAFT_WHISPER_DIR`.
pub fn download_listener(dir: &str, quick: bool) -> Result<(), String> {
    use scormcraft_tts::download::Pack;
    fetch(if quick { Pack::ListenQuick } else { Pack::ListenWell }, dir)?;
    say(&format!("the model is in {dir}"));
    Ok(())
}

fn fetch(pack: scormcraft_tts::download::Pack, dir: &str) -> Result<(), String> {
    use scormcraft_tts::download;
    let total = download::total_bytes(pack) / 1_000_000;
    let mut last = u64::MAX;
    download::download(pack, Path::new(dir), &std::sync::atomic::AtomicBool::new(false), &mut |done| {
        let mb = done / 1_000_000;
        if mb / 10 != last / 10 {
            say(&format!("{mb} of {total} MB"));
            last = mb;
        }
    })
    .map_err(|e| e.to_string())
}

/// Narrate the course at `course_path` from the script at `script_path`,
/// writing the package to `out`. Reports progress on stdout.
pub fn run(course_path: &str, script_path: &str, out: &str) -> Result<(), String> {
    let read = |p: &str| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"));
    let mut course = Course::from_json(&read(course_path)?).map_err(|e| format!("{course_path}: {e}"))?;
    let script: Script = serde_json::from_str(&read(script_path)?).map_err(|e| format!("{script_path}: {e}"))?;
    for id in script.slides.keys() {
        if course.find_slide(id).is_none() {
            return Err(format!("{script_path}: the course has no slide {id}"));
        }
    }
    let dir = std::env::var("SCORMCRAFT_KOKORO_DIR").unwrap_or_else(|_| DEFAULT_KOKORO_DIR.into());
    let kokoro = scormcraft_tts::Kokoro::load(Path::new(&dir)).map_err(|e| format!("Kokoro ({dir}): {e}"))?;
    let locale = course.metadata.language.clone();

    let mut files = Vec::new();
    let mut n = 0;
    for slide in course.scenes.iter_mut().flat_map(|s| s.slides.iter_mut()) {
        let Some(text) = script.slides.get(slide.id()) else { continue };
        n += 1;
        let speech = kokoro.speak(text, &script.voice, script.speed as f32).map_err(|e| format!("{}: {e}", one_line(&slide.base.name)))?;
        let name = format!("{MEDIA_DIR}vo-{n:02}.wav");
        let src = MediaSrc::try_from(name.clone()).map_err(|e| e.to_string())?;
        let spoken = Spoken {
            duration_ms: speech.duration_ms(),
            sentences: speech.sentences.iter().map(|s| (s.text.clone(), s.start_ms, s.end_ms)).collect(),
        };
        apply(slide, &locale, src, &spoken, &script.voice, script.speed, text);
        say(&format!("voice {:>2}  {:<28} {:>5.1}s  {} subtitles", n, one_line(&slide.base.name), spoken.duration_ms as f64 / 1000.0, spoken.sentences.len()));
        files.push((name, speech.to_wav()));
    }
    course.check().map_err(|e| format!("the narrated course is invalid: {e}"))?;
    let zip = package(&course, &files)?;
    std::fs::write(out, &zip).map_err(|e| format!("{out}: {e}"))?;
    say(&format!("wrote {out} ({} recordings, {:.1} MB)", files.len(), zip.len() as f64 / 1e6));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn course() -> Course {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/courses/phishing-awareness.json");
        Course::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn a_recording_brings_subtitles_and_lengthens_the_watch_time() {
        let mut c = course();
        let locale = c.metadata.language.clone();
        let slide = c.scenes[0].slides.first_mut().unwrap();
        let before = match slide.base.completion_rule {
            Some(SlideCompletionRule::Duration { minimum_ms }) => minimum_ms,
            _ => panic!("the first slide must be watched"),
        };
        let spoken = Spoken { duration_ms: before + 3000, sentences: vec![("One.".into(), 0, 900), ("Two.".into(), 1150, 2000), (" ".into(), 2000, 2100)] };
        let src = MediaSrc::try_from("scormcraft/media/vo-01.wav").unwrap();
        apply(slide, &locale, src, &spoken, "af_heart", 1.0, "One. Two.");
        let audio = slide.base.audio.as_ref().unwrap();
        assert_eq!(audio.duration_ms, Some((before + 3000) as f64));
        assert_eq!(audio.captions[&locale].iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["One.", "Two."]);
        assert_eq!(audio.generated[&locale].voice, "af_heart");
        assert_eq!(slide.base.completion_rule, Some(SlideCompletionRule::Duration { minimum_ms: before + 3000 }));
        assert!(c.check().is_ok());
    }

    #[test]
    fn the_package_imports_with_its_recordings() {
        let mut c = course();
        let locale = c.metadata.language.clone();
        let spoken = Spoken { duration_ms: 1000, sentences: vec![("Hi.".into(), 0, 1000)] };
        apply(&mut c.scenes[0].slides[0], &locale, MediaSrc::try_from("scormcraft/media/vo-01.wav").unwrap(), &spoken, "af_heart", 1.0, "Hi.");
        let zip = package(&c, &[("scormcraft/media/vo-01.wav".into(), b"RIFFxxxxWAVE".to_vec())]).unwrap();
        let got = scormcraft_scorm::import(&zip).unwrap();
        assert_eq!(got.assets.len(), 1);
        let audio = got.course.scenes[0].slides[0].base.audio.as_ref().unwrap();
        assert_eq!(audio.src[&locale].as_ref(), got.assets[0].placeholder);
        assert_eq!(audio.captions[&locale][0].text, "Hi.");
    }
}
