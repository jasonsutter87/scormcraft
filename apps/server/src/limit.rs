//! Throttles for the endpoints an anonymous or low-privilege caller can use
//! to burn CPU or guess passwords: per-key token buckets, and a cap on how
//! many Argon2 hashes run at once.
//!
//! Buckets live in memory, so limits are per server process. That is enough
//! for one instance; several instances behind a balancer each allow the
//! full rate.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;

use crate::error::{ApiError, ApiResult};
use crate::AppState;

/// `burst` requests at once, refilled evenly over `per`: `burst: 10, per:
/// 15 min` allows ten at once, then one every 90 seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rate {
    pub burst: u32,
    pub per: Duration,
}

impl Rate {
    pub const fn new(burst: u32, per: Duration) -> Self {
        Self { burst, per }
    }

    fn seconds_per_token(&self) -> f64 {
        self.per.as_secs_f64() / f64::from(self.burst.max(1))
    }
}

/// How hard each throttled endpoint may be hit.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Login attempts from one client address.
    pub login_per_ip: Rate,
    /// Failed logins for one email, from anywhere. Successful logins don't
    /// count.
    pub login_per_account: Rate,
    pub signup_per_ip: Rate,
    pub signup_per_email: Rate,
    /// `/validate` calls by one user.
    pub validate_per_user: Rate,
    /// Password hashes computed at once. More wait up to `hash_wait`, then
    /// get `429`.
    pub concurrent_hashes: usize,
    pub hash_wait: Duration,
}

const MINUTE: Duration = Duration::from_secs(60);

impl Default for Limits {
    fn default() -> Self {
        Self {
            login_per_ip: Rate::new(20, MINUTE),
            login_per_account: Rate::new(10, 15 * MINUTE),
            signup_per_ip: Rate::new(10, 60 * MINUTE),
            signup_per_email: Rate::new(5, 60 * MINUTE),
            validate_per_user: Rate::new(30, MINUTE),
            concurrent_hashes: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4),
            hash_wait: Duration::from_secs(5),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    tokens: f64,
    at: Instant,
}

/// Token buckets for one rate, keyed by caller (an address, an email, a user id).
#[derive(Debug)]
pub struct Limiter {
    rate: Rate,
    buckets: Mutex<HashMap<String, Bucket>>,
}

/// Above this many keys, buckets that have refilled completely are dropped
/// (they are indistinguishable from a new one).
const PRUNE_AT: usize = 10_000;

impl Limiter {
    pub fn new(rate: Rate) -> Self {
        Self { rate, buckets: Mutex::new(HashMap::new()) }
    }

    fn refill(&self, b: &mut Bucket, now: Instant) {
        let earned = now.saturating_duration_since(b.at).as_secs_f64() / self.rate.seconds_per_token();
        b.tokens = (b.tokens + earned).min(f64::from(self.rate.burst));
        b.at = now;
    }

    /// Spend one request for `key`, or say how long to wait.
    pub fn take(&self, key: &str) -> ApiResult<()> {
        self.take_at(key, Instant::now()).map_err(|retry_after| ApiError::RateLimited { retry_after })
    }

    /// `Err` is the whole seconds until a request would be allowed.
    fn take_at(&self, key: &str, now: Instant) -> Result<(), u64> {
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= PRUNE_AT {
            let full = f64::from(self.rate.burst);
            map.retain(|_, b| {
                let mut b = *b;
                self.refill(&mut b, now);
                b.tokens < full
            });
        }
        let b = map.entry(key.to_owned()).or_insert(Bucket { tokens: f64::from(self.rate.burst), at: now });
        self.refill(b, now);
        if b.tokens >= 1.0 {
            b.tokens -= 1.0;
            Ok(())
        } else {
            let wait = (1.0 - b.tokens) * self.rate.seconds_per_token();
            Err((wait.ceil() as u64).max(1))
        }
    }

