//! Finding the texts of a course that have a version per language, and
//! giving each one a name that survives edits.
//!
//! A unit's id is the id of the nearest object around it that has one (a
//! block, an answer, a question, the course), then the way down from there.
//! So a text keeps its id when slides are moved, other blocks are added or
//! the text itself is edited; it only changes if its own object is deleted.

use std::collections::HashMap;

use scormcraft_core::limits::{MAX_BLOCK_CONTENT, MAX_CONTENT};
use scormcraft_core::LocaleKey;
use serde_json::{Map, Value};

/// The fields that hold text by language (see `Localized` in the course
/// format). The same list the find-and-replace dialog uses.
const FIELDS: &[&str] = &["content", "label", "prompt", "text", "match", "feedback", "correct", "incorrect", "message", "alt", "altText", "title", "description"];

/// Stops a course nested absurdly deep from taking the stack with it; real
/// courses nest a few dozen levels at most.
const MAX_DEPTH: usize = 256;

/// A text found in the course.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    /// Stable name, safe to use as an XML id.
    pub id: String,
    /// The text in the course's own language: HTML when `html` is set.
    pub source: String,
    /// The text already in the target language, when one was asked for.
    pub target: Option<String>,
    pub html: bool,
    /// Where it is, in words, for the translator.
    pub context: String,
    /// JSON pointer to the object that holds this text by language.
    pub(crate) parent: String,
    /// Longest the text may be, in characters.
    pub(crate) max: usize,
}

struct Walk<'a> {
    source: &'a str,
    target: Option<&'a str>,
    out: Vec<Unit>,
    names: HashMap<String, u32>,
    /// The nearest id above, and the way down from it.
    anchor: String,
    rel: Vec<String>,
    pointer: Vec<String>,
    place: String,
    slides: usize,
}

/// Every text of `course_json` that has a version in `source`, in the order
/// the course is stored.
pub(crate) fn find(course_json: &Value, source: &str, target: Option<&str>) -> Vec<Unit> {
    let mut w = Walk {
        source,
        target,
        out: Vec::new(),
        names: HashMap::new(),
        anchor: "course".into(),
        rel: Vec::new(),
        pointer: Vec::new(),
        place: "Course".into(),
        slides: 0,
    };
    w.value(course_json, "", 0);
    w.out
}

impl Walk<'_> {
    fn value(&mut self, v: &Value, list: &str, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        match v {
            Value::Object(map) => self.object(map, list, depth),
            Value::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    self.pointer.push(i.to_string());
                    self.rel.push(i.to_string());
                    self.value(item, list, depth + 1);
                    self.rel.pop();
                    self.pointer.pop();
                }
            }
            _ => {}
        }
    }

    fn object(&mut self, map: &Map<String, Value>, list: &str, depth: usize) {
        // An object with an id starts a fresh way down.
        let id = map.get("id").and_then(Value::as_str).filter(|s| !s.is_empty() && s.len() <= 200);
        let saved = id.map(|id| (std::mem::replace(&mut self.anchor, id.to_owned()), std::mem::take(&mut self.rel)));
        let saved_place = self.place.clone();
        let name = || map.get("name").and_then(Value::as_str).unwrap_or_default();
        match (list, id) {
            ("slides", Some(_)) => {
                self.slides += 1;
                self.place = format!("Slide {}: {}", self.slides, name());
            }
            ("slideMasters", _) => self.place = format!("Master: {}", name()),
            ("components", _) => self.place = format!("Component: {}", name()),
            ("questionPools", _) => self.place = format!("Question pool: {}", name()),
            _ => {}
        }
        let rich_parent = matches!(map.get("type").and_then(Value::as_str), Some("text" | "marker")) || (self.rel.len() >= 2 && self.rel[self.rel.len() - 2] == "changes");
        for (key, child) in map {
            self.pointer.push(escape(key));
            self.rel.push(key.clone());
            match child {
                Value::Object(by_locale) if FIELDS.contains(&key.as_str()) && is_localized(by_locale) => {
                    self.unit(by_locale, key, rich_parent && key == "content");
                }
                _ => self.value(child, key, depth + 1),
            }
            self.rel.pop();
            self.pointer.pop();
        }
        self.place = saved_place;
        if let Some((anchor, rel)) = saved {
            self.anchor = anchor;
            self.rel = rel;
        }
    }

    fn unit(&mut self, by_locale: &Map<String, Value>, key: &str, html: bool) {
        let Some(source) = by_locale.get(self.source).and_then(Value::as_str).filter(|s| !s.trim().is_empty()) else { return };
        let target = self.target.and_then(|t| by_locale.get(t)).and_then(Value::as_str).filter(|s| !s.trim().is_empty());
        let mut id = format!("{}.{}", self.anchor, self.rel.join("."));
        id = id.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect();
        // Two texts that would share an id (an id used twice, odd characters
        // folded together) are told apart in the order they are found.
        let n = self.names.entry(id.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            id = format!("{id}~{n}");
        }
        let blocky = self.pointer.iter().any(|p| p == "blocks" || p == "innerBlocks");
        self.out.push(Unit {
            id,
            source: xml_safe(source),
            target: target.map(xml_safe),
            html,
            context: format!("{} / {}", self.place, key),
            parent: format!("/{}", self.pointer.join("/")),
            max: if blocky { MAX_BLOCK_CONTENT } else { MAX_CONTENT },
        });
    }
}

/// Text by locale: every key a locale code and every value text.
fn is_localized(map: &Map<String, Value>) -> bool {
    !map.is_empty() && map.iter().all(|(k, v)| v.is_string() && LocaleKey::try_from(k.as_str()).is_ok())
}

fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// Without the characters XML 1.0 can't hold at all.
pub(crate) fn xml_safe(s: &str) -> String {
    s.chars().filter(|&c| matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')).collect()
}
