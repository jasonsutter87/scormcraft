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

use scormcraft_core::limits::{MAX_NAME, MAX_SLIDE_BLOCKS, MAX_SLIDE_BLURS, MAX_SLIDE_WEIGHT, MAX_TEXT};
use scormcraft_core::schema::expand::Expansion;
use scormcraft_core::schema::{is_pack_id, Block, BlockKind, Component, Course, FontEntry, FontRegistry, FontSource, Slide, SlideKind, StageSize, Theme};
use scormcraft_core::{is_safe_asset_path, is_theme_color_key, Color, Id, LocaleKey, SafeKey, Validate, Validator};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The value of `scormcraftThemePack` this build reads and writes.
pub const FORMAT_VERSION: u32 = 1;

pub const MAX_COLORWAYS: usize = 24;
pub const MAX_FONTS: usize = 16;
pub const MAX_TEMPLATES: usize = 100;
pub const MAX_COMPONENTS: usize = 100;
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
    /// Objects saved once and placed anywhere. Templates may use them; a
    /// course gets the ones it uses. Added in SCORMCraft 0.2.2.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<Component>,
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

    /// The pack's components that `blocks` draw, the ones inside those
    /// included.
    pub fn components_in<'a>(&'a self, blocks: impl IntoIterator<Item = &'a Block>) -> Vec<Component> {
        let mut used: BTreeSet<&Id> = BTreeSet::new();
        let mut next: Vec<&Block> = blocks.into_iter().collect();
        while let Some(top) = next.pop() {
            top.walk(&mut |b| {
                let BlockKind::ComponentInstance { component_id, .. } = &b.kind else { return };
                if let Some(c) = self.components.iter().find(|c| &c.id == component_id) {
                    if used.insert(&c.id) {
                        next.extend(&c.blocks);
                    }
                }
            });
        }
        self.components.iter().filter(|c| used.contains(&c.id)).cloned().collect()
    }

    /// The components a template's slide draws.
    pub fn components_of(&self, slide: &Slide) -> Vec<Component> {
        self.components_in(slide.all_blocks())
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
/// this `theme`, `fonts`, `components` and stage size: a template's thumbnail.
pub fn preview_course(slide: &Slide, theme: &Theme, fonts: &FontRegistry, components: Vec<Component>, stage: StageSize) -> Course {
    let doc = json!({
        "id": Id::new(),
        "metadata": { "title": { "en": "Preview" } },
        "scenes": [{ "id": Id::new(), "name": "Preview", "slides": [slide] }],
    });
    let mut course: Course = serde_json::from_value(doc).expect("a checked template slide decodes");
    course.theme = theme.clone();
    course.fonts = fonts.clone();
    course.components = components;
    course.stage_size = stage;
    course
}

/// The fonts of a pack as a course font registry, keyed by font id.
pub fn font_registry(fonts: &[FontEntry]) -> FontRegistry {
    fonts.iter().filter_map(|f| Some((SafeKey::try_from(f.id.to_string()).ok()?, f.clone()))).collect()
}

/// A template's slide or a component with its English text filed under
/// `locale` instead, for a course written in another language. Text that is
/// already there for `locale` stays, and a course in English changes nothing.
pub fn in_locale<T: Clone + Serialize + serde::de::DeserializeOwned>(item: &T, locale: &str) -> T {
    moved_locale(item, TEMPLATE_LOCALE, locale)
}

/// The other way round: text in `locale` filed as English, for putting part
/// of a course into a pack.
pub fn from_locale<T: Clone + Serialize + serde::de::DeserializeOwned>(item: &T, locale: &str) -> T {
    moved_locale(item, locale, TEMPLATE_LOCALE)
}

fn moved_locale<T: Clone + Serialize + serde::de::DeserializeOwned>(item: &T, from: &str, to: &str) -> T {
    fn rekey(v: &mut Value, from: &str, to: &str) {
        match v {
            Value::Object(m) => {
                // Only maps by language: an object's own field can be spelled
                // like one (`id` is Indonesian).
                if !m.contains_key(to) && m.keys().all(|k| LocaleKey::try_from(k.as_str()).is_ok()) {
                    if let Some(text) = m.remove(from) {
                        m.insert(to.to_owned(), text);
                    }
                }
                m.values_mut().for_each(|v| rekey(v, from, to));
            }
            Value::Array(a) => a.iter_mut().for_each(|v| rekey(v, from, to)),
            _ => {}
        }
    }
    if from == to {
        return item.clone();
    }
    let mut v = serde_json::to_value(item).expect("part of a course serializes");
    rekey(&mut v, from, to);
    serde_json::from_value(v).unwrap_or_else(|_| item.clone())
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

impl PackTemplate {
    /// `stubs` are the pack's components without their blocks, so a template
    /// may use one and checking many templates stays cheap.
    fn validate_in(&self, stubs: &[Component], sizes: &Expansion, v: &mut Validator) {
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
            "components": stubs,
        });
        let cost = sizes.parts_cost(&self.slide, None);
        let drawn = cost.objects;
        if cost.weight > MAX_SLIDE_WEIGHT || cost.blurs > MAX_SLIDE_BLURS {
            v.error("slide/blocks", "holds too much to show, its components included");
        }
        if drawn > MAX_SLIDE_BLOCKS as u64 {
            v.error("slide/blocks", format!("draws more than {MAX_SLIDE_BLOCKS} objects with its components"));
        }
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

        check_fonts(&self.fonts, stored, v);

        v.count("components", self.components.len(), 0, MAX_COMPONENTS);
        v.count("templates", self.templates.len(), 0, MAX_TEMPLATES);
        // Each template is checked beside every component, so a pack over
        // either limit is refused before that work, not after it.
        if self.components.len() > MAX_COMPONENTS || self.templates.len() > MAX_TEMPLATES {
            return;
        }
        self.validate_components(v);
        let stubs: Vec<Component> = self.components.iter().map(|c| Component { blocks: vec![], ..c.clone() }).collect();
        let sizes = Expansion::from_components(&self.components);
        v.at("templates", |v| {
            for (i, t) in self.templates.iter().enumerate() {
                v.at(i, |v| t.validate_in(&stubs, &sizes, v));
            }
        });
        v.unique_by("templates", &self.templates, |t| t.id.clone(), "template id");
    }
}

