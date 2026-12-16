//! Native text to speech with Kokoro, run through ONNX Runtime.
//!
//! [`Kokoro::load`] reads the model once; [`Kokoro::speak`] turns text into a
//! [`Speech`]: audio plus when each sentence is heard, ready to become a
//! WAV file and subtitles. English is turned into phonemes here, from
//! Kokoro's own dictionaries; other languages use the `espeak-ng` program.

#[cfg(feature = "download")]
pub mod download;
mod english;
mod error;
mod kokoro;
mod phonemize;
mod text;
mod vocab;
mod voice;
mod wav;

pub use error::TtsError;
pub use kokoro::{installed_voices, Kokoro, Speech, Spoken, MAX_SPEED, MAX_TEXT_CHARS, MIN_SPEED, SAMPLE_RATE};
pub use voice::VoiceInfo;
