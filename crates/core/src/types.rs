//! Validated string newtypes. Each can only be constructed through
//! `TryFrom<String>` (which serde uses on deserialize), so holding one is
//! proof the value is well-formed.

use std::fmt;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::limits::MAX_URL;

pub type Timestamp = chrono::DateTime<chrono::Utc>;

pub fn now() -> Timestamp {
    chrono::Utc::now()
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid {kind}: {reason}")]
pub struct FormatError {
    pub kind: &'static str,
    pub reason: &'static str,
}

/// Declare a `String` newtype whose constructor runs `$check`.
macro_rules! validated_string {
    ($(#[$meta:meta])* $name:ident, $kind:literal, $check:expr) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = FormatError;
            fn try_from(s: String) -> Result<Self, FormatError> {
                let check: fn(&str) -> Result<(), &'static str> = $check;
                check(&s).map_err(|reason| FormatError { kind: $kind, reason })?;
                Ok(Self(s))
            }
        }

        impl std::str::FromStr for $name {
            type Err = FormatError;
            fn from_str(s: &str) -> Result<Self, FormatError> {
                Self::try_from(s.to_owned())
            }
        }

        impl TryFrom<&str> for $name {
            type Error = FormatError;
            fn try_from(s: &str) -> Result<Self, FormatError> {
                Self::try_from(s.to_owned())
            }
        }

        impl std::str::FromStr for $name {
            type Err = FormatError;
            fn from_str(s: &str) -> Result<Self, FormatError> {
                Self::try_from(s.to_owned())
            }
        }

        impl From<$name> for String {
            fn from(v: $name) -> String {
                v.0
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

/// A JSON Schema for a validated string: a string, described, and matching
/// `pattern` (in JSON Schema's own regex dialect) where the rule is one.
macro_rules! string_schema {
    ($name:ident, $description:literal $(, $pattern:literal)?) => {
        #[cfg(feature = "schema")]
        impl schemars::JsonSchema for $name {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }
            fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                #[allow(unused_mut)]
                let mut s = schemars::json_schema!({ "type": "string", "description": $description });
                $( s.insert("pattern".into(), $pattern.into()); )?
                s
            }
        }
    };
}

fn rx(pattern: &str) -> Regex {
    Regex::new(pattern).expect("static regex")
}

static ID_RX: LazyLock<Regex> = LazyLock::new(|| {
    rx(r"(?i)^(?:[a-z]+-)?[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")
});

validated_string!(
    /// Entity id: a UUID, optionally prefixed with a kind tag (`text-<uuid>`).
    Id, "id",
    |s| if s.len() <= 80 && ID_RX.is_match(s) { Ok(()) } else { Err("expected a uuid, optionally prefixed with a kind tag") }
);

impl Id {
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().to_string())
    }

    pub fn with_prefix(prefix: &str) -> Self {
        Self::try_from(format!("{prefix}-{}", uuid::Uuid::new_v4())).expect("prefix must be [a-z]+")
    }
}

impl Default for Id {
    fn default() -> Self {
        Self::new()
    }
}

static LOCALE_RX: LazyLock<Regex> =
    LazyLock::new(|| rx(r"^[a-zA-Z]{2,3}(?:-[a-zA-Z]{2,4})?(?:-[a-zA-Z]{2}|-[0-9]{3})?$"));

validated_string!(
    /// BCP-47-shaped locale code: `en`, `en-US`, `zh-Hans-CN`.
    LocaleKey, "locale",
    |s| if LOCALE_RX.is_match(s) { Ok(()) } else { Err("expected a locale code like 'en' or 'en-US'") }
);

static KEY_RX: LazyLock<Regex> = LazyLock::new(|| rx(r"^[A-Za-z0-9._-]{1,80}$"));

validated_string!(
    /// Author-supplied map key (font ids, asset ids, pose names). Restricted
    /// charset keeps keys safe in CSS selectors, file paths and LRS payloads.
    SafeKey, "key",
    |s| if KEY_RX.is_match(s) { Ok(()) } else { Err("may only contain letters, digits, '.', '_' or '-' (max 80)") }
);

// Colour numbers allow at most 4 integer + 4 fractional digits.
const NUM: &str = r"-?(?:\d{1,4}(?:\.\d{1,4})?|\.\d{1,4})";
const SEP: &str = r"(?:\s*[,/]\s*|\s+)";

static HEX_RX: LazyLock<Regex> =
    LazyLock::new(|| rx(r"^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$"));
static RGB_RX: LazyLock<Regex> = LazyLock::new(|| {
    rx(&format!(r"^rgba?\(\s*{NUM}%?{SEP}{NUM}%?{SEP}{NUM}%?(?:{SEP}{NUM}%?)?\s*\)$"))
});
static HSL_RX: LazyLock<Regex> = LazyLock::new(|| {
    rx(&format!(r"^hsla?\(\s*{NUM}(?:deg|turn|rad|grad)?{SEP}{NUM}%?{SEP}{NUM}%?(?:{SEP}{NUM}%?)?\s*\)$"))
});

/// `var(--pd-<key>)`: a reference to a theme colour. Only this exact shape
/// is allowed, with no fallback and no other property, so a colour can't
/// smuggle anything else into a stylesheet.
static THEME_VAR_RX: LazyLock<Regex> = LazyLock::new(|| rx(r"^var\(--pd-[a-z][a-z0-9-]{0,31}\)$"));
static THEME_KEY_RX: LazyLock<Regex> = LazyLock::new(|| rx(r"^[a-z][a-z0-9-]{0,31}$"));

/// Whether `k` is a usable theme colour name (the `<key>` of `var(--pd-<key>)`).
pub fn is_theme_color_key(k: &str) -> bool {
    THEME_KEY_RX.is_match(k)
}

pub fn is_allowed_css_color(c: &str) -> bool {
    c.len() <= crate::limits::MAX_COLOR
        && (c == "transparent"
            || c == "currentColor"
            || HEX_RX.is_match(c)
            || RGB_RX.is_match(c)
            || HSL_RX.is_match(c)
            || THEME_VAR_RX.is_match(c))
}

validated_string!(
    /// CSS colour restricted to hex / rgb() / hsl() / `transparent` /
    /// `currentColor` / `var(--pd-<key>)` (a theme colour), so it can be
    /// interpolated into CSS without injection.
    Color, "color",
    |s| if is_allowed_css_color(s) { Ok(()) } else { Err("expected #hex, rgb(), hsl(), transparent, currentColor or a theme colour") }
);

impl Color {
    pub fn hex(s: &str) -> Self {
        Self::try_from(s).expect("valid colour literal")
    }
}

validated_string!(
    /// Hex-only colour, for slots consumed by hex-assuming maths (duotone).
    HexColor, "hex color",
    |s| if s.len() <= crate::limits::MAX_COLOR && HEX_RX.is_match(s) { Ok(()) } else { Err("expected #rgb, #rrggbb or #rrggbbaa") }
);

/// True when `p` is a relative path that can't escape its bundle (no
/// absolute prefix, drive letter, home dir, traversal, NUL, or encoded slash).
pub fn is_safe_asset_path(p: &str) -> bool {
    let len = p.chars().count();
    if !(1..=256).contains(&len) {
        return false;
    }
    if p.starts_with(['/', '\\', '~']) {
        return false;
    }
    let b = p.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return false;
    }
    let lower = p.to_ascii_lowercase();
    !(p.contains("..") || p.contains('\0') || lower.contains("%2f") || lower.contains("%5c"))
}

