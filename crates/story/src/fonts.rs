//! The fonts a course names that SCORMCraft ships (see `scormcraft_fonts`), given to
//! the course as its own font files: a `.story` names its fonts but doesn't
//! carry them.

use std::collections::BTreeSet;

use scormcraft_core::types::Id;
use serde_json::{json, Map, Value};

use crate::ctx::Notes;
use crate::media::AssetSink;

/// Font registry entries for the families `course` uses (and its theme's),
/// keyed as `Course::fonts` keys them; their files go to `sink`. A font that
/// isn't shipped is served by the open font closest to it, under its own
/// name, so the course keeps naming the font the author chose; `notes` say
/// which stand in and which have nothing.
pub fn attach(course: &Value, sink: &mut AssetSink, notes: &mut Notes) -> Map<String, Value> {
    let mut names = BTreeSet::new();
    families(course, &mut names);
    for k in ["heading", "body"] {
        if let Some(f) = course["theme"]["fonts"][k].as_str() {
            names.insert(f.to_owned());
        }
    }
    let mut out = Map::new();
    let mut stood_in: Vec<String> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    let mut not_fetched: Vec<String> = Vec::new();
    for name in names {
        let found = match scormcraft_fonts::find(&name) {
            Some(f) => f,
            None => match scormcraft_fonts::substitute(&name) {
                Some((f, family)) => {
                    stood_in.push(format!("{name} with {family}"));
                    f
                }
                None => {
                    if !is_generic(&name) {
                        missing.push(name);
                    }
                    continue;
                }
            },
        };
        for face in found.faces {
            let Some(bytes) = face.bytes() else {
                if !not_fetched.contains(&name) {
                    not_fetched.push(name.clone());
                }
                continue;
            };
            let weights: Vec<String> = match found.weight {
                Some(w) => vec![w.to_string()],
                None if face.weights.0 == face.weights.1 => vec![face.weights.0.to_string()],
                None => vec![face.weights.0.to_string(), face.weights.1.to_string()],
            };
            let url = sink.intern_bytes(&format!("scormcraft-fonts/{}", face.file), face.file, bytes);
            let key: String = format!("{}-{}{}", name, weights.join("-"), if face.italic { "-italic" } else { "" })
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
                .take(80)
                .collect();
            out.insert(
                key,
                json!({
                    "id": Id::new(),
                    "family": name,
                    "source": "uploaded",
                    "weights": weights,
                    "italic": face.italic,
                    "url": url,
                    "fallback": if face.serif { "serif" } else { "sans-serif" },
                }),
            );
        }
    }
    if !stood_in.is_empty() {
        notes.add(format!("Fonts SCORMCraft doesn't ship were replaced by the open font closest to them: {}.", stood_in.join(", ")));
    }
    if !not_fetched.is_empty() {
        notes.add(format!("These fonts couldn't be downloaded, so text shows in the viewer's own font unless it has them: {}. Import the file again to add them.", not_fetched.join(", ")));
    }
    if !missing.is_empty() {
        notes.add(format!("Fonts with no open replacement show in the viewer's own font unless it has them: {}.", missing.join(", ")));
    }
    out
}

/// A generic family or a theme font reference, which needs no file.
fn is_generic(name: &str) -> bool {
    matches!(name.to_ascii_lowercase().as_str(), "serif" | "sans-serif" | "monospace" | "cursive" | "fantasy" | "system-ui") || name.starts_with("var(")
}

/// Every `fontFamily` the course sets, and every `font-family` inside its text.
fn families(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                match (k.as_str(), x) {
                    ("fontFamily", Value::String(f)) => {
                        out.insert(f.trim().to_owned());
                    }
                    _ => families(x, out),
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|x| families(x, out)),
        Value::String(s) => {
            for part in s.split("font-family:").skip(1) {
                let f = part.split([';', '"', '\'', '>']).find(|f| !f.trim().is_empty()).unwrap_or_default();
                let f = f.replace("&quot;", "");
                let f = f.split(',').next().unwrap_or_default().trim();
                if !f.is_empty() {
                    out.insert(f.to_owned());
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_families_get_their_files_once() {
        let course = json!({ "scenes": [{ "blocks": [
            { "style": { "fontFamily": "Montserrat" } },
            { "style": { "fontFamily": "Montserrat Medium" } },
            { "style": { "fontFamily": "Comic Sans MS" } },
            { "content": { "en": "<p><span style=\"font-family:Open Sans;font-size:20px\">x</span></p>" } },
        ] }] });
        let mut sink = AssetSink::default();
        let mut notes = Notes::default();
        let fonts = attach(&course, &mut sink, &mut notes);
        assert!(notes.finish().iter().any(|n| n.contains("no open replacement") && n.contains("Comic Sans MS")));
        let mut keys: Vec<&str> = fonts.keys().map(String::as_str).collect();
        keys.sort();
        assert_eq!(keys, ["montserrat-100-900", "montserrat-100-900-italic", "montserrat-medium-500", "montserrat-medium-500-italic", "open-sans-300-800", "open-sans-300-800-italic"]);
        assert_eq!(fonts["montserrat-medium-500"]["family"], "Montserrat Medium");
        assert_eq!(fonts["montserrat-medium-500"]["url"], fonts["montserrat-100-900"]["url"], "one file serves both names");
        let assets = sink.into_assets();
        assert_eq!(assets.len(), 4);
        assert!(assets.iter().all(|a| a.mime_type == "font/woff2"));
        // The entries are valid registry entries.
        let reg: scormcraft_core::schema::FontRegistry = serde_json::from_value(Value::Object(fonts)).unwrap();
        assert_eq!(reg.len(), 6);
    }
}
