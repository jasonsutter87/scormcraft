//! The Mac app's side of the voiceover: recordings decoded in Rust
//! (symphonia), played by the window (the player's native audio element).

use std::io::Cursor;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::editor::voiceover::peaks::Peaks;
use crate::i18n::tr;
use crate::trf;

/// Decode a recording (MP3, WAV, Ogg, FLAC, AAC) into its levels.
pub async fn decode(bytes: &[u8]) -> Result<Peaks, String> {
    let (mono, rate) = samples(bytes.to_vec())?;
    Ok(Peaks::from_samples(&mono, rate as f32))
}

/// The loudest channel at each moment, and the sample rate.
fn samples(bytes: Vec<u8>) -> Result<(Vec<f32>, u32), String> {
    let unreadable = |_| tr("The recording couldn't be read").to_owned();
    let stream = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let probed = symphonia::default::get_probe().format(&Hint::new(), stream, &FormatOptions::default(), &MetadataOptions::default()).map_err(unreadable)?;
    let mut format = probed.format;
    // A video's first track is its picture.
    let sound = |t: &&symphonia::core::formats::Track| symphonia::default::get_codecs().get_codec(t.codec_params.codec).is_some();
    let track = format.tracks().iter().find(sound).ok_or(tr("The recording has no audio"))?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(unreadable)?;
    let mut rate = track.codec_params.sample_rate.unwrap_or(44_100);
    let mut mono: Vec<f32> = Vec::new();
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != track_id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else { continue };
        let spec = *decoded.spec();
        rate = spec.rate;
        let channels = spec.channels.count().max(1);
        let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buf.copy_interleaved_ref(decoded);
        for frame in buf.samples().chunks(channels) {
            mono.push(frame.iter().copied().fold(0.0f32, |m, s| if s.abs() > m.abs() { s } else { m }));
        }
    }
    if mono.is_empty() {
        return Err(tr("The recording couldn't be read").into());
    }
    Ok((mono, rate))
}

/// Fetch a recording the server holds and decode it.
pub async fn fetch_and_decode(url: &str) -> Result<Peaks, String> {
    decode(&fetch(url).await?).await
}

/// Fetch a recording, or a video, and decode its sound.
pub async fn fetch_samples(url: &str) -> Result<(Vec<f32>, f32), String> {
    let (mono, rate) = samples(fetch(url).await?)?;
    Ok((mono, rate as f32))
}

async fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let res = crate::http::send(crate::http::Req::new("GET", url)).await?;
    if !(200..300).contains(&res.status) {
        return Err(trf!("The recording couldn't be loaded (HTTP {status})", status = res.status));
    }
    Ok(res.body)
}

/// Plays one recording. Times are in ms.
#[derive(Clone)]
pub struct Narration {
    el: std::rc::Rc<scormcraft_player_ui::NativeAudio>,
    url: String,
}

impl Narration {
    pub fn new(url: &str) -> Option<Self> {
        Some(Narration { el: std::rc::Rc::new(scormcraft_player_ui::NativeAudio::new(url)?), url: url.to_owned() })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn play_from(&self, ms: f64) {
        self.el.set_current_time(ms / 1000.0);
        let _ = self.el.play();
    }

    pub fn pause(&self) {
        let _ = self.el.pause();
    }

    pub fn seek(&self, ms: f64) {
        self.el.set_current_time(ms / 1000.0);
    }

    pub fn time(&self) -> f64 {
        self.el.current_time() * 1000.0
    }

    pub fn playing(&self) -> bool {
        !self.el.paused() && !self.el.ended()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_decodes_to_its_levels() {
        // 0.1 s of a full-scale square wave at 8 kHz, 16-bit mono.
        let rate = 8000u32;
        let n = 800usize;
        let mut wav = Vec::new();
        let data_len = (n * 2) as u32;
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        for i in 0..n {
            let s: i16 = if (i / 20) % 2 == 0 { i16::MAX } else { i16::MIN + 1 };
            wav.extend_from_slice(&s.to_le_bytes());
        }
        let (mono, r) = samples(wav).unwrap();
        assert_eq!((mono.len(), r), (n, rate));
        assert!(mono.iter().all(|s| s.abs() > 0.99));
        assert!(samples(b"not audio".to_vec()).is_err());
    }
}
