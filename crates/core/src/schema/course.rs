//! The course document root: metadata, theme, navigation, scoring, and the
//! course-wide integrity checks.
//!
//! Tenancy and the asset library are not part of the document. They are
//! server records; a course refers to assets by path or id.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::a11y::A11yConfig;
use super::blocks::{Block, BlockKind, Character, Component, SlideMaster, BUILTIN_STATES};
use super::interactions::{
    BranchingPath, CompletionConfig, QuestionPool, TriggerAction, TriggerEvent, Variable,
};
use super::media::{validate_map, FontRegistry};
use super::primitives::{FontWeight, LocalizedString};
use super::slides::{PlayerConfig, Scene, Slide, SlideKind};
use super::styling::{BackgroundStack, Fill, VerticalAlign};
use crate::limits::*;
use crate::types::{now, Color, Id, LocaleKey, MediaSrc, Timestamp};
use crate::validate::{Validate, ValidationErrors, Validator};

/// Version of the course JSON format this build writes, as semver.
///
/// Bump the minor version for additive changes (new optional fields, new
/// enum values) and the major version for anything an older reader would
/// misread. Nothing reads it back yet: every stored document is 1.0.0, and
/// the first major bump needs an upgrade step that runs before decoding (see
/// `docs/decisions/0001-course-format-stability.md`).
pub const SCHEMA_VERSION: &str = "1.0.0";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ScoringMode {
    #[default]
    Graded,
    KnowledgeCheck,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ScoringConfig {
    pub mode: ScoringMode,
    pub passing_score: f64,
    /// 0 = unlimited.
    pub max_attempts: u32,
    pub show_results: bool,
    /// Report each interaction to the LMS.
    pub track_interactions: bool,
}

impl Default for ScoringConfig {
    fn default() -> Self {
        Self {
            mode: ScoringMode::Graded,
            passing_score: 80.0,
            max_attempts: 1,
            show_results: true,
            track_interactions: true,
        }
    }
}

impl Validate for ScoringConfig {
    fn validate(&self, v: &mut Validator) {
        v.range("passingScore", self.passing_score, 0.0, 100.0);
        v.range("maxAttempts", self.max_attempts.into(), 0.0, 1000.0);
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NavigationMode {
    Free,
    #[default]
    Linear,
    Locked,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NavigationConfig {
    pub mode: NavigationMode,
    pub show_menu: bool,
    pub show_progress: bool,
    pub allow_back: bool,
    pub allow_skip: bool,
}

impl Default for NavigationConfig {
    fn default() -> Self {
        Self { mode: NavigationMode::Linear, show_menu: true, show_progress: true, allow_back: true, allow_skip: false }
    }
}

// ---------------------------------------------------------------------------
// Theme
// ---------------------------------------------------------------------------

/// Named typography bundle; only the set fields are applied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextStylePreset {
    pub id: Id,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<FontWeight>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical_align: Option<VerticalAlign>,
}

impl Validate for TextStylePreset {
    fn validate(&self, v: &mut Validator) {
        v.len_between("name", &self.name, 1, MAX_NAME);
        v.opt_max_len("fontFamily", &self.font_family, MAX_NAME);
        v.opt_range("fontSize", self.font_size, 6.0, 400.0);
        v.opt_range("lineHeight", self.line_height, 0.8, 3.0);
        v.opt_range("letterSpacing", self.letter_spacing, -20.0, 100.0);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ButtonStylePreset {
    pub id: Id,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<FontWeight>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f64>,
}

impl Validate for ButtonStylePreset {
    fn validate(&self, v: &mut Validator) {
        v.len_between("name", &self.name, 1, MAX_NAME);
        v.opt_max_len("fontFamily", &self.font_family, MAX_NAME);
        v.opt_range("fontSize", self.font_size, 6.0, 400.0);
        v.opt_range("cornerRadius", self.corner_radius, 0.0, 500.0);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ThemeColors {
    pub primary: Color,
    pub secondary: Color,
    pub accent: Color,
    pub background: Color,
    pub surface: Color,
    pub text: Color,
    pub text_light: Color,
    pub success: Color,
    pub error: Color,
    pub warning: Color,
}

impl Default for ThemeColors {
    fn default() -> Self {
        let c = Color::hex;
        Self {
            primary: c("#0066cc"),
            secondary: c("#4d4d4d"),
            accent: c("#ff6600"),
            background: c("#ffffff"),
            surface: c("#f5f5f5"),
            text: c("#333333"),
            text_light: c("#666666"),
            success: c("#28a745"),
            error: c("#dc3545"),
            warning: c("#ffc107"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeFonts {
    pub heading: String,
    pub body: String,
}

impl Default for ThemeFonts {
    fn default() -> Self {
        Self { heading: "Inter".into(), body: "Inter".into() }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlayerChrome {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress_bar: Option<Color>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DecorationPosition {
    TopRight,
    BottomLeft,
    Watermark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionDecoration {
    pub src: MediaSrc,
    pub position: DecorationPosition,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_pct: Option<f64>,
}

/// Branded chrome for question slides. Gradients are typed [`Fill`]s
/// rather than free CSS strings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QuestionChrome {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header_fill: Option<Fill>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header_height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub option_radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub option_border_color: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub option_selected_fill: Option<Fill>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub submit_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decoration: Option<QuestionDecoration>,
}

impl Validate for QuestionChrome {
    fn validate(&self, v: &mut Validator) {
        v.nested("headerFill", &self.header_fill);
        v.opt_range("headerHeight", self.header_height, 0.0, 200.0);
        v.opt_range("optionRadius", self.option_radius, 0.0, 64.0);
        v.nested("optionSelectedFill", &self.option_selected_fill);
        v.opt_max_len("submitLabel", &self.submit_label, 40);
        if let Some(d) = &self.decoration {
            v.opt_range("decoration/opacity", d.opacity, 0.0, 1.0);
            v.opt_range("decoration/widthPct", d.width_pct, 1.0, 100.0);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub colors: ThemeColors,
    #[serde(default)]
    pub fonts: ThemeFonts,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<MediaSrc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_chrome: Option<PlayerChrome>,
    /// Inherited by every slide; slides choose to replace or layer over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_stack: Option<BackgroundStack>,
    #[serde(default)]
    pub text_styles: Vec<TextStylePreset>,
    #[serde(default)]
    pub button_styles: Vec<ButtonStylePreset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question_chrome: Option<QuestionChrome>,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            id: "default".into(),
            name: "Default".into(),
            colors: ThemeColors::default(),
            fonts: ThemeFonts::default(),
            logo: None,
            player_chrome: None,
            background_stack: None,
            text_styles: Vec::new(),
            button_styles: Vec::new(),
            question_chrome: None,
        }
    }
}

impl Validate for Theme {
    fn validate(&self, v: &mut Validator) {
        v.max_len("id", &self.id, MAX_NAME);
        v.len_between("name", &self.name, 1, MAX_NAME);
        v.max_len("fonts/heading", &self.fonts.heading, MAX_NAME);
        v.max_len("fonts/body", &self.fonts.body, MAX_NAME);
        v.nested("backgroundStack", &self.background_stack);
        v.each("textStyles", &self.text_styles, MAX_ITEMS);
        v.unique_by("textStyles", &self.text_styles, |p| p.id.clone(), "text style id");
        v.each("buttonStyles", &self.button_styles, MAX_ITEMS);
        v.unique_by("buttonStyles", &self.button_styles, |p| p.id.clone(), "button style id");
        v.nested("questionChrome", &self.question_chrome);
    }
}

// ---------------------------------------------------------------------------
// Metadata
// ---------------------------------------------------------------------------

fn en() -> LocaleKey {
    LocaleKey::try_from("en").unwrap()
}

fn default_locales() -> Vec<LocaleKey> {
    vec![en()]
}

/// The author's own course version, which starts at 1.0.0. Unrelated to
/// [`SCHEMA_VERSION`] even though the two start out equal.
fn default_course_version() -> String {
    "1.0.0".into()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseMetadata {
    pub title: LocalizedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<LocalizedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organization: Option<String>,
    /// Author-facing course version, distinct from the schema version.
    #[serde(default = "default_course_version")]
    pub version: String,
    /// Primary locale and fallback for missing translations.
    #[serde(default = "en")]
    pub language: LocaleKey,
    #[serde(default = "default_locales")]
    pub supported_locales: Vec<LocaleKey>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<MediaSrc>,
    /// Template this course was created from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloned_from_course_id: Option<Id>,
    /// Missing in a document means "now" at decode time, so decoding such a
    /// document twice gives two different courses. Writers always set it.
    #[serde(default = "now")]
    pub created_at: Timestamp,
    #[serde(default = "now")]
    pub updated_at: Timestamp,
}

impl Validate for CourseMetadata {
    fn validate(&self, v: &mut Validator) {
        v.nested("title", &self.title);
        if self.title.0.is_empty() {
            v.error("title", "needs at least one locale");
        }
        v.nested("description", &self.description);
        if let Some(a) = &self.author {
            v.len_between("author", a, 1, MAX_NAME);
        }
        if let Some(o) = &self.organization {
            v.len_between("organization", o, 1, MAX_NAME);
        }
        v.max_len("version", &self.version, 20);
        v.count("supportedLocales", self.supported_locales.len(), 1, MAX_LOCALES);
        if !self.supported_locales.contains(&self.language) {
            v.error("supportedLocales", format!("must include the primary language \"{}\"", self.language));
        }
        v.count("tags", self.tags.len(), 0, MAX_TAGS);
        for t in &self.tags {
            v.max_len("tags", t, 100);
        }
    }
}

/// Author-time canvas size, painted at the desktop breakpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageSize {
    pub width: u32,
    pub height: u32,
}

impl Default for StageSize {
    fn default() -> Self {
        Self { width: 1280, height: 720 }
    }
}

impl Validate for StageSize {
    fn validate(&self, v: &mut Validator) {
        v.range("width", self.width.into(), 320.0, 7680.0);
        v.range("height", self.height.into(), 240.0, 4320.0);
    }
}

fn schema_version() -> String {
    SCHEMA_VERSION.into()
}

// ---------------------------------------------------------------------------
// Course
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Course {
    /// Format version the document was written in. A document without one
    /// is read as the current version, which is only right while there has
    /// never been a second version.
    #[serde(default = "schema_version")]
    pub schema_version: String,
    pub id: Id,
    pub metadata: CourseMetadata,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub stage_size: StageSize,
    #[serde(default)]
    pub navigation: NavigationConfig,
    #[serde(default)]
    pub scoring: ScoringConfig,
    #[serde(default)]
    pub question_pools: Vec<QuestionPool>,
    pub scenes: Vec<Scene>,
    #[serde(default)]
    pub variables: Vec<Variable>,
    #[serde(default)]
    pub fonts: FontRegistry,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub a11y: Option<A11yConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion: Option<CompletionConfig>,
    #[serde(default)]
    pub branching_paths: Vec<BranchingPath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<PlayerConfig>,
    #[serde(default)]
    pub slide_masters: Vec<SlideMaster>,
    #[serde(default)]
    pub components: Vec<Component>,
    #[serde(default)]
    pub characters: Vec<Character>,
}

impl Course {
    /// Parse JSON and run every structural and integrity check.
    pub fn from_json(json: &str) -> Result<Self, CourseError> {
        let de = &mut serde_json::Deserializer::from_str(json);
        let course: Course = serde_path_to_error::deserialize(de).map_err(CourseError::from_path)?;
        course.check()?;
        Ok(course)
    }

    /// Like [`Course::from_json`], from an already-parsed value.
    pub fn from_value(value: serde_json::Value) -> Result<Self, CourseError> {
        let course = Self::decode(value)?;
        course.check()?;
        Ok(course)
    }

    /// Decode without validating, for tools that repair a course before
    /// checking it. Anything stored or played must pass [`Validate::check`].
    pub fn decode(value: serde_json::Value) -> Result<Self, CourseError> {
        serde_path_to_error::deserialize(value).map_err(CourseError::from_path)
    }

    pub fn slides(&self) -> impl Iterator<Item = &Slide> {
        self.scenes.iter().flat_map(|s| &s.slides)
    }

    pub fn find_slide(&self, id: &Id) -> Option<&Slide> {
        self.slides().find(|s| s.id() == id)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CourseError {
    /// The JSON doesn't have the course's shape. `path` locates the value
    /// (dotted, e.g. `scenes[0].slides[2].blocks`), as deep as decoding got.
    #[error("malformed course JSON at {path}: {source}")]
    Json { path: String, source: serde_json::Error },
    #[error(transparent)]
    Invalid(#[from] ValidationErrors),
}

impl CourseError {
    fn from_path(e: serde_path_to_error::Error<serde_json::Error>) -> Self {
        let path = e.path().to_string();
        CourseError::Json { path, source: e.into_inner() }
    }
}

impl Validate for Course {
    fn validate(&self, v: &mut Validator) {
        if !self.schema_version.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
            || self.schema_version.split('.').count() != 3
        {
            v.error("schemaVersion", "must be semver, e.g. 1.0.0");
        }
        v.nested("metadata", &self.metadata);
        v.nested("theme", &self.theme);
        v.nested("stageSize", &self.stage_size);
        v.nested("scoring", &self.scoring);
        v.each("questionPools", &self.question_pools, 100);
        v.count("scenes", self.scenes.len(), 1, 100);
        v.each("scenes", &self.scenes, 100);
        v.each("variables", &self.variables, MAX_ITEMS);
        validate_map(v, "fonts", &self.fonts);
        v.nested("a11y", &self.a11y);
        v.nested("completion", &self.completion);
        v.each("branchingPaths", &self.branching_paths, 50);
        v.nested("player", &self.player);
        v.each("slideMasters", &self.slide_masters, 50);
        v.each("components", &self.components, 200);
        v.each("characters", &self.characters, 200);
        check_integrity(self, v);
    }
}

/// Course-wide invariants: every id is unique, and every reference points
/// at something that exists.
fn check_integrity(c: &Course, v: &mut Validator) {
    // Ids are unique across the whole document so any entity is
    // addressable by id alone.
    let mut ids: Vec<(&Id, &'static str)> = Vec::new();
    for scene in &c.scenes {
        ids.push((&scene.id, "scene"));
        for slide in &scene.slides {
            ids.push((slide.id(), "slide"));
            ids.extend(slide.base.layers.iter().map(|l| (&l.id, "layer")));
            ids.extend(slide.all_blocks().into_iter().map(|b| (b.id(), "block")));
            if let SlideKind::Quiz { question } = &slide.kind {
                ids.push((&question.base.id, "question"));
            }
        }
    }
    // Answers are keyed by question id, so two questions sharing one would
    // share a learner's attempts and grade.
    ids.extend(c.question_pools.iter().flat_map(|p| &p.questions).map(|q| (&q.base.id, "question")));
    ids.extend(c.variables.iter().map(|x| (&x.id, "variable")));
    ids.extend(c.question_pools.iter().map(|x| (&x.id, "question pool")));
    ids.extend(c.components.iter().map(|x| (&x.id, "component")));
    let mut seen: HashMap<&Id, &'static str> = HashMap::new();
    for (id, kind) in ids {
        if let Some(prev) = seen.insert(id, kind) {
            v.error("", format!("duplicate id \"{id}\" (used by a {prev} and a {kind})"));
        }
    }

    let scenes: HashSet<&Id> = c.scenes.iter().map(|s| &s.id).collect();
    let slides: HashSet<&Id> = c.slides().map(|s| s.id()).collect();
    let variables: HashSet<&Id> = c.variables.iter().map(|x| &x.id).collect();
    let pools: HashSet<&Id> = c.question_pools.iter().map(|p| &p.id).collect();
    let components: HashSet<&Id> = c.components.iter().map(|x| &x.id).collect();
    let characters: HashSet<&Id> = c.characters.iter().map(|x| &x.id).collect();
    let masters: HashSet<&Id> = c.slide_masters.iter().map(|m| &m.id).collect();

    // `lectern-import` finds triggers to drop by this message prefix (and by
    // "has no state" below); keep the wording or change both together.
    let missing = |v: &mut Validator, path: &str, what: &str, id: &Id| {
        v.error(path, format!("refers to unknown {what} \"{id}\""));
    };

    for (si, scene) in c.scenes.iter().enumerate() {
        for (li, slide) in scene.slides.iter().enumerate() {
            let at = format!("scenes/{si}/slides/{li}");
            let blocks: HashMap<&Id, &Block> = slide.all_blocks().into_iter().map(|b| (b.id(), b)).collect();
            let layers: HashSet<&Id> = slide.base.layers.iter().map(|l| &l.id).collect();
            let cues: HashSet<&Id> = slide
                .base
                .timeline
                .iter()
                .chain(slide.base.layers.iter().filter_map(|l| l.timeline.as_ref()))
                .flat_map(|t| &t.cue_points)
                .map(|c| &c.id)
                .collect();

            if let SlideKind::QuizPool { pool_id } = &slide.kind {
                if !pools.contains(pool_id) {
                    missing(v, &format!("{at}/poolId"), "question pool", pool_id);
                }
            }
            if let Some(m) = &slide.base.slide_master_id {
                if !masters.contains(m) {
                    missing(v, &format!("{at}/slideMasterId"), "slide master", m);
                }
            }
            if let Some(f) = &slide.base.freeform_interaction {
                for id in f.block_ids() {
                    if !blocks.contains_key(id) {
                        missing(v, &format!("{at}/freeformInteraction"), "block", id);
                    }
                }
            }
            for t in slide.base.timeline.iter().flat_map(|t| &t.entries) {
                if !blocks.contains_key(&t.object_id) {
                    missing(v, &format!("{at}/timeline"), "block", &t.object_id);
                }
            }
            for b in blocks.values() {
                match &b.kind {
                    BlockKind::ComponentInstance { component_id } if !components.contains(component_id) => {
                        missing(v, &format!("{at}/blocks"), "component", component_id)
                    }
                    BlockKind::Character { character_id, .. } if !characters.contains(character_id) => {
                        missing(v, &format!("{at}/blocks"), "character", character_id)
                    }
                    BlockKind::Slider { variable_id: Some(id), .. } | BlockKind::Dial { variable_id: Some(id), .. }
                        if !variables.contains(id) =>
                    {
                        missing(v, &format!("{at}/blocks"), "variable", id)
                    }
                    _ => {}
                }
            }

            for (ti, trig) in slide.base.triggers.iter().enumerate() {
                let tp = format!("{at}/triggers/{ti}");
                let block = |v: &mut Validator, id: &Id| {
                    if !blocks.contains_key(id) {
                        missing(v, &tp, "block on this slide", id);
                    }
                };
                match &trig.event {
                    TriggerEvent::Click { target_id } | TriggerEvent::Hover { target_id } => block(v, target_id),
                    TriggerEvent::MediaComplete { object_id } => block(v, object_id),
                    TriggerEvent::DragDrop { source_id, target_id } => {
                        block(v, source_id);
                        block(v, target_id);
                    }
                    TriggerEvent::VariableChange { variable_id } if !variables.contains(variable_id) => {
                        missing(v, &tp, "variable", variable_id)
                    }
                    TriggerEvent::TimelineReach { cue_point_id: Some(id), .. } if !cues.contains(id) => {
                        missing(v, &tp, "cue point", id)
                    }
                    _ => {}
                }
                for cond in &trig.conditions {
                    if !variables.contains(&cond.variable_id) {
                        missing(v, &tp, "variable", &cond.variable_id);
                    }
                }
                for action in &trig.actions {
                    match action {
                        TriggerAction::GoToSlide { slide_id } if !slides.contains(slide_id) => {
                            missing(v, &tp, "slide", slide_id)
                        }
                        TriggerAction::GoToScene { scene_id } if !scenes.contains(scene_id) => {
                            missing(v, &tp, "scene", scene_id)
                        }
                        TriggerAction::ShowLayer { layer_id }
                        | TriggerAction::HideLayer { layer_id }
                        | TriggerAction::ToggleLayer { layer_id }
                            if !layers.contains(layer_id) =>
                        {
                            missing(v, &tp, "layer on this slide", layer_id)
                        }
                        TriggerAction::SetVariable { variable_id, .. } if !variables.contains(variable_id) => {
                            missing(v, &tp, "variable", variable_id)
                        }
                        TriggerAction::PlayMedia { object_id }
                        | TriggerAction::PauseMedia { object_id }
                        | TriggerAction::AddClass { target_id: object_id, .. } => block(v, object_id),
                        TriggerAction::SetState { target_id, state } => match blocks.get(target_id) {
                            None => missing(v, &tp, "block on this slide", target_id),
                            Some(b) => {
                                let known = BUILTIN_STATES.contains(&state.as_str())
                                    || b.base.states.iter().any(|s| &s.name == state);
                                if !known {
                                    v.error(&tp, format!("block \"{target_id}\" has no state \"{state}\""));
                                }
                            }
                        },
                        _ => {}
                    }
                }
            }
        }
    }

    for (bi, path) in c.branching_paths.iter().enumerate() {
        for step in &path.steps {
            if !scenes.contains(&step.scene_id) {
                missing(v, &format!("branchingPaths/{bi}"), "scene", &step.scene_id);
            }
            if let Some(s) = &step.slide_id {
                if !slides.contains(s) {
                    missing(v, &format!("branchingPaths/{bi}"), "slide", s);
                }
            }
        }
    }
    if c.branching_paths.iter().filter(|p| p.is_default).count() > 1 {
        v.error("branchingPaths", "at most one path may be the default");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id(n: u32) -> String {
        format!("{n:08x}-0000-4000-8000-000000000000")
    }

    fn minimal() -> serde_json::Value {
        json!({
            "id": id(1),
            "metadata": { "title": { "en": "Safety 101" } },
            "variables": [{ "id": id(50), "name": "score", "type": "number", "defaultValue": 0 }],
            "scenes": [{
                "id": id(2), "name": "Intro",
                "slides": [
                    {
                        "id": id(3), "name": "Welcome", "type": "content",
                        "blocks": [{ "id": id(4), "type": "button", "label": { "en": "Go" },
                            "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 40 } }],
                        "layers": [{ "id": id(5), "name": "Popup" }],
                        "triggers": [{
                            "id": id(6), "event": { "type": "click", "targetId": id(4) },
                            "actions": [{ "type": "showLayer", "layerId": id(5) },
                                        { "type": "setVariable", "variableId": id(50), "value": 1, "operator": "add" }]
                        }]
                    },
                    { "id": id(7), "name": "Done", "type": "results" }
                ]
            }]
        })
    }

    #[test]
    fn minimal_course_is_valid_and_filled_with_defaults() {
        let c: Course = serde_json::from_value(minimal()).unwrap();
        c.check().unwrap();
        assert_eq!(c.stage_size, StageSize::default());
        assert_eq!(c.theme.colors.primary, Color::hex("#0066cc"));
        assert_eq!(c.navigation.mode, NavigationMode::Linear);
        let back: Course = serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn duplicate_ids_across_entities_are_rejected() {
        let mut raw = minimal();
        raw["scenes"][0]["slides"][1]["id"] = json!(id(4)); // collides with the button
        let c: Course = serde_json::from_value(raw).unwrap();
        let errs = c.check().unwrap_err().0;
        assert!(errs.iter().any(|i| i.message.contains("duplicate id")), "{errs:?}");
    }

    #[test]
    fn question_ids_are_unique_across_slides_and_pools() {
        let mut raw = minimal();
        let q = json!({ "id": id(60), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true });
        raw["scenes"][0]["slides"][1] = json!({ "id": id(7), "name": "Q", "type": "quiz", "question": q.clone() });
        raw["scenes"][0]["slides"].as_array_mut().unwrap().push(
            json!({ "id": id(8), "name": "Q2", "type": "quiz", "question": q.clone() }));
        let c: Course = serde_json::from_value(raw.clone()).unwrap();
        let errs = c.check().unwrap_err().0;
        assert!(errs.iter().any(|i| i.message.contains("duplicate id") && i.message.contains("question")), "{errs:?}");

        raw["scenes"][0]["slides"].as_array_mut().unwrap().pop();
        raw["questionPools"] = json!([{ "id": id(61), "name": "P", "drawCount": 1, "questions": [q] }]);
        let c: Course = serde_json::from_value(raw).unwrap();
        assert!(c.check().is_err(), "a pool question may not reuse a quiz slide's question id");
    }

    #[test]
    fn dangling_trigger_references_are_reported() {
        let mut raw = minimal();
        raw["scenes"][0]["slides"][0]["triggers"][0]["actions"] = json!([
            { "type": "goToSlide", "slideId": id(99) },
            { "type": "setState", "targetId": id(4), "state": "glowing" }
        ]);
        let c: Course = serde_json::from_value(raw).unwrap();
        let msgs: Vec<String> = c.check().unwrap_err().0.into_iter().map(|i| i.message).collect();
        assert!(msgs.iter().any(|m| m.contains("unknown slide")), "{msgs:?}");
        assert!(msgs.iter().any(|m| m.contains("no state \"glowing\"")), "{msgs:?}");
    }

    /// Pins every reference check in `check_integrity`: one broken
    /// reference of each kind, with the exact path and message reported
    /// (`lectern-import` depends on both).
    #[test]
    fn every_dangling_reference_kind_is_reported_with_its_path() {
        let b = |n: u32, extra: serde_json::Value| {
            let mut block = json!({ "id": id(n), "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } });
            block.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            block
        };
        let mut raw = minimal();
        let slide = &mut raw["scenes"][0]["slides"][0];
        slide["slideMasterId"] = json!(id(90));
        slide["freeformInteraction"] = json!({ "type": "hotspot", "correctBlockIds": [id(91)] });
        slide["timeline"] = json!({ "entries": [{ "objectId": id(92), "startTime": 0, "duration": 1 }],
                                    "cuePoints": [{ "id": id(30), "time": 0 }] });
        slide["blocks"].as_array_mut().unwrap().extend([
            b(10, json!({ "type": "component-instance", "componentId": id(93) })),
            b(11, json!({ "type": "character", "characterId": id(94), "pose": "standing" })),
            b(12, json!({ "type": "slider", "variableId": id(95) })),
            b(13, json!({ "type": "dial", "variableId": id(50) })),
        ]);
        slide["triggers"] = json!([
            { "id": id(20), "event": { "type": "hover", "targetId": id(80) },
              "conditions": [{ "variableId": id(81), "operator": "==", "value": 1 }],
              "actions": [
                { "type": "goToSlide", "slideId": id(82) },
                { "type": "goToScene", "sceneId": id(83) },
                { "type": "hideLayer", "layerId": id(84) },
                { "type": "toggleLayer", "layerId": id(5) },
                { "type": "setVariable", "variableId": id(85), "value": 1 },
                { "type": "playMedia", "objectId": id(86) },
                { "type": "pauseMedia", "objectId": id(4) },
                { "type": "addClass", "targetId": id(87), "className": "x" },
                { "type": "setState", "targetId": id(88), "state": "hover" },
                { "type": "setState", "targetId": id(4), "state": "glowing" },
                { "type": "setState", "targetId": id(4), "state": "hover" }
              ] },
            { "id": id(21), "event": { "type": "dragDrop", "sourceId": id(4), "targetId": id(70) }, "actions": [{ "type": "nextSlide" }] },
            { "id": id(22), "event": { "type": "mediaComplete", "objectId": id(71) }, "actions": [{ "type": "nextSlide" }] },
            { "id": id(23), "event": { "type": "variableChange", "variableId": id(72) }, "actions": [{ "type": "nextSlide" }] },
            { "id": id(24), "event": { "type": "timelineReach", "cuePointId": id(73) }, "actions": [{ "type": "nextSlide" }] },
            { "id": id(25), "event": { "type": "timelineReach", "cuePointId": id(30) }, "actions": [{ "type": "nextSlide" }] },
            { "id": id(26), "event": { "type": "click", "targetId": id(13) }, "actions": [{ "type": "nextSlide" }] }
        ]);
        raw["scenes"][0]["slides"][1] = json!({ "id": id(7), "name": "Pool", "type": "quiz-pool", "poolId": id(74) });
        raw["branchingPaths"] = json!([
            { "id": id(40), "name": "A", "isDefault": true, "steps": [{ "sceneId": id(75) }, { "sceneId": id(2), "slideId": id(76) }] },
            { "id": id(41), "name": "B", "isDefault": true, "steps": [{ "sceneId": id(2), "slideId": id(3) }] }
        ]);
        let c: Course = serde_json::from_value(raw).unwrap();
        let mut got: Vec<String> = c.check().unwrap_err().0.iter().map(|i| i.to_string()).collect();
        got.sort();
        let s = "/scenes/0/slides/0";
        let t0 = format!("{s}/triggers/0");
        let mut want = vec![
            format!("{s}/slideMasterId: refers to unknown slide master \"{}\"", id(90)),
            format!("{s}/freeformInteraction: refers to unknown block \"{}\"", id(91)),
            format!("{s}/timeline: refers to unknown block \"{}\"", id(92)),
            format!("{s}/blocks: refers to unknown component \"{}\"", id(93)),
            format!("{s}/blocks: refers to unknown character \"{}\"", id(94)),
            format!("{s}/blocks: refers to unknown variable \"{}\"", id(95)),
            format!("{t0}: refers to unknown block on this slide \"{}\"", id(80)),
            format!("{t0}: refers to unknown variable \"{}\"", id(81)),
            format!("{t0}: refers to unknown slide \"{}\"", id(82)),
            format!("{t0}: refers to unknown scene \"{}\"", id(83)),
            format!("{t0}: refers to unknown layer on this slide \"{}\"", id(84)),
            format!("{t0}: refers to unknown variable \"{}\"", id(85)),
            format!("{t0}: refers to unknown block on this slide \"{}\"", id(86)),
            format!("{t0}: refers to unknown block on this slide \"{}\"", id(87)),
            format!("{t0}: refers to unknown block on this slide \"{}\"", id(88)),
            format!("{t0}: block \"{}\" has no state \"glowing\"", id(4)),
            format!("{s}/triggers/1: refers to unknown block on this slide \"{}\"", id(70)),
            format!("{s}/triggers/2: refers to unknown block on this slide \"{}\"", id(71)),
            format!("{s}/triggers/3: refers to unknown variable \"{}\"", id(72)),
            format!("{s}/triggers/4: refers to unknown cue point \"{}\"", id(73)),
            format!("/scenes/0/slides/1/poolId: refers to unknown question pool \"{}\"", id(74)),
            format!("/branchingPaths/0: refers to unknown scene \"{}\"", id(75)),
            format!("/branchingPaths/0: refers to unknown slide \"{}\"", id(76)),
            "/branchingPaths: at most one path may be the default".to_string(),
        ];
        want.sort();
        assert_eq!(got, want);
    }

    #[test]
    fn primary_language_must_be_supported() {
        let mut raw = minimal();
        raw["metadata"]["language"] = json!("fr");
        let c: Course = serde_json::from_value(raw).unwrap();
        assert!(c.check().is_err());
    }
}
