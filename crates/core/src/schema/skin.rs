//! A player skin: the slide plays inside the author's own artwork.
//!
//! `theme.player.skin` holds the artwork, the rectangle of it where the slide
//! plays, hot zones that work the player, and displays that show where the
//! learner is. It is data and pictures: nothing in a skin runs. Pictures are
//! drawn as images, where a script in an SVG does nothing.
//!
//! All measures are in the artwork's own pixels. See `docs/player-skins.md`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::primitives::LocalizedString;
use super::slides::is_font_stack;
use crate::limits::*;
use crate::types::{Color, MediaSrc};
use crate::validate::{Validate, Validator};

/// Largest side of the artwork, in px.
pub const MAX_SKIN_SIDE: f64 = 8192.0;
/// Smallest side of the artwork, in px.
pub const MIN_SKIN_SIDE: f64 = 100.0;
pub const MAX_HOT_ZONES: usize = 40;
pub const MAX_DISPLAYS: usize = 12;
/// Most keys for one hot zone.
pub const MAX_ZONE_KEYS: usize = 4;
/// Smallest screen a slide is shown on inside a skin, in px on the learner's
/// display. With less room the standard player is used.
pub const MIN_SCREEN: (f64, f64) = (480.0, 270.0);

/// What a hot zone does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum SkinAction {
    Back,
    Next,
    /// Submits the slide's questions.
    Submit,
    /// Opens the course's outline.
    Menu,
    /// Plays the slide from its start.
    Replay,
    PlayPause,
    /// Turns the sound off and on.
    Mute,
    VolumeUp,
    VolumeDown,
    /// Turns subtitles on and off.
    Captions,
    /// Leaves the course, after asking.
    Exit,
}

