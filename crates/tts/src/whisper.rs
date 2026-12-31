//! Speech to text with Whisper, run through ONNX Runtime: what is said in a
//! recording and when, for subtitles.
//!
//! A long recording is heard a window at a time ([`Whisper::listen`]). Each
//! answer says how far it got, which is where the next window starts, so the
//! caller can show progress and stop in between.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ort::session::{Session, SessionInputValue};
use ort::value::Tensor;

use crate::engine::environment;
use crate::error::TtsError;
use crate::mel;

/// The rate [`Whisper::listen`] takes sound at.
pub const LISTEN_RATE: u32 = mel::RATE as u32;
/// Most samples it hears at once: 30 seconds.
pub const LISTEN_SAMPLES: usize = mel::WINDOW;

const END: i64 = 50257;
const START: i64 = 50258;
const TRANSCRIBE: i64 = 50359;
const NO_SPEECH: usize = 50362;
/// The first of the time marks, 20 ms apart, up to 30 s.
const TIME: i64 = 50364;
const TIMES: i64 = 1501;
const MARK_MS: u64 = 20;
/// Most tokens Whisper writes for a window.
const MOST: usize = 220;
/// No window starts later than this many marks into itself.
const LATEST_START: i64 = 50;
/// The languages, in the order of their tokens after [`START`].
const LANGUAGES: &str = "en zh de es ru ko fr ja pt tr pl ca nl ar sv it id hi fi vi he uk el ms cs ro da hu ta no th ur hr bg lt la mi ml cy sk te fa lv bn sr az sl kn et mk br eu is hy ne mn bs kk sq sw gl mr pa si km sn yo so af oc ka be tg sd gu am yi lo uz fo ht ps tk nn mt sa lb my bo tl mg as tt haw ln ha ba jw su";
/// Sounds and signs that aren't words, which Whisper is told not to write.
const NOT_WORDS: [usize; 82] = [
    1, 2, 7, 8, 9, 10, 14, 25, 26, 27, 28, 29, 31, 58, 59, 60, 61, 62, 63, 90, 91, 92, 93, 359, 503, 522, 542, 873, 893, 902, 918, 922, 931, 1350, 1853, 1982, 2460, 2627, 3246, 3253, 3268, 3536,
    3846, 3961, 4183, 4667, 6585, 6647, 7273, 9061, 9383, 10428, 10929, 11938, 12033, 12331, 12562, 13793, 14157, 14635, 15265, 15618, 16553, 16604, 18362, 18956, 20075, 21675, 22520, 26130, 26161,
    26435, 28279, 29464, 31650, 32302, 32470, 36865, 42863, 47425, 49870, 50254,
];
/// A space, which nothing starts with.
const SPACE: usize = 220;

/// Something said, and when, in ms from the window's start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

/// What was heard in a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    pub lines: Vec<Line>,
    /// How far it got, in ms: the next window starts here.
    pub until_ms: u64,
    /// The language it was in, as Whisper names it, such as `en`.
    pub language: String,
}

/// A loaded Whisper model. Calls take turns; each keeps the CPU busy for
/// seconds, so async code should use `spawn_blocking`.
pub struct Whisper {
    parts: Mutex<Parts>,
    /// The bytes each token stands for.
    words: Vec<Vec<u8>>,
}

struct Parts {
    encoder: Session,
    decoder: Session,
    layers: usize,
    heads: usize,
    width: usize,
}

/// Where the model is, or what is missing.
fn files(dir: &Path) -> Result<[PathBuf; 3], TtsError> {
    let files = ["encoder.onnx", "vocab.json", "decoder.onnx"].map(|f| dir.join(f));
    match files.iter().find(|f| !f.is_file()) {
        Some(f) => Err(TtsError::NotInstalled { dir: dir.to_owned(), why: format!("{} is missing", f.file_name().unwrap_or_default().to_string_lossy()) }),
        None => Ok(files),
    }
}

/// Whether `dir` holds a whole Whisper model.
pub fn can_listen(dir: &Path) -> bool {
    files(dir).is_ok()
}

