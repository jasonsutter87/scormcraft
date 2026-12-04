//! A shared limit on large parsing and validation work.
//!
//! Such work runs on the blocking pool, which allows hundreds of threads. A
//! parsed course is many times the size of its JSON, so the number running at
//! once, not the number of requests, decides how much memory they hold. Jobs
//! beyond the limit wait their turn.

use std::sync::LazyLock;

use tokio::sync::Semaphore;

/// Jobs that may run at once: one per core, between 2 and 8.
fn permits() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(2, 8)
}

static SLOTS: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(permits()));

/// Run `work` on the blocking pool once one of the shared slots is free. The
/// slot is held until `work` returns, even if the caller stops waiting.
pub async fn cpu<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, tokio::task::JoinError> {
    let permit = SLOTS.acquire().await.expect("the semaphore is never closed");
    // A static semaphore's permit borrows it for good, so it can move into the job.
    tokio::task::spawn_blocking(move || {
        let _held = permit;
        work()
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn no_more_jobs_run_at_once_than_there_are_slots() {
        let running = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let mut tasks = Vec::new();
        for _ in 0..(permits() * 4) {
            let (running, peak) = (running.clone(), peak.clone());
            tasks.push(tokio::spawn(cpu(move || {
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(20));
                running.fetch_sub(1, Ordering::SeqCst);
            })));
        }
        for t in tasks {
            t.await.unwrap().unwrap();
        }
        assert!(peak.load(Ordering::SeqCst) <= permits());
        assert!(peak.load(Ordering::SeqCst) >= 2);
    }
}
