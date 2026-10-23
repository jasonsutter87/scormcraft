//! Convert Lectern course JSON into a Podium [`Course`].
//!
//! Lectern's schema accepted shapes Podium's core rejects. This crate
//! rewrites them on the raw JSON first, then parses and validates with
//! `podium-core`:
//!
//! - invalid or duplicate ids get fresh UUIDs, and references to them are
//!   rewritten where the old id was unambiguous
//! - the `assets` library is lifted out of the document (assets are server
//!   records in Podium) and returned for upload
//! - bare-string `altText` becomes a localized string
//! - bare-string fill-in-blank answers become `{ value }` entries
//! - `theme.questionChrome` is reshaped to typed fills
//! - `format` and `tenantId` are dropped
//!
//! Every change is recorded in [`Import::notes`].
//!
//! Lectern was Podium's TypeScript proof of concept; its schema (Zod, in its
//! `packages/core`) is not part of this repository. The files in
//! `tests/fixtures` are the record of what Lectern wrote, so keep them when
//! the Lectern sources are gone. `podium-player`'s `real_courses` test plays
//! them through this importer too.

use std::collections::{HashMap, HashSet};

use podium_core::schema::{Course, CourseError};
use podium_core::{Color, Id};
use serde_json::{json, Map, Value};

/// Upper bound on input size; larger files are malformed or hostile.
pub const MAX_INPUT_BYTES: usize = 50 * 1024 * 1024;

#[derive(Debug)]
pub struct Import {
    pub course: Course,
    /// Lectern's asset library entries, keyed by their (possibly re-minted)
    /// ids, for the caller to upload.
    pub assets: Vec<Value>,
    /// Human-readable descriptions of each change made.
    pub notes: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("input is larger than {MAX_INPUT_BYTES} bytes")]
    TooLarge,
    #[error("not JSON: {0}")]
    NotJson(serde_json::Error),
    #[error("not a Lectern course: {0}")]
    NotACourse(&'static str),
    /// Converted, but the result still fails Podium validation.
    #[error("{error}")]
    Invalid { error: CourseError, notes: Vec<String> },
}

pub fn import(json: &str) -> Result<Import, ImportError> {
    if json.len() > MAX_INPUT_BYTES {
        return Err(ImportError::TooLarge);
    }
    let mut v: Value = serde_json::from_str(json).map_err(ImportError::NotJson)?;
    let root = v.as_object_mut().ok_or(ImportError::NotACourse("top level is not an object"))?;
    if !root.contains_key("scenes") || !root.contains_key("metadata") {
        return Err(ImportError::NotACourse("missing scenes or metadata"));
    }

    let mut notes = Vec::new();
    for key in ["format", "tenantId"] {
        root.remove(key);
    }
    let assets = take_assets(root, &mut notes);
    let lang = root
        .get("metadata")
        .and_then(|m| m.get("language"))
        .and_then(Value::as_str)
        .unwrap_or("en")
        .to_owned();

    // Reshape before re-minting so renamed reference fields get rewritten too.
    reshape(&mut v, &lang, &mut notes);
    remint_ids(&mut v, &mut notes);
    reshape_question_chrome(&mut v, &mut notes);

    let mut course = match Course::decode(v) {
        Ok(c) => c,
        Err(error) => return Err(ImportError::Invalid { error, notes }),
    };
    drop_orphan_timeline_entries(&mut course, &mut notes);
    drop_broken_triggers(&mut course, &mut notes);
    match podium_core::Validate::check(&course) {
        Ok(()) => Ok(Import { course, assets, notes }),
        Err(e) => Err(ImportError::Invalid { error: CourseError::Invalid(e), notes }),
    }
}

/// Remove timeline entries that animate a block the slide doesn't have.
fn drop_orphan_timeline_entries(course: &mut Course, notes: &mut Vec<String>) {
    let mut dropped = 0;
    for slide in course.scenes.iter_mut().flat_map(|s| s.slides.iter_mut()) {
        let blocks: HashSet<Id> = slide.all_blocks().into_iter().map(|b| b.id().clone()).collect();
        if let Some(t) = slide.base.timeline.as_mut() {
            let before = t.entries.len();
            t.entries.retain(|e| blocks.contains(&e.object_id));
            dropped += before - t.entries.len();
        }
    }
    if dropped > 0 {
        notes.push(format!("dropped {dropped} timeline entries for blocks that don't exist in the file"));
    }
}

