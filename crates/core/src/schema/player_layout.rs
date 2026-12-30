//! The learner player's layout and look, as data.
//!
//! A theme (or an author, or an AI) sets `theme.player` and the player
//! builds its chrome from it. Everything is optional: a [`PlayerLayout`]
//! names a [`PlayerPreset`] and overrides it field by field, and
//! [`PlayerLayout::resolve`] gives the full result the player draws.
//!
//! The chrome has five regions. `top` and `bottom` are bars, `left` and
//! `right` are side panels, and `overlay` floats over the slide. Each holds
//! an ordered list of [`Widget`]s. See `docs/player.md`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::primitives::LocalizedString;
use super::skin::Skin;
use super::slides::is_font_stack;
use crate::limits::*;
use crate::types::Color;
use crate::validate::{Validate, Validator};

/// Most widgets in one region.
pub const MAX_WIDGETS: usize = 24;

/// A starting layout. A course overrides it field by field.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum PlayerPreset {
    /// A top bar, a left panel with Menu, Resources, Glossary and Transcript
    /// tabs, and a control bar under the slide.
    #[default]
    Panels,
    /// The original layout: one top bar with a menu button, the title and
    /// the buttons, a thin progress strip and a menu that slides in.
    Classic,
    /// The slide and a slim bottom bar.
    Minimal,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum RegionName {
    Top,
    Bottom,
    #[default]
    Left,
    Right,
    Overlay,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ProgressStyle {
    /// A rounded bar, with its label when `label` is set.
    #[default]
    Bar,
    /// A thin strip across the whole width, under the region's row.
    Strip,
    /// One step per slide.
    Steps,
    /// The percentage as text.
    Text,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ChromeScheme {
    /// Follow the learner's light or dark setting.
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum PhonePanels {
    /// Side panels slide in from the left, over the slide.
    #[default]
    Drawer,
    /// Side panels rise from the bottom, as a sheet.
    Sheet,
}

fn on() -> bool {
    true
}

/// One piece of chrome. `type` names it; the rest are its options.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Widget {
    /// The course title, with the slide name under it unless `subtitle` is off.
    Title {
        #[serde(default = "on")]
        subtitle: bool,
    },
    /// The theme's logo. Nothing shows when the theme has none.
    Logo,
    /// "Complete" once the course is.
    Badge,
    /// How far through the course the learner is.
    Progress {
        #[serde(default)]
        style: ProgressStyle,
        /// Write the percentage beside a bar.
        #[serde(default = "on")]
        label: bool,
    },
    /// "6 / 14".
    SlideCounter,
    /// Opens and closes a side region.
    PanelToggle {
        #[serde(default)]
        target: RegionName,
    },
    /// The outline: scenes and slides.
    Menu,
    Resources,
    Glossary,
    /// The slide voiceover's subtitles; the current line is highlighted and
    /// a line can be clicked to jump to it.
    Transcript,
    /// The slide's notes.
    Notes,
    Back {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<LocalizedString>,
    },
    Next {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<LocalizedString>,
    },
    /// Submits the slide's questions. Without it each question has its own.
    Submit {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<LocalizedString>,
    },
    /// Leaves the course, after asking.
    Exit {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<LocalizedString>,
    },
    PlayPause,
    Replay,
    Volume,
    Speed,
    /// The subtitles toggle. Only shows on slides that have subtitles.
    Cc,
    /// The slide's timeline, which can be scrubbed.
    Seekbar,
    /// "Play narration", when the browser would not start the voiceover.
    NarrationPrompt,
    /// Pushes what follows to the end of the row.
    Spacer,
}

impl Widget {
    /// A panel widget has content of its own: in a side region it is a tab,
    /// elsewhere it is a button that opens it.
    pub fn is_panel(&self) -> bool {
        matches!(self, Widget::Menu | Widget::Resources | Widget::Glossary | Widget::Transcript | Widget::Notes)
    }

    /// Controls the learner uses while the slide plays. On a phone they
    /// move to the bottom bar.
    pub fn is_control(&self) -> bool {
        matches!(
            self,
            Widget::Back { .. }
                | Widget::Next { .. }
                | Widget::Submit { .. }
                | Widget::PlayPause
                | Widget::Replay
                | Widget::Volume
                | Widget::Speed
                | Widget::Cc
                | Widget::Seekbar
                | Widget::SlideCounter
                | Widget::NarrationPrompt
        )
    }

    /// The wire name, which is also the `type`.
    pub fn name(&self) -> &'static str {
        match self {
            Widget::Title { .. } => "title",
            Widget::Logo => "logo",
            Widget::Badge => "badge",
            Widget::Progress { .. } => "progress",
            Widget::SlideCounter => "slide-counter",
            Widget::PanelToggle { .. } => "panel-toggle",
            Widget::Menu => "menu",
            Widget::Resources => "resources",
            Widget::Glossary => "glossary",
            Widget::Transcript => "transcript",
            Widget::Notes => "notes",
            Widget::Back { .. } => "back",
            Widget::Next { .. } => "next",
            Widget::Submit { .. } => "submit",
            Widget::Exit { .. } => "exit",
            Widget::PlayPause => "play-pause",
            Widget::Replay => "replay",
            Widget::Volume => "volume",
            Widget::Speed => "speed",
            Widget::Cc => "cc",
            Widget::Seekbar => "seekbar",
            Widget::NarrationPrompt => "narration-prompt",
            Widget::Spacer => "spacer",
        }
    }

    /// Every widget once, with default options. The studio offers these.
    pub fn catalog() -> Vec<Widget> {
        vec![
            Widget::Title { subtitle: true },
            Widget::Logo,
            Widget::Badge,
            Widget::Progress { style: ProgressStyle::Bar, label: true },
            Widget::SlideCounter,
            Widget::PanelToggle { target: RegionName::Left },
            Widget::Menu,
            Widget::Resources,
            Widget::Glossary,
            Widget::Transcript,
            Widget::Notes,
            Widget::Back { label: None },
            Widget::Next { label: None },
            Widget::Submit { label: None },
            Widget::Exit { label: None },
            Widget::PlayPause,
            Widget::Replay,
            Widget::Volume,
            Widget::Speed,
            Widget::Cc,
            Widget::Seekbar,
            Widget::NarrationPrompt,
            Widget::Spacer,
        ]
    }
}

impl Validate for Widget {
    fn validate(&self, v: &mut Validator) {
        if let Widget::Back { label } | Widget::Next { label } | Widget::Submit { label } | Widget::Exit { label } = self {
            if let Some(l) = label {
                v.nested("label", l);
                for (locale, text) in &l.0 {
                    v.at("label", |v| v.max_len(locale.as_str(), text, 40));
                }
            }
        }
    }
}

/// One region of the chrome. Every field overrides the preset's when set.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default, rename_all = "camelCase")]
pub struct Region {
    /// The region's widgets, in order. Replaces the preset's list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub widgets: Option<Vec<Widget>>,
    /// A side region can be closed and opened again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collapsible: Option<bool>,
    /// Whether a side region is open when the course starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open: Option<bool>,
    /// A side region's width in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
}

impl Validate for Region {
    fn validate(&self, v: &mut Validator) {
        if let Some(w) = &self.widgets {
            v.each("widgets", w, MAX_WIDGETS);
        }
        v.opt_range("width", self.width, MIN_PANEL_WIDTH, MAX_PANEL_WIDTH);
    }
}

pub const MIN_PANEL_WIDTH: f64 = 200.0;
pub const MAX_PANEL_WIDTH: f64 = 640.0;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct Regions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top: Option<Region>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom: Option<Region>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<Region>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<Region>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overlay: Option<Region>,
}

