//! What can go wrong while speaking.

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum TtsError {
    #[error("there is no text to speak")]
    EmptyText,
    #[error("the text is over {limit} characters")]
    TextTooLong { limit: usize },
    #[error("speed must be between {min} and {max}")]
    BadSpeed { min: f32, max: f32 },
    #[error("unknown voice \"{0}\"")]
    UnknownVoice(String),
    #[error("the {0} voices aren't supported yet")]
    UnsupportedLanguage(&'static str),
    #[error("the {0} voices need the espeak-ng program, which isn't installed")]
    NeedsEspeak(&'static str),
    #[error("no Kokoro model files in {}: {why}", dir.display())]
    NotInstalled { dir: PathBuf, why: String },
    #[error("couldn't read {}: {source}", path.display())]
    Read { path: PathBuf, source: std::io::Error },
    #[error("bad model files: {0}")]
    BadModel(String),
    #[error("espeak-ng failed: {0}")]
    Phonemizer(String),
    #[error("the speech engine failed: {0}")]
    Engine(String),
}

impl<R> From<ort::Error<R>> for TtsError {
    fn from(e: ort::Error<R>) -> Self {
        Self::Engine(e.to_string())
    }
}
