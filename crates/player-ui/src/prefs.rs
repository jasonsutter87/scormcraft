//! What the learner likes: their subtitles' size, colours and place, whether
//! subtitles show, the volume and the speed. Kept in the browser, so the next
//! course (or the next visit to this one) starts the way they left it. Nothing
//! here is sent anywhere, the LMS included.

use scormcraft_core::schema::{CaptionPosition, CaptionStyle, ResolvedPlayer, SkinAction, Widget};
use scormcraft_core::Color;
use serde::{Deserialize, Serialize};

use crate::i18n::mark;

/// How large subtitles are, against the size the author gave them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptionSize {
    Small,
    #[default]
    Normal,
    Large,
    Larger,
    Largest,
}

impl CaptionSize {
    pub const ALL: [(CaptionSize, &'static str); 5] = [
        (CaptionSize::Small, mark("Small")),
        (CaptionSize::Normal, mark("Normal")),
        (CaptionSize::Large, mark("Large")),
        (CaptionSize::Larger, mark("Extra large")),
        (CaptionSize::Largest, mark("Largest")),
    ];

    pub fn factor(self) -> f64 {
        match self {
            CaptionSize::Small => 0.8,
            CaptionSize::Normal => 1.0,
            CaptionSize::Large => 1.4,
            CaptionSize::Larger => 1.8,
            CaptionSize::Largest => 2.4,
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            CaptionSize::Small => "small",
            CaptionSize::Normal => "normal",
            CaptionSize::Large => "large",
            CaptionSize::Larger => "larger",
            CaptionSize::Largest => "largest",
        }
    }
}

/// The subtitles' colours: the author's, or a pair that is easy to read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CaptionLook {
    #[default]
    Course,
    WhiteOnBlack,
    YellowOnBlack,
    BlackOnWhite,
}

impl CaptionLook {
    pub const ALL: [(CaptionLook, &'static str); 4] = [
        (CaptionLook::Course, mark("Course colours")),
        (CaptionLook::WhiteOnBlack, mark("White on black")),
        (CaptionLook::YellowOnBlack, mark("Yellow on black")),
        (CaptionLook::BlackOnWhite, mark("Black on white")),
    ];

    /// Text and background, when they aren't the course's.
    fn colors(self) -> Option<(&'static str, &'static str)> {
        match self {
            CaptionLook::Course => None,
            CaptionLook::WhiteOnBlack => Some(("#ffffff", "#000000")),
            CaptionLook::YellowOnBlack => Some(("#ffee00", "#000000")),
            CaptionLook::BlackOnWhite => Some(("#000000", "#ffffff")),
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            CaptionLook::Course => "course",
            CaptionLook::WhiteOnBlack => "white-on-black",
            CaptionLook::YellowOnBlack => "yellow-on-black",
            CaptionLook::BlackOnWhite => "black-on-white",
        }
    }
}

/// How the learner wants subtitles to look.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CaptionPrefs {
    pub size: CaptionSize,
    pub look: CaptionLook,
    /// Over the slide's top or bottom; `None` is where the author put them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<CaptionPosition>,
}

impl CaptionPrefs {
    /// The author's subtitle style with the learner's choices over it.
    pub fn over(&self, mut style: CaptionStyle) -> CaptionStyle {
        style.font_size_px = (f64::from(style.font_size_px) * self.size.factor()).round() as u32;
        if let Some((text, background)) = self.look.colors() {
            style.color = Color::hex(text);
            style.background_color = Color::hex(background);
            style.background_opacity = 1.0;
        }
        if let Some(position) = self.position {
            style.position = position;
        }
        style
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    /// The language last picked, for courses that have it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Subtitles on or off, once the learner has chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitles: Option<bool>,
    pub caption: CaptionPrefs,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<f64>,
    /// Whether a skin may change how slides look, once the learner has chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen_effect: Option<bool>,
}

impl Prefs {
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub fn parse(text: &str) -> Self {
        let p: Prefs = serde_json::from_str(text).unwrap_or_default();
        Prefs {
            // Never start silent or at a speed the player doesn't have.
            volume: p.volume.filter(|v| (0.05..=1.0).contains(v)),
            speed: p.speed.filter(|s| crate::chrome::SPEEDS.contains(s)),
            ..p
        }
    }

