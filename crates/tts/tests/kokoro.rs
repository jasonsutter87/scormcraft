//! Real inference. Runs when `SCORMCRAFT_KOKORO_DIR` names the model directory
//! or the default models directory exists; otherwise it says so and skips.

use std::path::PathBuf;

use scormcraft_tts::{Kokoro, TtsError, SAMPLE_RATE};

const DEFAULT_DIR: &str = "/Users/jasonsutter/Documents/Projects/SCORMCraft/models/kokoro";

fn model_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("SCORMCRAFT_KOKORO_DIR").map_or_else(|| PathBuf::from(DEFAULT_DIR), PathBuf::from);
    if dir.join("model.onnx").is_file() {
        Some(dir)
    } else {
        eprintln!("skipping: no Kokoro model in {} (set SCORMCRAFT_KOKORO_DIR)", dir.display());
        None
    }
}

#[test]
fn speaks_a_paragraph_with_increasing_sentence_timings() {
    let Some(dir) = model_dir() else { return };
    let kokoro = Kokoro::load(&dir).unwrap();
    assert!(kokoro.voices().iter().any(|v| v.id == "af_heart"));
    assert_eq!(scormcraft_tts::installed_voices(&dir).unwrap(), kokoro.voices());

    let started = std::time::Instant::now();
    let speech = kokoro
        .speak("Welcome to the safety course. Please read each slide carefully, and take notes! Are you ready to begin?", "af_heart", 1.0)
        .unwrap();
    eprintln!("generated {} ms of audio in {:?}", speech.duration_ms(), started.elapsed());

    assert_eq!(speech.sample_rate, SAMPLE_RATE);
    assert_eq!(speech.sentences.len(), 3);
    assert!(speech.duration_ms() > 3000, "{} ms", speech.duration_ms());
    assert!(speech.samples.iter().any(|s| s.abs() > 0.05), "the audio is silent");

    let total = speech.duration_ms();
    let mut previous_end = 0;
    for (i, s) in speech.sentences.iter().enumerate() {
        assert!(s.start_ms < s.end_ms, "{s:?}");
        assert!(i == 0 || s.start_ms > previous_end, "sentences overlap: {:?}", speech.sentences);
        assert!(s.end_ms <= total, "{s:?} runs past {total}");
        previous_end = s.end_ms;
    }
    assert_eq!(speech.sentences[0].start_ms, 0);
    assert_eq!(speech.sentences[2].end_ms, total);

    let wav = speech.to_wav();
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(wav.len(), 44 + speech.samples.len() * 2);
}

#[test]
fn refuses_bad_requests_without_running_the_model() {
    let Some(dir) = model_dir() else { return };
    let kokoro = Kokoro::load(&dir).unwrap();
    let bad = |text: &str, voice: &str, speed: f32| kokoro.speak(text, voice, speed).unwrap_err();
    assert!(matches!(bad("", "af_heart", 1.0), TtsError::EmptyText));
    assert!(matches!(bad("Hi.", "af_heart", 3.0), TtsError::BadSpeed { .. }));
    assert!(matches!(bad("Hi.", "../af_heart", 1.0), TtsError::UnknownVoice(_)));
    assert!(matches!(bad("Hi.", "af_nobody", 1.0), TtsError::UnknownVoice(_)));
    assert!(matches!(bad(&"a".repeat(50_001), "af_heart", 1.0), TtsError::TextTooLong { .. }));
    assert!(matches!(bad("Hi.", "zf_xiaobei", 1.0), TtsError::UnsupportedLanguage(_)));
}

#[test]
fn a_directory_without_the_model_is_not_installed() {
    let err = Kokoro::load(std::env::temp_dir().as_path()).err().unwrap();
    assert!(matches!(err, TtsError::NotInstalled { .. }), "{err}");
}
