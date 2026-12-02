//! Leaf-level schema types with no dependencies on other schema modules.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::limits::*;
use crate::types::{Color, LocaleKey};
use crate::validate::{Validate, Validator};

/// A value stored in a variable or compared in a condition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(untagged)]
pub enum ScalarValue {
    Bool(bool),
    Number(f64),
    String(String),
}

impl Validate for ScalarValue {
    fn validate(&self, v: &mut Validator) {
        if let ScalarValue::String(s) = self {
            v.max_len("", s, MAX_TEXT);
        }
    }
}

/// Text keyed by locale, with each value capped at `MAX` characters.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Localized<const MAX: usize>(pub BTreeMap<LocaleKey, String>);

/// Every `Localized` is the same shape in JSON; the length cap is checked
/// when a course is validated.
#[cfg(feature = "schema")]
impl<const MAX: usize> schemars::JsonSchema for Localized<MAX> {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Localized".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "object",
            "description": "Text by locale code, e.g. `{\"en\": \"Hello\"}`.",
            "additionalProperties": { "type": "string" }
        })
    }
}

/// Course-level text such as titles and descriptions.
pub type LocalizedString = Localized<MAX_CONTENT>;
/// Per-block text and labels; tighter because it multiplies across blocks.
pub type BlockLocalizedString = Localized<MAX_BLOCK_CONTENT>;

impl<const MAX: usize> Localized<MAX> {
    pub fn single(locale: &str, text: impl Into<String>) -> Self {
        let key = LocaleKey::try_from(locale).expect("valid locale literal");
        Self(BTreeMap::from([(key, text.into())]))
    }

    pub fn get(&self, locale: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| k.as_str() == locale).map(|(_, s)| s.as_str())
    }

    /// Text for `locale`, falling back to `fallback`, then to any locale.
    pub fn resolve(&self, locale: &str, fallback: &str) -> Option<&str> {
        self.get(locale)
            .or_else(|| self.get(fallback))
            .or_else(|| self.0.values().next().map(String::as_str))
    }
}

impl<const MAX: usize> Validate for Localized<MAX> {
    fn validate(&self, v: &mut Validator) {
        v.count("", self.0.len(), 0, MAX_LOCALES);
        for (locale, text) in &self.0 {
            v.max_len(locale.as_str(), text, MAX);
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum BackgroundFit {
    #[default]
    Cover,
    Contain,
    Fill,
}

/// Single-layer background. Superseded by `BackgroundStack`, which wins when
/// both are present.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Background {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default)]
    pub fit: BackgroundFit,
}

impl Validate for Background {
    fn validate(&self, v: &mut Validator) {
        v.opt_max_len("image", &self.image, MAX_URL);
    }
}

/// As a block's `position`: stage pixels from the top-left corner, at the
/// course's `stageSize`; children of a group are relative to the group's
/// origin. Point lists (hotspot polygons, motion paths) are not rendered
/// yet, so their frame of reference is still undecided.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Position {
    pub x: f64,
    pub y: f64,
}

impl Validate for Position {
    fn validate(&self, _: &mut Validator) {}
}

/// Stage pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

impl Validate for Size {
    fn validate(&self, v: &mut Validator) {
        v.positive("width", self.width);
        v.positive("height", self.height);
    }
}

/// Responsive breakpoints below desktop. Desktop is the base and never
/// appears as an override key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum BreakpointId {
    TabletLandscape,
    TabletPortrait,
    PhoneLandscape,
    PhonePortrait,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum Easing {
    #[default]
    Linear,
    Ease,
    EaseIn,
    EaseOut,
    EaseInOut,
    Bounce,
}

impl Easing {
    /// Eased progress for a raw fraction `p` in `0..=1` (clamped).
    pub fn apply(self, p: f64) -> f64 {
        let p = p.clamp(0.0, 1.0);
        match self {
            Easing::Linear => p,
            Easing::EaseIn => p * p * p,
            Easing::EaseOut => 1.0 - (1.0 - p).powi(3),
            Easing::Ease | Easing::EaseInOut => {
                if p < 0.5 { 4.0 * p * p * p } else { 1.0 - (-2.0 * p + 2.0).powi(3) / 2.0 }
            }
            Easing::Bounce => {
                let (n, d) = (7.5625, 2.75);
                if p < 1.0 / d {
                    n * p * p
                } else if p < 2.0 / d {
                    let p = p - 1.5 / d;
                    n * p * p + 0.75
                } else if p < 2.5 / d {
                    let p = p - 2.25 / d;
                    n * p * p + 0.9375
                } else {
                    let p = p - 2.625 / d;
                    n * p * p + 0.984375
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ComparisonOperator {
    #[serde(rename = "==")]
    Eq,
    #[serde(rename = "!=")]
    Ne,
    #[serde(rename = ">")]
    Gt,
    #[serde(rename = "<")]
    Lt,
    #[serde(rename = ">=")]
    Ge,
    #[serde(rename = "<=")]
    Le,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum FontWeight {
    #[serde(rename = "100")]
    W100,
    #[serde(rename = "200")]
    W200,
    #[serde(rename = "300")]
    W300,
    #[default]
    #[serde(rename = "400")]
    W400,
    #[serde(rename = "500")]
    W500,
    #[serde(rename = "600")]
    W600,
    #[serde(rename = "700")]
    W700,
    #[serde(rename = "800")]
    W800,
    #[serde(rename = "900")]
    W900,
}

/// Serde default helpers shared across schema modules, named short because
/// they appear in many attributes: `d::t` is `true`, `d::one` is `1.0`.
pub(crate) mod d {
    pub fn t() -> bool {
        true
    }
    pub fn one() -> f64 {
        1.0
    }
}
