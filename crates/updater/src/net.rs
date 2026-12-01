//! The two kinds of request the updater makes: GET of the manifest (and its
//! signature) and GET of the update file. Both from this project's GitHub
//! releases, over https, following only redirects to GitHub's own hosts.

use std::io::Read;
use std::time::Duration;

use crate::host;

/// GET `url` (a release URL), at most `limit` bytes.
pub fn get(url: &str, limit: usize, timeout: Duration) -> Result<Vec<u8>, String> {
    if !host::is_release_url(url) {
        return Err("refusing to download from outside this project's GitHub releases".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .user_agent("SCORMCraft-updater")
        .build()
        .into();
    let mut url = url.to_owned();
    for _ in 0..6 {
        let mut resp = agent.get(&url).call().map_err(|e| format!("couldn't reach GitHub: {e}"))?;
        let status = resp.status().as_u16();
        if (301..=308).contains(&status) && status != 304 {
            let next = resp.headers().get("location").and_then(|v| v.to_str().ok()).ok_or("a redirect without a location")?.to_owned();
            if !host::is_allowed_redirect(&next) {
                return Err("refusing a redirect away from GitHub".into());
            }
            url = next;
            continue;
        }
        if status != 200 {
            return Err(format!("GitHub answered {status}"));
        }
        return read_capped(resp.body_mut().as_reader(), limit);
    }
    Err("too many redirects".into())
}

/// Read at most `limit` bytes. The buffer is sized once for the most that can
/// arrive (the signed manifest names the exact size), so it never doubles
/// while it grows; more than `limit` bytes is an error.
fn read_capped(reader: impl Read, limit: usize) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    body.try_reserve_exact(limit.saturating_add(1)).map_err(|_| "not enough memory for the download".to_string())?;
    reader.take(limit as u64 + 1).read_to_end(&mut body).map_err(|e| format!("the download broke off: {e}"))?;
    if body.len() > limit {
        return Err("the download is larger than expected".into());
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_read_is_capped_at_the_limit() {
        assert_eq!(read_capped(&b"12345"[..], 5).unwrap(), b"12345");
        assert!(read_capped(&b"123456"[..], 5).unwrap_err().contains("larger"));
        assert_eq!(read_capped(&b""[..], 5).unwrap(), b"");
    }

    #[test]
    fn nothing_outside_the_releases_is_fetched() {
        for url in ["https://example.com/latest.json", "http://github.com/jasonsutter87/scormcraft/releases/latest/download/latest.json", "file:///etc/passwd"] {
            let e = get(url, 10, Duration::from_secs(1)).unwrap_err();
            assert!(e.contains("refusing"), "{url}: {e}");
        }
    }
}

#[cfg(test)]
mod live {
    use super::*;

    /// Needs the internet: `cargo test -p scormcraft-updater -- --ignored`. Proves TLS and the
    /// redirect handling work against GitHub (a repository with no release answers 404, one with a
    /// release serves the file after a redirect to GitHub's asset host).
    #[test]
    #[ignore]
    fn github_answers_over_tls() {
        match get(crate::MANIFEST_URL, crate::manifest::MAX_MANIFEST_BYTES, Duration::from_secs(30)) {
            Ok(body) => assert!(crate::manifest::Manifest::parse(&body).is_ok()),
            Err(e) => assert!(e.contains("GitHub answered 404"), "{e}"),
        }
    }
}