/// Whisper's name for a language tag such as `pt-BR`, if it knows it.
pub fn listens_to(tag: &str) -> Option<&'static str> {
    let main = tag.split(['-', '_']).next()?.to_ascii_lowercase();
    let main = match main.as_str() {
        // Newer or other codes for the same.
        "nb" => "no",
        "iw" => "he",
        "fil" => "tl",
        "jv" => "jw",
        "cmn" => "zh",
        m => m,
    };
    LANGUAGES.split(' ').find(|l| *l == main)
}

impl Whisper {
    /// Load the model from a folder holding `encoder.onnx`, `decoder.onnx`
    /// and `vocab.json`.
    pub fn load(dir: &Path) -> Result<Self, TtsError> {
        let [encoder, vocab, decoder] = files(dir)?;
        let text = std::fs::read_to_string(&vocab).map_err(|source| TtsError::Read { path: vocab.clone(), source })?;
        let words = read_vocab(&text)?;
        let threads = std::thread::available_parallelism().map_or(4, usize::from);
        let open = |p: &Path| -> Result<Session, TtsError> { Ok(Session::builder(environment()?)?.with_intra_threads(threads)?.commit_from_file(p)?) };
        let (encoder, decoder) = (open(&encoder)?, open(&decoder)?);
        let layers = decoder.inputs().iter().filter(|i| i.name().starts_with("past_key_values.") && i.name().ends_with(".encoder.key")).count();
        let shape = decoder.inputs().iter().find(|i| i.name() == "past_key_values.0.decoder.key").and_then(|i| i.dtype().tensor_shape().map(|s| s.to_vec()));
        let (heads, width) = match shape.as_deref() {
            Some([_, heads, _, width]) if *heads > 0 && *width > 0 && *heads <= 64 && *width <= 256 => (*heads as usize, *width as usize),
            _ => return Err(TtsError::BadModel("decoder.onnx isn't a Whisper decoder with a cache".into())),
        };
        if layers == 0 || !decoder.inputs().iter().any(|i| i.name() == "use_cache_branch") {
            return Err(TtsError::BadModel("decoder.onnx isn't a Whisper decoder with a cache".into()));
        }
        Ok(Self { parts: Mutex::new(Parts { encoder, decoder, layers, heads, width }), words })
    }

    /// Hear up to 30 seconds of `pcm`, mono at [`LISTEN_RATE`]. `language` is
    /// a tag such as `en` or `pt-BR`; without one Whisper finds out. `last`
    /// says that nothing comes after, so a line cut off at the end counts.
    pub fn listen(&self, pcm: &[f32], language: Option<&str>, last: bool) -> Result<Heard, TtsError> {
        let pcm = &pcm[..pcm.len().min(LISTEN_SAMPLES)];
        let length = pcm.len() as u64 * 1000 / mel::RATE as u64;
        let named = language.and_then(listens_to);
        let nothing = |l: &str| Heard { lines: Vec::new(), until_ms: length, language: l.to_owned() };
        // Whisper makes words up when there are none.
        if !pcm.iter().any(|x| x.abs() > 0.004) {
            return Ok(nothing(named.unwrap_or_default()));
        }
        let mut parts = self.parts.lock().unwrap_or_else(|e| e.into_inner());
        let mut run = parts.start(pcm)?;
        let spoken = match named {
            Some(l) => l,
            None => {
                let (logits, _) = parts.step(&mut run, &[START])?;
                let first = START as usize + 1;
                let n = LANGUAGES.split(' ').count();
                let best = best(&logits[first..first + n]);
                run.clear();
                LANGUAGES.split(' ').nth(best).unwrap_or("en")
            }
        };
        let token = START + 1 + LANGUAGES.split(' ').position(|l| l == spoken).unwrap_or(0) as i64;
        let (mut logits, silence) = parts.step(&mut run, &[START, token, TRANSCRIBE])?;
        let latest = TIME + (length / MARK_MS) as i64;
        let mut said: Vec<i64> = Vec::new();
        let mut sure = 0.0f64;
        while said.len() < MOST {
            allow(&mut logits, &said, latest);
            let (next, chance) = pick(&logits);
            sure += chance;
            if next == END {
                break;
            }
            said.push(next);
            if repeats(&said) {
                break;
            }
            logits = parts.step(&mut run, &[next])?.0;
        }
        let sure = sure / (said.len() + 1) as f64;
        if silence > 0.6 && sure < -1.0 {
            return Ok(nothing(spoken));
        }
        Ok(lines_of(&self.words, &said, length, last, spoken))
    }
}

