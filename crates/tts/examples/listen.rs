//! `cargo run --release -p scormcraft-tts --example listen -- <model folder> <16 kHz mono 16-bit wav> [language]`:
//! write down what is said, with how long it took.

use std::path::Path;
use std::time::Instant;

use scormcraft_tts::{Whisper, LISTEN_RATE, LISTEN_SAMPLES};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, wav, rest @ ..] = args.as_slice() else { panic!("a model folder and a wav file") };
    let bytes = std::fs::read(wav).expect("the wav file");
    let data = bytes.windows(4).position(|w| w == b"data").expect("sound") + 8;
    let pcm: Vec<f32> = bytes[data..].as_chunks::<2>().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0).collect();
    let at = Instant::now();
    let model = Whisper::load(Path::new(dir)).expect("the model");
    println!("loaded in {:.1?}", at.elapsed());
    let at = Instant::now();
    let mut from = 0;
    while from < pcm.len() {
        let end = (from + LISTEN_SAMPLES).min(pcm.len());
        let heard = model.listen(&pcm[from..end], rest.first().map(String::as_str), end == pcm.len()).expect("listening");
        let base = from as u64 * 1000 / u64::from(LISTEN_RATE);
        for l in &heard.lines {
            println!("{:>7} {:>7} [{}] {}", base + l.start_ms, base + l.end_ms, heard.language, l.text);
        }
        if end == pcm.len() {
            break;
        }
        from += (heard.until_ms * u64::from(LISTEN_RATE) / 1000) as usize;
    }
    println!("{:.1} s of sound in {:.1?}", pcm.len() as f64 / f64::from(LISTEN_RATE), at.elapsed());
}
