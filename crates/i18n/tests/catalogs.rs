//! Every catalog matches its source (the studio's, or the player's): each `tr("…")`, `trf!("…")` and
//! `mark("…")` there has a translation, each translation keeps its English's
//! `{name}`s, and no catalog keeps text the studio no longer says.
//!
//! After adding or changing studio text, run
//! `SCORMCRAFT_I18N_UPDATE=1 cargo test -p scormcraft-i18n --test catalogs`:
//! it adds the new English to every catalog with an empty translation and
//! drops what is gone, keeping every translation that still applies. Then
//! fill in the empty ones.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use scormcraft_i18n::{placeholders, Domain, Lang};

/// Where each domain's translatable text lives.
fn sources(domain: Domain) -> &'static [&'static str] {
    match domain {
        Domain::Studio => &["../../apps/studio/src", "../designs/src", "../theme-packs/src"],
        Domain::Player => &["../player-ui/src"],
    }
}
/// The calls whose first argument is English to translate.
const CALLS: &[&str] = &["tr(", "trf!(", "mark("];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let p = entry.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

/// The string literal at the start of `s` (which begins with `"`), unescaped.
fn literal(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = s.strip_prefix('"')?.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                '0' => out.push('\0'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                '\'' => out.push('\''),
                'u' => {
                    let rest: String = chars.by_ref().take_while(|c| *c != '}').collect();
                    let hex = rest.trim_start_matches('{');
                    out.push(char::from_u32(u32::from_str_radix(hex, 16).ok()?)?);
                }
                '\n' => {
                    // A line continuation: skip the next line's leading space.
                    let rest: String = chars.clone().collect();
                    let skip = rest.len() - rest.trim_start().len();
                    for _ in 0..rest[..skip].chars().count() {
                        chars.next();
                    }
                }
                _ => return None,
            },
            c => out.push(c),
        }
    }
    None
}

/// Every English text a domain asks to translate, with where it was seen.
fn english(domain: Domain) -> BTreeMap<String, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for dir in sources(domain) {
        rust_files(&root.join(dir), &mut files);
    }
    files.sort();
    let mut found = BTreeMap::new();
    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        for call in CALLS {
            let mut from = 0;
            while let Some(i) = text[from..].find(call) {
                let at = from + i;
                from = at + call.len();
                // `tr(` must be the whole name, not the end of `attr(`.
                let before = text[..at].chars().next_back();
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let args = text[from..].trim_start();
                if let Some(s) = args.starts_with('"').then(|| literal(args)).flatten() {
                    let line = text[..at].lines().count();
                    let rel = file.strip_prefix(root).unwrap_or(&file).display().to_string();
                    found.entry(s).or_insert(format!("{rel}:{line}"));
                }
            }
        }
    }
    found
}

fn catalog_path(domain: Domain, lang: Lang) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("catalogs").join(domain.dir()).join(format!("{}.json", lang.tag()))
}

fn read_catalog(domain: Domain, lang: Lang) -> BTreeMap<String, String> {
    serde_json::from_str(&fs::read_to_string(catalog_path(domain, lang)).unwrap()).expect("catalog is a JSON object of strings")
}

#[test]
fn studio_catalogs_match_the_studio() {
    check(Domain::Studio);
}

#[test]
fn player_catalogs_match_the_player() {
    check(Domain::Player);
}

fn check(domain: Domain) {
    let english = english(domain);
    assert!(english.len() > 10, "the scan found almost nothing; are the sources right?");
    let update = std::env::var_os("SCORMCRAFT_I18N_UPDATE").is_some();
    let mut problems = Vec::new();
    for &lang in domain.langs().iter().filter(|l| **l != Lang::En) {
        let mut catalog = read_catalog(domain, lang);
        if update {
            catalog.retain(|k, _| english.contains_key(k));
            for k in english.keys() {
                catalog.entry(k.clone()).or_default();
            }
            let mut json = serde_json::to_string_pretty(&catalog).unwrap();
            json.push('\n');
            fs::write(catalog_path(domain, lang), json).unwrap();
        }
        let keys: BTreeSet<&String> = catalog.keys().collect();
        for (en, at) in &english {
            match catalog.get(en) {
                None => problems.push(format!("{}: missing {en:?} ({at})", lang.tag())),
                Some(t) if t.trim().is_empty() => problems.push(format!("{}: untranslated {en:?} ({at})", lang.tag())),
                Some(t) if placeholders(t) != placeholders(en) => {
                    problems.push(format!("{}: {t:?} must use the same {{names}} as {en:?}", lang.tag()))
                }
                Some(_) => {}
            }
        }
        for k in keys.into_iter().filter(|k| !english.contains_key(*k)) {
            problems.push(format!("{}: {k:?} is no longer used", lang.tag()));
        }
    }
    let shown: Vec<_> = problems.iter().take(40).cloned().collect();
    assert!(
        problems.is_empty(),
        "{} {domain:?} catalog problems (run with SCORMCRAFT_I18N_UPDATE=1 to add and drop keys):\n{}",
        problems.len(),
        shown.join("\n")
    );
}

#[test]
fn literals_unescape_like_rust() {
    assert_eq!(literal(r#""Appearance\u{2026}" rest"#).as_deref(), Some("Appearance\u{2026}"));
    assert_eq!(literal(r#""say \"hi\"\n""#).as_deref(), Some("say \"hi\"\n"));
}
