//! Software simulations: a slide for each step in a program, made of a picture
//! of it and where to click.
//!
//! Every slide is ordinary: a picture, hotspots, a text, triggers. So the
//! steps are edited afterwards like anything else, and play in every export.
//! The same [`Step`]s make a [`Mode::Demo`] to watch, a [`Mode::Try`] to do
//! with help, and a [`Mode::Test`] that is scored.

use std::io::Cursor;

use image::metadata::Orientation;
use image::{ImageDecoder, ImageEncoder, ImageReader, Limits};
use scormcraft_core::schema::{Slide, StageSize};
use scormcraft_core::{Id, LocaleKey, MediaSrc};
use serde_json::{json, Value};

/// Most steps made at once.
pub const MAX_STEPS: usize = 200;
/// Largest side of a picture that can be covered, in pixels.
const MAX_SIDE: u32 = 10_000;
/// Smallest click area, in the slide's px: WCAG 2.2 asks for 24.
const LEAST_AREA: f64 = 24.0;

/// A place on a picture, in shares (0 to 1) of it from its top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    /// Around a click on a picture of `(w, h)` px: about the size of a button.
    pub fn around(x: f64, y: f64, (w, h): (u32, u32)) -> Self {
        let side = f64::from(w.max(h)).max(1.0) * 0.035;
        let (hw, hh) = (side * 1.4 / f64::from(w.max(1)), side * 0.8 / f64::from(h.max(1)));
        Self { x: x - hw, y: y - hh, width: 2.0 * hw, height: 2.0 * hh }.within()
    }

    /// The part of it that is on the picture.
    pub fn within(self) -> Self {
        let side = |at: f64, size: f64| {
            let (a, b) = (if at.is_finite() { at } else { 0.0 }, if size.is_finite() { size.max(0.0) } else { 0.0 });
            let (from, to) = (a.clamp(0.0, 1.0), (a + b).clamp(0.0, 1.0));
            (from, to - from)
        };
        let ((x, width), (y, height)) = (side(self.x, self.width), side(self.y, self.height));
        Self { x, y, width, height }
    }

    pub fn middle(self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub picture: MediaSrc,
    /// Its size in pixels.
    pub size: (u32, u32),
    /// Where to click to go on. Without one the learner reads, and goes on.
    pub click: Option<Area>,
    /// What to do, or what there is to see. Plain text.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The learner watches the pointer do it.
    Demo,
    /// The learner does it. A wrong click shows where to click.
    Try,
    /// The learner does it, and each step counts for the score.
    Test,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Demo, Mode::Try, Mode::Test];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Demo => "demo",
            Mode::Try => "try",
            Mode::Test => "test",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.key() == key)
    }
}

/// The words the slides need besides the steps' own, in the course's language.
#[derive(Debug, Clone, PartialEq)]
pub struct Words {
    /// A slide's name and its picture's description, before the step's number.
    pub step: String,
    /// The place to click, for a screen reader.
    pub here: String,
    /// All the rest of the picture.
    pub elsewhere: String,
    /// What helps after a wrong click.
    pub hint: String,
}

impl Default for Words {
    fn default() -> Self {
        Self { step: "Step".into(), here: "Click here".into(), elsewhere: "Somewhere else in the program".into(), hint: "Not there. Click the marked place.".into() }
    }
}

fn escaped(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\n', "<br>")
}

const DARK: &str = "#101828";
const MARK: &str = "#e11d48";
/// A pointer, its tip at the top left.
const POINTER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 32"><path d="M1 1v24l6-5 4 10 5-2-4-10h8z" fill="#ffffff" stroke="#101828" stroke-width="2" stroke-linejoin="round"/></svg>"##;

/// How long the pointer waits, and moves, in ms.
const WAIT: f64 = 700.0;
const MOVE: f64 = 900.0;

/// Time to read `text`, in ms.
fn reading(text: &str) -> f64 {
    (1500.0 + 380.0 * text.split_whitespace().count() as f64).min(20_000.0)
}

struct Place {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Place {
    /// A picture of `size`, as large as fits in the middle of the slide.
    fn fit(size: (u32, u32), stage: StageSize) -> Self {
        let (w, h) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
        let (sw, sh) = (f64::from(stage.width), f64::from(stage.height));
        let k = (sw / w).min(sh / h);
        Self { x: ((sw - w * k) / 2.0).round(), y: ((sh - h * k) / 2.0).round(), w: (w * k).round(), h: (h * k).round() }
    }

