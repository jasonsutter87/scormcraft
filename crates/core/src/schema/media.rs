//! Fonts and assets. In SCORMCraft these are records owned by the server; a
//! course references them by id, and the export pipeline bundles the files.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::primitives::{FontWeight, LocalizedString, Size};
use crate::limits::*;
use crate::types::{now, AssetPath, Id, MimeType, SafeKey, Timestamp};
use crate::validate::{Validate, Validator};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum FontSource {
    System,
    Google,
    Uploaded,
}

fn default_weights() -> Vec<FontWeight> {
    vec![FontWeight::W400]
}

fn default_fallback() -> String {
    "sans-serif".into()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FontEntry {
    pub id: Id,
    pub family: String,
    pub source: FontSource,
    #[serde(default = "default_weights")]
    pub weights: Vec<FontWeight>,
    #[serde(default)]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub google_family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default = "default_fallback")]
    pub fallback: String,
}

impl Validate for FontEntry {
    fn validate(&self, v: &mut Validator) {
        v.len_between("family", &self.family, 1, MAX_NAME);
        v.count("weights", self.weights.len(), 0, 9);
        v.opt_max_len("googleFamily", &self.google_family, MAX_NAME);
        v.opt_max_len("url", &self.url, MAX_URL);
        v.max_len("fallback", &self.fallback, 100);
        match self.source {
            FontSource::Google if self.google_family.is_none() => {
                v.error("googleFamily", "required when source is \"google\"")
            }
            FontSource::Uploaded if self.google_family.is_some() => {
                v.error("googleFamily", "not allowed when source is \"uploaded\"")
            }
            FontSource::Uploaded if self.asset_id.is_none() && self.url.is_none() => {
                v.error("assetId", "source \"uploaded\" requires an assetId or url")
            }
            _ => {}
        }
    }
}

pub type FontRegistry = BTreeMap<SafeKey, FontEntry>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AssetType {
    Image,
    Video,
    Audio,
    Font,
    Document,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<Id>,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: AssetType,
    pub mime_type: MimeType,
    pub path: AssetPath,
    /// Bytes.
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<Size>,
    /// Milliseconds, for audio and video.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<LocalizedString>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uploaded_by: Option<String>,
    #[serde(default = "now")]
    pub created_at: Timestamp,
    #[serde(default = "now")]
    pub updated_at: Timestamp,
}

impl Validate for Asset {
    fn validate(&self, v: &mut Validator) {
        v.len_between("name", &self.name, 1, MAX_NAME);
        if self.size > i32::MAX as u64 {
            v.error("size", "must be at most 2 GiB");
        }
        v.nested("dimensions", &self.dimensions);
        v.opt_range("duration", self.duration, 0.0, 86_400_000.0);
        v.nested("alt", &self.alt);
        v.count("tags", self.tags.len(), 0, MAX_TAGS);
        for (i, t) in self.tags.iter().enumerate() {
            v.max_len(&format!("tags/{i}"), t, 100);
        }
        v.opt_max_len("uploadedBy", &self.uploaded_by, MAX_NAME);
    }
}

pub type AssetLibrary = BTreeMap<SafeKey, Asset>;

/// Validate a keyed registry: bound its size and validate each entry.
pub(crate) fn validate_map<K: std::fmt::Display, T: Validate>(
    v: &mut Validator,
    field: &str,
    map: &BTreeMap<K, T>,
) {
    v.count(field, map.len(), 0, MAX_RECORD_KEYS);
    v.at(field, |v| {
        for (k, item) in map {
            v.at(k, |v| item.validate(v));
        }
    });
}