/// Remove triggers that reference slides, blocks, layers or variables that
/// don't exist. Lectern files exported from Storyline lose some targets,
/// and a trigger with no target can't fire meaningfully.
///
/// Relies on the wording of `podium-core`'s integrity messages ("refers to
/// unknown ...", "has no state ...") and on their paths; a reworded message
/// quietly stops the repair, and the import then fails validation.
fn drop_broken_triggers(course: &mut Course, notes: &mut Vec<String>) {
    let Err(errs) = podium_core::Validate::check(course) else { return };
    // Paths look like /scenes/{s}/slides/{l}/triggers/{t}.
    let mut broken: Vec<(usize, usize, usize)> = errs
        .0
        .iter()
        .filter(|i| i.message.starts_with("refers to unknown") || i.message.contains("has no state"))
        .filter_map(|i| {
            let p: Vec<&str> = i.path.trim_start_matches('/').split('/').collect();
            match p.as_slice() {
                ["scenes", s, "slides", l, "triggers", t] => Some((s.parse().ok()?, l.parse().ok()?, t.parse().ok()?)),
                _ => None,
            }
        })
        .collect();
    broken.sort_unstable();
    broken.dedup();
    for &(s, l, t) in broken.iter().rev() {
        course.scenes[s].slides[l].base.triggers.remove(t);
    }
    if !broken.is_empty() {
        notes.push(format!("dropped {} triggers whose targets don't exist in the file", broken.len()));
    }
}

