//! The picture of a sound that Whisper listens to: how loud each of 80 pitch
//! bands is, 100 times a second, as OpenAI's own code makes it.

use std::f64::consts::PI;
use std::sync::OnceLock;

pub const RATE: usize = 16_000;
pub const BANDS: usize = 80;
/// Whisper always looks at 30 seconds.
pub const WINDOW: usize = 30 * RATE;
pub const FRAMES: usize = WINDOW / HOP;
const HOP: usize = 160;
const FFT: usize = 400;
const BINS: usize = FFT / 2 + 1;

struct Tables {
    hann: Vec<f32>,
    cos: Vec<f32>,
    sin: Vec<f32>,
    /// For each band, its first bin and how much each bin from there counts.
    bands: Vec<(usize, Vec<f32>)>,
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let turn = |i: usize| 2.0 * PI * i as f64 / FFT as f64;
        // Slaney's scale: even steps up to 1 kHz, then even ratios.
        let step = 200.0 / 3.0;
        let ratio = 6.4f64.ln() / 27.0;
        let to_mel = |hz: f64| if hz < 1000.0 { hz / step } else { 15.0 + (hz / 1000.0).ln() / ratio };
        let to_hz = |mel: f64| if mel < 15.0 { mel * step } else { 1000.0 * ((mel - 15.0) * ratio).exp() };
        let top = to_mel(RATE as f64 / 2.0);
        let edges: Vec<f64> = (0..BANDS + 2).map(|i| to_hz(top * i as f64 / (BANDS + 1) as f64)).collect();
        let bands = edges
            .windows(3)
            .map(|e| {
                let weight = |bin: usize| {
                    let hz = bin as f64 * RATE as f64 / FFT as f64;
                    ((hz - e[0]) / (e[1] - e[0])).min((e[2] - hz) / (e[2] - e[1])).max(0.0) * 2.0 / (e[2] - e[0])
                };
                let first = (0..BINS).find(|b| weight(*b) > 0.0).unwrap_or(0);
                (first, (first..BINS).map(weight).take_while(|w| *w > 0.0).map(|w| w as f32).collect())
            })
            .collect();
        Tables {
            hann: (0..FFT).map(|i| (0.5 - 0.5 * turn(i).cos()) as f32).collect(),
            cos: (0..FFT).map(|i| turn(i).cos() as f32).collect(),
            sin: (0..FFT).map(|i| turn(i).sin() as f32).collect(),
            bands,
        }
    })
}

/// The bands of up to 30 seconds of `pcm` at 16 kHz, band by band, with
/// silence after it.
pub fn log_mel(pcm: &[f32]) -> Vec<f32> {
    let t = tables();
    let half = FFT / 2;
    // As if the sound were mirrored before its start.
    let at = |i: isize| pcm.get(i.unsigned_abs()).copied().unwrap_or(0.0);
    let mut out = vec![-10.0f32; BANDS * FRAMES];
    let mut frame = [0.0f32; FFT];
    let mut power = [0.0f32; BINS];
    for f in 0..FRAMES.min((pcm.len() + half) / HOP + 1) {
        for (i, x) in frame.iter_mut().enumerate() {
            *x = at((f * HOP + i) as isize - half as isize) * t.hann[i];
        }
        for (bin, p) in power.iter_mut().enumerate() {
            let (mut re, mut im, mut k) = (0.0f32, 0.0f32, 0);
            for x in frame {
                re += x * t.cos[k];
                im += x * t.sin[k];
                k += bin;
                if k >= FFT {
                    k -= FFT;
                }
            }
            *p = re * re + im * im;
        }
        for (b, (first, weights)) in t.bands.iter().enumerate() {
            let sum: f32 = weights.iter().zip(&power[*first..]).map(|(w, p)| w * p).sum();
            out[b * FRAMES + f] = sum.max(1e-10).log10();
        }
    }
    let loudest = out.iter().copied().fold(f32::MIN, f32::max);
    for x in &mut out {
        *x = (x.max(loudest - 8.0) + 4.0) / 4.0;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_is_loudest_in_its_own_band() {
        let tone = |hz: f32| (0..RATE).map(|i| (i as f32 / RATE as f32 * hz * 2.0 * std::f32::consts::PI).sin() * 0.5).collect::<Vec<_>>();
        let band = |hz: f32| {
            let mel = log_mel(&tone(hz));
            assert_eq!(mel.len(), BANDS * FRAMES);
            (0..BANDS).max_by(|a, b| mel[a * FRAMES + 50].total_cmp(&mel[b * FRAMES + 50])).unwrap()
        };
        let (low, mid, high) = (band(200.0), band(1000.0), band(4000.0));
        assert!(low < mid && mid < high, "{low} {mid} {high}");
        // 1 kHz is mel 15 of 45.2, a third of the way up.
        assert!((25..=28).contains(&mid), "{mid}");
    }

    #[test]
    fn silence_and_nothing_are_fine() {
        assert!(log_mel(&[]).iter().all(|x| x.is_finite()));
        assert!(log_mel(&[0.0; 500]).iter().all(|x| *x == -1.5));
    }
}
