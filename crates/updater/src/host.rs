//! Where the updater may download from: this project's GitHub releases.

/// The only place an update file (or the manifest) may be named as coming from.
const RELEASES: &str = "https://github.com/jasonsutter87/scormcraft/releases/";

/// Hosts a redirect from a release URL may land on (GitHub serves the file
/// from its release-asset storage). Anything fetched is verified against the
/// signing key regardless; this keeps the app from talking to anyone else.
const REDIRECT_HOSTS: &[&str] = &["github.com", "objects.githubusercontent.com", "release-assets.githubusercontent.com"];

/// True for `https://github.com/jasonsutter87/scormcraft/releases/...`, with
/// nothing that could change which host or path that really is.
pub fn is_release_url(url: &str) -> bool {
    url.starts_with(RELEASES) && url.len() < 2048 && url.bytes().all(|b| b.is_ascii_graphic() && b != b'\\') && !url.contains("..") && !url.contains('@') && !url.contains('#')
}

/// True when a redirect target is an https URL on a GitHub host.
pub fn is_allowed_redirect(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.contains('@') && !host.contains(':') && REDIRECT_HOSTS.contains(&host)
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
        for bad in ["http://objects.githubusercontent.com/a", "https://evil.example/a", "https://github.com.evil.example/a", "https://github.com@evil.example/a", "https://objects.githubusercontent.com:8443/a", "https://objects.githubusercontent.com.evil.example/a", "ftp://github.com/a"] {
            assert!(!is_allowed_redirect(bad), "{bad}");
        }
    }
}