fn take_assets(root: &mut Map<String, Value>, notes: &mut Vec<String>) -> Vec<Value> {
    match root.remove("assets") {
        Some(Value::Object(m)) if !m.is_empty() => {
            notes.push(format!("moved {} asset library entries out of the document", m.len()));
            m.into_values().collect()
        }
        _ => Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// Ids
// ---------------------------------------------------------------------------

fn is_valid_id(s: &str) -> bool {
    Id::try_from(s).is_ok()
}

/// Is `key` (in an object) a reference to another entity's id?
fn is_ref_key(key: &str) -> bool {
    key != "id" && (key.ends_with("Id") || key.ends_with("Ids") || key == "ariaDescribedBy")
}

/// Walk every object with an `id`, except the theme and drop zones, whose ids
/// are author-chosen names that items refer to by `zone`, minting a fresh id for invalid or repeated values.
fn remint_ids(v: &mut Value, notes: &mut Vec<String>) {
    let mut seen: HashSet<String> = HashSet::new();
    // old id -> new id, when an old value was replaced exactly once.
    let mut mapping: HashMap<String, Option<String>> = HashMap::new();
    let mut count = 0usize;

    fn walk(
        v: &mut Value,
        skip: bool,
        seen: &mut HashSet<String>,
        mapping: &mut HashMap<String, Option<String>>,
        count: &mut usize,
    ) {
        match v {
            Value::Object(m) => {
                if !skip {
                    if let Some(Value::String(old)) = m.get("id") {
                        let old = old.clone();
                        if !is_valid_id(&old) || seen.contains(&old) {
                            let new = Id::new().to_string();
                            // An old value replaced twice has no single target.
                            mapping
                                .entry(old.clone())
                                .and_modify(|e| *e = None)
                                .or_insert_with(|| Some(new.clone()));
                            m.insert("id".into(), Value::String(new.clone()));
                            seen.insert(new);
                            *count += 1;
                        } else {
                            seen.insert(old);
                        }
                    }
                }
                for (k, child) in m.iter_mut() {
                    walk(child, k == "theme" || k == "zones", seen, mapping, count);
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|c| walk(c, skip, seen, mapping, count)),
            _ => {}
        }
    }
    walk(v, false, &mut seen, &mut mapping, &mut count);
    if count == 0 {
        return;
    }
    notes.push(format!("replaced {count} invalid or duplicate ids"));

    // A valid id that was duplicated stays on its first owner, so references
    // to it already point somewhere sensible; only rewrite unique mappings
    // of ids that were invalid to begin with.
    let rewrite: HashMap<&str, &str> = mapping
        .iter()
        .filter(|(old, _)| !is_valid_id(old))
        .filter_map(|(old, new)| new.as_deref().map(|n| (old.as_str(), n)))
        .collect();
    let ambiguous: Vec<&String> = mapping.iter().filter(|(o, n)| n.is_none() && !is_valid_id(o)).map(|(o, _)| o).collect();

    let mut dangling = 0usize;
    fn fix_refs(v: &mut Value, rewrite: &HashMap<&str, &str>, ambiguous: &[&String], dangling: &mut usize) {
        match v {
            Value::Object(m) => {
                for (k, child) in m.iter_mut() {
                    if is_ref_key(k) {
                        let fix = |s: &mut Value, d: &mut usize| {
                            if let Value::String(old) = s {
                                if let Some(new) = rewrite.get(old.as_str()) {
                                    *s = Value::String((*new).into());
                                } else if ambiguous.iter().any(|a| *a == old) {
                                    *d += 1;
                                }
                            }
                        };
                        match child {
                            Value::Array(a) => a.iter_mut().for_each(|s| fix(s, dangling)),
                            s => fix(s, dangling),
                        }
                    } else {
                        fix_refs(child, rewrite, ambiguous, dangling);
                    }
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|c| fix_refs(c, rewrite, ambiguous, dangling)),
            _ => {}
        }
    }
    fix_refs(v, &rewrite, &ambiguous, &mut dangling);
    if dangling > 0 {
        notes.push(format!(
            "{dangling} references pointed at an id shared by several entities ({}) and could not be resolved",
            ambiguous.iter().map(|s| format!("{s:?}")).collect::<Vec<_>>().join(", ")
        ));
    }
}

// ---------------------------------------------------------------------------
// Legacy shapes
// ---------------------------------------------------------------------------

/// The field a trigger action names its target with, for actions that
/// Lectern's editor wrote with a generic `target`.
fn action_target_field(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "goToSlide" => "slideId",
        "goToScene" => "sceneId",
        "showLayer" | "hideLayer" | "toggleLayer" => "layerId",
        "playMedia" | "pauseMedia" => "objectId",
        "openUrl" => "url",
        _ => return None,
    })
}

#[derive(Default)]
struct Counts {
    alt: usize,
    answers: usize,
    timeline: usize,
    targets: usize,
    empty_media: usize,
    bare_events: usize,
    https: usize,
}

fn reshape(v: &mut Value, lang: &str, notes: &mut Vec<String>) {
    let mut n = Counts::default();
    walk_reshape(v, lang, &mut n);
    let mut say = |count: usize, what: &str| {
        if count > 0 {
            notes.push(format!("{what} ({count})"));
        }
    };
    say(n.alt, &format!("converted plain-text alt texts to localized text in {lang:?}"));
    say(n.answers, "converted fill-in-blank answers to answer objects");
    say(n.timeline, "renamed blockId to objectId on timeline entries");
    say(n.targets, "renamed trigger action `target` to the specific id field");
    say(n.empty_media, "replaced media blocks with no source by transparent placeholder shapes");
    say(n.bare_events, "wrapped bare-string trigger events as event objects");
    say(n.https, "upgraded http:// links in openUrl actions to https://");
}

fn walk_reshape(v: &mut Value, lang: &str, n: &mut Counts) {
    match v {
        Value::Object(m) => {
            let kind = m.get("type").and_then(Value::as_str).unwrap_or("").to_owned();
            // Only trigger actions; button and hotspot actions use `target`.
            if m.contains_key("event") {
                for action in m.get_mut("actions").and_then(Value::as_array_mut).into_iter().flatten() {
                    let Some(a) = action.as_object_mut() else { continue };
                    let kind = a.get("type").and_then(Value::as_str).unwrap_or("").to_owned();
                    if kind == "setState" {
                        for (from, to) in [("target", "targetId"), ("stateName", "state")] {
                            if !a.contains_key(to) {
                                if let Some(x) = a.remove(from) {
                                    a.insert(to.into(), x);
                                }
                            }
                        }
                    }
                    let field = action_target_field(a.get("type").and_then(Value::as_str).unwrap_or(""));
                    if let Some(field) = field {
                        if !a.contains_key(field) {
                            if let Some(t) = a.remove("target") {
                                a.insert(field.into(), t);
                                n.targets += 1;
                            }
                        }
                    }
                    // Podium only opens https links; upgrade plain http ones.
                    if kind == "openUrl" {
                        if let Some(Value::String(url)) = a.get_mut("url") {
                            if let Some(rest) = url.strip_prefix("http://") {
                                *url = format!("https://{rest}");
                                n.https += 1;
                            }
                        }
                    }
                }
            }
            // An image/video/audio with an empty src can't render; keep its
            // id and geometry so references still resolve.
            if matches!(kind.as_str(), "image" | "video" | "audio")
                && m.get("src").and_then(Value::as_str) == Some("")
                && m.contains_key("position")
            {
                for k in ["src", "alt", "fit", "filter", "provider", "autoplay", "captions", "voiceover", "showOnCanvas"] {
                    m.remove(k);
                }
                m.insert("type".into(), json!("shape"));
                m.insert("shape".into(), json!("rectangle"));
                m.insert("fill".into(), json!("transparent"));
                n.empty_media += 1;
            }
            // The editor wrote `"event": "click"` with the clicked block in a
            // trigger-level `blockId`; the schema form is an event object.
            if m.contains_key("actions") {
                if let Some(Value::String(e)) = m.get("event").cloned() {
                    let mut event = json!({ "type": e });
                    if let Some(block) = m.remove("blockId") {
                        if matches!(e.as_str(), "click" | "hover") {
                            event["targetId"] = block;
                        }
                    }
                    m.insert("event".into(), event);
                    n.bare_events += 1;
                }
            }
            walk_legacy(m, lang, n);
            m.values_mut().for_each(|c| walk_reshape(c, lang, n));
        }
        Value::Array(a) => a.iter_mut().for_each(|c| walk_reshape(c, lang, n)),
        _ => {}
    }
}

fn walk_legacy(m: &mut Map<String, Value>, lang: &str, n: &mut Counts) {
    if let Some(a11y) = m.get_mut("a11y").and_then(Value::as_object_mut) {
        if let Some(Value::String(s)) = a11y.get("altText") {
            let s = s.clone();
            a11y.insert("altText".into(), json!({ lang: s }));
            n.alt += 1;
        }
    }
    // Lectern's editor wrote timeline entries with `blockId`; its schema
    // (and Podium's) calls it `objectId`.
    if m.contains_key("startTime") && !m.contains_key("objectId") {
        if let Some(b) = m.remove("blockId") {
            m.insert("objectId".into(), b);
            n.timeline += 1;
        }
    }
    if m.get("type").and_then(Value::as_str) == Some("fill-in-blank") {
        if let Some(Value::Array(list)) = m.get_mut("acceptedAnswers") {
            for entry in list.iter_mut() {
                if let Value::String(s) = entry {
                    *entry = json!({ "value": s.clone() });
                    n.answers += 1;
                }
            }
        }
    }
}

/// Lectern stored question chrome paints as free CSS strings. Podium uses a
/// typed `Fill`; plain colours carry over and anything else is dropped.
fn reshape_question_chrome(v: &mut Value, notes: &mut Vec<String>) {
    let Some(theme) = v.get_mut("theme").and_then(Value::as_object_mut) else { return };
    let Some(Value::Object(old)) = theme.remove("questionChrome") else { return };
    let mut new = Map::new();
    let mut dropped = Vec::new();
    let as_fill = |s: &Value, name: &str, dropped: &mut Vec<String>| -> Option<Value> {
        let s = s.as_str()?;
        if Color::try_from(s).is_ok() {
            Some(json!({ "kind": "solid", "color": s }))
        } else {
            dropped.push(name.to_owned());
            None
        }
    };
    if let Some(h) = old.get("headerBar") {
        if let Some(f) = h.get("color").and_then(|c| as_fill(c, "headerBar.color", &mut dropped)) {
            new.insert("headerFill".into(), f);
        }
        if let Some(n) = h.get("height") {
            new.insert("headerHeight".into(), n.clone());
        }
    }
    if let Some(o) = old.get("optionStyle") {
        if let Some(n) = o.get("radius") {
            new.insert("optionRadius".into(), n.clone());
        }
        if let Some(c) = o.get("borderColor") {
            new.insert("optionBorderColor".into(), c.clone());
        }
        if let Some(f) = o.get("selectedFill").and_then(|c| as_fill(c, "optionStyle.selectedFill", &mut dropped)) {
            new.insert("optionSelectedFill".into(), f);
        }
    }
    if let Some(s) = old.get("submitLabel") {
        new.insert("submitLabel".into(), s.clone());
    }
    if let Some(d) = old.get("decoration") {
        let src = d.get("src").and_then(Value::as_str).unwrap_or("");
        if podium_core::MediaSrc::try_from(src).is_ok() {
            new.insert("decoration".into(), d.clone());
        } else {
            dropped.push("decoration (src must be https:// or a relative path)".into());
        }
    }
    theme.insert("questionChrome".into(), Value::Object(new));
    notes.push("reshaped theme.questionChrome".into());
    if !dropped.is_empty() {
        notes.push(format!("dropped question chrome values Podium can't represent: {}", dropped.join(", ")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u32) -> String {
        format!("{n:08x}-0000-4000-8000-000000000000")
    }

    #[test]
    fn repairs_shared_invalid_ids_and_legacy_shapes() {
        let raw = json!({
            "format": "lectern-course",
            "id": id(1),
            "metadata": { "title": { "en": "Jedi" } },
            "theme": { "id": "imported", "name": "Imported",
                "questionChrome": { "headerBar": { "color": "linear-gradient(red, blue)", "height": 40 },
                                    "optionStyle": { "selectedFill": "#112233" } } },
            "assets": { (id(9)): { "id": id(9), "name": "a.png" } },
            "scenes": [{ "id": id(2), "name": "S", "slides": [
                { "id": "utf-8", "name": "One", "type": "content",
                  "blocks": [{ "id": "img-1", "type": "image", "src": "media/a.png", "alt": {},
                               "a11y": { "altText": "A droid" },
                               "position": { "x": 0, "y": 0 }, "size": { "width": 1, "height": 1 } }],
                  "triggers": [{ "id": id(5), "event": { "type": "click", "targetId": "img-1" },
                                 "actions": [{ "type": "nextSlide" }] }] },
                { "id": "utf-8", "name": "Two", "type": "quiz",
                  "question": { "id": id(6), "type": "fill-in-blank", "prompt": { "en": "Who?" },
                                "acceptedAnswers": ["Yoda"] } }
            ]}]
        });
        let out = import(&raw.to_string()).unwrap();
        let slides: Vec<_> = out.course.slides().collect();
        assert_ne!(slides[0].id(), slides[1].id());
        // The trigger's reference to the re-minted block id was rewritten.
        let block = slides[0].base.blocks[0].id().clone();
        let podium_core::schema::TriggerEvent::Click { target_id } = &slides[0].base.triggers[0].event else { panic!() };
        assert_eq!(target_id, &block);
        assert_eq!(out.assets.len(), 1);
        assert_eq!(out.course.theme.id, "imported");
        let qc = out.course.theme.question_chrome.as_ref().unwrap();
        assert!(qc.header_fill.is_none() && qc.option_selected_fill.is_some());
        let joined = out.notes.join("\n");
        assert!(joined.contains("replaced 3 invalid or duplicate ids"), "{joined}");
        assert!(joined.contains("alt texts"));
        assert!(joined.contains("fill-in-blank answers"));
        assert!(joined.contains("headerBar.color"));
    }

    #[test]
    fn references_to_an_invalid_id_shared_by_several_entities_are_reported() {
        let shape = |n: u32| json!({ "id": "dup", "type": "shape", "shape": "circle", "name": format!("s{n}"),
            "position": { "x": 0, "y": 0 }, "size": { "width": 1, "height": 1 } });
        let raw = json!({
            "id": id(1),
            "metadata": { "title": { "en": "Dup" } },
            "scenes": [{ "id": id(2), "name": "S", "slides": [
                { "id": id(3), "name": "One", "type": "content", "blocks": [shape(1), shape(2)],
                  "triggers": [{ "id": id(5), "event": { "type": "click", "targetId": "dup" },
                                 "actions": [{ "type": "nextSlide" }] }] }
            ]}]
        });
        // The unresolved reference keeps its invalid id, so the course then
        // fails to decode; the notes say why.
        let Err(ImportError::Invalid { notes, .. }) = import(&raw.to_string()) else { panic!("expected Invalid") };
        assert_eq!(notes, [
            "replaced 2 invalid or duplicate ids",
            "1 references pointed at an id shared by several entities (\"dup\") and could not be resolved",
        ]);
    }

    #[test]
    fn keeps_named_drop_zone_ids() {
        let raw = json!({
            "id": id(1),
            "metadata": { "title": { "en": "Zones" } },
            "scenes": [{ "id": id(2), "name": "S", "slides": [
                { "id": id(3), "name": "Q", "type": "quiz",
                  "question": { "id": id(4), "type": "drag-drop", "prompt": { "en": "Sort" },
                    "zones": [{ "id": "left", "label": { "en": "L" } }, { "id": "right", "label": { "en": "R" } }],
                    "items": [{ "id": id(5), "label": { "en": "a" }, "zone": "left" },
                              { "id": id(6), "label": { "en": "b" }, "zone": "right" }] } }
            ]}]
        });
        let out = import(&raw.to_string()).unwrap();
        assert!(!out.notes.join("\n").contains("invalid or duplicate"), "{:?}", out.notes);
    }

    #[test]
    fn rejects_non_courses() {
        assert!(matches!(import("[1,2]"), Err(ImportError::NotACourse(_))));
        assert!(matches!(import(r#"{"statements":[]}"#), Err(ImportError::NotACourse(_))));
        assert!(matches!(import("{"), Err(ImportError::NotJson(_))));
    }
}