    /// Return a request spent by [`take`](Self::take), for one that turned
    /// out not to count (a successful login).
    pub fn give_back(&self, key: &str) {
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(b) = map.get_mut(key) {
            b.tokens = (b.tokens + 1.0).min(f64::from(self.rate.burst));
        }
    }
}

/// Every limiter the server uses, built from [`Limits`].
#[derive(Debug)]
pub struct Limiters {
    pub login_ip: Limiter,
    pub login_account: Limiter,
    pub signup_ip: Limiter,
    pub signup_email: Limiter,
    pub validate: Limiter,
    hashing: std::sync::Arc<tokio::sync::Semaphore>,
    hash_wait: Duration,
}

impl Limiters {
    pub fn new(l: &Limits) -> Self {
        Self {
            login_ip: Limiter::new(l.login_per_ip),
            login_account: Limiter::new(l.login_per_account),
            signup_ip: Limiter::new(l.signup_per_ip),
            signup_email: Limiter::new(l.signup_per_email),
            validate: Limiter::new(l.validate_per_user),
            hashing: std::sync::Arc::new(tokio::sync::Semaphore::new(l.concurrent_hashes)),
            hash_wait: l.hash_wait,
        }
    }

    /// Run password hashing or verification on the blocking pool, at most
    /// `concurrent_hashes` at a time. A caller that can't get a slot within
    /// `hash_wait` gets `429` instead of queueing without bound.
    pub async fn hash<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static) -> ApiResult<T> {
        let permit = tokio::time::timeout(self.hash_wait, self.hashing.clone().acquire_owned())
            .await
            .map_err(|_| ApiError::RateLimited { retry_after: 1 })?
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work()
        })
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))
    }
}

/// The caller's address as a rate-limit key. IPv6 clients are grouped by
/// /64, the block one subscriber usually gets, so rotating addresses inside
/// it doesn't reset the limit. With `Config::trust_proxy` the last
/// `X-Forwarded-For` entry (the address the proxy saw) is used instead of
/// the socket's peer.
pub struct ClientIp(pub String);

fn ip_key(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => {
                let s = v6.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
        },
    }
}

impl FromRequestParts<AppState> for ClientIp {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let forwarded = state
            .config
            .trust_proxy
            .then(|| parts.headers.get("x-forwarded-for")?.to_str().ok()?.rsplit(',').next()?.trim().parse::<IpAddr>().ok())
            .flatten();
        let peer = parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip());
        // Without either (tests driving the router directly), every caller
        // shares one bucket.
        Ok(ClientIp(forwarded.or(peer).map(ip_key).unwrap_or_else(|| "unknown".into())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_allow_a_burst_then_refill_evenly() {
        let l = Limiter::new(Rate::new(3, Duration::from_secs(30)));
        let t0 = Instant::now();
        for _ in 0..3 {
            assert_eq!(l.take_at("a", t0), Ok(()));
        }
        // One token every 10 s.
        assert_eq!(l.take_at("a", t0), Err(10));
        assert_eq!(l.take_at("a", t0 + Duration::from_secs(4)), Err(6));
        assert_eq!(l.take_at("a", t0 + Duration::from_secs(10)), Ok(()));
        assert_eq!(l.take_at("a", t0 + Duration::from_secs(10)), Err(10));
        // Keys are independent.
        assert_eq!(l.take_at("b", t0), Ok(()));
        // Never more than the burst, however long the wait.
        let later = t0 + Duration::from_secs(3600);
        for _ in 0..3 {
            assert_eq!(l.take_at("a", later), Ok(()));
        }
        assert!(l.take_at("a", later).is_err());
    }

    #[test]
    fn give_back_refunds_one() {
        let l = Limiter::new(Rate::new(1, Duration::from_secs(60)));
        let t0 = Instant::now();
        assert_eq!(l.take_at("a", t0), Ok(()));
        assert!(l.take_at("a", t0).is_err());
        l.give_back("a");
        assert_eq!(l.take_at("a", t0), Ok(()));
    }

    #[test]
    fn full_buckets_are_pruned() {
        let l = Limiter::new(Rate::new(2, Duration::from_secs(2)));
        let t0 = Instant::now();
        for i in 0..PRUNE_AT {
            l.take_at(&i.to_string(), t0).unwrap();
        }
        // Long after, every bucket is full again and the next insert drops them.
        l.take_at("new", t0 + Duration::from_secs(60)).unwrap();
        assert_eq!(l.buckets.lock().unwrap().len(), 1);
    }

    #[test]
    fn ipv6_clients_share_their_64() {
        let a: IpAddr = "2001:db8:1:2:aaaa::1".parse().unwrap();
        let b: IpAddr = "2001:db8:1:2:bbbb::2".parse().unwrap();
        assert_eq!(ip_key(a), ip_key(b));
        assert_eq!(ip_key("::ffff:10.0.0.1".parse().unwrap()), "10.0.0.1");
        assert_eq!(ip_key("10.0.0.1".parse().unwrap()), "10.0.0.1");
    }
}
