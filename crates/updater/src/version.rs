//! Semantic versions (`1.2.3`, `1.2.3-beta.1`, build metadata ignored).

use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pre: Vec<String>,
}

impl Version {
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim().strip_prefix('v').unwrap_or(s.trim());
        let s = s.split('+').next()?;
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let mut nums = core.split('.');
        let mut next = || -> Option<u64> {
            let n = nums.next()?;
            if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) || (n.len() > 1 && n.starts_with('0')) || n.len() > 9 {
                return None;
            }
            n.parse().ok()
        };
        let (major, minor, patch) = (next()?, next()?, next()?);
        if nums.next().is_some() {
            return None;
        }
        let pre = match pre {
            None => Vec::new(),
            Some(p) => {
                let ids: Vec<String> = p.split('.').map(str::to_owned).collect();
                if ids.iter().any(|i| i.is_empty() || !i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
                    return None;
                }
                ids
            }
        };
        Some(Version { major, minor, patch, pre })
    }

    pub fn is_newer_than(&self, other: &Version) -> bool {
        self > other
    }
}

/// True when `s` is safe to put in a file name or a command line: a version
/// `Version::parse` accepts, written with only `0-9 A-Z a-z . -` (so no build
/// metadata after `+`, no `v`, no spaces, quotes, slashes or `&`), at most 64 characters.
pub fn is_plain_version(s: &str) -> bool {
    s.len() <= 64 && s.starts_with(|c: char| c.is_ascii_digit()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') && Version::parse(s).is_some()
}

impl Ord for Version {
    fn cmp(&self, o: &Self) -> Ordering {
        (self.major, self.minor, self.patch).cmp(&(o.major, o.minor, o.patch)).then_with(|| match (self.pre.is_empty(), o.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                for (a, b) in self.pre.iter().zip(&o.pre) {
                    let c = match (a.parse::<u64>(), b.parse::<u64>()) {
                        (Ok(x), Ok(y)) => x.cmp(&y),
                        (Ok(_), Err(_)) => Ordering::Less,
                        (Err(_), Ok(_)) => Ordering::Greater,
                        (Err(_), Err(_)) => a.cmp(b),
                    };
                    if c != Ordering::Equal {
                        return c;
                    }
                }
                self.pre.len().cmp(&o.pre.len())
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap_or_else(|| panic!("{s}"))
    }

    #[test]
    fn compares_numbers_not_text() {
        assert!(v("0.10.0").is_newer_than(&v("0.9.9")));
        assert!(v("1.0.0").is_newer_than(&v("0.99.99")));
        assert!(v("0.1.1").is_newer_than(&v("0.1.0")));
        assert!(!v("0.1.0").is_newer_than(&v("0.1.0")));
        assert!(!v("0.1.0").is_newer_than(&v("0.1.1")));
        assert!(v("v0.2.0").is_newer_than(&v("0.1.9")));
    }

    #[test]
    fn a_release_beats_its_own_prerelease() {
        assert!(v("1.0.0").is_newer_than(&v("1.0.0-rc.1")));
        assert!(v("1.0.0-rc.2").is_newer_than(&v("1.0.0-rc.1")));
        assert!(v("1.0.0-rc.10").is_newer_than(&v("1.0.0-rc.9")));
        assert!(v("1.0.0-beta").is_newer_than(&v("1.0.0-alpha")));
        assert!(!v("1.0.0+abc").is_newer_than(&v("1.0.0+xyz")));
    }

    #[test]
    fn only_plain_versions_may_reach_a_file_name() {
        for ok in ["0.1.0", "1.2.3-rc.1", "10.20.30-beta-2"] {
            assert!(is_plain_version(ok), "{ok}");
        }
        for bad in ["1.2.3+build", "1.2.3+..\\..\\x", "1.2.3+a&calc", "1.2.3+\"", "v1.2.3", " 1.2.3", "1.2.3 ", "1.2.3/../x", "1.2.3\\x", "1.2.3-a b", "1.2.3\0", "1.2.3-\u{202e}x", "1.2.3%2e", &format!("1.2.3-{}", "a".repeat(64))] {
            assert!(!is_plain_version(bad), "{bad:?}");
        }
    }

    #[test]
    fn refuses_what_is_not_a_version() {
        for bad in ["", "1", "1.2", "1.2.3.4", "1.2.x", "01.2.3", "1.2.3-", "1.2.3-a..b", "-1.2.3", "1.2.3 beta", "99999999999.0.0"] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
    }
}
