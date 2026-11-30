//! The fonts a course names that SCORMCraft ships (see `scormcraft_fonts`), given to
//! the course as its own font files: a `.story` names its fonts but doesn't
//! carry them.

use std::collections::BTreeSet;

use scormcraft_core::types::Id;
use serde_json::{json, Map, Value};

use crate::media::AssetSink;

/// Font registry entries for the shipped families `course` uses, keyed as
/// `Course::fonts` keys them; their files go to `sink`.
pub fn attach(course: &Value, sink: &mut AssetSink) -> Map<String, Value> {
    let mut names = BTreeSet::new();
    families(course, &mut names);
    let mut out = Map::new();
    for name in names {
        let Some(found) = scormcraft_fonts::find(&name) else { continue };
        for face in found.faces {
            let weights: Vec<String> = match found.weight {
                Some(w) => vec![w.to_string()],
                None if face.weights.0 == face.weights.1 => vec![face.weights.0.to_string()],
                None => vec![face.weights.0.to_string(), face.weights.1.to_string()],
            };
            let url = sink.intern_bytes(&format!("scormcraft-fonts/{}", face.file), face.file, face.bytes);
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
    out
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
        let fonts = attach(&course, &mut sink);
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