impl Regions {
    pub fn get(&self, name: RegionName) -> Option<&Region> {
        match name {
            RegionName::Top => self.top.as_ref(),
            RegionName::Bottom => self.bottom.as_ref(),
            RegionName::Left => self.left.as_ref(),
            RegionName::Right => self.right.as_ref(),
            RegionName::Overlay => self.overlay.as_ref(),
        }
    }

    pub fn get_mut(&mut self, name: RegionName) -> &mut Option<Region> {
        match name {
            RegionName::Top => &mut self.top,
            RegionName::Bottom => &mut self.bottom,
            RegionName::Left => &mut self.left,
            RegionName::Right => &mut self.right,
            RegionName::Overlay => &mut self.overlay,
        }
    }
}

/// How the chrome looks. Colours left out come from the theme's colours
/// (`primary` is the theme's primary) and the light or dark scheme.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default, rename_all = "camelCase")]
pub struct PlayerLook {
    /// Behind the panels and the slide.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Color>,
    /// Bars, panels and cards.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<Color>,
    /// Main text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<Color>,
    /// Secondary text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub muted: Option<Color>,
    /// Borders and the progress track.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<Color>,
    /// Buttons, the progress fill and the current item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary: Option<Color>,
    /// Text on `primary`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_primary: Option<Color>,
    /// The current item's tint.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub soft: Option<Color>,
    /// Corner radius in pixels, 0 to 40. Buttons get the same, rounded off
    /// to a pill when it is 24 or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// A CSS font-family list for the chrome.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// A CSS font-family list for headings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading_font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density: Option<Density>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheme: Option<ChromeScheme>,
}

