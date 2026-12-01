//! Which saved revisions of a course are kept.
//!
//! Every save is a revision. Keeping all of them grows without bound (a
//! large course adds megabytes per save), so older ones are pruned: the
//! newest `keep_last`, plus the last save of each day for `daily_days`
//! days, plus any revision that is labelled or that a review link or
//! comment points at. The current revision is never removed.

use scormcraft_core::Timestamp;

/// How many saves are kept, and for how long one a day is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionPolicy {
    /// The newest saves of each course that are always kept. 0 turns pruning
    /// off: every revision is kept.
    pub keep_last: usize,
    /// Beyond those, the last save of each day is kept for this many days.
    pub daily_days: i64,
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self { keep_last: 100, daily_days: 90 }
    }
}

impl RetentionPolicy {
    /// The default, with `SCORMCRAFT_REVISIONS_KEEP` (saves kept per course;
    /// 0 keeps everything) and `SCORMCRAFT_REVISIONS_DAILY_DAYS` (days one
    /// save a day is kept) applied. An unreadable value is an error.
    pub fn from_env() -> Result<Self, String> {
        let mut p = Self::default();
        if let Ok(v) = std::env::var("SCORMCRAFT_REVISIONS_KEEP") {
            p.keep_last = v.trim().parse().map_err(|e| format!("SCORMCRAFT_REVISIONS_KEEP: {e}"))?;
        }
        if let Ok(v) = std::env::var("SCORMCRAFT_REVISIONS_DAILY_DAYS") {
            p.daily_days = v.trim().parse().map_err(|e| format!("SCORMCRAFT_REVISIONS_DAILY_DAYS: {e}"))?;
        }
        Ok(p)
    }

    pub fn prunes(&self) -> bool {
        self.keep_last > 0
    }

    /// The revisions of one course to remove.
    pub fn prunable(&self, revisions: &[RevisionMeta], now: Timestamp) -> Vec<u64> {
        if !self.prunes() {
            return Vec::new();
        }
        let mut newest_first: Vec<&RevisionMeta> = revisions.iter().collect();
        newest_first.sort_by_key(|r| std::cmp::Reverse(r.revision));
        let cutoff = now - chrono::Duration::days(self.daily_days.max(0));
        let mut days = std::collections::HashSet::new();
        let mut out = Vec::new();
        for (i, r) in newest_first.iter().enumerate() {
            // Newest first, so the first save seen on a day is that day's last.
            let day_kept = r.saved_at >= cutoff && days.insert(r.saved_at.date_naive());
            if i >= self.keep_last && !r.protected && !day_kept {
                out.push(r.revision);
            }
        }
        out
    }
}

/// What pruning needs to know about one saved revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RevisionMeta {
    pub revision: u64,
    pub saved_at: Timestamp,
    /// Labelled, or named by a review link or comment: never pruned.
    pub protected: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone, Utc};

    fn at(day: i64, hour: i64) -> Timestamp {
        Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap() + Duration::days(day) + Duration::hours(hour)
    }

    #[test]
    fn keeps_last_n_one_a_day_and_protected() {
        let p = RetentionPolicy { keep_last: 3, daily_days: 3 };
        let now = at(100, 12);
        // Revision 1..=4: ancient (day 0); the first is protected.
        // 5, 6: day 95, hours 1 and 2; 7, 8: day 99; 9, 10, 11: today.
        let mut revs = vec![];
        for (n, day, hour, protected) in [
            (1, 0, 0, true), (2, 0, 1, false), (3, 0, 2, false), (4, 0, 3, false),
            (5, 95, 1, false), (6, 95, 2, false), (7, 99, 1, false), (8, 99, 2, false),
            (9, 100, 1, false), (10, 100, 2, false), (11, 100, 3, false),
        ] {
            revs.push(RevisionMeta { revision: n, saved_at: at(day, hour), protected });
        }
        let mut gone = p.prunable(&revs, now);
        gone.sort();
        // Kept: 9, 10, 11 (last 3); 11 is also today's; 8 (last of day 99); 1
        // (protected). Day 95 is beyond 3 days, so 5 and 6 go, with the
        // ancient unprotected ones and 7 (not the last of its day).
        assert_eq!(gone, vec![2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn zero_keeps_everything_and_the_newest_always_stays() {
        let revs: Vec<_> = (1..=500).map(|n| RevisionMeta { revision: n, saved_at: at(0, 0), protected: false }).collect();
        assert!(RetentionPolicy { keep_last: 0, daily_days: 90 }.prunable(&revs, at(1000, 0)).is_empty());
        let gone = RetentionPolicy { keep_last: 1, daily_days: 0 }.prunable(&revs, at(1000, 0));
        assert_eq!(gone.len(), 499);
        assert!(!gone.contains(&500));
    }

    #[test]
    fn the_defaults_are_100_and_90_days() {
        let p = RetentionPolicy::default();
        assert_eq!((p.keep_last, p.daily_days), (100, 90));
        let revs: Vec<_> = (1..=150).map(|n| RevisionMeta { revision: n, saved_at: at(0, 0), protected: false }).collect();
        // All within one old day: the last 100 stay, the rest go (the day is long past).
        assert_eq!(p.prunable(&revs, at(500, 0)).len(), 50);
        // Within the 90 days, the day's last save is already among the 100.
        assert_eq!(p.prunable(&revs, at(1, 0)).len(), 50);
    }
}
