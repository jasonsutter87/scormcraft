//! Column encodings shared by every table: ids and timestamps as TEXT.
//!
//! Timestamps are RFC 3339 text of UTC values, as `to_rfc3339()` writes
//! them (`2026-10-23T12:00:00.123456+00:00`). `list_courses` and
//! `list_assets` sort by that text, so every writer goes through
//! [`db_time`]: mixing `Z` and `+00:00`, or local offsets, breaks the order.

use scormcraft_core::{Id, Timestamp};

use crate::{Result, StoreError};

/// A timestamp as stored.
pub(crate) fn db_time(t: Timestamp) -> String {
    t.to_rfc3339()
}

pub(crate) fn parse_time(s: String) -> Result<Timestamp> {
    chrono::DateTime::parse_from_rfc3339(&s)
        .map(|t| t.with_timezone(&chrono::Utc))
        .map_err(|e| StoreError::Corrupt(e.to_string()))
}

pub(crate) fn parse_id(s: String) -> Result<Id> {
    Id::try_from(s).map_err(|e| StoreError::Corrupt(e.to_string()))
}
