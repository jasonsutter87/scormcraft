//! Accessibility settings at course and block level.

use serde::{Deserialize, Serialize};

use super::primitives::LocalizedString;
use crate::limits::MAX_NAME;
use crate::types::{Color, Id};
use crate::validate::{Validate, Validator};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum WcagLevel {
    A,
    #[default]
    AA,
    AAA,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default, rename_all = "camelCase")]
pub struct A11yConfig {
    pub wcag_level: WcagLevel,
    pub high_contrast: bool,
    pub reduced_motion: bool,
    pub screen_reader_optimized: bool,
    pub focus_indicator_color: Color,
    pub focus_indicator_width: f64,
    pub minimum_font_size: f64,
    pub keyboard_navigable: bool,
}

impl Default for A11yConfig {
    fn default() -> Self {
        Self {
            wcag_level: WcagLevel::AA,
            high_contrast: false,
            reduced_motion: false,
            screen_reader_optimized: false,
            focus_indicator_color: Color::hex("#005fcc"),
            focus_indicator_width: 2.0,
            minimum_font_size: 14.0,
            keyboard_navigable: true,
        }
    }
}

impl Validate for A11yConfig {
    fn validate(&self, v: &mut Validator) {
        v.range("focusIndicatorWidth", self.focus_indicator_width, 1.0, 10.0);
        v.range("minimumFontSize", self.minimum_font_size, 8.0, 48.0);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BlockA11y {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aria_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aria_described_by: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_index: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_order: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt_text: Option<LocalizedString>,
    /// Removed from focus order and hidden from screen readers.
    #[serde(default)]
    pub decorative: bool,
    #[serde(default)]
    pub skip_navigation: bool,
}

impl Validate for BlockA11y {
    fn validate(&self, v: &mut Validator) {
        v.opt_max_len("role", &self.role, 50);
        v.opt_max_len("ariaLabel", &self.aria_label, MAX_NAME);
        if let Some(t) = self.tab_index {
            v.range("tabIndex", t.into(), -1.0, 9999.0);
        }
        if let Some(o) = self.focus_order {
            v.range("focusOrder", o.into(), 0.0, 9999.0);
        }
        v.nested("altText", &self.alt_text);
    }
}