    /// `a` on the slide, and not too small to hit.
    fn of(&self, a: Area) -> Self {
        let a = a.within();
        let grow = |at: f64, size: f64, from: f64, room: f64| {
            let to = size.max(LEAST_AREA).min(room);
            let at = at - (to - size) / 2.0;
            (at.clamp(from, (from + room - to).max(from)).round(), to.round())
        };
        let (x, w) = grow(self.x + a.x * self.w, a.width * self.w, self.x, self.w);
        let (y, h) = grow(self.y + a.y * self.h, a.height * self.h, self.y, self.h);
        Self { x, y, w, h }
    }

    fn json(&self) -> (Value, Value) {
        (json!({ "x": self.x, "y": self.y }), json!({ "width": self.w, "height": self.h }))
    }
}

fn block(id: &Id, name: &str, at: &Place, kind: Value) -> Value {
    let (position, size) = at.json();
    let mut b = json!({ "id": id, "name": name, "position": position, "size": size });
    b.as_object_mut().expect("an object").extend(kind.as_object().expect("an object").clone());
    b
}

fn trigger(name: &str, event: Value, action: Value) -> Value {
    json!({ "id": Id::new(), "name": name, "event": event, "actions": [action] })
}

/// A slide for each step, in order.
pub fn slides(steps: &[Step], mode: Mode, stage: StageSize, locale: &LocaleKey, words: &Words) -> Result<Vec<Slide>, String> {
    if steps.is_empty() {
        return Err("there are no steps".into());
    }
    if steps.len() > MAX_STEPS {
        return Err(format!("a simulation has at most {MAX_STEPS} steps"));
    }
    // Where the pointer comes from: the click before, else the middle.
    let mut from = (f64::from(stage.width) / 2.0, f64::from(stage.height) / 2.0);
    let mut out = Vec::with_capacity(steps.len());
    for (i, step) in steps.iter().enumerate() {
        let (slide, to) = one(step, i, i + 1 == steps.len(), mode, stage, locale, words, from);
        from = to;
        out.push(serde_json::from_value(slide).map_err(|e| format!("step {}: {e}", i + 1))?);
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn one(step: &Step, i: usize, last: bool, mode: Mode, stage: StageSize, locale: &LocaleKey, words: &Words, from: (f64, f64)) -> (Value, (f64, f64)) {
    let said = |s: &str| json!({ locale.as_str(): s });
    let id = Id::new();
    let name = format!("{} {}", words.step, i + 1);
    let picture = Place::fit(step.size, stage);
    let target = step.click.map(|a| picture.of(a));
    let text = step.text.trim();
    let scale = f64::from(stage.height) / 720.0;

    let mut blocks = vec![block(&Id::new(), &name, &picture, json!({ "type": "image", "src": step.picture, "alt": said(&name), "fit": "fill" }))];
    let (mut layers, mut triggers, mut entries) = (vec![], vec![], vec![]);
    let mut slide = json!({ "id": id, "type": "content", "name": name });
    let mut to = from;

    if let Some(t) = &target {
        let here = Id::new();
        to = ((t.x + t.w / 2.0).round(), (t.y + t.h / 2.0).round());
        let ring = |id: &Id| {
            let line = (3.0 * scale).max(2.0);
            block(id, &words.here, t, json!({ "type": "shape", "shape": "rectangle", "fill": "transparent", "border": { "width": line, "style": "solid", "color": MARK, "radius": 6.0 } }))
        };
        if mode == Mode::Demo {
            let (mark, pointer) = (Id::new(), Id::new());
            blocks.push(ring(&mark));
            entries.push(json!({ "objectId": mark, "startTime": WAIT + MOVE, "duration": 300.0, "animation": "fadeIn", "easing": "ease" }));
            let at = Place { x: from.0, y: from.1, w: (24.0 * scale).round(), h: (32.0 * scale).round() };
            let mut p = block(&pointer, "Pointer", &at, json!({ "type": "svg", "src": "", "markup": POINTER, "a11y": { "decorative": true } }));
            p["motionPaths"] = json!([{ "id": Id::new(), "objectId": pointer, "type": "line", "relative": false, "startTime": WAIT, "duration": MOVE,
                "startPosition": { "x": from.0, "y": from.1 }, "endPosition": { "x": to.0, "y": to.1 } }]);
            blocks.push(p);
        } else {
            let elsewhere = Id::new();
            blocks.push(block(&elsewhere, &words.elsewhere, &picture, json!({ "type": "hotspot", "a11y": { "ariaLabel": words.elsewhere } })));
            // Someone who can't see the picture goes by these names, in a test too.
            let label = if mode == Mode::Try && !text.is_empty() { text } else { &words.here };
            blocks.push(block(&here, &words.here, t, json!({ "type": "hotspot", "a11y": { "ariaLabel": label } })));
            let next = json!({ "type": "nextSlide" });
            if mode == Mode::Try {
                let (layer, mark, hint) = (Id::new(), Id::new(), Id::new());
                let box_ = caption(stage, to.1 < f64::from(stage.height) / 2.0, scale);
                layers.push(json!({ "id": layer, "name": words.hint, "blocks": [ring(&mark), text_block(&hint, &words.hint, &box_, scale, said(&format!("<p>{}</p>", escaped(format!("{} {text}", words.hint).trim()))))] }));
                triggers.push(trigger(&words.here, json!({ "type": "click", "targetId": here }), next.clone()));
                triggers.push(trigger(&words.here, json!({ "type": "click", "targetId": mark }), next));
                triggers.push(trigger(&words.hint, json!({ "type": "click", "targetId": elsewhere }), json!({ "type": "showLayer", "layerId": layer })));
            } else {
                // Either way the next picture shows how it looks after the right click.
                triggers.push(trigger(&words.here, json!({ "type": "quizPass" }), next.clone()));
                triggers.push(trigger(&words.elsewhere, json!({ "type": "quizFail" }), next));
                slide["freeformInteraction"] = json!({ "type": "hotspot", "correctBlockIds": [here] });
                // Coming back doesn't give another try.
                slide["revisitBehavior"] = json!("resume");
                slide["completionRule"] = json!({ "type": "interactionAttempted" });
                slide["navigation"] = json!({ "showNext": false, "allowSkip": false });
            }
        }
    }
    if !text.is_empty() {
        let box_ = caption(stage, to.1 < f64::from(stage.height) / 2.0 || target.is_none(), scale);
        blocks.push(text_block(&Id::new(), "Caption", &box_, scale, said(&format!("<p>{}</p>", escaped(text)))));
    }
    if mode == Mode::Demo {
        let length = if target.is_some() { WAIT + MOVE + 900.0 } else { 1000.0 };
        slide["timeline"] = json!({ "duration": length.max(reading(text)).round(), "entries": entries, "cuePoints": [] });
        if !last {
            slide["advanceBehavior"] = json!("auto");
        }
    }
    slide["blocks"] = Value::Array(blocks);
    slide["layers"] = Value::Array(layers);
    slide["triggers"] = Value::Array(triggers);
    (slide, to)
}

/// The caption's place: at the bottom, or at the top when the click is below.
fn caption(stage: StageSize, below: bool, scale: f64) -> Place {
    let (sw, sh) = (f64::from(stage.width), f64::from(stage.height));
    let (w, h, gap) = ((sw * 0.6).round(), (84.0 * scale).round(), (20.0 * scale).round());
    Place { x: ((sw - w) / 2.0).round(), y: if below { sh - h - gap } else { gap }, w, h }
}

fn text_block(id: &Id, name: &str, at: &Place, scale: f64, content: Value) -> Value {
    let pad = (12.0 * scale).round();
    block(id, name, at, json!({ "type": "text", "content": content, "fill": DARK, "padding": { "top": pad, "right": pad, "bottom": pad, "left": pad }, "border": { "width": 0.0, "style": "solid", "color": DARK, "radius": 8.0 },
        "style": { "fontSize": (20.0 * scale).round().max(16.0), "color": "#ffffff", "textAlign": "center", "verticalAlign": "center" } }))
}

fn open(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    let mut r = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(400 * 1024 * 1024);
    r.limits(limits);
    let mut d = r.into_decoder().map_err(|e| e.to_string())?;
    // As it is shown: a photo may say which way up it goes. What the author
    // covers is where they see it.
    let turn = d.orientation().map_err(|e| e.to_string())?;
    let mut img = image::DynamicImage::from_decoder(d).map_err(|e| e.to_string())?;
    img.apply_orientation(turn);
    Ok(img)
}

/// A PNG or JPEG picture's size in pixels, the way up it is shown.
pub fn size_of(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut d = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let (w, h) = d.dimensions();
    let on_its_side = matches!(d.orientation().ok()?, Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH);
    Some(if on_its_side { (h, w) } else { (w, h) }).filter(|(w, h)| *w > 0 && *h > 0 && *w <= MAX_SIDE && *h <= MAX_SIDE)
}

/// A small PNG of the picture, at most `side` px wide and high.
pub fn thumbnail(bytes: &[u8], side: u32) -> Result<Vec<u8>, String> {
    let small = open(bytes)?.thumbnail(side, side).into_rgb8();
    png(&small)
}

/// The picture with `areas` painted over, as a PNG. What was there is gone from
/// the file, not only from sight.
pub fn cover(bytes: &[u8], areas: &[Area]) -> Result<Vec<u8>, String> {
    let mut img = open(bytes)?.into_rgb8();
    let (w, h) = img.dimensions();
    for a in areas {
        let a = a.within();
        // Every pixel it touches.
        let span = |at: f64, size: f64, all: u32| ((at * f64::from(all)).floor() as u32, ((at + size) * f64::from(all)).ceil().min(f64::from(all)) as u32);
        let ((x0, x1), (y0, y1)) = (span(a.x, a.width, w), span(a.y, a.height, h));
        for y in y0..y1 {
            for x in x0..x1 {
                img.put_pixel(x, y, image::Rgb([0x98, 0xa2, 0xb3]));
            }
        }
    }
    png(&img)
}

fn png(img: &image::RgbImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out).write_image(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use scormcraft_core::Validate;

    use super::*;

    const STAGE: StageSize = StageSize { width: 1280, height: 720 };

    fn steps() -> Vec<Step> {
        let step = |click: Option<Area>, text: &str| Step { picture: MediaSrc::try_from("media/a.png".to_owned()).unwrap(), size: (1000, 1000), click, text: text.into() };
        vec![step(Some(Area { x: 0.0, y: 0.0, width: 0.1, height: 0.05 }), "Click File & <Open>"), step(Some(Area::around(0.99, 0.99, (1000, 1000))), ""), step(None, "Done")]
    }

    fn made(mode: Mode) -> Vec<Value> {
        let all = slides(&steps(), mode, STAGE, &LocaleKey::try_from("en").unwrap(), &Words::default()).unwrap();
        for s in &all {
            s.check().unwrap();
        }
        all.iter().map(|s| serde_json::to_value(s).unwrap()).collect()
    }

    #[test]
    fn a_try_goes_on_from_the_right_place_and_helps_elsewhere() {
        let all = made(Mode::Try);
        assert_eq!(all.len(), 3);
        let blocks = all[0]["blocks"].as_array().unwrap();
        // A square picture in the middle of a wide slide, and the click on it.
        assert_eq!((&blocks[0]["position"]["x"], &blocks[0]["size"]["width"]), (&json!(280.0), &json!(720.0)));
        assert_eq!((&blocks[2]["position"], &blocks[2]["size"]), (&json!({ "x": 280.0, "y": 0.0 }), &json!({ "width": 72.0, "height": 36.0 })));
        assert_eq!(blocks[2]["a11y"]["ariaLabel"], "Click File & <Open>");
        assert!(blocks[3]["content"]["en"].as_str().unwrap().contains("File &amp; &lt;Open&gt;"));
        assert_eq!(all[0]["triggers"].as_array().unwrap().len(), 3);
        assert_eq!(all[0]["layers"].as_array().unwrap().len(), 1);
        assert!(all[2]["triggers"].as_array().unwrap().is_empty());
        // The caption keeps clear of a click at the bottom.
        assert!(all[1]["layers"][0]["blocks"][1]["position"]["y"].as_f64().unwrap() < 100.0);
    }

    #[test]
    fn a_test_scores_each_click_and_a_demo_plays_by_itself() {
        let test = made(Mode::Test);
        assert_eq!(test[0]["freeformInteraction"]["correctBlockIds"], json!([test[0]["blocks"][2]["id"]]));
        assert!(test[2].get("freeformInteraction").is_none());
        let demo = made(Mode::Demo);
        assert_eq!((&demo[0]["advanceBehavior"], &demo[2]["advanceBehavior"]), (&json!("auto"), &json!("user")));
        // The pointer starts where it clicked before.
        assert_eq!(demo[1]["blocks"][2]["motionPaths"][0]["startPosition"], demo[0]["blocks"][2]["motionPaths"][0]["endPosition"]);
    }

    #[test]
    fn they_play() {
        use scormcraft_player::{Effect, Input, Player};
        let play = |mode: Mode| {
            let course = json!({ "id": Id::new(), "metadata": { "title": { "en": "How to" } }, "scenes": [{ "id": Id::new(), "name": "One", "slides": made(mode) }] });
            let mut p = Player::new(std::sync::Arc::new(serde_json::from_value(course).unwrap()), 1);
            p.handle(Input::Start);
            p
        };
        let spot = |p: &Player, n: usize| p.current_slide().base.blocks[n].id().clone();
        let at = |p: &Player| p.current_slide().base.name.clone();

        let mut p = play(Mode::Try);
        let wrong = p.handle(Input::Click { block_id: spot(&p, 1) });
        assert!(wrong.iter().any(|e| matches!(e, Effect::LayerShown { .. })) && at(&p) == "Step 1", "{wrong:?}");
        // The mark that helps can be clicked too.
        let mark = p.current_slide().base.layers[0].blocks[0].id().clone();
        p.handle(Input::Click { block_id: mark });
        assert_eq!(at(&p), "Step 2");
        p.handle(Input::Click { block_id: spot(&p, 2) });
        assert_eq!((at(&p), p.score()), ("Step 3".into(), None));

        let mut p = play(Mode::Test);
        p.handle(Input::Next);
        assert_eq!(at(&p), "Step 1", "no way round a step");
        p.handle(Input::Click { block_id: spot(&p, 2) });
        p.handle(Input::Click { block_id: spot(&p, 1) });
        assert_eq!((at(&p), p.score()), ("Step 3".into(), Some(50.0)));

        let mut p = play(Mode::Demo);
        for _ in 0..200 {
            p.handle(Input::Tick { ms: 100.0 });
        }
        assert_eq!(at(&p), "Step 3");
    }

    #[test]
    fn covered_parts_are_gone_from_the_picture() {
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png).write_image(&[200u8; 10 * 10 * 3], 10, 10, image::ExtendedColorType::Rgb8).unwrap();
        assert_eq!(size_of(&png), Some((10, 10)));
        let out = image::load_from_memory(&cover(&png, &[Area { x: 0.25, y: 0.0, width: 0.2, height: 2.0 }]).unwrap()).unwrap().into_rgb8();
        let row: Vec<bool> = (0..10).map(|x| out.get_pixel(x, 9).0 == [200; 3]).collect();
        assert_eq!(row, [true, true, false, false, false, true, true, true, true, true]);
        assert_eq!(size_of(&thumbnail(&png, 4).unwrap()), Some((4, 4)));
        assert!(cover(b"not a picture", &[]).is_err());

        // A photo that says it is on its side: what is covered is what is seen.
        let mut jpeg = Vec::new();
        // Stored 40 by 20, red on the left. Shown 20 by 40, red at the top.
        let stored = image::RgbImage::from_fn(40, 20, |x, _| image::Rgb(if x < 20 { [255, 0, 0] } else { [0, 0, 255] }));
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg).encode_image(&stored).unwrap();
        let exif = b"\xff\xe1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        jpeg.splice(2..2, exif.iter().copied());
        assert_eq!(size_of(&jpeg), Some((20, 40)));
        let out = image::load_from_memory(&cover(&jpeg, &[Area { x: 0.0, y: 0.0, width: 1.0, height: 0.55 }]).unwrap()).unwrap().into_rgb8();
        assert_eq!(out.dimensions(), (20, 40));
        assert!(out.pixels().all(|p| p.0[0] < 0xa8), "nothing red is left");
        assert_eq!(size_of(b"GIF89a"), None);
    }

    #[test]
    fn a_click_area_stays_on_the_picture() {
        let a = Area::around(0.0, 1.0, (1600, 900));
        assert!(a.x == 0.0 && a.y + a.height <= 1.0 && a.width > 0.0 && a.height > 0.0, "{a:?}");
        assert_eq!(Area { x: f64::NAN, y: -5.0, width: f64::INFINITY, height: 5.5 }.within(), Area { x: 0.0, y: 0.0, width: 0.0, height: 0.5 });
    }
}
