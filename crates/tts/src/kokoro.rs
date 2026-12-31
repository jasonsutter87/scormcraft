//! The Kokoro model: load it once, then turn text into speech.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;

use crate::english::{self, Lexicon};
use crate::error::TtsError;
use crate::phonemize::{has_espeak, phonemize_sentence, phonemize_word};
use crate::text::sentences;
use crate::vocab::{Vocab, MAX_TOKENS, PAD};
use crate::voice::{self, VoiceInfo};
use crate::wav;

/// Kokoro always speaks at this rate.
pub const SAMPLE_RATE: u32 = 24_000;
/// Most characters one request may speak.
pub const MAX_TEXT_CHARS: usize = 50_000;
pub const MIN_SPEED: f32 = 0.5;
pub const MAX_SPEED: f32 = 2.0;
/// Silence between sentences.
const GAP_MS: u64 = 250;

/// Style vectors per voice file, and floats per vector.
const STYLE_ROWS: usize = 510;
const STYLE_DIM: usize = 256;

/// One sentence of a [`Speech`] and where it sits in the audio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spoken {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

/// Generated audio and when each sentence is heard in it.
#[derive(Debug, Clone)]
pub struct Speech {
    /// Mono samples between -1.0 and 1.0.
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub sentences: Vec<Spoken>,
}

impl Speech {
    pub fn duration_ms(&self) -> u64 {
        ms_at(self.samples.len(), self.sample_rate)
    }

    /// 16-bit PCM mono WAV.
    pub fn to_wav(&self) -> Vec<u8> {
        wav::encode(&self.samples, self.sample_rate)
    }
}

fn ms_at(samples: usize, rate: u32) -> u64 {
    samples as u64 * 1000 / u64::from(rate)
}

/// A loaded Kokoro model. Share it behind an `Arc`; calls take turns on the
/// one session. Inference is CPU-heavy, so async code should call
/// [`speak`](Self::speak) from `spawn_blocking`.
pub struct Kokoro {
    session: Mutex<Session>,
    vocab: Vocab,
    voices_dir: PathBuf,
    voices: BTreeMap<String, VoiceInfo>,
    styles: Mutex<HashMap<String, Arc<Vec<f32>>>>,
    dir: PathBuf,
    /// American and British English dictionaries, read on first use.
    english: [OnceLock<Lexicon>; 2],
}

impl Kokoro {
    /// Load the model from a directory holding `model.onnx`,
    /// `tokenizer.json`, `voices/<id>.bin` and, to speak English without
    /// espeak-ng, the dictionaries in `english/`.
    pub fn load(dir: &Path) -> Result<Self, TtsError> {
        let files = Files::find(dir)?;
        let json = std::fs::read_to_string(&files.tokenizer).map_err(|source| TtsError::Read { path: files.tokenizer.clone(), source })?;
        let vocab = Vocab::from_json(&json)?;
        let voices = files.voices()?;
        let model = files.model;
        let voices_dir = files.voices_dir;
        let threads = std::thread::available_parallelism().map_or(4, usize::from);
        let session = Session::builder(environment()?)?.with_intra_threads(threads)?.commit_from_file(&model)?;
        check_signature(&session)?;
        Ok(Self { session: Mutex::new(session), vocab, voices_dir, voices, styles: Mutex::new(HashMap::new()), dir: files.dir, english: Default::default() })
    }

    /// The voices that can speak here, by id.
    pub fn voices(&self) -> Vec<VoiceInfo> {
        speakable(&self.dir, self.voices.values().cloned())
    }

    /// The phonemes of `sentence` in the language whose espeak-ng name is
    /// `espeak`.
    fn phonemes(&self, sentence: &str, espeak: &str) -> Result<String, TtsError> {
        let british = espeak == "en-gb";
        if !espeak.starts_with("en") || !has_dictionaries(&self.dir, british) {
            return phonemize_sentence(sentence, espeak);
        }
        let slot = &self.english[usize::from(british)];
        let lexicon = match slot.get() {
            Some(l) => l,
            None => {
                let read = Lexicon::load(&self.dir, british)?;
                slot.get_or_init(|| read)
            }
        };
        Ok(english::phonemize(lexicon, sentence, &|word| if has_espeak() { phonemize_word(word, espeak) } else { None }))
    }

