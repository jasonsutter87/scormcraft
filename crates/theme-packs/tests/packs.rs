//! Checks the theme packs under `packs/`: the files parse, every template slide
//! is a real SCORMCraft slide, every `var(--pd-key)` colour is defined, every font
//! and media file exists, and each template validates as part of a course.
//!

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use scormcraft_core::schema::{Course, Slide};
use regex::Regex;
use serde_json::{json, Value};

const LAYOUTS: [&str; 7] = ["layout-cover", "layout-divider", "layout-concept", "layout-steps", "layout-checklist", "layout-quiz", "layout-summary"];
const PACKS: [&str; 3] = ["field-manual", "soft-modern", "trail-guide"];
const CATEGORIES: [&str; 9] = ["series", "cover", "divider", "concept", "steps", "checklist", "quiz", "summary", "other"];
const KEY: &str = r"[a-z][a-z0-9-]{0,31}";

fn pack_dir(id: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("packs").join(id)
}

fn load(id: &str) -> Value {
    let path = pack_dir(id).join("theme.json");
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn palette_of(v: &Value) -> BTreeMap<String, String> {
    v.as_object()
        .unwrap_or_else(|| panic!("palette is not an object: {v}"))
        .iter()
        .map(|(k, c)| (k.clone(), c.as_str().unwrap_or_else(|| panic!("palette colour {k} is not a string")).to_owned()))
        .collect()
}

fn base_palette(pack: &Value) -> BTreeMap<String, String> {
    palette_of(&pack["theme"]["colors"]["palette"])
}

/// Every `var(--pd-key)` key used anywhere in `text`.
fn vars_in(text: &str) -> BTreeSet<String> {
    let rx = Regex::new(&format!(r"var\(--pd-({KEY})\)")).unwrap();
    // The theme's two fonts are variables too, but not colours.
    rx.captures_iter(text).map(|c| c[1].to_owned()).filter(|k| !matches!(k.as_str(), "font-heading" | "font-body")).collect()
}

/// Strings anywhere in `v` that satisfy `pick`.
fn strings<'a>(v: &'a Value, pick: &dyn Fn(&str) -> bool, out: &mut Vec<&'a str>) {
    match v {
        Value::String(s) if pick(s) => out.push(s),
        Value::Array(a) => a.iter().for_each(|x| strings(x, pick, out)),
        Value::Object(o) => o.values().for_each(|x| strings(x, pick, out)),
        _ => {}
    }
}

