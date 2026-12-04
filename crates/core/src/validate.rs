//! Structural validation.
//!
//! Format rules (ids, colours, paths, locales) live in the newtypes in
//! [`crate::types`] and are enforced at deserialization. Everything that
//! depends on context (string lengths, numeric ranges, list sizes, cross-field
//! invariants) is checked by [`Validate`], which collects every issue with a
//! JSON-pointer-style path instead of stopping at the first.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Issue {
    /// Path to the offending value, e.g. `/scenes/0/slides/3/title`.
    pub path: String,
    pub message: String,
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", if self.path.is_empty() { "/" } else { &self.path }, self.message)
    }
}

#[derive(Debug, Clone)]
pub struct ValidationErrors(pub Vec<Issue>);

impl fmt::Display for ValidationErrors {
    // Hand-written because the field is public, so the list can be empty.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0.first() {
            Some(first) => write!(f, "{} validation issue(s); first: {first}", self.0.len()),
            None => f.write_str("0 validation issue(s)"),
        }
    }
}

impl std::error::Error for ValidationErrors {}

pub trait Validate {
    fn validate(&self, v: &mut Validator);

    /// Validate from the root, returning every issue found.
    fn check(&self) -> Result<(), ValidationErrors> {
        let mut v = Validator::default();
        self.validate(&mut v);
        v.finish()
    }
}

impl<T: Validate> Validate for Option<T> {
    fn validate(&self, v: &mut Validator) {
        if let Some(x) = self {
            x.validate(v);
        }
    }
}

impl<T: Validate> Validate for Box<T> {
    fn validate(&self, v: &mut Validator) {
        (**self).validate(v);
    }
}

#[derive(Debug, Default)]
pub struct Validator {
    path: Vec<String>,
    issues: Vec<Issue>,
    /// Issues found past [`MAX_ISSUES`], counted and not kept.
    more: usize,
}

/// Issues a validator keeps. A hostile document can have one per byte, and
/// nobody reads past the first few; the rest are counted.
pub const MAX_ISSUES: usize = 100;

impl Validator {
    pub fn finish(mut self) -> Result<(), ValidationErrors> {
        if self.more > 0 {
            let message = format!("and {} more issue(s) not listed", self.more);
            self.issues.push(Issue { path: String::new(), message });
        }
        if self.issues.is_empty() { Ok(()) } else { Err(ValidationErrors(self.issues)) }
    }

    pub fn issues(&self) -> &[Issue] {
        &self.issues
    }

    pub fn error(&mut self, field: &str, message: impl Into<String>) {
        if self.issues.len() >= MAX_ISSUES {
            self.more += 1;
            return;
        }
        let mut path = self.current_path();
        if !field.is_empty() {
            path.push('/');
            path.push_str(field);
        }
        self.issues.push(Issue { path, message: message.into() });
    }

    fn current_path(&self) -> String {
        self.path.iter().map(|p| format!("/{p}")).collect()
    }

    /// Run `f` with `segment` pushed onto the path.
    pub fn at(&mut self, segment: impl fmt::Display, f: impl FnOnce(&mut Self)) {
        self.path.push(segment.to_string());
        f(self);
        self.path.pop();
    }

    pub fn nested<T: Validate + ?Sized>(&mut self, field: &str, value: &T) {
        self.at(field, |v| value.validate(v));
    }

    pub fn max_len(&mut self, field: &str, s: &str, max: usize) {
        let n = s.chars().count();
        if n > max {
            self.error(field, format!("must be at most {max} characters (got {n})"));
        }
    }

    pub fn len_between(&mut self, field: &str, s: &str, min: usize, max: usize) {
        let n = s.chars().count();
        if n < min || n > max {
            self.error(field, format!("must be {min}..={max} characters (got {n})"));
        }
    }

    pub fn opt_max_len(&mut self, field: &str, s: &Option<String>, max: usize) {
        if let Some(s) = s {
            self.max_len(field, s, max);
        }
    }

    pub fn range(&mut self, field: &str, n: f64, min: f64, max: f64) {
        if !(min..=max).contains(&n) {
            self.error(field, format!("must be between {min} and {max} (got {n})"));
        }
    }

    pub fn opt_range(&mut self, field: &str, n: Option<f64>, min: f64, max: f64) {
        if let Some(n) = n {
            self.range(field, n, min, max);
        }
    }

    pub fn positive(&mut self, field: &str, n: f64) {
        if n.is_nan() || n <= 0.0 {
            self.error(field, format!("must be positive (got {n})"));
        }
    }

    pub fn count(&mut self, field: &str, len: usize, min: usize, max: usize) {
        if len < min || len > max {
            self.error(field, format!("must have {min}..={max} items (got {len})"));
        }
    }

    /// Bound a list's length and validate every element.
    pub fn each<T: Validate>(&mut self, field: &str, items: &[T], max: usize) {
        self.count(field, items.len(), 0, max);
        self.at(field, |v| {
            for (i, item) in items.iter().enumerate() {
                v.at(i, |v| item.validate(v));
            }
        });
    }

    /// Reject duplicate keys within a list, e.g. slide ids within a scene.
    pub fn unique_by<'a, T: 'a, K: Eq + std::hash::Hash + fmt::Display>(
        &mut self,
        field: &str,
        items: impl IntoIterator<Item = &'a T>,
        key: impl Fn(&T) -> K,
        label: &str,
    ) {
        let mut seen = std::collections::HashSet::new();
        for (i, item) in items.into_iter().enumerate() {
            let k = key(item);
            let msg = format!("duplicate {label} \"{k}\"");
            if !seen.insert(k) {
                self.error(&format!("{field}/{i}"), msg);
            }
        }
    }
}

/// Strings and numbers carry no nested structure to validate.
macro_rules! leaf_validate {
    ($($t:ty),*) => { $(impl Validate for $t { fn validate(&self, _: &mut Validator) {} })* };
}
leaf_validate!(String, bool, f64, i64, u32, u64);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_issue_list_is_capped_and_the_rest_counted() {
        let mut v = Validator::default();
        for i in 0..(MAX_ISSUES + 250) {
            v.error("x", format!("bad {i}"));
        }
        let e = v.finish().unwrap_err();
        assert_eq!(e.0.len(), MAX_ISSUES + 1);
        assert_eq!(e.0.last().unwrap().message, "and 250 more issue(s) not listed");
    }

    #[test]
    fn display_survives_an_empty_list() {
        assert_eq!(ValidationErrors(vec![]).to_string(), "0 validation issue(s)");
        let one = ValidationErrors(vec![Issue { path: "/a".into(), message: "bad".into() }]);
        assert_eq!(one.to_string(), "1 validation issue(s); first: /a: bad");
    }
}
