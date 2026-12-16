//! The video guard: Next and the LMS's completed status wait until each
//! video has been on screen for its own length, counted on the clock from
//! the moment it first appeared with a known length. A video whose length
//! hasn't arrived holds for as long as it is loading, until it fails. Fullscreen, speed,
//! seeking and pausing don't change it.
//!
//! No DOM here: callers pass the clock in (ms) and the video's length (s).

use std::collections::{BTreeMap, BTreeSet};

use scormcraft_core::schema::VideoGuard;
use scormcraft_core::Id;

/// How long after a slide appears (or a saved one is resumed) the page may
/// take to first report its videos, while they still count as pending.
pub const LENGTH_GRACE_MS: f64 = 3_000.0;

/// Whether the guard applies, given the course setting and the device.
pub fn active(mode: VideoGuard, mobile: bool) -> bool {
    match mode {
        VideoGuard::Off => false,
        VideoGuard::Mobile => mobile,
        VideoGuard::Always => true,
    }
}

/// Phones and tablets, from the user agent. `touch_points` catches iPadOS,
/// which reports a Mac.
pub fn is_mobile_agent(user_agent: &str, touch_points: u32) -> bool {
    let ua = user_agent.to_ascii_lowercase();
    ["android", "webos", "iphone", "ipad", "ipod", "blackberry", "iemobile", "opera mini"].iter().any(|k| ua.contains(k))
        || (ua.contains("macintosh") && touch_points > 1)
}

/// Seconds-resolution `m:ss`, rounded up so it never shows 0:00 while waiting.
pub fn clock(remaining_ms: f64) -> String {
    let s = (remaining_ms.max(0.0) / 1000.0).ceil() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// When a video's timer ends: `(started, length)`, all in ms.
fn remaining(start_ms: f64, duration_ms: f64, now_ms: f64) -> f64 {
    (duration_ms - (now_ms - start_ms)).max(0.0)
}

/// What the learner is waiting for: when they can really go on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wait {
    /// Ms until the last running timer ends (0 when only lengths are awaited).
    pub remaining_ms: f64,
    /// Which video (1-based) of `total` that last timer belongs to.
    pub index: usize,
    /// Videos counted: timed ones and those whose length is still awaited.
    pub total: usize,
    /// A video's length isn't known yet, so the wait may be longer.
    pub loading: bool,
}

/// One timer per video block, started once.
#[derive(Debug, Clone, Default)]
pub struct Timers {
    started: BTreeMap<Id, (f64, f64)>,
    /// Reported on screen without a length: held for as long as it loads.
    pending: BTreeSet<Id>,
    /// Reported as unable to play (an error, no source): never held.
    broken: BTreeSet<Id>,
}

impl Timers {
    /// Start `id`'s timer at `now_ms` unless it has one. A video with no
    /// length yet is held as pending, however long its length takes.
    pub fn start(&mut self, id: &Id, duration_sec: f64, now_ms: f64) {
        if duration_sec.is_finite() && duration_sec > 0.0 {
            self.started.entry(id.clone()).or_insert((now_ms, duration_sec * 1000.0));
        } else if !self.has(id) {
            self.pending.insert(id.clone());
        }
    }

    /// `id` can't play: it stops holding the learner.
    pub fn mark_broken(&mut self, id: &Id) {
        self.broken.insert(id.clone());
    }

    pub fn has(&self, id: &Id) -> bool {
        self.started.contains_key(id)
    }

    pub fn is_pending(&self, id: &Id) -> bool {
        self.pending.contains(id)
    }

    pub fn is_broken(&self, id: &Id) -> bool {
        self.broken.contains(id)
    }

    /// Ms left on `id`'s timer; 0 when it has run out or never started.
    pub fn remaining_ms(&self, id: &Id, now_ms: f64) -> f64 {
        self.started.get(id).map_or(0.0, |&(start, len)| remaining(start, len, now_ms))
    }