/// The largest corner radius.
pub const MAX_RADIUS: f64 = 40.0;

impl Validate for PlayerLook {
    fn validate(&self, v: &mut Validator) {
        v.opt_range("radius", self.radius, 0.0, MAX_RADIUS);
        for (field, font) in [("font", &self.font), ("headingFont", &self.heading_font)] {
            if let Some(f) = font {
                v.max_len(field, f, MAX_NAME);
                if !is_font_stack(f) {
                    v.error(field, "must be a CSS font-family list");
                }
            }
        }
    }
}

/// What the chrome does on a narrow screen.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default, rename_all = "camelCase")]
pub struct PhoneLayout {
    /// The width in pixels below which the phone layout applies (760).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub breakpoint: Option<f64>,
    /// Side panels become a drawer or a sheet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panels: Option<PhonePanels>,
    /// The controls move to a bar along the bottom (true).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom_bar: Option<bool>,
}

pub const DEFAULT_BREAKPOINT: f64 = 760.0;

impl Validate for PhoneLayout {
    fn validate(&self, v: &mut Validator) {
        v.opt_range("breakpoint", self.breakpoint, 320.0, 1200.0);
    }
}

/// `theme.player`: a preset and what the course changes about it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default, rename_all = "camelCase")]
pub struct PlayerLayout {
    pub preset: PlayerPreset,
    #[serde(skip_serializing_if = "is_default")]
    pub regions: Regions,
    #[serde(skip_serializing_if = "is_default")]
    pub look: PlayerLook,
    #[serde(skip_serializing_if = "is_default")]
    pub phone: PhoneLayout,
    /// The slide plays inside this artwork. The rest of the layout is for
    /// when there is no room for it. (Added in 1.9.0.)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skin: Option<Box<Skin>>,
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

impl Validate for PlayerLayout {
    fn validate(&self, v: &mut Validator) {
        v.at("regions", |v| {
            for name in [RegionName::Top, RegionName::Bottom, RegionName::Left, RegionName::Right, RegionName::Overlay] {
                if let Some(r) = self.regions.get(name) {
                    v.nested(&format!("{name:?}").to_lowercase(), r);
                }
            }
        });
        v.nested("look", &self.look);
        v.nested("phone", &self.phone);
        if let Some(skin) = &self.skin {
            v.nested("skin", skin.as_ref());
        }
        // A panel is a tab with one id, so each can be placed once.
        let resolved = self.resolve();
        let mut seen = BTreeSet::new();
        for (name, region) in resolved.regions() {
            for w in region.widgets.iter().filter(|w| w.is_panel()) {
                if !seen.insert(w.name()) {
                    v.error("regions", format!("the {} panel is placed twice (again in {name:?})", w.name()));
                }
            }
        }
    }
}

/// A region with every field settled.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedRegion {
    pub widgets: Vec<Widget>,
    pub collapsible: bool,
    pub open: bool,
    pub width: f64,
}