/// Lines out of tokens: a time mark, words, a time mark, and so on.
fn lines_of(words: &[Vec<u8>], said: &[i64], length: u64, last: bool, language: &str) -> Heard {
    let mark = |t: i64| ((t - TIME) as u64 * MARK_MS).min(length);
    let mut lines: Vec<Line> = Vec::new();
    let (mut start, mut bytes) = (0, Vec::new());
    let mut until = 0;
    for t in said {
        if *t < TIME {
            bytes.extend(words.get(*t as usize).into_iter().flatten());
            continue;
        }
        let at = mark(*t);
        let text = String::from_utf8_lossy(&bytes).trim().to_owned();
        if text.is_empty() {
            start = at;
        } else {
            if at > start {
                lines.push(Line { text, start_ms: start, end_ms: at });
            }
            until = at;
            start = at;
        }
        bytes.clear();
    }
    let rest = String::from_utf8_lossy(&bytes).trim().to_owned();
    // Cut off by the end of the window: heard again from its start, but
    // for what would never end.
    if !rest.is_empty() && (last || until == 0) && start < length {
        lines.push(Line { text: rest, start_ms: start, end_ms: length });
        until = length;
    } else if rest.is_empty() && (last || until == 0 || (said.len() > 1 && said[said.len() - 2] < TIME)) {
        // Nothing began after the last line.
        until = length;
    }
    Heard { lines, until_ms: if last { length } else { until.max(1000).min(length) }, language: language.to_owned() }
}

/// One window being written down.
struct Run {
    hidden: Tensor<f32>,
    /// What the decoder knows so far, by the name of the input it goes in.
    past: HashMap<String, ort::value::DynValue>,
}

impl Run {
    fn clear(&mut self) {
        self.past.clear();
    }
}

impl Parts {
    fn start(&mut self, pcm: &[f32]) -> Result<Run, TtsError> {
        let mel = Tensor::from_array(([1usize, mel::BANDS, mel::FRAMES], mel::log_mel(pcm)))?;
        let mut out = self.encoder.run(ort::inputs!["input_features" => mel])?;
        let hidden = out.remove("last_hidden_state").ok_or_else(|| TtsError::BadModel("encoder.onnx gives no last_hidden_state".into()))?;
        Ok(Run { hidden: hidden.downcast::<ort::value::TensorValueType<f32>>()?, past: HashMap::new() })
    }

    /// Give the decoder `tokens`. What it thinks comes next, and after the
    /// first tokens how likely it is that nobody speaks.
    fn step(&mut self, run: &mut Run, tokens: &[i64]) -> Result<(Vec<f32>, f32), TtsError> {
        let first = run.past.is_empty();
        let mut inputs: Vec<(String, SessionInputValue)> = vec![
            ("input_ids".into(), Tensor::from_array(([1usize, tokens.len()], tokens.to_vec()))?.into()),
            ("encoder_hidden_states".into(), run.hidden.view().into()),
            ("use_cache_branch".into(), Tensor::from_array(([1usize], vec![!first]))?.into()),
        ];
        for layer in 0..self.layers {
            for part in ["decoder.key", "decoder.value", "encoder.key", "encoder.value"] {
                let name = format!("past_key_values.{layer}.{part}");
                let value = match run.past.get(&name) {
                    Some(v) => SessionInputValue::from(v.view()),
                    None => Tensor::<f32>::new(&ort::memory::Allocator::default(), [1usize, self.heads, 0, self.width])?.into(),
                };
                inputs.push((name, value));
            }
        }
        let mut out = self.decoder.run(inputs)?;
        let (shape, all) = out["logits"].try_extract_tensor::<f32>()?;
        let size = shape.last().copied().unwrap_or(0) as usize;
        if size < (TIME + TIMES) as usize || all.len() < size {
            return Err(TtsError::BadModel("decoder.onnx doesn't know Whisper's time marks".into()));
        }
        let silence = if first { likely(&all[..size], NO_SPEECH) } else { 0.0 };
        let next = all[all.len() - size..].to_vec();
        for layer in 0..self.layers {
            for part in ["decoder.key", "decoder.value", "encoder.key", "encoder.value"] {
                // What it heard doesn't change, and comes back empty.
                if !first && part.starts_with("encoder") {
                    continue;
                }
                if let Some(v) = out.remove(format!("present.{layer}.{part}")) {
                    run.past.insert(format!("past_key_values.{layer}.{part}"), v);
                }
            }
        }
        Ok((next, silence))
    }
}

