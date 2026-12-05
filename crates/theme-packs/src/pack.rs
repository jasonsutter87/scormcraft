//! The theme pack document: `theme.json` inside a `.scormcrafttheme` file.
//!
//! A pack carries a course theme (colours, fonts, chrome), colourways (named
//! palettes that recolour everything built on `var(--pd-<name>)`), the fonts
//! it needs, and slide templates the studio offers on New slide.
//!
//! In a stored pack the font and media paths point at the organisation's
//! uploaded assets (`media/<id>.woff2`); in a file they are
//! `fonts/<name>` and `media/<name>` inside the zip.

use std::collections::{BTreeMap, BTreeSet};

use scormcraft_core::limits::{MAX_NAME, MAX_TEXT};
use scormcraft_core::schema::{is_pack_id, Course, FontEntry, FontRegistry, FontSource, Slide, SlideKind, StageSize, Theme};
use scormcraft_core::{is_safe_asset_path, is_theme_color_key, Color, Id, SafeKey, Validate, Validator};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The value of `scormcraftThemePack` this build reads and writes.
pub const FORMAT_VERSION: u32 = 1;

pub const MAX_COLORWAYS: usize = 24;
pub const MAX_FONTS: usize = 16;
pub const MAX_TEMPLATES: usize = 100;
/// Longest `$schema` URL.
pub const MAX_SCHEMA_URL: usize = 2048;
/// Most colours in a colourway; the same bound as a theme palette.
pub const MAX_PALETTE: usize = scormcraft_core::schema::MAX_PALETTE;

/// What kind of slide a template is, for grouping on New slide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TemplateCategory {
    Series,
    Cover,
    Divider,
    Concept,
    Steps,
    Checklist,
    Quiz,
    Summary,
    Other,
}

impl TemplateCategory {
    pub const ALL: [TemplateCategory; 9] = [
        Self::Series,
        Self::Cover,
        Self::Divider,
        Self::Concept,
        Self::Steps,
        Self::Checklist,
        Self::Quiz,
        Self::Summary,
        Self::Other,
    ];

    /// The name in JSON (`"steps"`), and after `Layout: ` in a layout.
    pub fn key(self) -> &'static str {
        match self {
            Self::Series => "series",
            Self::Cover => "cover",
            Self::Divider => "divider",
            Self::Concept => "concept",
            Self::Steps => "steps",
            Self::Checklist => "checklist",
            Self::Quiz => "quiz",
            Self::Summary => "summary",
            Self::Other => "other",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Series => mark("Series"),
            Self::Cover => mark("Cover"),
            Self::Divider => mark("Divider"),
            Self::Concept => mark("Concept"),
            Self::Steps => mark("Steps"),
            Self::Checklist => mark("Checklist"),
            Self::Quiz => mark("Quiz"),
            Self::Summary => mark("Summary"),
            Self::Other => mark("Other"),
        }
    }
}

/// A named palette. Applying it merges `palette` over the theme's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Colorway {
    /// `[a-z0-9-]{1,64}`, unique within the pack.
    pub id: String,
    pub name: String,
    /// Colours by name: `var(--pd-<name>)` anywhere in the course. A name
    /// matching a fixed theme colour (`accent`, `background`, `text-light`,
    /// ...) replaces that colour too.
    pub palette: BTreeMap<String, Color>,
}

/// A slide the author can insert. Its ids are replaced on insert.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackTemplate {
    /// `[a-z0-9-]{1,64}`, unique within the pack.
    pub id: String,
    pub name: String,
    pub category: TemplateCategory,
    #[serde(default)]
    pub description: String,
    pub slide: Slide,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThemePack {
    /// The URL of the JSON Schema, for editors that check `theme.json` as it
    /// is written. SCORMCraft doesn't read it.
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// The format version: always `1`.
    /// Files written before the rename say `podiumThemePack`; that is read too.
    #[serde(alias = "podiumThemePack")]
    pub scormcraft_theme_pack: u32,
    /// `[a-z0-9-]{1,64}`. Importing the same id again replaces the pack when
    /// the version is newer.
    pub id: String,
    pub name: String,
    /// `major.minor.patch`.
    pub version: String,
    #[serde(default)]
    pub description: String,
    pub theme: Theme,
    #[serde(default)]
    pub colorways: Vec<Colorway>,
    #[serde(default)]
    pub fonts: Vec<FontEntry>,
    #[serde(default)]
    pub templates: Vec<PackTemplate>,
}