#[test]
fn theme_json_parses_and_describes_the_pack() {
    let semver = Regex::new(r"^\d+\.\d+\.\d+$").unwrap();
    for id in PACKS {
        let pack = load(id);
        assert_eq!(pack["scormcraftThemePack"], 1, "{id}");
        assert_eq!(pack["id"], id);
        assert!(semver.is_match(pack["version"].as_str().unwrap()), "{id} version");
        assert!(!pack["name"].as_str().unwrap().is_empty() && !pack["description"].as_str().unwrap().is_empty());
        assert_eq!(pack["theme"]["id"], id);

        let templates = pack["templates"].as_array().unwrap();
        let ids: Vec<_> = templates.iter().map(|t| t["id"].as_str().unwrap()).collect();
        // Sample slides, then layouts (Trail Guide has only layouts).
        let samples: Vec<_> = ids.iter().copied().filter(|t| !t.starts_with("layout-")).collect();
        let layouts: Vec<_> = ids.iter().copied().filter(|t| t.starts_with("layout-")).collect();
        if id != "trail-guide" {
            assert_eq!(samples, ["series", "cover", "divider", "concept", "steps", "checklist", "quiz", "summary"], "{id}");
        }
        if id != "field-manual" {
            assert_eq!(layouts, LAYOUTS, "{id}");
        }
        for t in templates {
            assert!(CATEGORIES.contains(&t["category"].as_str().unwrap()), "{id}/{}", t["id"]);
            assert!(!t["name"].as_str().unwrap().is_empty() && !t["description"].as_str().unwrap().is_empty());
        }

        let ways: Vec<_> = pack["colorways"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
        let want: &[&str] = if id == "trail-guide" { &["night", "canyon", "alpine"] } else { &["housing", "volunteering", "safety", "life"] };
        assert_eq!(ways, want, "{id}");
    }
}

#[test]
fn every_template_slide_is_a_scormcraft_slide() {
    for id in PACKS {
        let pack = load(id);
        let mut seen = BTreeSet::new();
        for t in pack["templates"].as_array().unwrap() {
            let tid = t["id"].as_str().unwrap();
            let slide: Slide = serde_json::from_value(t["slide"].clone()).unwrap_or_else(|e| panic!("{id}/{tid}: {e}"));
            assert!(!slide.all_blocks().is_empty(), "{id}/{tid} has no blocks");
            // Ids stay unique across the pack so all templates can sit in one course.
            assert!(seen.insert(slide.id().to_string()), "{id}/{tid}: duplicate slide id");
            for b in slide.all_blocks() {
                assert!(seen.insert(b.id().to_string()), "{id}/{tid}: duplicate block id {}", b.id());
            }
        }
        // The quiz template is a real question slide.
        let quiz = pack["templates"].as_array().unwrap().iter().find(|t| t["category"] == "quiz").unwrap();
        assert_eq!(quiz["slide"]["type"], "quiz", "{id}");
        assert_eq!(quiz["slide"]["question"]["type"], "multiple-choice", "{id}");
    }
}

#[test]
fn every_colour_variable_is_in_the_base_palette() {
    let key = Regex::new(&format!("^{KEY}$")).unwrap();
    for id in PACKS {
        let pack = load(id);
        let base = base_palette(&pack);
        assert!(!base.is_empty(), "{id}: no base palette");
        for k in base.keys() {
            assert!(key.is_match(k), "{id}: bad palette key {k:?}");
        }
        // Everything outside the palette itself: the slides and the rest of the theme.
        let mut theme = pack["theme"].clone();
        theme["colors"]["palette"] = Value::Null;
        let used: BTreeSet<_> = vars_in(&pack["templates"].to_string()).union(&vars_in(&theme.to_string())).cloned().collect();
        assert!(!used.is_empty(), "{id}: no colour variables used");
        for k in &used {
            assert!(base.contains_key(k), "{id}: var(--pd-{k}) is not in the base palette");
        }
        // The fixed palette keys the brief for the first two packs asked for.
        let brief: &[&str] = if id == "trail-guide" { &["ink", "mist", "ground", "line"] } else { &["ink", "body", "ground", "line"] };
        for &k in brief {
            assert!(base.contains_key(k), "{id}: base palette has no {k:?}");
        }
    }
}

#[test]
fn every_colourway_defines_the_keys_that_vary() {
    let hex = Regex::new(r"^#[0-9A-Fa-f]{6}$").unwrap();
    for id in PACKS {
        let pack = load(id);
        let base = base_palette(&pack);
        let ways = pack["colorways"].as_array().unwrap();
        let varying: BTreeSet<String> = ways.iter().flat_map(|c| palette_of(&c["palette"]).into_keys()).collect();
        // Soft Modern also sets `primary` (its deep colour), so the player follows the colourway.
        // Trail Guide is dark in every colourway, so each one moves every colour.
        let want: &[&str] = match id {
            "field-manual" => &["accent"],
            "soft-modern" => &["deep", "main", "primary", "tint"],
            _ => &[
                "accent", "background", "blaze", "contour", "deep", "ground", "ink", "line", "mist", "moss", "panel", "panel-hi", "primary", "surface",
                "text", "text-light",
            ],
        };
        assert_eq!(varying.iter().map(String::as_str).collect::<Vec<_>>(), want, "{id}");
        for c in ways {
            let pal = palette_of(&c["palette"]);
            for k in &varying {
                assert!(pal.contains_key(k), "{id}/{}: missing {k}", c["id"]);
            }
            for (k, v) in &pal {
                assert!(base.contains_key(k), "{id}/{}: {k} is not a base palette key", c["id"]);
                assert!(hex.is_match(v), "{id}/{}: {k}={v}", c["id"]);
            }
        }
        // Every colour that varies is actually used by the slides or the
        // theme (the player, the question panel), and differs between colourways.
        let mut theme = pack["theme"].clone();
        theme["colors"]["palette"] = Value::Null;
        let used: BTreeSet<_> = vars_in(&pack["templates"].to_string()).union(&vars_in(&theme.to_string())).cloned().collect();
        for k in &varying {
            // Fixed theme roles are read by the player chrome and the theme, not only the slides.
            let role = ["primary", "background", "surface", "accent", "text", "text-light"].contains(&k.as_str());
            assert!(used.contains(k) || role, "{id}: slides never use var(--pd-{k})");
            let values: BTreeSet<_> = ways.iter().map(|c| palette_of(&c["palette"])[k].clone()).collect();
            assert_eq!(values.len(), ways.len(), "{id}: colourways share a {k}");
        }
    }
}

#[test]
fn font_and_media_files_exist() {
    for id in PACKS {
        let dir = pack_dir(id);
        let pack = load(id);
        let fonts = pack["fonts"].as_array().unwrap();
        if id == "trail-guide" {
            // Fonts every computer has, so the pack ships none.
            assert!(fonts.is_empty());
            let mut asked = Vec::new();
            collect_families(&pack["templates"], &mut asked);
            collect_families(&pack["theme"], &mut asked);
            for fam in &asked {
                assert!(["Georgia", "Trebuchet MS", "var(--pd-font-heading)", "var(--pd-font-body)"].contains(&fam.as_str()), "{id}: {fam}");
            }
            continue;
        }
        let mut families = BTreeSet::new();
        for f in fonts {
            let url = f["url"].as_str().unwrap();
            assert_eq!(f["source"], "uploaded");
            assert!(url.starts_with("fonts/") && url.ends_with(".woff2"), "{id}: {url}");
            let file = dir.join(url);
            let bytes = fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
            assert_eq!(&bytes[..4], b"wOF2", "{url} is not a woff2 file");
            families.insert(f["family"].as_str().unwrap().to_owned());
        }
        // Each licence sits next to the fonts.
        let licences = fs::read_dir(dir.join("fonts"))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with("OFL"))
            .count();
        assert!(licences >= 1, "{id}: no OFL licence in fonts/");

        // Every font family a slide or the theme asks for is one the pack ships.
        let mut asked = Vec::new();
        collect_families(&pack["templates"], &mut asked);
        collect_families(&pack["theme"], &mut asked);
        assert!(!asked.is_empty());
        for fam in &asked {
            if fam.starts_with("var(--pd-font-") {
                continue;
            }
            assert!(families.contains(fam), "{id}: font family {fam:?} is not in the pack's fonts");
        }

        // Media: any "media/..." path a slide or the theme refers to.
        let mut media = Vec::new();
        strings(&pack["templates"], &|s| s.starts_with("media/"), &mut media);
        strings(&pack["theme"], &|s| s.starts_with("media/"), &mut media);
        for m in media {
            assert!(dir.join(m).is_file(), "{id}: missing media file {m}");
        }
    }
}