fn best(logits: &[f32]) -> usize {
    logits.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |(i, _)| i)
}

/// ln(sum(exp(x))).
fn total(logits: &[f32]) -> f64 {
    let top = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    if top == f32::NEG_INFINITY {
        return f64::NEG_INFINITY;
    }
    f64::from(top) + logits.iter().map(|x| f64::from(x - top).exp()).sum::<f64>().ln()
}

fn likely(logits: &[f32], at: usize) -> f32 {
    (f64::from(logits[at]) - total(logits)).exp() as f32
}

/// The next token and the logarithm of its chance.
fn pick(logits: &[f32]) -> (i64, f64) {
    let (words, times) = logits.split_at(TIME as usize);
    // Many times that are each a little likely make a time, not a word.
    let time = total(times) > f64::from(words.iter().copied().fold(f32::NEG_INFINITY, f32::max));
    let at = if time { TIME as usize + best(times) } else { best(logits) };
    (at as i64, f64::from(logits[at]) - total(logits))
}

/// Rule out what can't come next, as OpenAI's own code does: time marks come
/// in pairs around the words, never go back, and don't pass `latest`.
fn allow(logits: &mut [f32], said: &[i64], latest: i64) {
    const NO: f32 = f32::NEG_INFINITY;
    for t in NOT_WORDS {
        logits[t] = NO;
    }
    // Everything between the words and the time marks, but the end.
    logits[END as usize + 1..TIME as usize].fill(NO);
    let is_time = |back: usize| said.len().checked_sub(back).and_then(|i| said.get(i)).map(|t| *t >= TIME);
    match (is_time(1), is_time(2)) {
        // It starts with when.
        (None, _) => {
            logits[..TIME as usize].fill(NO);
            logits[(TIME + LATEST_START + 1) as usize..].fill(NO);
        }
        // After the end of a line comes the start of the next, or the end.
        (Some(true), Some(false)) => logits[..END as usize].fill(NO),
        // After a start come words.
        (Some(true), _) => {
            logits[TIME as usize..].fill(NO);
            logits[SPACE] = NO;
            logits[END as usize] = NO;
        }
        _ => {}
    }
    if let Some(last) = said.iter().rev().find(|t| **t >= TIME) {
        // The same mark may end a line and start the next; a line takes time.
        let from = if is_time(1) == Some(true) { *last } else { *last + 1 };
        let from = (from as usize).min(logits.len());
        logits[TIME as usize..from].fill(NO);
    }
    let end = ((latest + 1).max(TIME) as usize).min(logits.len());
    logits[end..].fill(NO);
    if logits.iter().all(|x| *x == NO) {
        logits[END as usize] = 0.0;
    }
}

/// Whether the end of `said` says the same thing over and over, which Whisper
/// does with music and noise.
fn repeats(said: &[i64]) -> bool {
    let words: Vec<i64> = said.iter().copied().filter(|t| *t < TIME).collect();
    (1..=12).any(|n| {
        let times = if n < 4 { 8 } else { 4 };
        words.len() >= n * times && words[words.len() - n * times..].chunks(n).all(|c| c == &words[words.len() - n..])
    })
}

