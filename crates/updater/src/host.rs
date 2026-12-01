//! Where the updater may download from: this project's GitHub releases.

/// The only place an update file (or the manifest) may be named as coming from.
const RELEASES: &str = "https://github.com/jasonsutter87/scormcraft/releases/";

/// Hosts a redirect from a release URL may land on (GitHub serves the file
/// from its release-asset storage). Anything fetched is verified against the
/// signing key regardless; this keeps the app from talking to anyone else.
const REDIRECT_HOSTS: &[&str] = &["github.com", "objects.githubusercontent.com", "release-assets.githubusercontent.com"];

/// Where a redirect that stays on github.com may land (what a release URL redirects to).
const REDIRECT_PATH: &str = "/jasonsutter87/scormcraft/releases/download/";

/// A path segment: plain characters only (so no `%` escapes, no `.` or `..`).
fn plain_segment(seg: &str) -> bool {
    !matches!(seg, "" | "." | "..") && seg.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'~' | b'+'))
}

/// True for `https://github.com/jasonsutter87/scormcraft/releases/<path>`: the
/// exact scheme, host and repository, no user info or port, no query or
/// fragment, and a path of plain segments only (no empty or dot segments, no
/// percent-escapes, so nothing needs normalising to know where it points).
pub fn is_release_url(url: &str) -> bool {
    let Some(path) = url.strip_prefix(RELEASES) else { return false };
    url.len() < 2048 && path.split('/').all(plain_segment)
}

/// True when a redirect target is an https URL on a GitHub host: the exact
/// host, no user info or port. On github.com itself only this project's
/// release downloads (plain path segments); the asset hosts' signed addresses
/// may carry a query.
pub fn is_allowed_redirect(url: &str) -> bool {
    if url.len() >= 4096 || !url.bytes().all(|b| b.is_ascii_graphic() && b != b'\\') {
        return false;
    }
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let (authority, tail) = rest.split_once('/').map_or((rest, ""), |(a, t)| (a, t));
    if !REDIRECT_HOSTS.contains(&authority) {
        return false;
    }
    if authority != "github.com" {
        return true;
    }
    // On github.com: no query, no fragment, and a plain path under this project's downloads.
    let path = format!("/{tail}");
    path.strip_prefix(REDIRECT_PATH).is_some_and(|p| p.split('/').all(plain_segment))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_projects_release_urls() {
        assert!(is_release_url("https://github.com/jasonsutter87/scormcraft/releases/download/v0.1.1/SCORMCraft.app.tar.gz"));
        assert!(is_release_url("https://github.com/jasonsutter87/scormcraft/releases/latest/download/latest.json"));
        for bad in [
            "http://github.com/jasonsutter87/scormcraft/releases/download/v1/a",
            "https://github.com/someoneelse/scormcraft/releases/download/v1/a",
            "https://github.com.evil.example/jasonsutter87/scormcraft/releases/download/v1/a",
            "https://evil.example/jasonsutter87/scormcraft/releases/download/v1/a",
            "https://github.com/jasonsutter87/scormcraft-evil/releases/download/v1/a",
            "https://github.com/jasonsutter87/scormcraft/releases/../../../evil/x",
            "https://github.com/jasonsutter87/scormcraft/releases/%2e%2e/%2e%2e/evil/x",
            "https://github.com/jasonsutter87/scormcraft/releases/%2E%2e/x",
            "https://github.com/jasonsutter87/scormcraft/releases/download/v1/a%00",
            "https://github.com/jasonsutter87/scormcraft/releases/download/v1/a?x=//evil.example",
            "https://github.com/jasonsutter87/scormcraft/releases/download/v1/a#frag",
            "https://github.com/jasonsutter87/scormcraft/releases/download/./v1/a",
            "https://github.com/jasonsutter87/scormcraft/releases//download/v1/a",
            "https://github.com/jasonsutter87/scormcraft/releases/download/v1/",
            "https://github.com/jasonsutter87/scormcraft/releases/",
            "https://github.com/jasonsutter87/scormcraft/releases/download/v1/a&b",
            "https://github.com:443/jasonsutter87/scormcraft/releases/download/v1/a",
            "https://GITHUB.com/jasonsutter87/scormcraft/releases/download/v1/a",
            "HTTPS://github.com/jasonsutter87/scormcraft/releases/download/v1/a",
            "https://user:pw@github.com/jasonsutter87/scormcraft/releases/download/v1/a",
            "https://github.com/jasonsutter87/scormcraft/releases/download/v1/a b",
            "https://github.com/jasonsutter87/scormcraft/releases/download/v1/a\\b",
            "https://github.com@evil.example/jasonsutter87/scormcraft/releases/download/v1/a",
            "file:///etc/passwd",
            "",
        ] {
            assert!(!is_release_url(bad), "{bad}");
        }
    }

    #[test]
    fn redirects_stay_on_github() {
        assert!(is_allowed_redirect("https://objects.githubusercontent.com/github-production-release-asset/1?x=y"));
        assert!(is_allowed_redirect("https://release-assets.githubusercontent.com/a/b"));
        assert!(is_allowed_redirect("https://github.com/jasonsutter87/scormcraft/releases/download/v1/a"));
        // On github.com only this project's release downloads, and nothing that needs normalising.
        for bad in [
            "https://github.com/someoneelse/repo/releases/download/v1/a",
            "https://github.com/jasonsutter87/scormcraft/archive/main.zip",
            "https://github.com/jasonsutter87/scormcraft/releases/download/%2e%2e/%2e%2e/x",
            "https://github.com/jasonsutter87/scormcraft/releases/download/v1/a?x=1",
            "https://github.com/jasonsutter87/scormcraft/releases/download/../../../evil/x",
            "https://github.com/",
            "https://github.com",
            "https://GITHUB.com/jasonsutter87/scormcraft/releases/download/v1/a",
            "https://github.com./jasonsutter87/scormcraft/releases/download/v1/a",
        ] {
            assert!(!is_allowed_redirect(bad), "{bad}");
        }
        for bad in ["http://objects.githubusercontent.com/a", "https://evil.example/a", "https://github.com.evil.example/a", "https://github.com@evil.example/a", "https://objects.githubusercontent.com:8443/a", "https://objects.githubusercontent.com.evil.example/a", "ftp://github.com/a"] {
            assert!(!is_allowed_redirect(bad), "{bad}");
        }
    }
}
