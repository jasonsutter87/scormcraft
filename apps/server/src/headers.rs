//! Security headers on every response: no sniffing, no framing, a short
//! referrer, no browser features the studio doesn't use, a window and
//! resources other sites can't reach into, and a Content-Security-Policy.
//! API responses (JSON) get a policy that allows nothing and aren't cached;
//! the studio page gets one it can run under. Behind HTTPS (a `public_url`
//! that starts `https://`), browsers are told to use nothing else.
//!
//! The studio is a Dioxus WebAssembly app. Its policy allows:
//! - scripts from its own origin, WebAssembly compilation
//!   (`'wasm-unsafe-eval'`), and the inline scripts of its `index.html` by
//!   hash (read when the router is built; restart after rebuilding the
//!   studio). Not `'unsafe-eval'`: nothing in the studio calls
//!   `document::eval`, and nothing should.
//! - inline styles, which scormcraft-render emits for every block;
//! - images, audio, video and fonts from its own origin (the API's media
//!   routes) and from https, since a course may point at https media;
//! - frames for the two video providers scormcraft-render embeds, and for the
//!   page a course's JavaScript runs in. That page alone may be framed by the
//!   studio, and its own policy gives it an origin of its own.
//!
//! An `Embed` block's `srcdoc` frame inherits this policy, so embedded
//! scripts don't run in the studio; they run in a published player under
//! `scormcraft_render::components::EMBED_CSP`.

use axum::extract::Request;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, REFERRER_POLICY, STRICT_TRANSPORT_SECURITY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;
use sha2::{Digest, Sha256};

/// For the page a course's JavaScript runs in: whoever opens it, it has no
/// origin, no network and no way out.
pub const SCRIPT_CSP: &str = "sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval' blob:; worker-src blob:; base-uri 'none'; \
    form-action 'none'; frame-ancestors 'self'";

/// For JSON and errors: nothing may load, nothing may frame it.
pub const API_CSP: &str = "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";

/// Browser features: none, except fullscreen for the studio and the video
/// players it embeds, and copying (a reviewer's link).
pub const PERMISSIONS_POLICY: &str = "accelerometer=(), autoplay=(self \"https://www.youtube-nocookie.com\" \"https://player.vimeo.com\"), camera=(), display-capture=(), geolocation=(), \
    gyroscope=(), hid=(), magnetometer=(), microphone=(), midi=(), payment=(), publickey-credentials-get=(), serial=(), usb=(), \
    xr-spatial-tracking=(), clipboard-write=(self), \
    fullscreen=(self \"https://www.youtube-nocookie.com\" \"https://player.vimeo.com\"), picture-in-picture=(self \"https://www.youtube-nocookie.com\" \"https://player.vimeo.com\")";

/// The same for a course shared by link, whose page has an origin of its own.
pub const PLAY_PERMISSIONS: &str = "accelerometer=(), autoplay=*, camera=(), display-capture=(), geolocation=(), gyroscope=(), hid=(), magnetometer=(), \
    microphone=(), midi=(), payment=(), publickey-credentials-get=(), serial=(), usb=(), xr-spatial-tracking=(), fullscreen=*, picture-in-picture=*";

/// Two years, every subdomain. Not `preload`: that is a promise to the
/// browser vendors that is slow to take back, and is the operator's call.
pub const HSTS: &str = "max-age=63072000; includeSubDomains";

/// What the layer adds, fixed when the router is built.
#[derive(Clone)]
pub struct Policy {
    /// The studio page's CSP, when the server serves the studio.
    pub studio_csp: Option<HeaderValue>,
    /// Send `Strict-Transport-Security`: the server is reached over HTTPS.
    pub hsts: bool,
}

/// The studio's policy, allowing `index_html`'s inline scripts by hash.
pub fn studio_csp(index_html: &str) -> String {
    let hashes: String = inline_scripts(index_html).map(|s| format!(" 'sha256-{}'", base64(&Sha256::digest(s)))).collect();
    format!(
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'{hashes}; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data: blob: https:; media-src 'self' data: blob: https:; font-src 'self' data: https:; \
         connect-src 'self'; frame-src 'self' https://www.youtube-nocookie.com https://player.vimeo.com; \
         object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'"
    )
}

/// The bodies of `<script>` elements without a `src`, as a CSP hash covers
/// them: the exact text between the tags.
fn inline_scripts(html: &str) -> impl Iterator<Item = &str> {
    html.split("<script").skip(1).filter_map(|rest| {
        let (attrs, after) = rest.split_once('>')?;
        let (body, _) = after.split_once("</script>")?;
        (!attrs.contains("src=")).then_some(body)
    })
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The layer. A response that already set a policy (asset downloads set a
/// sandbox) or a cache rule (files are cached by ETag) keeps it.
pub async fn security_headers(policy: Policy, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let api = path.starts_with("/api/");
    let csp = match (!api && path != "/healthz", policy.studio_csp) {
        (true, Some(studio)) => studio,
        _ => HeaderValue::from_static(API_CSP),
    };
    // A course shared by link is meant for other sites' frames, and its page
    // counts as another site itself (see `publish`).
    // `/play/` with no token is the studio's, as any other address is.
    let shared = path.strip_prefix(scormcraft_api::PLAY_PATH).is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
        // An LMS opens these in a frame of its own.
        || path.starts_with(scormcraft_api::LTI_PATH);
    let scripts = path == scormcraft_api::SCRIPT_FRAME_PATH;
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    if !h.contains_key(CONTENT_SECURITY_POLICY) {
        h.insert(CONTENT_SECURITY_POLICY, csp);
    }
    // Courses, members and sessions stay out of shared and disk caches.
    if api && !h.contains_key(CACHE_CONTROL) {
        h.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    if policy.hsts {
        h.insert(STRICT_TRANSPORT_SECURITY, HeaderValue::from_static(HSTS));
    }
    h.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    if !shared {
        h.insert(X_FRAME_OPTIONS, HeaderValue::from_static(if scripts { "SAMEORIGIN" } else { "DENY" }));
    }
    h.insert(REFERRER_POLICY, HeaderValue::from_static("strict-origin-when-cross-origin"));
    h.insert("permissions-policy", HeaderValue::from_static(if shared { PLAY_PERMISSIONS } else { PERMISSIONS_POLICY }));
    // Pop-out panels are same-origin, so they keep their opener.
    // Browsers refuse a sandboxed page that asks for an opener policy.
    h.insert("cross-origin-opener-policy", HeaderValue::from_static(if shared { "unsafe-none" } else { "same-origin" }));
    h.insert("cross-origin-resource-policy", HeaderValue::from_static(if shared { "cross-origin" } else { "same-origin" }));
    h.insert("x-permitted-cross-domain-policies", HeaderValue::from_static("none"));
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard_alphabet() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0xfd]), "//79");
    }

    #[test]
    fn hashes_only_inline_scripts() {
        let html = "<script type=\"module\" src=\"/app.js\"></script><script>\n  window.x = 1;\n</script>";
        assert_eq!(inline_scripts(html).collect::<Vec<_>>(), ["\n  window.x = 1;\n"]);
        let csp = studio_csp(html);
        // `printf '\n  window.x = 1;\n' | openssl dgst -sha256 -binary | base64`
        assert!(csp.contains("script-src 'self' 'wasm-unsafe-eval' 'sha256-71QSeJao7s9f8QkiGAobKfw51kYcHKHfLxA3M+VbI04=';"), "{csp}");
        assert!(!csp.contains("'unsafe-eval'"), "{csp}");
    }
}
