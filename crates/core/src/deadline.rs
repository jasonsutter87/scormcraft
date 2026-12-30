//! A time limit for work that can't be stopped from outside, such as an
//! import on a thread of its own. The work asks now and then whether its time
//! is up ([`check`]), and if so it ends there. Without a limit, as in the
//! browser and at the command line, asking does nothing.

use std::cell::Cell;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::time::{Duration, Instant};

/// How many times to be asked before looking at the clock.
const EVERY: u32 = 64;

thread_local! {
    static UNTIL: Cell<Option<Instant>> = const { Cell::new(None) };
    static ASKED: Cell<u32> = const { Cell::new(0) };
}

/// The work took longer than it may.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooSlow;

/// Do `work` on this thread, for at most about `limit`.
pub fn within<T>(limit: Duration, work: impl FnOnce() -> T) -> Result<T, TooSlow> {
    let before = UNTIL.replace(Instant::now().checked_add(limit));
    // What the work has made is dropped with it, so nothing half done is seen.
    let done = catch_unwind(AssertUnwindSafe(work));
    UNTIL.set(before);
    done.map_err(|why| if why.is::<TooSlow>() { TooSlow } else { resume_unwind(why) })
}

/// End the work here if its time is up. Cheap enough for the innermost loops.
#[inline]
pub fn check() {
    if let Some(until) = UNTIL.get() {
        look(until);
    }
}

/// Like [`check`], looking at the clock every time: for steps that each take
/// long enough that dozens of them would run well past the limit.
pub fn check_now() {
    if let Some(until) = UNTIL.get() {
        stop_after(until);
    }
}

fn look(until: Instant) {
    let n = ASKED.get().wrapping_add(1);
    ASKED.set(n);
    if n.is_multiple_of(EVERY) {
        stop_after(until);
    }
}

fn stop_after(until: Instant) {
    if Instant::now() >= until && !std::thread::panicking() {
        UNTIL.set(None);
        // Not a panic to report: `within` is waiting for it.
        resume_unwind(Box::new(TooSlow));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_ends_when_its_time_is_up() {
        let started = Instant::now();
        let endless = || -> () {
            loop {
                check();
            }
        };
        assert_eq!(within(Duration::from_millis(20), endless), Err(TooSlow));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(within(Duration::ZERO, check_now), Err(TooSlow), "at the first asking");
        // The next work has time of its own, and work without a limit goes on.
        assert_eq!(within(Duration::from_secs(60), || (0..1_000).inspect(|_| check()).count()), Ok(1_000));
        (0..1_000).for_each(|_| check());
    }

    #[test]
    fn another_panic_stays_one() {
        let why = catch_unwind(|| within(Duration::from_secs(60), || resume_unwind(Box::new("a mistake")))).unwrap_err();
        assert_eq!(why.downcast_ref::<&str>(), Some(&"a mistake"));
    }
}