impl ThemePack {
    /// The pack's JSON form, as `theme.json` holds it.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a pack serializes")
    }

    pub fn from_json(json: &str) -> Result<Self, PackFormatError> {
        let de = &mut serde_json::Deserializer::from_str(json);
        serde_path_to_error::deserialize(de)
            .map_err(|e| PackFormatError { path: e.path().to_string(), message: e.into_inner().to_string() })
    }

    pub fn colorway(&self, id: &str) -> Option<&Colorway> {
        self.colorways.iter().find(|c| c.id == id)
    }

    /// The pack's layout for a category (see [`crate::layout`]), if it has one.
    pub fn layout(&self, category: TemplateCategory) -> Option<&Slide> {
        self.templates.iter().map(|t| &t.slide).find(|s| crate::layout::layout_category(s) == Some(category))
    }

    /// Whether the pack lays slides out: it has at least one layout.
    pub fn has_layouts(&self) -> bool {
        self.templates.iter().any(|t| crate::layout::layout_category(&t.slide).is_some())
    }

    pub fn template(&self, id: &str) -> Option<&PackTemplate> {
        self.templates.iter().find(|t| t.id == id)
    }

    /// The pack's theme with a colourway applied: its palette merged over the
    /// theme's, and `pack` pointing back here. With no colourway named, the
    /// first one is used when the pack has any.
    pub fn themed(&self, colorway: Option<&str>) -> Theme {
        let mut theme = self.theme.clone();
        let way = match colorway {
            Some(id) => self.colorway(id),
            None => self.colorways.first(),
        };
        if let Some(way) = way {
            theme.colors.apply_palette(&way.palette);
        }
        theme.pack = Some(scormcraft_core::schema::ThemePackRef {
            id: self.id.clone(),
            version: self.version.clone(),
            colorway: way.map(|w| w.id.clone()),
        });
        theme
    }

    /// Every file path (`fonts/…`, `media/…`) the pack refers to.
    pub fn referenced_files(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        walk_strings(&serde_json::to_value(self).expect("a pack serializes"), &mut |s| {
            if is_file_ref(s) {
                out.insert(s.to_owned());
            }
        });
        out
    }

    /// A copy with every file path found in `paths` replaced by its value.
    pub fn with_paths_replaced(&self, paths: &BTreeMap<String, String>) -> ThemePack {
        let mut v = serde_json::to_value(self).expect("a pack serializes");
        replace_strings(&mut v, paths);
        serde_json::from_value(v).expect("a pack with replaced paths still decodes")
    }
}

/// The locale templates are written in. A pack's text is English; see
/// [`in_locale`].
pub const TEMPLATE_LOCALE: &str = "en";

/// A one-slide course for drawing `slide` as it would look in a course with
/// this `theme`, `fonts` and stage size: a template's thumbnail.
pub fn preview_course(slide: &Slide, theme: &Theme, fonts: &FontRegistry, stage: StageSize) -> Course {
    let doc = json!({
        "id": Id::new(),
        "metadata": { "title": { "en": "Preview" } },
        "scenes": [{ "id": Id::new(), "name": "Preview", "slides": [slide] }],
    });
    let mut course: Course = serde_json::from_value(doc).expect("a checked template slide decodes");
    course.theme = theme.clone();
    course.fonts = fonts.clone();
    course.stage_size = stage;
    course
}

/// The fonts of a pack as a course font registry, keyed by font id.
pub fn font_registry(fonts: &[FontEntry]) -> FontRegistry {
    fonts.iter().filter_map(|f| Some((SafeKey::try_from(f.id.to_string()).ok()?, f.clone()))).collect()
}