    /// Speak `text` in `voice` at `speed` (0.5 to 2.0, 1.0 is normal).
    ///
    /// Each sentence is generated on its own and joined to the next with a
    /// short silence, so [`Speech::sentences`] timings are exact.
    pub fn speak(&self, text: &str, voice: &str, speed: f32) -> Result<Speech, TtsError> {
        if text.trim().is_empty() {
            return Err(TtsError::EmptyText);
        }
        if text.chars().count() > MAX_TEXT_CHARS {
            return Err(TtsError::TextTooLong { limit: MAX_TEXT_CHARS });
        }
        if !(MIN_SPEED..=MAX_SPEED).contains(&speed) {
            return Err(TtsError::BadSpeed { min: MIN_SPEED, max: MAX_SPEED });
        }
        let info = self.voices.get(voice).ok_or_else(|| TtsError::UnknownVoice(voice.to_owned()))?;
        let language = info.id.chars().next().and_then(voice::language);
        let espeak = language
            .and_then(|l| l.espeak)
            .ok_or(TtsError::UnsupportedLanguage(language.map_or("these", |l| l.name)))?;
        if !can_speak(&self.dir, voice, has_espeak()) {
            return Err(TtsError::NeedsEspeak(language.map_or("these", |l| l.name)));
        }
        let style = self.style(voice)?;

        let gap = vec![0.0; (u64::from(SAMPLE_RATE) * GAP_MS / 1000) as usize];
        let mut samples: Vec<f32> = Vec::new();
        let mut spoken = Vec::new();
        for sentence in sentences(text) {
            let phonemes = self.phonemes(&sentence, espeak)?;
            let chunks = self.vocab.encode_chunks(&phonemes, MAX_TOKENS);
            if chunks.is_empty() {
                continue;
            }
            if !samples.is_empty() {
                samples.extend_from_slice(&gap);
            }
            let start = samples.len();
            for tokens in chunks {
                samples.extend(self.run(&tokens, &style, speed)?);
            }
            spoken.push(Spoken {
                text: sentence,
                start_ms: ms_at(start, SAMPLE_RATE),
                end_ms: ms_at(samples.len(), SAMPLE_RATE),
            });
        }
        if spoken.is_empty() {
            return Err(TtsError::EmptyText);
        }
        Ok(Speech { samples, sample_rate: SAMPLE_RATE, sentences: spoken })
    }

    /// One model call: up to [`MAX_TOKENS`] phoneme tokens in, audio out.
    fn run(&self, tokens: &[i64], style: &[f32], speed: f32) -> Result<Vec<f32>, TtsError> {
        // The style vector depends on how long the sequence is.
        let row = tokens.len().min(STYLE_ROWS - 1);
        let style = style[row * STYLE_DIM..(row + 1) * STYLE_DIM].to_vec();
        let mut ids = Vec::with_capacity(tokens.len() + 2);
        ids.push(PAD);
        ids.extend_from_slice(tokens);
        ids.push(PAD);
        let len = ids.len();
        let inputs = ort::inputs![
            "input_ids" => Tensor::from_array(([1, len], ids))?,
            "style" => Tensor::from_array(([1, STYLE_DIM], style))?,
            "speed" => Tensor::from_array(([1], vec![speed]))?,
        ];
        let mut session = self.session.lock().map_err(|_| TtsError::Engine("the session lock was poisoned".into()))?;
        let outputs = session.run(inputs)?;
        let (_, audio) = outputs["waveform"].try_extract_tensor::<f32>()?;
        Ok(audio.to_vec())
    }

    /// A voice's style table, read on first use.
    fn style(&self, voice: &str) -> Result<Arc<Vec<f32>>, TtsError> {
        let mut cache = self.styles.lock().map_err(|_| TtsError::Engine("the voice cache lock was poisoned".into()))?;
        if let Some(style) = cache.get(voice) {
            return Ok(style.clone());
        }
        // `voice` is a key of `voices`, which only holds well-formed ids.
        let path = self.voices_dir.join(format!("{voice}.bin"));
        let bytes = std::fs::read(&path).map_err(|source| TtsError::Read { path: path.clone(), source })?;
        if bytes.len() != STYLE_ROWS * STYLE_DIM * 4 {
            return Err(TtsError::BadModel(format!("{} is {} bytes, not a voice", path.display(), bytes.len())));
        }
        let floats: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let style = Arc::new(floats);
        cache.insert(voice.to_owned(), style.clone());
        Ok(style)
    }
}

/// The voices installed in `dir` that can speak, without loading the model.
/// Fails the way [`Kokoro::load`] does when the model files aren't all there.
pub fn installed_voices(dir: &Path) -> Result<Vec<VoiceInfo>, TtsError> {
    Ok(speakable(dir, Files::find(dir)?.voices()?.into_values()))
}

fn speakable(dir: &Path, voices: impl Iterator<Item = VoiceInfo>) -> Vec<VoiceInfo> {
    let espeak = has_espeak();
    voices.filter(|v| can_speak(dir, &v.id, espeak)).collect()
}