    /// What `ids` still hold back: the longest running timer, and videos
    /// whose length is awaited (pending ones without end, unreported ones
    /// while `grace` lasts). None once nothing holds.
    pub fn wait<'a>(&self, ids: impl Iterator<Item = &'a Id>, now_ms: f64, grace: bool) -> Option<Wait> {
        let (mut total, mut loading, mut last) = (0, false, None::<(usize, f64)>);
        for id in ids {
            if self.has(id) {
                total += 1;
                let left = self.remaining_ms(id, now_ms);
                if left > 0.0 && last.is_none_or(|(_, most)| left > most) {
                    last = Some((total, left));
                }
            } else if !self.is_broken(id) && (grace || self.is_pending(id)) {
                total += 1;
                loading = true;
            }
        }
        (last.is_some() || loading).then(|| {
            let (index, remaining_ms) = last.unwrap_or((total, 0.0));
            Wait { remaining_ms, index, total, loading }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> Id {
        Id::try_from(format!("00000000-0000-4000-8000-0000000000{n:02}")).unwrap()
    }

    #[test]
    fn the_timer_runs_on_the_clock_whatever_the_learner_does() {
        let mut t = Timers::default();
        t.start(&id(1), 240.0, 10_000.0);
        assert_eq!(t.remaining_ms(&id(1), 10_000.0), 240_000.0);
        // A video watched at 2x ends at 120 s; the timer still has 120 s.
        assert_eq!(t.remaining_ms(&id(1), 130_000.0), 120_000.0);
        assert_eq!(clock(t.remaining_ms(&id(1), 155_000.0)), "1:35");
        assert_eq!(t.remaining_ms(&id(1), 250_000.0), 0.0);
        assert_eq!(t.remaining_ms(&id(1), 9_999_999.0), 0.0);
    }

    #[test]
    fn it_starts_once_and_a_missing_length_is_pending() {
        let mut t = Timers::default();
        t.start(&id(1), 0.0, 0.0);
        t.start(&id(2), f64::NAN, 0.0);
        assert!(!t.has(&id(1)) && t.is_pending(&id(1)) && t.is_pending(&id(2)));
        assert_eq!(t.remaining_ms(&id(1), 5.0), 0.0, "no timer, nothing running");
        t.start(&id(1), 10.0, 1_000.0);
        t.start(&id(1), 99.0, 5_000.0);
        t.start(&id(1), 0.0, 6_000.0);
        assert_eq!(t.remaining_ms(&id(1), 6_000.0), 5_000.0);
    }

    #[test]
    fn the_total_wait_is_the_longest_running_timer() {
        let mut t = Timers::default();
        let (a, b, c) = (id(1), id(2), id(3));
        t.start(&a, 10.0, 0.0);
        t.start(&b, 60.0, 0.0);
        let ids = [a.clone(), b.clone(), c.clone()];
        let w = t.wait(ids.iter(), 4_000.0, false).unwrap();
        assert_eq!((w.index, w.total, w.remaining_ms, w.loading), (2, 2, 56_000.0, false));
        let w = t.wait(ids.iter(), 20_000.0, false).unwrap();
        assert_eq!((w.index, w.total, w.remaining_ms), (2, 2, 40_000.0));
        assert_eq!(t.wait(ids.iter(), 60_000.0, false), None);
    }

    #[test]
    fn a_video_whose_length_is_awaited_holds_until_it_is_known_or_broken() {
        let mut t = Timers::default();
        let (a, b) = (id(1), id(2));
        let ids = [a.clone(), b.clone()];
        // Not reported yet: only the grace holds it.
        assert_eq!(t.wait(ids.iter(), 0.0, false), None);
        let w = t.wait(ids.iter(), 0.0, true).unwrap();
        assert_eq!((w.total, w.loading, w.remaining_ms), (2, true, 0.0));
        // Reported without a length: held with no limit of time.
        t.start(&a, 0.0, 0.0);
        assert!(t.wait(ids.iter(), 9_999_999.0, false).is_some_and(|w| w.loading && w.total == 1));
        t.mark_broken(&a);
        assert_eq!(t.wait(ids.iter(), 9_999_999.0, true).map(|w| w.total), Some(1), "only b is left to grace");
        t.mark_broken(&b);
        assert_eq!(t.wait(ids.iter(), 0.0, true), None);
    }

    #[test]
    fn the_guard_follows_the_setting_and_the_device() {
        assert!(!active(VideoGuard::Off, true));
        assert!(active(VideoGuard::Mobile, true));
        assert!(!active(VideoGuard::Mobile, false));
        assert!(active(VideoGuard::Always, false));
        assert!(is_mobile_agent("Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X)", 5));
        assert!(is_mobile_agent("Mozilla/5.0 (Linux; Android 14)", 5));
        assert!(is_mobile_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", 5), "iPadOS");
        assert!(!is_mobile_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", 0));
        assert!(!is_mobile_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64)", 0));
    }

    #[test]
    fn the_clock_rounds_up() {
        assert_eq!(clock(59_001.0), "1:00");
        assert_eq!(clock(1.0), "0:01");
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(600_000.0), "10:00");
    }
}