/// A layout with the preset applied and every override merged in. Colours
/// stay optional: `None` means the theme's or the scheme's.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedPlayer {
    pub preset: PlayerPreset,
    pub top: ResolvedRegion,
    pub bottom: ResolvedRegion,
    pub left: ResolvedRegion,
    pub right: ResolvedRegion,
    pub overlay: ResolvedRegion,
    pub look: PlayerLook,
    pub breakpoint: f64,
    pub phone_panels: PhonePanels,
    pub phone_bottom_bar: bool,
    pub skin: Option<Box<Skin>>,
}

impl ResolvedPlayer {
    pub fn region(&self, name: RegionName) -> &ResolvedRegion {
        match name {
            RegionName::Top => &self.top,
            RegionName::Bottom => &self.bottom,
            RegionName::Left => &self.left,
            RegionName::Right => &self.right,
            RegionName::Overlay => &self.overlay,
        }
    }

    /// The regions in drawing order, with their names.
    pub fn regions(&self) -> [(RegionName, &ResolvedRegion); 5] {
        [
            (RegionName::Top, &self.top),
            (RegionName::Bottom, &self.bottom),
            (RegionName::Left, &self.left),
            (RegionName::Right, &self.right),
            (RegionName::Overlay, &self.overlay),
        ]
    }
}

fn region(widgets: Vec<Widget>, open: bool, collapsible: bool, width: f64) -> ResolvedRegion {
    ResolvedRegion { widgets, collapsible, open, width }
}

fn bar(widgets: Vec<Widget>) -> ResolvedRegion {
    region(widgets, true, false, 320.0)
}

fn empty() -> ResolvedRegion {
    bar(Vec::new())
}

fn toggle() -> Widget {
    Widget::PanelToggle { target: RegionName::Left }
}

impl PlayerPreset {
    /// The preset's regions and look.
    pub fn layout(self) -> ResolvedPlayer {
        let (top, bottom, left, look) = match self {
            PlayerPreset::Panels => (
                bar(vec![
                    toggle(),
                    Widget::Logo,
                    Widget::Title { subtitle: true },
                    Widget::Progress { style: ProgressStyle::Bar, label: true },
                    Widget::Exit { label: None },
                ]),
                bar(vec![
                    Widget::Seekbar,
                    Widget::SlideCounter,
                    Widget::PlayPause,
                    Widget::Replay,
                    Widget::Cc,
                    Widget::Volume,
                    Widget::NarrationPrompt,
                    Widget::Back { label: None },
                    Widget::Next { label: None },
                ]),
                region(vec![Widget::Menu, Widget::Resources, Widget::Glossary, Widget::Transcript], true, true, 320.0),
                PlayerLook::default(),
            ),
            PlayerPreset::Classic => (
                bar(vec![
                    toggle(),
                    Widget::Title { subtitle: true },
                    Widget::Badge,
                    Widget::NarrationPrompt,
                    Widget::Cc,
                    Widget::Back { label: None },
                    Widget::Next { label: None },
                    Widget::Progress { style: ProgressStyle::Strip, label: false },
                ]),
                empty(),
                region(vec![Widget::Menu], false, true, 260.0),
                PlayerLook { radius: Some(6.0), density: Some(Density::Compact), ..Default::default() },
            ),
            PlayerPreset::Minimal => (
                empty(),
                bar(vec![
                    toggle(),
                    Widget::Back { label: None },
                    Widget::Progress { style: ProgressStyle::Bar, label: false },
                    Widget::SlideCounter,
                    Widget::NarrationPrompt,
                    Widget::Cc,
                    Widget::Next { label: None },
                ]),
                region(vec![Widget::Menu], false, true, 280.0),
                PlayerLook { density: Some(Density::Compact), ..Default::default() },
            ),
        };
        ResolvedPlayer {
            preset: self,
            top,
            bottom,
            left,
            right: region(Vec::new(), false, true, 320.0),
            overlay: empty(),
            look,
            breakpoint: DEFAULT_BREAKPOINT,
            phone_panels: PhonePanels::Drawer,
            phone_bottom_bar: true,
            skin: None,
        }
    }
}