impl SkinAction {
    /// The wire name.
    pub fn name(self) -> &'static str {
        match self {
            SkinAction::Back => "back",
            SkinAction::Next => "next",
            SkinAction::Submit => "submit",
            SkinAction::Menu => "menu",
            SkinAction::Replay => "replay",
            SkinAction::PlayPause => "play-pause",
            SkinAction::Mute => "mute",
            SkinAction::VolumeUp => "volume-up",
            SkinAction::VolumeDown => "volume-down",
            SkinAction::Captions => "captions",
            SkinAction::Exit => "exit",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SkinRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl SkinRect {
    /// Whether it has a size and lies on artwork of `width` by `height`.
    fn is_on(&self, width: f64, height: f64) -> bool {
        // Written so that a value that is not a number fails.
        self.x >= 0.0 && self.y >= 0.0 && self.width > 0.0 && self.height > 0.0 && self.x + self.width <= width && self.y + self.height <= height
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ZoneShape {
    #[default]
    Rect,
    Ellipse,
}

/// Pictures laid over the artwork at a hot zone, each filling it. A state
/// without one keeps `normal`; without that, the artwork itself shows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
pub struct ZoneImages {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normal: Option<MediaSrc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hover: Option<MediaSrc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pressed: Option<MediaSrc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled: Option<MediaSrc>,
}

impl ZoneImages {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A part of the artwork that works the player: a button, for the learner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct HotZone {
    pub action: SkinAction,
    pub rect: SkinRect,
    #[serde(default)]
    pub shape: ZoneShape,
    /// What a screen reader calls it. Without one it has the action's usual
    /// name, in the learner's language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<LocalizedString>,
    #[serde(default, skip_serializing_if = "ZoneImages::is_empty")]
    pub images: ZoneImages,
    /// Keys that press it: one character, or a name from [`KEY_NAMES`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
}

/// The keys with names that a hot zone can have. Tab and Escape stay the
/// browser's and the dialogs'.
pub const KEY_NAMES: [&str; 22] = [
    "Enter", "Space", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "PageUp", "PageDown", "Home", "End", "F1", "F2", "F3", "F4", "F5", "F6", "F7",
    "F8", "F9", "F10", "F11", "F12",
];

/// One printed character, which someone who speaks to their computer can
/// type by accident (WCAG 2.1.4).
pub fn is_character_key(key: &str) -> bool {
    let mut chars = key.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if !c.is_whitespace() && !c.is_control())
}

/// What a display shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum DisplayKind {
    /// The course's title.
    Title,
    /// The slide's name.
    Slide,
    /// "6 / 14".
    Counter,
    /// A bar that fills as the learner gets on.
    Progress,
    /// "43%".
    Percent,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum DisplayAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SkinDisplay {
    pub shows: DisplayKind,
    pub rect: SkinRect,
    /// The text, or the bar's filled part.
    pub color: Color,
    /// Behind it. Without one the artwork shows through, and whether the
    /// text can be read on it is for the author to see.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Color>,
    /// In the artwork's px. Without one, two thirds of the height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    #[serde(default)]
    pub align: DisplayAlign,
}

/// Fewest and most shades of a filter.
pub const SHADES: std::ops::RangeInclusive<usize> = 2..=8;

/// How the slide looks on the skin's screen, like an old display. The course
/// itself stays as it is, and the learner can turn it off.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
pub struct ScreenFilter {
    /// The only colours there are, `#rrggbb`, from the darkest to the
    /// lightest: 2 to 8. Each part of the slide gets the one for how light it
    /// is.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shades: Vec<Color>,
    /// The size of a dot, in the artwork's px.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pixels: Option<f64>,
    /// How dark the lines across the screen are, up to 0.5.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scanlines: Option<f64>,
}

/// `#rrggbb` as red, green and blue, 0 to 255.
fn rgb(c: &Color) -> Option<[f64; 3]> {
    let hex = c.as_str().strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii())?;
    let part = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok().map(f64::from);
    Some([part(0)?, part(2)?, part(4)?])
}

impl ScreenFilter {
    /// How light the filter takes red, green and blue to be, together 1.
    pub const LIGHT: [f64; 3] = [0.2126, 0.7152, 0.0722];

    /// The shades as red, green and blue, 0 to 255. Empty when it has none.
    pub fn shades(&self) -> Vec<[f64; 3]> {
        self.shades.iter().filter_map(rgb).collect()
    }

    /// What a colour becomes on the screen.
    pub fn shown(&self, color: [f64; 3]) -> [f64; 3] {
        let shades = self.shades();
        let light: f64 = color.iter().zip(Self::LIGHT).map(|(c, l)| c / 255.0 * l).sum();
        // A thousandth, for white, which adds up to a little under 1.
        let at = ((light + 0.001) * shades.len() as f64) as usize;
        shades.get(at.min(shades.len().saturating_sub(1))).copied().unwrap_or(color)
    }
}

impl Validate for ScreenFilter {
    fn validate(&self, v: &mut Validator) {
        if *self == Self::default() {
            v.error("shades", "a filter needs shades, pixels or scanlines");
        }
        if !self.shades.is_empty() {
            v.count("shades", self.shades.len(), *SHADES.start(), *SHADES.end());
        }
        if self.shades.iter().any(|c| rgb(c).is_none()) {
            v.error("shades", "must be colours like #0f380f");
        }
        v.opt_range("pixels", self.pixels, 2.0, 40.0);
        v.opt_range("scanlines", self.scanlines, 0.0, 0.5);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Skin {
    pub name: String,
    /// The artwork, an SVG or another picture, drawn `width` by `height`.
    pub art: MediaSrc,
    pub width: f64,
    pub height: f64,
    /// Where the slide plays.
    pub screen: SkinRect,
    /// Around the artwork.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Color>,
    /// Behind the slide, where its shape leaves some of the screen free.
    #[serde(default, rename = "screenColor", skip_serializing_if = "Option::is_none")]
    pub screen_color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<ScreenFilter>,
    pub zones: Vec<HotZone>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub displays: Vec<SkinDisplay>,
    /// A CSS font-family list for the displays. A skin's own font is one of
    /// the course's `fonts`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// A short sound when a hot zone is pressed. Silent while muted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub click: Option<MediaSrc>,
}

impl Skin {
    /// How large the artwork is drawn in a space of `width` by `height`, as
    /// a factor.
    pub fn scale_in(&self, width: f64, height: f64) -> f64 {
        (width / self.width).min(height / self.height)
    }

    /// The smallest factor at which the slide can still be used.
    pub fn least_scale(&self) -> f64 {
        (MIN_SCREEN.0 / self.screen.width).max(MIN_SCREEN.1 / self.screen.height)
    }

    /// Whether a space has room for the skin. If not, the standard player
    /// is used.
    pub fn fits(&self, width: f64, height: f64) -> bool {
        self.scale_in(width, height) >= self.least_scale()
    }

    pub fn has(&self, action: SkinAction) -> bool {
        self.zones.iter().any(|z| z.action == action)
    }

    /// The action of the zone that has `key`.
    pub fn key(&self, key: &str) -> Option<SkinAction> {
        let same = |k: &String| if is_character_key(k) { k.to_lowercase() == key.to_lowercase() } else { k == key };
        self.zones.iter().find(|z| z.keys.iter().any(same)).map(|z| z.action)
    }

    /// The pictures it draws.
    pub fn pictures(&self) -> impl Iterator<Item = &MediaSrc> {
        let images = self.zones.iter().flat_map(|z| [&z.images.normal, &z.images.hover, &z.images.pressed, &z.images.disabled]);
        std::iter::once(&self.art).chain(images.flatten())
    }

    /// The files it draws and plays.
    pub fn files(&self) -> impl Iterator<Item = &MediaSrc> {
        self.pictures().chain(&self.click)
    }

    /// The skin with each file replaced by what `to` has for it.
    pub fn with_files(&self, to: &BTreeMap<String, String>) -> Skin {
        let mut s = self.clone();
        let swap = |f: &mut MediaSrc| {
            if let Some(new) = to.get(f.as_str()).and_then(|p| MediaSrc::try_from(p.as_str()).ok()) {
                *f = new;
            }
        };
        swap(&mut s.art);
        for z in &mut s.zones {
            [&mut z.images.normal, &mut z.images.hover, &mut z.images.pressed, &mut z.images.disabled].into_iter().flatten().for_each(&swap);
        }
        s.click.iter_mut().for_each(swap);
        s
    }
}

impl Validate for Skin {
    fn validate(&self, v: &mut Validator) {
        v.len_between("name", &self.name, 1, MAX_NAME);
        v.range("width", self.width, MIN_SKIN_SIDE, MAX_SKIN_SIDE);
        v.range("height", self.height, MIN_SKIN_SIDE, MAX_SKIN_SIDE);
        let on = |r: &SkinRect| r.is_on(self.width, self.height);
        const OFF: &str = "must have a size and lie on the artwork";
        if !on(&self.screen) {
            v.error("screen", OFF);
        }
        v.nested("filter", &self.filter);
        // Someone else's server would learn who takes the course, and an
        // export would need it to be there.
        if self.files().any(|f| f.as_str().contains("://")) {
            v.error("art", "a skin's pictures and sound must be files in the course, not web addresses");
        }
        v.count("zones", self.zones.len(), 1, MAX_HOT_ZONES);
        if !self.has(SkinAction::Next) {
            v.error("zones", "needs a hot zone for \"next\", or a learner with a mouse can't go on");
        }
        let mut keys = BTreeSet::new();
        for (i, z) in self.zones.iter().enumerate().take(MAX_HOT_ZONES) {
            v.at(format!("zones/{i}"), |v| {
                if !on(&z.rect) {
                    v.error("rect", OFF);
                }
                if let Some(l) = &z.label {
                    v.nested("label", l);
                    for (locale, text) in &l.0 {
                        v.at("label", |v| v.max_len(locale.as_str(), text, 80));
                    }
                }
                v.count("keys", z.keys.len(), 0, MAX_ZONE_KEYS);
                for k in z.keys.iter().take(MAX_ZONE_KEYS) {
                    if !is_character_key(k) && !KEY_NAMES.contains(&k.as_str()) {
                        v.error("keys", format!("must be one character or one of {}", KEY_NAMES.join(", ")));
                    } else if !keys.insert(k.to_lowercase()) {
                        v.error("keys", format!("the key {k} is used twice"));
                    }
                }
            });
        }
        v.count("displays", self.displays.len(), 0, MAX_DISPLAYS);
        for (i, d) in self.displays.iter().enumerate().take(MAX_DISPLAYS) {
            v.at(format!("displays/{i}"), |v| {
                if !on(&d.rect) {
                    v.error("rect", OFF);
                }
                v.opt_range("fontSize", d.font_size, 1.0, MAX_SKIN_SIDE);
            });
        }
        if let Some(f) = &self.font {
            v.max_len("font", f, MAX_NAME);
            if !is_font_stack(f) {
                v.error("font", "must be a CSS font-family list");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;

    fn doc() -> Value {
        json!({
            "name": "Radio", "art": "media/radio.svg", "width": 1600.0, "height": 1000.0,
            "screen": { "x": 200.0, "y": 100.0, "width": 1200.0, "height": 675.0 },
            "zones": [
                { "action": "next", "rect": { "x": 1200.0, "y": 850.0, "width": 100.0, "height": 100.0 }, "shape": "ellipse", "keys": ["PageDown", "n"] },
                { "action": "play-pause", "rect": { "x": 800.0, "y": 850.0, "width": 100.0, "height": 100.0 }, "images": { "pressed": "media/p.png" } }
            ],
            "displays": [{ "shows": "counter", "rect": { "x": 0.0, "y": 0.0, "width": 200.0, "height": 40.0 }, "color": "#ffffff", "align": "center" }],
            "font": "'Pixel', monospace", "click": "media/click.mp3"
        })
    }

    fn problem(change: impl FnOnce(&mut Value)) -> Option<String> {
        let mut d = doc();
        change(&mut d);
        serde_json::from_value::<Skin>(d).map_err(|e| e.to_string()).and_then(|s| s.check().map_err(|e| e.to_string())).err()
    }

    #[test]
    fn a_skin_round_trips_and_is_part_of_a_layout() {
        let skin: Skin = serde_json::from_value(doc()).unwrap();
        assert!(skin.check().is_ok(), "{:?}", skin.check());
        assert_eq!(serde_json::from_value::<Skin>(serde_json::to_value(&skin).unwrap()).unwrap(), skin);
        assert_eq!(skin.files().map(|f| f.as_str()).collect::<Vec<_>>(), ["media/radio.svg", "media/p.png", "media/click.mp3"]);
        let layout: crate::schema::PlayerLayout = serde_json::from_value(json!({ "skin": doc() })).unwrap();
        assert_eq!(layout.resolve().skin.as_deref(), Some(&skin));
        let bad: crate::schema::PlayerLayout = serde_json::from_value(json!({ "skin": { "name": "", "art": "a.svg", "width": 1.0, "height": 1.0, "screen": { "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0 }, "zones": [] } })).unwrap();
        assert!(bad.check().is_err());
    }

    #[test]
    fn a_skin_that_cannot_work_is_refused() {
        assert_eq!(problem(|_| {}), None);
        let has = |what: &str, change: fn(&mut Value)| {
            let got = problem(change).unwrap_or_default();
            assert!(got.contains(what), "{what:?} not in {got:?}");
        };
        has("next", |d| d["zones"][0]["action"] = json!("back"));
        has("lie on the artwork", |d| d["screen"]["x"] = json!(500.0));
        has("lie on the artwork", |d| d["zones"][1]["rect"]["width"] = json!(0.0));
        has("lie on the artwork", |d| d["displays"][0]["rect"]["y"] = json!(-1.0));
        has("web addresses", |d| d["art"] = json!("https://example.com/a.svg"));
        has("web addresses", |d| d["zones"][1]["images"]["hover"] = json!("https://example.com/a.svg"));
        has("web addresses", |d| d["click"] = json!("https://example.com/a.mp3"));
        has("used twice", |d| d["zones"][1]["keys"] = json!(["N"]));
        has("one character", |d| d["zones"][1]["keys"] = json!(["Escape"]));
        has("one character", |d| d["zones"][1]["keys"] = json!(["Tab"]));
        has("font-family", |d| d["font"] = json!("x; background: url(//e)"));
        // Nothing that could be a script has a place to be.
        has("unknown field", |d| d["script"] = json!("alert(1)"));
        has("unknown field", |d| d["zones"][0]["onclick"] = json!("alert(1)"));
        has("unknown variant", |d| d["zones"][0]["action"] = json!("open-url"));
    }

    #[test]
    fn it_scales_down_until_the_slide_is_too_small() {
        let skin: Skin = serde_json::from_value(doc()).unwrap();
        assert_eq!(skin.scale_in(800.0, 1000.0), 0.5);
        assert_eq!(skin.least_scale(), 0.4);
        assert!(skin.fits(800.0, 500.0) && skin.fits(1920.0, 400.0));
        assert!(!skin.fits(600.0, 1000.0) && !skin.fits(1920.0, 380.0) && !skin.fits(0.0, 0.0));
    }

    #[test]
    fn actions_are_named_as_on_the_wire() {
        use SkinAction::*;
        for a in [Back, Next, Submit, Menu, Replay, PlayPause, Mute, VolumeUp, VolumeDown, Captions, Exit] {
            assert_eq!(serde_json::to_value(a).unwrap(), a.name());
        }
    }

    #[test]
    fn a_filter_gives_each_colour_a_shade() {
        let f: ScreenFilter = serde_json::from_value(json!({ "shades": ["#0f380f", "#306230", "#8bac0f", "#9bbc0f"] })).unwrap();
        let (dark, light) = ([15.0, 56.0, 15.0], [155.0, 188.0, 15.0]);
        assert_eq!(f.shown([0.0; 3]), dark);
        assert_eq!(f.shown([255.0; 3]), light);
        assert_eq!(f.shown([0.0, 0.0, 255.0]), dark, "blue is dark");
        assert_eq!(f.shown([110.0; 3]), [48.0, 98.0, 48.0]);
        assert_eq!(ScreenFilter::default().shown([1.0, 2.0, 3.0]), [1.0, 2.0, 3.0]);
        for good in [json!({ "scanlines": 0.3 }), json!({ "pixels": 6.0 }), json!({ "shades": ["#000000", "#ffffff"] })] {
            assert_eq!(problem(|d| d["filter"] = good.clone()), None);
        }
        for bad in [json!({}), json!({ "shades": ["#000000"] }), json!({ "shades": ["#000", "#fff"] }), json!({ "shades": ["var(--pd-ink)", "#ffffff"] }), json!({ "pixels": 1.0 }), json!({ "scanlines": 0.9 }), json!({ "blur": 1.0 })] {
            assert!(problem(|d| d["filter"] = bad.clone()).is_some(), "{bad}");
        }
    }

    #[test]
    fn keys_press_zones() {
        let skin: Skin = serde_json::from_value(doc()).unwrap();
        assert_eq!((skin.key("PageDown"), skin.key("N"), skin.key("pagedown"), skin.key("x")), (Some(SkinAction::Next), Some(SkinAction::Next), None, None));
        assert!(is_character_key("é") && !is_character_key(" ") && !is_character_key("") && !is_character_key("F1"));
    }
}