static SCHEME_RX: LazyLock<Regex> = LazyLock::new(|| rx(r"^[a-zA-Z][a-zA-Z0-9+.-]*:"));
static HTTPS_RX: LazyLock<Regex> = LazyLock::new(|| rx(r"^https://\S+$"));

/// Absolute URL = has a `scheme:` prefix whose colon precedes any slash, so
/// `assets/file:1.jpg` stays relative.
fn looks_absolute(s: &str) -> bool {
    SCHEME_RX.is_match(s) && s.find(':') < Some(s.find('/').unwrap_or(usize::MAX))
}

validated_string!(
    /// Bundle-relative asset path.
    AssetPath, "asset path",
    |s| if is_safe_asset_path(s) { Ok(()) } else { Err("must be relative, with no '..', leading slash, drive letter or encoded slash") }
);

validated_string!(
    /// Media source: a bundle-relative path or an `https://` URL. Rejects
    /// `blob:`, `data:`, `http:`, `javascript:` and every other scheme.
    MediaSrc, "media src",
    |s| {
        let ok = !s.is_empty() && s.len() <= MAX_URL
            && if looks_absolute(s) { HTTPS_RX.is_match(s) } else { is_safe_asset_path(s) };
        if ok { Ok(()) } else { Err("must be a relative asset path or an https:// URL") }
    }
);

validated_string!(
    /// Caption track source: bundle-relative only. A cross-origin `<track>`
    /// fetch leaks learner IP and LMS launch URL on every play.
    CaptionSrc, "caption src",
    |s| if s.len() <= MAX_URL && !SCHEME_RX.is_match(s) && is_safe_asset_path(s) { Ok(()) } else { Err("must be a relative asset path") }
);

static MIME_RX: LazyLock<Regex> = LazyLock::new(|| rx(r"(?i)^[a-z]+/[a-z0-9.+-]+$"));

validated_string!(
    MimeType, "mime type",
    |s| if s.len() <= 127 && MIME_RX.is_match(s) { Ok(()) } else { Err("expected type/subtype") }
);

string_schema!(Id, "A UUID, optionally prefixed with a kind tag such as `text-`.",
    "^(?:[a-zA-Z]+-)?[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$");