/// `vocab.json` as the bytes of each token. It writes bytes as letters, as
/// GPT-2 does.
fn read_vocab(json: &str) -> Result<Vec<Vec<u8>>, TtsError> {
    let ids: HashMap<String, usize> = serde_json::from_str(json).map_err(|e| TtsError::BadModel(format!("vocab.json: {e}")))?;
    let shown = |b: u8| matches!(b, b'!'..=b'~' | 0xa1..=0xac | 0xae..=0xff);
    let mut bytes: HashMap<char, u8> = HashMap::new();
    let mut other = 256;
    for b in 0..=255u8 {
        let c = if shown(b) {
            char::from(b)
        } else {
            other += 1;
            char::from_u32(other - 1).expect("a letter")
        };
        bytes.insert(c, b);
    }
    let mut out = vec![Vec::new(); END as usize];
    for (word, id) in ids {
        if let Some(slot) = out.get_mut(id) {
            *slot = word.chars().filter_map(|c| bytes.get(&c).copied()).collect();
        }
    }
    if out.iter().filter(|w| !w.is_empty()).count() < 50_000 {
        return Err(TtsError::BadModel("vocab.json isn't Whisper's".into()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(said: &[i64], length: u64, last: bool) -> (Vec<(String, u64, u64)>, u64) {
        let words = ["", " One", " two", ".", " Three"].map(|w| w.as_bytes().to_vec());
        let h = lines_of(&words, said, length, last, "en");
        (h.lines.into_iter().map(|l| (l.text, l.start_ms, l.end_ms)).collect(), h.until_ms)
    }

    fn at(ms: i64) -> i64 {
        TIME + ms / 20
    }

    #[test]
    fn marks_and_words_become_lines() {
        let said = [at(200), 1, 2, 3, at(1500), at(1800), 4, 3, at(2600)];
        let two = vec![("One two.".to_owned(), 200, 1500), ("Three.".to_owned(), 1800, 2600)];
        assert_eq!(heard(&said, 30_000, true), (two.clone(), 30_000));
        // One mark at the end: nothing more was said in this window.
        assert_eq!(heard(&said, 30_000, false), (two, 30_000));
    }

    #[test]
    fn a_line_cut_off_is_left_for_the_next_window() {
        let said = [at(0), 1, 2, 3, at(1500), at(1800), 4];
        assert_eq!(heard(&said, 30_000, false), (vec![("One two.".to_owned(), 0, 1500)], 1500));
        assert_eq!(heard(&said, 2_000, true).0[1], ("Three".to_owned(), 1800, 2000));
        // A line that fills the whole window can't wait.
        assert_eq!(heard(&[at(0), 1, 2], 30_000, false), (vec![("One two".to_owned(), 0, 30_000)], 30_000));
        assert_eq!(heard(&[], 30_000, false), (vec![], 30_000));
    }

    #[test]
    fn what_comes_next_keeps_whispers_rules() {
        let open = |said: &[i64]| {
            let mut l = vec![0.0f32; (TIME + TIMES) as usize];
            allow(&mut l, said, at(10_000));
            move |t: i64| l[t as usize] == 0.0
        };
        let ok = open(&[]);
        assert!(ok(at(0)) && ok(at(1000)) && !ok(at(1020)) && !ok(1000) && !ok(END));
        let ok = open(&[at(400)]);
        assert!(ok(1000) && !ok(at(400)) && !ok(at(500)) && !ok(END));
        let ok = open(&[at(400), 1000]);
        assert!(ok(1001) && !ok(at(400)) && ok(at(420)) && ok(END) && !ok(at(10_020)) && !ok(1) && !ok(START));
        let ok = open(&[at(400), 1000, at(600)]);
        assert!(!ok(1001) && ok(at(600)) && !ok(at(580)) && ok(END));
    }

    #[test]
    fn languages_go_by_their_main_part() {
        assert_eq!([listens_to("en"), listens_to("pt-BR"), listens_to("zh-Hans"), listens_to("nb-NO"), listens_to("xx")], [Some("en"), Some("pt"), Some("zh"), Some("no"), None]);
        assert_eq!(LANGUAGES.split(' ').count() as i64, TRANSCRIBE - 1 - START - 1);
    }

    #[test]
    fn saying_it_again_and_again_is_noticed() {
        assert!(repeats(&[5, 6, 7, 8].repeat(4)));
        assert!(!repeats(&[5, 6, 7, 8].repeat(3)));
        assert!(repeats(&[9; 8]) && !repeats(&[9; 7]));
    }
}