    /// Without what this player gives the learner no control to change back.
    pub fn for_layout(mut self, layout: &ResolvedPlayer) -> Self {
        let regions = [&layout.top, &layout.bottom, &layout.left, &layout.right, &layout.overlay];
        let has = |w: &Widget| regions.iter().any(|r| r.widgets.contains(w));
        // A skin that is on show has only its own controls.
        let skin = layout.skin.as_deref();
        if !has(&Widget::Volume) || skin.is_some_and(|s| !s.has(SkinAction::VolumeUp)) {
            self.volume = None;
        }
        if !has(&Widget::Speed) || skin.is_some() {
            self.speed = None;
        }
        if !has(&Widget::Cc) && skin.is_none() {
            self.subtitles = None;
            self.caption = CaptionPrefs::default();
        }
        self
    }
}

#[cfg(target_arch = "wasm32")]
const KEY: &str = "scormcraft.learner";

/// The browser's storage, if the page may use it (an LMS's frame may not).
#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

/// What was kept on this device.
pub fn load() -> Prefs {
    #[cfg(target_arch = "wasm32")]
    if let Some(text) = storage().and_then(|s| s.get_item(KEY).ok().flatten()) {
        return Prefs::parse(&text);
    }
    Prefs::default()
}

/// Change what is kept, leaving the rest as it is.
pub fn update(change: impl FnOnce(&mut Prefs)) {
    let mut p = load();
    change(&mut p);
    #[cfg(target_arch = "wasm32")]
    if let (Some(s), Ok(text)) = (storage(), serde_json::to_string(&p)) {
        // Full or refused: the choice still holds for this visit.
        let _ = s.set_item(KEY, &text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scormcraft_core::schema::PlayerLayout;

    #[test]
    fn the_learners_choices_go_over_the_authors_style() {
        let course = CaptionStyle { font_size_px: 20, color: Color::hex("#ff0000"), ..Default::default() };
        assert_eq!(CaptionPrefs::default().over(course.clone()), course, "no choices, no change");
        let p = CaptionPrefs { size: CaptionSize::Larger, look: CaptionLook::BlackOnWhite, position: Some(CaptionPosition::Top) };
        let s = p.over(course.clone());
        assert_eq!((s.font_size_px, s.position), (36, CaptionPosition::Top));
        assert_eq!((s.color, s.background_color, s.background_opacity), (Color::hex("#000000"), Color::hex("#ffffff"), 1.0));
    }

    #[test]
    fn what_was_kept_comes_back_and_nonsense_does_not() {
        let p = Prefs { subtitles: Some(false), volume: Some(0.5), speed: Some(1.5), ..Default::default() };
        assert_eq!(Prefs::parse(&serde_json::to_string(&p).unwrap()), p);
        assert_eq!(Prefs::parse("not json"), Prefs::default());
        assert_eq!(Prefs::parse(r#"{"volume":0,"speed":40}"#), Prefs::default(), "silence and odd speeds are not kept");
    }

    #[test]
    fn a_choice_with_no_control_to_undo_it_is_left_out() {
        let p = Prefs { subtitles: Some(false), volume: Some(0.5), speed: Some(2.0), ..Default::default() };
        // The usual player has volume and CC, and no speed button.
        let got = p.for_layout(&PlayerLayout::default().resolve());
        assert_eq!((got.subtitles, got.volume, got.speed), (Some(false), Some(0.5), None));
    }

    #[test]
    fn a_skin_keeps_only_what_can_be_changed_back_on_it() {
        let p = || Prefs { subtitles: Some(true), volume: Some(0.1), speed: Some(2.0), ..Default::default() };
        let with = |action: &str| {
            let rect = serde_json::json!({ "x": 0.0, "y": 0.0, "width": 9.0, "height": 9.0 });
            let widgets = serde_json::json!([{ "type": "volume" }, { "type": "speed" }]);
            let layout: PlayerLayout = serde_json::from_value(serde_json::json!({ "regions": { "bottom": { "widgets": widgets } },
                "skin": { "name": "S", "art": "media/a.svg", "width": 160.0, "height": 100.0, "screen": rect, "zones": [{ "action": action, "rect": rect }] } }))
            .unwrap();
            let got = p().for_layout(&layout.resolve());
            (got.subtitles, got.volume, got.speed)
        };
        // Subtitles have their button under the artwork.
        assert_eq!(with("next"), (Some(true), None, None));
        assert_eq!(with("volume-up"), (Some(true), Some(0.1), None));
    }
}
