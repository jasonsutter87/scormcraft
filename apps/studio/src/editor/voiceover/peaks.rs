//! A recording reduced to how loud it is over time: what the waveform
//! draws, and where the pauses are.

/// Length of one level, in ms.
pub const BUCKET_MS: f64 = 10.0;

/// Quieter than this share of the loudest moment counts as a pause.
const QUIET_SHARE: f32 = 0.1;

/// Never treat sound above this level as a pause, however loud the rest is.
const QUIET_FLOOR: f32 = 0.01;

#[derive(Debug, Clone, PartialEq)]
pub struct Peaks {
    /// The loudest sample in each bucket, 0 to 1.
    levels: Vec<f32>,
    bucket_ms: f64,
    loudest: f32,
}

impl Peaks {
    pub fn from_levels(levels: Vec<f32>, bucket_ms: f64) -> Self {
        let loudest = levels.iter().copied().fold(0.0, f32::max);
        Peaks { levels, bucket_ms, loudest }
    }

    /// From mono samples at `rate` per second.
    pub fn from_samples(samples: &[f32], rate: f32) -> Self {
        let per = ((rate as f64 * BUCKET_MS / 1000.0).round() as usize).max(1);
        let levels = samples.chunks(per).map(|c| c.iter().fold(0.0f32, |m, s| m.max(s.abs())).min(1.0)).collect();
        Peaks::from_levels(levels, BUCKET_MS)
    }

    pub fn duration_ms(&self) -> f64 {
        self.levels.len() as f64 * self.bucket_ms
    }

    fn quiet(&self) -> f32 {
        (self.loudest * QUIET_SHARE).max(QUIET_FLOOR)
    }

    /// From the first sound to the end of the last, in ms; `None` if the
    /// recording is silent.
    pub fn speech_span(&self) -> Option<(f64, f64)> {
        let q = self.quiet();
        let first = self.levels.iter().position(|l| *l >= q)?;
        let last = self.levels.iter().rposition(|l| *l >= q)?;
        Some((first as f64 * self.bucket_ms, (last + 1) as f64 * self.bucket_ms))
    }

    /// Stretches of quiet at least `min_ms` long, as `(start, end)` in ms.
    pub fn pauses(&self, min_ms: f64) -> Vec<(f64, f64)> {
        let q = self.quiet();
        let mut out = Vec::new();
        let mut from = None;
        for (i, l) in self.levels.iter().chain(std::iter::once(&f32::INFINITY)).enumerate() {
            match (from, *l < q) {
                (None, true) => from = Some(i),
                (Some(f), false) => {
                    let (a, b) = (f as f64 * self.bucket_ms, i as f64 * self.bucket_ms);
                    if b - a >= min_ms {
                        out.push((a, b));
                    }
                    from = None;
                }
                _ => {}
            }
        }
        out
    }

    /// Bar heights, 0 to 1 of the loudest moment, one every `step_px` at
    /// `px_per_ms`.
    pub fn bars(&self, px_per_ms: f64, step_px: f64) -> Vec<f32> {
        let per_bar = step_px / px_per_ms / self.bucket_ms;
        let count = (self.levels.len() as f64 / per_bar).ceil() as usize;
        let scale = 1.0 / self.loudest.max(1e-3);
        (0..count)
            .map(|i| {
                let a = (i as f64 * per_bar) as usize;
                let b = (((i + 1) as f64 * per_bar) as usize).clamp(a + 1, self.levels.len());
                self.levels[a.min(self.levels.len() - 1)..b].iter().copied().fold(0.0, f32::max) * scale
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_become_ten_millisecond_levels() {
        // 1 s at 1 kHz: quiet for the first half, then a full-scale tone.
        let samples: Vec<f32> = (0..1000).map(|i| if i < 500 { 0.0 } else if i % 2 == 0 { 1.0 } else { -1.0 }).collect();
        let p = Peaks::from_samples(&samples, 1000.0);
        assert_eq!(p.duration_ms(), 1000.0);
        assert_eq!(p.speech_span(), Some((500.0, 1000.0)));
        assert_eq!(p.pauses(100.0), [(0.0, 500.0)]);
        assert_eq!(p.pauses(600.0), []);
    }

    #[test]
    fn bars_scale_to_the_loudest_moment() {
        let p = Peaks::from_levels(vec![0.1, 0.2, 0.4, 0.0, 0.0, 0.2], 10.0);
        // 1 px per 10 ms, a bar every 2 px: two levels per bar.
        assert_eq!(p.bars(0.1, 2.0), [0.5, 1.0, 0.5]);
        // Zoomed far in, each level is drawn by several bars.
        assert_eq!(p.bars(1.0, 5.0).len(), 12);
        assert!(Peaks::from_levels(vec![0.0; 4], 10.0).speech_span().is_none());
    }
}