impl PlayerLayout {
    /// The preset, with this layout's overrides merged in field by field.
    pub fn resolve(&self) -> ResolvedPlayer {
        let mut r = self.preset.layout();
        for (name, slot) in [
            (RegionName::Top, &mut r.top),
            (RegionName::Bottom, &mut r.bottom),
            (RegionName::Left, &mut r.left),
            (RegionName::Right, &mut r.right),
            (RegionName::Overlay, &mut r.overlay),
        ] {
            let Some(o) = self.regions.get(name) else { continue };
            if let Some(w) = &o.widgets {
                slot.widgets = w.clone();
            }
            slot.collapsible = o.collapsible.unwrap_or(slot.collapsible);
            slot.open = o.open.unwrap_or(slot.open);
            slot.width = o.width.unwrap_or(slot.width);
        }
        let l = &self.look;
        let p = &mut r.look;
        macro_rules! over {
            ($($f:ident),*) => { $( if l.$f.is_some() { p.$f = l.$f.clone(); } )* };
        }
        over!(background, surface, text, muted, line, primary, on_primary, soft, radius, font, heading_font, density, scheme);
        r.breakpoint = self.phone.breakpoint.unwrap_or(r.breakpoint);
        r.phone_panels = self.phone.panels.unwrap_or(r.phone_panels);
        r.phone_bottom_bar = self.phone.bottom_bar.unwrap_or(r.phone_bottom_bar);
        r.skin = self.skin.clone();
        r
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn parse(v: serde_json::Value) -> PlayerLayout {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn empty_is_the_panels_preset() {
        let p = parse(json!({}));
        assert_eq!(p.preset, PlayerPreset::Panels);
        assert_eq!(p.resolve(), PlayerPreset::Panels.layout());
        assert!(p.check().is_ok());
    }

    #[test]
    fn every_preset_validates_and_round_trips() {
        for preset in [PlayerPreset::Panels, PlayerPreset::Classic, PlayerPreset::Minimal] {
            let layout = PlayerLayout { preset, ..Default::default() };
            assert!(layout.check().is_ok(), "{preset:?}");
            let back: PlayerLayout = serde_json::from_str(&serde_json::to_string(&layout).unwrap()).unwrap();
            assert_eq!(back, layout);
            // The default look stays out of the file.
            assert_eq!(serde_json::to_value(&layout).unwrap(), json!({ "preset": format!("{preset:?}").to_lowercase() }));
        }
    }

    #[test]
    fn a_full_layout_round_trips() {
        let doc = json!({
            "preset": "classic",
            "regions": {
                "top": { "widgets": [
                    { "type": "logo" }, { "type": "title", "subtitle": false }, { "type": "spacer" },
                    { "type": "progress", "style": "steps", "label": false },
                    { "type": "next", "label": { "en": "Continue" } }
                ] },
                "left": { "open": true, "width": 300.0, "widgets": [{ "type": "menu" }, { "type": "transcript" }] },
                "right": { "collapsible": false, "widgets": [{ "type": "glossary" }] },
                "overlay": { "widgets": [{ "type": "narration-prompt" }] }
            },
            "look": {
                "primary": "#b54708", "surface": "#ffffff", "radius": 24.0,
                "font": "'Plus Jakarta Sans', system-ui", "density": "compact", "scheme": "dark"
            },
            "phone": { "breakpoint": 640.0, "panels": "sheet", "bottomBar": false }
        });
        let p = parse(doc.clone());
        assert!(p.check().is_ok(), "{:?}", p.check());
        assert_eq!(serde_json::to_value(&p).unwrap(), doc);
    }

    #[test]
    fn overrides_merge_field_by_field() {
        let p = parse(json!({
            "preset": "panels",
            "regions": { "left": { "open": false }, "bottom": { "widgets": [{ "type": "next" }] } },
            "look": { "radius": 12.0 }
        }));
        let r = p.resolve();
        let base = PlayerPreset::Panels.layout();
        // The left panel keeps the preset's widgets and width; only `open` changes.
        assert!(!r.left.open);
        assert_eq!(r.left.widgets, base.left.widgets);
        assert_eq!(r.left.width, 320.0);
        assert_eq!(r.bottom.widgets, vec![Widget::Next { label: None }]);
        assert_eq!(r.top, base.top);
        assert_eq!(r.look.radius, Some(12.0));
    }

    #[test]
    fn presets_differ() {
        let (p, c, m) = (PlayerPreset::Panels.layout(), PlayerPreset::Classic.layout(), PlayerPreset::Minimal.layout());
        assert!(p.left.open && !c.left.open && !m.left.open);
        assert!(m.top.widgets.is_empty() && !m.bottom.widgets.is_empty());
        assert!(c.bottom.widgets.is_empty());
        assert!(p.left.widgets.contains(&Widget::Transcript));
    }

    #[test]
    fn the_catalog_has_every_widget_once_and_names_match_the_wire() {
        let all = Widget::catalog();
        let names: BTreeSet<_> = all.iter().map(Widget::name).collect();
        assert_eq!(names.len(), all.len());
        for w in all {
            let v = serde_json::to_value(&w).unwrap();
            assert_eq!(v["type"], w.name());
            assert_eq!(serde_json::from_value::<Widget>(v).unwrap(), w);
        }
    }

    #[test]
    fn a_course_without_a_layout_round_trips_unchanged_and_one_with_it_keeps_it() {
        let base = json!({
            "id": "00000001-0000-4000-8000-000000000000",
            "metadata": { "title": { "en": "T" } },
            "scenes": [{ "id": "00000002-0000-4000-8000-000000000000", "name": "S", "slides": [
                { "id": "00000003-0000-4000-8000-000000000000", "name": "A", "type": "content" }] }]
        });
        let plain = crate::schema::Course::from_json(&base.to_string()).unwrap();
        assert!(plain.theme.player.is_none());
        assert!(!serde_json::to_string(&plain).unwrap().contains("\"player\":{\"preset"), "nothing is written for an unset layout");

        let mut doc = base;
        doc["theme"] = json!({ "id": "t", "name": "T", "player": { "preset": "minimal", "look": { "radius": 12.0 } } });
        let course = crate::schema::Course::from_json(&doc.to_string()).unwrap();
        let layout = course.theme.player.clone().unwrap();
        assert_eq!(layout.preset, PlayerPreset::Minimal);
        let back = crate::schema::Course::from_json(&serde_json::to_string(&course).unwrap()).unwrap();
        assert_eq!(back.theme.player, Some(layout));
        // A bad layout fails the whole course.
        doc["theme"]["player"]["look"]["radius"] = json!(99.0);
        assert!(crate::schema::Course::from_json(&doc.to_string()).is_err());
    }

    #[test]
    fn rejects_bad_values() {
        let bad = |v: serde_json::Value| serde_json::from_value::<PlayerLayout>(v).ok().and_then(|p| p.check().err());
        assert!(bad(json!({ "look": { "radius": 99.0 } })).is_some());
        assert!(bad(json!({ "look": { "font": "x; background: url(//evil)" } })).is_some());
        assert!(bad(json!({ "regions": { "left": { "width": 20.0 } } })).is_some());
        assert!(bad(json!({ "phone": { "breakpoint": 10.0 } })).is_some());
        let many: Vec<_> = (0..30).map(|_| json!({ "type": "spacer" })).collect();
        assert!(bad(json!({ "regions": { "top": { "widgets": many } } })).is_some());
        assert!(bad(json!({ "regions": { "top": { "widgets": [{ "type": "back", "label": { "en": "x".repeat(41) } }] } } })).is_some());
        // The same panel in two places.
        assert!(bad(json!({ "regions": { "right": { "widgets": [{ "type": "menu" }] } } })).is_some());
        // These fail to parse at all.
        assert!(serde_json::from_value::<PlayerLayout>(json!({ "look": { "primary": "red; x" } })).is_err());
        assert!(serde_json::from_value::<PlayerLayout>(json!({ "preset": "fancy" })).is_err());
        assert!(serde_json::from_value::<PlayerLayout>(json!({ "regions": { "top": { "widgets": [{ "type": "nope" }] } } })).is_err());
    }
}