/// `slide` with its English text filed under `locale` instead, for a course
/// written in another language. A slide that already has text for `locale`,
/// or a course in English, is returned as it is.
pub fn in_locale(slide: &Slide, locale: &str) -> Slide {
    fn rekey(v: &mut Value, locale: &str) {
        match v {
            Value::Object(m) => {
                if !m.contains_key(locale) {
                    if let Some(text) = m.remove(TEMPLATE_LOCALE) {
                        m.insert(locale.to_owned(), text);
                    }
                }
                m.values_mut().for_each(|v| rekey(v, locale));
            }
            Value::Array(a) => a.iter_mut().for_each(|v| rekey(v, locale)),
            _ => {}
        }
    }
    if locale == TEMPLATE_LOCALE {
        return slide.clone();
    }
    let mut v = serde_json::to_value(slide).expect("a slide serializes");
    rekey(&mut v, locale);
    serde_json::from_value(v).expect("a re-keyed slide decodes")
}

/// `theme.json` isn't a theme pack: where, and why.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}{message}", if path.is_empty() || path == "." { String::new() } else { format!("{path}: ") })]
pub struct PackFormatError {
    pub path: String,
    pub message: String,
}

/// A string that names a file in the pack: `media/…` or `fonts/…`, one
/// token long, so prose and markup that merely begin that way don't count.
fn is_file_ref(s: &str) -> bool {
    (s.starts_with("media/") || s.starts_with("fonts/"))
        && s.len() <= 256
        && !s.contains(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '(' | ')'))
}

fn walk_strings(v: &Value, f: &mut impl FnMut(&str)) {
    match v {
        Value::String(s) => f(s),
        Value::Array(a) => a.iter().for_each(|v| walk_strings(v, f)),
        Value::Object(m) => m.values().for_each(|v| walk_strings(v, f)),
        _ => {}
    }
}

fn replace_strings(v: &mut Value, paths: &BTreeMap<String, String>) {
    match v {
        Value::String(s) => {
            if let Some(to) = paths.get(s.as_str()) {
                *s = to.clone();
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|v| replace_strings(v, paths)),
        Value::Object(m) => m.values_mut().for_each(|v| replace_strings(v, paths)),
        _ => {}
    }
}

/// `major.minor.patch`, as numbers.
pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.split('.');
    let mut next = || -> Option<u64> {
        let p = it.next()?;
        if p.is_empty() || p.len() > 9 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        p.parse().ok()
    };
    let out = (next()?, next()?, next()?);
    it.next().is_none().then_some(out)
}

/// Whether `new` is a later version than `old`. Unparseable versions never are.
pub fn is_newer(new: &str, old: &str) -> bool {
    matches!((parse_version(new), parse_version(old)), (Some(n), Some(o)) if n > o)
}

impl Validate for Colorway {
    fn validate(&self, v: &mut Validator) {
        if !is_pack_id(&self.id) {
            v.error("id", "must be 1-64 lowercase letters, digits or hyphens");
        }
        v.len_between("name", &self.name, 1, MAX_NAME);
        v.count("palette", self.palette.len(), 1, MAX_PALETTE);
        for k in self.palette.keys() {
            if !is_theme_color_key(k) {
                v.error(&format!("palette/{k}"), "not a colour name ([a-z][a-z0-9-]{0,31})");
            }
        }
    }
}

impl Validate for PackTemplate {
    fn validate(&self, v: &mut Validator) {
        if !is_pack_id(&self.id) {
            v.error("id", "must be 1-64 lowercase letters, digits or hyphens");
        }
        v.len_between("name", &self.name, 1, MAX_NAME);
        v.max_len("description", &self.description, MAX_TEXT);
        if matches!(self.slide.kind, SlideKind::QuizPool { .. }) {
            v.error("slide/type", "a template can't be a quiz-pool slide: it would point at a pool the course doesn't have");
        }
        // The slide on its own in a throwaway course, so everything the
        // course checks (references between triggers, layers, timelines and
        // blocks) is checked too.
        let course = json!({
            "id": Id::new(),
            "metadata": { "title": { "en": "Template" } },
            "scenes": [{ "id": Id::new(), "name": "Template", "slides": [self.slide.clone()] }],
        });
        crate::layout::check(&self.slide, self.category, v);
        if let Err(e) = Course::from_value(course) {
            match e {
                scormcraft_core::schema::CourseError::Invalid(errs) => {
                    for issue in errs.0 {
                        // `/scenes/0/slides/0/…` becomes `/slide/…`.
                        let rest = issue.path.strip_prefix("/scenes/0/slides/0").unwrap_or(&issue.path);
                        v.error(&format!("slide{rest}"), issue.message);
                    }
                }
                other => v.error("slide", other.to_string()),
            }
        }
    }
}