impl ThemePack {
    /// The components in a throwaway course, so everything a course checks
    /// about them (ids, sizes, one inside itself) is checked too.
    fn validate_components(&self, v: &mut Validator) {
        if self.components.is_empty() {
            return;
        }
        let course = json!({
            "id": Id::new(),
            "metadata": { "title": { "en": "Components" } },
            "scenes": [{ "id": Id::new(), "name": "Components", "slides": [{ "id": Id::new(), "name": "Empty", "type": "content" }] }],
            "components": self.components,
        });
        match Course::from_value(course) {
            Ok(_) => {}
            Err(scormcraft_core::schema::CourseError::Invalid(errs)) => {
                for issue in errs.0 {
                    v.error(issue.path.trim_start_matches('/'), issue.message);
                }
            }
            Err(other) => v.error("components", other.to_string()),
        }
    }
}

/// The fonts a pack or a skin carries. One that is `stored` on a server has
/// them among its media.
pub(crate) fn check_fonts(fonts: &[FontEntry], stored: bool, v: &mut Validator) {
    v.count("fonts", fonts.len(), 0, MAX_FONTS);
    v.at("fonts", |v| {
        for (i, f) in fonts.iter().enumerate() {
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
    v.unique_by("fonts", fonts, |f| f.id.clone(), "font id");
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
    fn a_language_spelled_like_a_field_leaves_the_field_alone() {
        let slide: Slide = serde_json::from_value(json!({ "id": Id::new(), "name": "S", "type": "content", "blocks": [
            { "id": Id::new(), "type": "text", "content": { "id": "Halo" }, "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } },
            { "id": Id::new(), "type": "video", "src": "media/a.mp4", "captions": { "id": "media/a.vtt" }, "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } }
        ] })).unwrap();
        let english = from_locale(&slide, "id");
        let json = serde_json::to_string(&english).unwrap();
        assert!(json.contains(r#"{"en":"Halo"}"#) && json.contains(r#"{"en":"media/a.vtt"}"#), "{json}");
        assert_eq!(english.id(), slide.id());
        assert_eq!(in_locale(&english, "id"), slide);
    }

    #[test]
    fn a_pack_with_too_many_templates_and_components_is_refused_at_once() {
        let id = |kind: u32, i: usize| format!("{kind:08x}-0000-4000-8000-{i:012x}");
        let pack: ThemePack = serde_json::from_value(json!({
            "scormcraftThemePack": 1, "id": "big", "name": "Big", "version": "1.0.0", "theme": { "id": "big", "name": "Big" },
            "templates": (0..8_000).map(|i| json!({ "id": format!("t{i}"), "name": "T", "category": "other", "slide": { "id": id(1, i), "name": "S", "type": "content" } })).collect::<Vec<_>>(),
            "components": (0..8_000).map(|i| json!({ "id": id(2, i), "name": "C", "width": 10, "height": 10, "blocks": [] })).collect::<Vec<_>>(),
        }))
        .unwrap();
        let start = std::time::Instant::now();
        let issues = pack.check().unwrap_err().0;
        assert!(["/templates", "/components"].iter().all(|p| issues.iter().any(|i| i.path == *p)), "{issues:?}");
        assert!(start.elapsed().as_secs() < 2, "took {:?}", start.elapsed());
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
