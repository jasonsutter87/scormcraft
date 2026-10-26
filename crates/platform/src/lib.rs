//! What the studio and player need from the platform they run on: the
//! browser (WebAssembly) or the Mac app (native, in a system web view).
//!
//! Time and timers are here. The page itself is reached the same way on
//! both through [`eval`]: a script run in the web view, whose answer comes
//! back as JSON.

use std::future::Future;

/// Wait `ms` milliseconds.
pub async fn sleep(ms: u32) {
    #[cfg(target_arch = "wasm32")]
    gloo_timers::future::TimeoutFuture::new(ms).await;
    #[cfg(not(target_arch = "wasm32"))]
    tokio::time::sleep(std::time::Duration::from_millis(ms.into())).await;
}

/// Run `f` after `ms` milliseconds, outside any component (as a browser
/// timer would).
pub fn after(ms: u32, f: impl FnOnce() + 'static) {
    dioxus::core::spawn_forever(async move {
        sleep(ms).await;
        f();
    });
}

/// Milliseconds on a monotonic clock, for measuring intervals.
pub fn now_ms() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window().and_then(|w| w.performance()).map(|p| p.now()).unwrap_or(0.0)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::OnceLock;
        static START: OnceLock<std::time::Instant> = OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
    }
}

/// Milliseconds since the Unix epoch.
pub fn epoch_ms() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::js_sys::Date::now()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
    }
}

/// A random number in `[0, 1)`, not for secrets.
pub fn random() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::js_sys::Math::random()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        (h.finish() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Run `script` in the page and decode what it returns (`return …;`).
/// `None` when it fails or returns something else.
pub async fn eval<T: serde::de::DeserializeOwned>(script: &str) -> Option<T> {
    let value = dioxus::document::eval(script).await.ok()?;
    serde_json::from_value(value).ok()
}

/// Run `script` in the page, not waiting for it.
pub fn run(script: &str) {
    let _ = dioxus::document::eval(script);
}

/// `s` as a JavaScript string literal, for building scripts.
pub fn js_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

/// Spawn `f` on the component's task, as `wasm_bindgen_futures::spawn_local` would.
pub fn spawn(f: impl Future<Output = ()> + 'static) {
    dioxus::prelude::spawn(f);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks_and_randomness() {
        let a = now_ms();
        assert!(now_ms() >= a);
        assert!(epoch_ms() > 1.7e12);
        let r = random();
        assert!((0.0..1.0).contains(&r));
        assert_eq!(js_str("a\"b</script>"), "\"a\\\"b</script>\"");
    }
}