impl Validate for ThemePack {
    fn validate(&self, v: &mut Validator) {
        self.validate_as(v, false);
    }
}

impl ThemePack {
    /// Check a pack as the server stores it: the same rules, with font and
    /// media paths already pointing at uploaded assets.
    pub fn check_stored(&self) -> Result<(), scormcraft_core::ValidationErrors> {
        let mut v = Validator::default();
        self.validate_as(&mut v, true);
        v.finish()
    }

    fn validate_as(&self, v: &mut Validator, stored: bool) {
        if self.scormcraft_theme_pack != FORMAT_VERSION {
            v.error("scormcraftThemePack", format!("this build reads format {FORMAT_VERSION}, the file says {}", self.scormcraft_theme_pack));
        }
        if !is_pack_id(&self.id) {
            v.error("id", "must be 1-64 lowercase letters, digits or hyphens");
        }
        v.len_between("name", &self.name, 1, MAX_NAME);
        if parse_version(&self.version).is_none() {
            v.error("version", "must be major.minor.patch, e.g. 1.0.0");
        }
        v.max_len("description", &self.description, MAX_TEXT);
        if let Some(s) = &self.schema {
            v.max_len("$schema", s, MAX_SCHEMA_URL);
        }
        v.nested("theme", &self.theme);
        if self.theme.pack.is_some() {
            v.error("theme/pack", "leave out: the studio sets it when the pack is applied");
        }

        v.each("colorways", &self.colorways, MAX_COLORWAYS);
        v.unique_by("colorways", &self.colorways, |c| c.id.clone(), "colorway id");

        v.count("fonts", self.fonts.len(), 0, MAX_FONTS);
        v.at("fonts", |v| {
            for (i, f) in self.fonts.iter().enumerate() {
                v.at(i, |v| {
                    f.validate(v);
                    if f.source != FontSource::Uploaded {
                        v.error("source", "must be \"uploaded\": a pack carries its font files");
                    }
                    match f.url.as_deref() {
                        Some(u) if is_font_path(u) => {}
                        Some(u) if stored && is_safe_asset_path(u) && u.starts_with("media/") => {}
                        _ => v.error("url", "must be a font file inside the pack, like \"fonts/Name.woff2\""),
                    }
                    if f.asset_id.is_some() {
                        v.error("assetId", "leave out: the server sets it");
                    }
                });
            }
        });
        v.unique_by("fonts", &self.fonts, |f| f.id.clone(), "font id");

        v.each("templates", &self.templates, MAX_TEMPLATES);
        v.unique_by("templates", &self.templates, |t| t.id.clone(), "template id");
    }
}

/// `fonts/<file>.woff2|woff|ttf|otf`, a safe path.
pub fn is_font_path(p: &str) -> bool {
    is_safe_asset_path(p)
        && p.strip_prefix("fonts/").is_some_and(|f| !f.contains('/'))
        && matches!(p.rsplit('.').next(), Some("woff2" | "woff" | "ttf" | "otf"))
}

/// English shown in the studio, which translates it where it is shown
/// (`crates/i18n` collects every `mark("…")`).
const fn mark(en: &'static str) -> &'static str {
    en
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(is_newer("1.10.0", "1.9.9"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("1.0.0", "1.0.1"));
        assert!(!is_newer("1.0", "0.9.0"));
        assert!(!is_newer("1.0.0-beta", "0.9.0"));
        assert_eq!(parse_version("2.0.13"), Some((2, 0, 13)));
        assert_eq!(parse_version("1.2.3.4"), None);
    }

    #[test]
    fn only_whole_tokens_count_as_file_references() {
        assert!(is_file_ref("media/cat.png"));
        assert!(is_file_ref("fonts/A-Variable.woff2"));
        assert!(!is_file_ref("media/ cat.png"));
        assert!(!is_file_ref("media/a.png\">x"));
        assert!(!is_file_ref("see media/cat.png"));
        assert!(!is_file_ref("https://x.com/media/a.png"));
    }
}
