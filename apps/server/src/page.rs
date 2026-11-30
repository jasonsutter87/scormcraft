//! Cursor pagination for list endpoints.
//!
//! Every list is newest first and ordered by a *sort key*: a string that
//! sorts the same way the list does (a fixed-width timestamp plus the id, or
//! a zero-padded revision). A cursor is the last returned item's key, hex
//! encoded so clients treat it as opaque. The next page is every item whose
//! key is below the cursor, so rows added or deleted between requests never
//! shift, repeat or skip items.
//!
//! The stores still return a tenant's whole list, which is cheap for
//! summaries; when that stops being true the key becomes a `WHERE key < ?`
//! and nothing a client sees changes.

use scormcraft_api::{Page, DEFAULT_PAGE_SIZE, MAX_PAGE_SIZE};
use scormcraft_core::{Id, Timestamp};
use serde::Deserialize;

use crate::error::{ApiError, ApiResult};

#[derive(Debug, Deserialize)]
pub struct PageQuery {
    limit: Option<usize>,
    cursor: Option<String>,
}

/// Sort key for a timestamped item: orders by time, then id.
pub fn time_key(at: &Timestamp, id: &Id) -> String {
    format!("{}|{id}", at.format("%Y-%m-%dT%H:%M:%S%.6fZ"))
}

/// Sort key for a timestamped item named by text rather than an [`Id`].
pub fn time_text_key(at: &Timestamp, name: &str) -> String {
    format!("{}|{name}", at.format("%Y-%m-%dT%H:%M:%S%.6fZ"))
}

pub fn revision_key(revision: u64) -> String {
    format!("{revision:020}")
}

fn encode(key: &str) -> String {
    key.bytes().map(|b| format!("{b:02x}")).collect()
}

fn decode(cursor: &str) -> Option<String> {
    if !cursor.len().is_multiple_of(2) || !cursor.is_ascii() {
        return None;
    }
    let bytes: Option<Vec<u8>> =
        (0..cursor.len()).step_by(2).map(|i| u8::from_str_radix(&cursor[i..i + 2], 16).ok()).collect();
    String::from_utf8(bytes?).ok()
}

/// Order `items` newest first by `key` and cut out the requested page.
pub fn paginate<T>(mut items: Vec<T>, q: &PageQuery, key: impl Fn(&T) -> String) -> ApiResult<Page<T>> {
    let limit = q.limit.unwrap_or(DEFAULT_PAGE_SIZE);
    if !(1..=MAX_PAGE_SIZE).contains(&limit) {
        return Err(ApiError::invalid("limit", format!("must be 1..={MAX_PAGE_SIZE}")));
    }
    let after = match &q.cursor {
        None => None,
        Some(c) => Some(decode(c).ok_or_else(|| ApiError::invalid("cursor", "not a cursor this API issued"))?),
    };
    let mut keyed: Vec<(String, T)> = items.drain(..).map(|i| (key(&i), i)).collect();
    keyed.sort_by(|a, b| b.0.cmp(&a.0));
    if let Some(after) = after {
        keyed.retain(|(k, _)| *k < after);
    }
    let more = keyed.len() > limit;
    keyed.truncate(limit);
    let next_cursor = if more { keyed.last().map(|(k, _)| encode(k)) } else { None };
    Ok(Page { items: keyed.into_iter().map(|(_, i)| i).collect(), next_cursor })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(limit: Option<usize>, cursor: Option<String>) -> PageQuery {
        PageQuery { limit, cursor }
    }

    #[test]
    fn walks_newest_first_without_repeats() {
        let items: Vec<u64> = (1..=7).collect();
        let mut seen = vec![];
        let mut cursor = None;
        loop {
            let page = paginate(items.clone(), &q(Some(3), cursor), |n| revision_key(*n)).unwrap();
            seen.extend(page.items);
            match page.next_cursor {
                Some(c) => cursor = Some(c),
                None => break,
            }
        }
        assert_eq!(seen, vec![7, 6, 5, 4, 3, 2, 1]);
    }

    #[test]
    fn a_deleted_cursor_item_does_not_shift_the_next_page() {
        let first = paginate((1..=5).collect::<Vec<u64>>(), &q(Some(2), None), |n| revision_key(*n)).unwrap();
        assert_eq!(first.items, vec![5, 4]);
        // 4 (the cursor's item) is gone by the time the next page is asked for.
        let next = paginate(vec![1, 2, 3, 5], &q(Some(2), first.next_cursor), |n| revision_key(*n)).unwrap();
        assert_eq!(next.items, vec![3, 2]);
    }

    #[test]
    fn rejects_bad_limits_and_cursors() {
        for bad in [q(Some(0), None), q(Some(MAX_PAGE_SIZE + 1), None), q(None, Some("zz".into())), q(None, Some("abc".into()))] {
            assert!(matches!(paginate(vec![1u64], &bad, |n| revision_key(*n)), Err(ApiError::Invalid(_))));
        }
    }
}
