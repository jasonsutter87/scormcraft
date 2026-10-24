//! Checks the theme packs under `packs/`: the files parse, every template slide
//! is a real Podium slide, every `var(--pd-key)` colour is defined, every font
//! and media file exists, and each template validates as part of a course.
//!
//! Colour variables: `Color` validation does not accept `var(--pd-key)` yet (the
//! import and render work adds it, with the `palette` field on `ThemeColors`).
//! Until that lands, the validation test is a shim. It replaces each
//! `var(--pd-key)` with the palette's hex colour (the base palette overridden by
//! one colourway) and then runs the full `Course` validator on the result. When
//! `Color` accepts the variables, drop the substitution and validate the pack
//! as written.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use podium_core::schema::{Course, Slide};
use regex::Regex;
use serde_json::{json, Value};

const PACKS: [&str; 2] = ["field-manual", "soft-modern"];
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
    rx.captures_iter(text).map(|c| c[1].to_owned()).collect()
}

fn substitute(text: &str, palette: &BTreeMap<String, String>) -> String {
    let rx = Regex::new(&format!(r"var\(--pd-({KEY})\)")).unwrap();
    rx.replace_all(text, |c: &regex::Captures| {
        palette.get(&c[1]).cloned().unwrap_or_else(|| panic!("--pd-{} is not defined", &c[1]))
    })
    .into_owned()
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
        assert_eq!(pack["podiumThemePack"], 1, "{id}");
        assert_eq!(pack["id"], id);
        assert!(semver.is_match(pack["version"].as_str().unwrap()), "{id} version");
        assert!(!pack["name"].as_str().unwrap().is_empty() && !pack["description"].as_str().unwrap().is_empty());
        assert_eq!(pack["theme"]["id"], id);

        let templates = pack["templates"].as_array().unwrap();
        let ids: Vec<_> = templates.iter().map(|t| t["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["series", "cover", "divider", "concept", "steps", "checklist", "quiz", "summary"], "{id}");
        for t in templates {
            assert!(CATEGORIES.contains(&t["category"].as_str().unwrap()), "{id}/{}", t["id"]);
            assert!(!t["name"].as_str().unwrap().is_empty() && !t["description"].as_str().unwrap().is_empty());
        }

        let ways: Vec<_> = pack["colourways"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
        assert_eq!(ways, ["housing", "volunteering", "safety", "life"], "{id}");
    }
}

#[test]
fn every_template_slide_is_a_podium_slide() {
    for id in PACKS {
        let pack = load(id);
        let mut seen = BTreeSet::new();
        for t in pack["templates"].as_array().unwrap() {
            let tid = t["id"].as_str().unwrap();
            // Shim, as below: `Color` rejects var(--pd-key) until the import work lands.
            let text = substitute(&t["slide"].to_string(), &base_palette(&pack));
            let slide: Slide = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{id}/{tid}: {e}"));
            assert!(!slide.all_blocks().is_empty(), "{id}/{tid} has no blocks");
            // Ids stay unique across the pack so all templates can sit in one course.
            assert!(seen.insert(slide.id().to_string()), "{id}/{tid}: duplicate slide id");
            for b in slide.all_blocks() {
                assert!(seen.insert(b.id().to_string()), "{id}/{tid}: duplicate block id {}", b.id());
            }
        }
        // The quiz template is a real question slide.
        let quiz = pack["templates"].as_array().unwrap().iter().find(|t| t["id"] == "quiz").unwrap();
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
        // The fixed palette keys the brief asks for.
        for k in ["ink", "body", "ground", "line"] {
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
        let ways = pack["colourways"].as_array().unwrap();
        let varying: BTreeSet<String> = ways.iter().flat_map(|c| palette_of(&c["palette"]).into_keys()).collect();
        let want: &[&str] = if id == "field-manual" { &["accent"] } else { &["deep", "main", "tint"] };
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
        // Every colour that varies is actually used by the slides, and every
        // varying colour used differs between colourways.
        let used = vars_in(&pack["templates"].to_string());
        for k in &varying {
            assert!(used.contains(k), "{id}: slides never use var(--pd-{k})");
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
        assert!(!fonts.is_empty());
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
        let base = base_palette(&pack);
        for way in pack["colourways"].as_array().unwrap() {
            let mut palette = base.clone();
            palette.extend(palette_of(&way["palette"]));
            let cid = way["id"].as_str().unwrap();

            // The shim: var(--pd-key) becomes the palette colour, in the theme and the slides.
            let theme: Value = serde_json::from_str(&substitute(&pack["theme"].to_string(), &palette)).unwrap();
            let slides: Value = serde_json::from_str(&substitute(
                &Value::Array(pack["templates"].as_array().unwrap().iter().map(|t| t["slide"].clone()).collect()).to_string(),
                &palette,
            ))
            .unwrap();
            let count = slides.as_array().unwrap().len();
            let course = json!({
                "id": "00000000-0000-4000-8000-0000000000aa",
                "metadata": { "title": { "en": format!("{id} / {cid}") } },
                "theme": theme,
                "scenes": [{ "id": "00000000-0000-4000-8000-0000000000bb", "name": "Templates", "slides": slides }],
            });
            let course = Course::from_json(&course.to_string()).unwrap_or_else(|e| panic!("{id}/{cid}: {e}"));
            assert_eq!(course.slides().count(), count);
        }
    }
}