/// Whether there is a way to turn text into `voice`'s sounds: our own for
/// English, espeak-ng for the rest.
fn can_speak(dir: &Path, voice: &str, espeak: bool) -> bool {
    match voice.chars().next().and_then(voice::language).and_then(|l| l.espeak) {
        Some(l) if l.starts_with("en") => espeak || has_dictionaries(dir, l == "en-gb"),
        Some(_) => espeak,
        None => false,
    }
}

fn has_dictionaries(dir: &Path, british: bool) -> bool {
    english::files(dir, british).iter().all(|f| f.is_file())
}

/// Where the parts of a Kokoro install are.
struct Files {
    dir: PathBuf,
    model: PathBuf,
    tokenizer: PathBuf,
    voices_dir: PathBuf,
}

impl Files {
    /// Check that `dir` holds a model, a tokenizer and a voices folder.
    fn find(dir: &Path) -> Result<Self, TtsError> {
        let files = Self {
            dir: dir.to_owned(),
            model: dir.join("model.onnx"),
            tokenizer: dir.join("tokenizer.json"),
            voices_dir: dir.join("voices"),
        };
        let missing = |what: &str| TtsError::NotInstalled { dir: files.dir.clone(), why: format!("{what} is missing") };
        if !files.model.is_file() {
            return Err(missing("model.onnx"));
        }
        if !files.tokenizer.is_file() {
            return Err(missing("tokenizer.json"));
        }
        if !files.voices_dir.is_dir() {
            return Err(missing("the voices folder"));
        }
        Ok(files)
    }

    fn voices(&self) -> Result<BTreeMap<String, VoiceInfo>, TtsError> {
        let voices = list_voices(&self.voices_dir)?;
        if voices.is_empty() {
            return Err(TtsError::NotInstalled { dir: self.dir.clone(), why: "there are no voice files".into() });
        }
        Ok(voices)
    }
}

/// Voices with a file in `dir`, keyed by id. Only well-formed ids count, so
/// the key is always safe to put back into a path.
fn list_voices(dir: &Path) -> Result<BTreeMap<String, VoiceInfo>, TtsError> {
    let read = |source| TtsError::Read { path: dir.to_owned(), source };
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(dir).map_err(read)? {
        let name = entry.map_err(read)?.file_name();
        let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".bin")) else { continue };
        if let Some(info) = VoiceInfo::from_id(id) {
            out.insert(info.id.clone(), info);
        }
    }
    Ok(out)
}

/// ONNX Runtime allows one environment per process, so loads share it.
pub(crate) fn environment() -> Result<&'static Environment, TtsError> {
    static ENV: OnceLock<Result<Environment, String>> = OnceLock::new();
    ENV.get_or_init(|| ort::environment::init().with_name("scormcraft-tts").build().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|e| TtsError::Engine(e.clone()))
}

/// Fail at load, not mid-sentence, if this isn't the Kokoro model.
fn check_signature(session: &Session) -> Result<(), TtsError> {
    let have: Vec<&str> = session.inputs().iter().map(|i| i.name()).collect();
    for want in ["input_ids", "style", "speed"] {
        if !have.contains(&want) {
            return Err(TtsError::BadModel(format!("model.onnx has inputs {have:?}, expected input_ids, style and speed")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timings_come_from_sample_counts() {
        assert_eq!(ms_at(24_000, SAMPLE_RATE), 1000);
        assert_eq!(ms_at(12_000, SAMPLE_RATE), 500);
        assert_eq!(ms_at(0, SAMPLE_RATE), 0);
    }

    #[test]
    fn lists_only_real_voice_files() {
        let dir = tempdir();
        for f in ["af_heart.bin", "bm_george.bin", "notes.txt", "..bin", "xx_bad.bin", "af_heart.bin.bak"] {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        let voices = list_voices(&dir).unwrap();
        assert_eq!(voices.keys().collect::<Vec<_>>(), ["af_heart", "bm_george"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn english_needs_its_dictionaries_or_espeak_and_the_rest_need_espeak() {
        let dir = std::env::temp_dir().join(format!("scormcraft-tts-english-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("english")).unwrap();
        assert!(!can_speak(&dir, "af_heart", false));
        assert!(can_speak(&dir, "af_heart", true));
        for f in ["us_gold.json", "us_silver.json"] {
            std::fs::write(dir.join("english").join(f), "{}").unwrap();
        }
        assert!(can_speak(&dir, "af_heart", false));
        assert!(!can_speak(&dir, "bf_emma", false), "British has its own");
        assert!(!can_speak(&dir, "ef_dora", false));
        assert!(can_speak(&dir, "ef_dora", true));
        assert!(!can_speak(&dir, "zf_xiaobei", true));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_directory_is_not_installed() {
        let err = Kokoro::load(Path::new("/definitely/not/here")).err().unwrap();
        assert!(matches!(err, TtsError::NotInstalled { .. }), "{err}");
    }

    fn tempdir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scormcraft-tts-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