/// `fontFamily` values and the theme's `fonts.heading` and `fonts.body`.
fn collect_families(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                match (k.as_str(), x) {
                    // The palette has a "body" colour; it is not a font.
                    ("palette", _) => {}
                    ("fontFamily" | "heading" | "body", Value::String(s)) => out.push(s.clone()),
                    _ => collect_families(x, out),
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|x| collect_families(x, out)),
        _ => {}
    }
}

#[test]
fn templates_validate_as_a_course_in_every_colourway() {
    for id in PACKS {
        let pack = load(id);
        for way in pack["colorways"].as_array().unwrap() {
            let cid = way["id"].as_str().unwrap();
            let slides: Vec<Value> = pack["templates"].as_array().unwrap().iter().map(|t| t["slide"].clone()).collect();
            let count = slides.len();
            let course = json!({
                "id": "00000000-0000-4000-8000-0000000000aa",
                "metadata": { "title": { "en": format!("{id} / {cid}") } },
                "theme": pack["theme"],
                "scenes": [{ "id": "00000000-0000-4000-8000-0000000000bb", "name": "Templates", "slides": slides }],
            });
            let course = Course::from_json(&course.to_string()).unwrap_or_else(|e| panic!("{id}/{cid}: {e}"));
            assert_eq!(course.slides().count(), count);
        }
    }
}

/// Packs written before the rename say `podiumThemePack`; they still read.
#[test]
fn the_old_format_key_is_still_read() {
    let json = include_str!("../testdata/sample/theme.json").replace("scormcraftThemePack", "podiumThemePack");
    let pack = scormcraft_theme_packs::ThemePack::from_json(&json).expect("reads");
    assert_eq!(pack.scormcraft_theme_pack, 1);
}

#[path = "../pack_json.rs"]
mod pack_json;

#[test]
fn packing_json_changes_only_the_space_between_its_parts() {
    let json = "{\n  \"a b\": [ 1, 2 ],\n\t\"quote \\\" and  \\\\\": \"two  spaces\\n\" ,\r\n \"x\" : \"\\\\\" }";
    let packed = pack_json::pack(json);
    assert_eq!(packed, r#"{"a b":[1,2],"quote \" and  \\":"two  spaces\n","x":"\\"}"#);
    let same = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
    assert_eq!(same(json), same(&packed));
}