string_schema!(LocaleKey, "A locale code such as `en` or `en-US`.",
    "^[a-zA-Z]{2,3}(?:-[a-zA-Z]{2,4})?(?:-[a-zA-Z]{2}|-[0-9]{3})?$");
string_schema!(SafeKey, "A key of letters, digits, `.`, `_` or `-`, at most 80 characters.", "^[A-Za-z0-9._-]{1,80}$");
string_schema!(Color, "A CSS colour: `#hex`, `rgb()`, `hsl()`, `transparent`, `currentColor`, or `var(--pd-<name>)` for a theme colour.");
string_schema!(HexColor, "A hex colour: `#rgb`, `#rrggbb` or `#rrggbbaa`.",
    "^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$");
string_schema!(AssetPath, "A path inside the course bundle: relative, with no `..`, leading slash, drive letter or encoded slash.");
string_schema!(MediaSrc, "A path inside the course bundle, or an `https://` URL.");
string_schema!(CaptionSrc, "A path inside the course bundle (captions are never fetched from elsewhere).");
string_schema!(MimeType, "A media type such as `image/png`.", "^[a-zA-Z]+/[a-zA-Z0-9.+-]+$");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert!(Id::try_from("550e8400-e29b-41d4-a716-446655440000").is_ok());
        assert!(Id::try_from("text-550e8400-e29b-41d4-a716-446655440000").is_ok());
        assert!(Id::try_from("slide-1").is_err());
        assert!(Id::try_from(Id::with_prefix("opt").to_string()).is_ok());
    }

    #[test]
    fn colors() {
        for ok in ["#fff", "#00ff00", "#00ff0080", "rgba(0,0,0,0.25)", "rgb(0 0 0 / 50%)", "hsl(120deg 50% 50%)", "transparent"] {
            assert!(Color::try_from(ok).is_ok(), "{ok}");
        }
        for bad in ["red", "red,0 0 9e9px red", "var(--x)", "rgb(99999,0,0)", "#ggg"] {
            assert!(Color::try_from(bad).is_err(), "{bad}");
        }
        assert!(HexColor::try_from("rgb(0,0,0)").is_err());
    }

    #[test]
    fn theme_colour_references() {
        for ok in ["var(--pd-accent)", "var(--pd-text-light)", "var(--pd-tint)", "var(--pd-a1)", &format!("var(--pd-a{})", "b".repeat(31))] {
            assert!(Color::try_from(ok).is_ok(), "{ok}");
        }
        for bad in [
            "var(--pd-accent, red)",
            "var(--pd-accent,#fff)",
            "var(--other)",
            "var(--pd-)",
            "var(--pd-Accent)",
            "var(--pd-1a)",
            "var(--pd--a)",
            "var( --pd-accent )",
            "var(--pd-accent) ",
            "VAR(--pd-accent)",
            "var(--pd-accent);color:red",
            "var(--pd-accent)var(--pd-text)",
            "var(var(--pd-a))",
            "calc(var(--pd-a))",
            "var(--pd-a\\)",
            &format!("var(--pd-a{})", "b".repeat(32)),
        ] {
            assert!(Color::try_from(bad).is_err(), "{bad}");
        }
        // Slots that do maths on the value still need a literal colour.
        assert!(HexColor::try_from("var(--pd-accent)").is_err());
        assert!(is_theme_color_key("accent") && is_theme_color_key("a-b-9"));
        for bad in ["", "Accent", "1a", "a_b", "a b", "-a"] {
            assert!(!is_theme_color_key(bad), "{bad}");
        }
    }

    #[test]
    fn paths_and_media() {
        assert!(AssetPath::try_from("media/a.png").is_ok());
        for bad in ["/etc/passwd", "../x", "a/../b", "C:\\x", "~/x", "a%2Fb", ""] {
            assert!(AssetPath::try_from(bad).is_err(), "{bad}");
        }
        assert!(MediaSrc::try_from("https://cdn.example.com/v.mp4").is_ok());
        assert!(MediaSrc::try_from("assets/file:1.jpg").is_ok());
        for bad in ["http://x.com/a", "blob:https://x/1", "data:image/png;base64,AA", "javascript:alert(1)"] {
            assert!(MediaSrc::try_from(bad).is_err(), "{bad}");
        }
        assert!(CaptionSrc::try_from("captions/en.vtt").is_ok());
        assert!(CaptionSrc::try_from("https://x.com/en.vtt").is_err());
    }

    #[test]
    fn locales_and_keys() {
        for ok in ["en", "en-US", "zh-Hans-CN", "es-419"] {
            assert!(LocaleKey::try_from(ok).is_ok(), "{ok}");
        }
        assert!(LocaleKey::try_from("<a>").is_err());
        assert!(SafeKey::try_from("font.inter_400").is_ok());
        assert!(SafeKey::try_from("a b").is_err());
    }
}
