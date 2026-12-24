//! A course as an MP4 video: `scormcraft video`, and the desktop app's
//! **Export**.
//!
//! The course is played by the real player, in a browser already on the
//! computer, and recorded a frame at a time:
//!
//! 1. [`prepare`] makes a copy of the course that plays by itself.
//! 2. The browser opens the player and that copy. It gets their files over
//!    its debugging connection, so there is no server and no port, and
//!    nothing is fetched from anywhere else.
//! 3. `clock.js` holds the page's clock, sound and video, and moves them on
//!    one frame at a time. A frame that looks like the last isn't drawn again.
//! 4. `encode.js` has the browser encode the pictures (H.264) and, once it is
//!    known what was heard when, the sound (AAC).
//! 5. [`mp4`] writes the file.
//!
//! What a learner would do is left undone unless the person says otherwise:
//! [`answers`] can have questions answered and a way chosen where the course
//! divides. What any other click would open stays closed.

pub mod answers;
mod mp4;
mod prepare;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use scormcraft_core::schema::{BlockKind, CaptionCue, Course};
use scormcraft_core::{Id, LocaleKey, MediaSrc};
use scormcraft_export::{export_scorm, Version};
use serde::Deserialize;
use serde_json::{json, Value};

use self::answers::Choices;
use crate::folder;
use crate::picture::{self, Session};
use crate::target::Target;

/// Where the page thinks it is. Encoders only work on a secure page, which
/// `https` makes it; the name can't exist (RFC 2606).
const SITE: &str = "https://course.scormcraft.invalid/";
/// An empty page, for finding out how long sounds and videos are.
const PROBE: &str = "probe/";
const FPS: u32 = 30;
/// Longest a picture stands before it is sent again, so a player can jump
/// about in a slide that doesn't move.
const REPEAT: u64 = FPS as u64;
/// Most frames between pictures that stand on their own, in a slide that
/// holds still and in one that moves.
const KEY_STILL: u64 = 5 * FPS as u64;
const KEY_MOVING: u64 = 2 * FPS as u64;
/// Frames without a change after which movement is over.
const REST: u64 = 3;
/// The video track's timescale: every frame is this many ticks of it.
const TICKS: u32 = 512;
/// Most of a file sent in one answer to a request for part of it.
const PART: usize = 4 * 1024 * 1024;
/// Longest video made, in minutes.
const MAX_MINUTES: u64 = 240;
/// Seconds of sound mixed at a time.
const MIX_S: f64 = 10.0;
/// Longest one step may take: a slow computer, a large video on the slide.
const STEP: Duration = Duration::from_secs(120);

const CLOCK: &str = include_str!("clock.js");
const ENCODE: &str = include_str!("encode.js");

/// How many lines of picture: the shorter side, whichever way up the slides are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Size {
    Hd720,
    #[default]
    Hd1080,
}

impl Size {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim_end_matches('p') {
            "720" => Some(Size::Hd720),
            "1080" => Some(Size::Hd1080),
            _ => None,
        }
    }

    /// Width and height for slides of `stage` size: even, as H.264 wants, and
    /// no more than the size's usual 16:9 picture holds.
    fn fit(self, stage: (f64, f64)) -> (u32, u32) {
        let (short, long) = match self {
            Size::Hd720 => (720.0, 1280.0),
            Size::Hd1080 => (1080.0, 1920.0),
        };
        let (w, h) = stage;
        let scale = (short / w.min(h)).min(long / w.max(h));
        let even = |x: f64| ((x * scale / 2.0).round() as u32 * 2).max(2);
        (even(w), even(h))
    }

    fn bitrate(self) -> u32 {
        match self {
            Size::Hd720 => 3_000_000,
            Size::Hd1080 => 6_000_000,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Captions {
    /// In a file beside the video, for the site it is uploaded to.
    #[default]
    File,
    /// Drawn on the picture.
    Burnt,
    Off,
}

impl Captions {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "file" => Some(Captions::File),
            "burnt" | "burned" | "burnt-in" => Some(Captions::Burnt),
            "none" | "off" => Some(Captions::Off),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Options {
    pub size: Size,
    pub captions: Captions,
    /// One of the course's languages; its own when `None`.
    pub language: Option<String>,
    /// How long a slide without narration stays. `None`: long enough to read it.
    pub seconds: Option<f64>,
    pub choices: Choices,
}

/// How far the work is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    /// 0 to 1.
    pub done: f64,
}

/// What [`make`] answers when `progress` told it to stop.
pub const CANCELLED: &str = "cancelled";

/// A finished video.
#[derive(Debug)]
pub struct Made {
    pub seconds: f64,
    pub width: u32,
    pub height: u32,
    /// The captions file written beside it.
    pub captions: Option<PathBuf>,
    /// Things the person should know.
    pub warnings: Vec<String>,
    /// The slides it shows, in order.
    pub slides: Vec<Id>,
}

/// The files the page may ask for, by their path.
type Files = HashMap<String, Vec<u8>>;

/// Record `course` to `out`. `media` holds the course's files and `player`
/// the built web player's. `progress` hears how far it is, often, and answers
/// whether to go on. Nothing is left at `out` unless the video is whole.
pub fn make(course: &Course, media: Vec<(MediaSrc, Vec<u8>)>, player: &[(String, Vec<u8>)], options: &Options, out: &Path, progress: &mut dyn FnMut(Progress) -> bool) -> Result<Made, String> {
    let browser = picture::browser().ok_or("no browser was found to play the course: install Chrome, Edge, Brave or Chromium (or set SCORMCRAFT_BROWSER to one)")?;
    if options.seconds.is_some_and(|s| !(1.0..=600.0).contains(&s)) {
        return Err("a slide can stay from 1 to 600 seconds".into());
    }
    let course = in_language(course, options.language.as_deref())?;
    let media: HashMap<MediaSrc, Vec<u8>> = media.into_iter().collect();
    let mut session = Session::open_moving(&browser)?;
    let mut tab = Tab::open(&mut session)?;

    let lengths = tab.lengths(&prepare::timed_media(&course), &media)?;
    let plan = prepare::prepare(course, &lengths, options.captions == Captions::Burnt, options.seconds, &options.choices);
    let site = site(&plan.course, &media, player)?;
    let spoken = if options.captions == Captions::File { spoken(&plan.course, &media) } else { Spoken::new() };
    drop(media);

    let stage = (f64::from(plan.course.stage_size.width), f64::from(plan.course.stage_size.height));
    let (width, height) = options.size.fit(stage);
    let mut recorder = Recorder::start(tab, site, stage, (width, height), options.size.bitrate())?;
    recorder.tab.eval::<Value>(None, &format!("__scormcraftVideo.direct({}, {}), null", json!(plan.acts), json!((options.captions == Captions::Burnt).then_some(&plan.course.metadata.language))))?;
    let taped = recorder.play(&plan, progress)?;
    let mut warnings = plan.notes;
    let missed: Vec<Id> = recorder.tab.eval(None, "__scormcraftVideo.missed()")?;
    let name = |id: &Id| plan.course.find_slide(id).map_or_else(|| id.to_string(), |s| format!("\"{}\"", crate::terminal::one_line(&s.base.name)));
    if !missed.is_empty() {
        warnings.push(format!("What you chose couldn't be done on {}, so the course went on without it.", missed.iter().take(3).map(name).collect::<Vec<_>>().join(", ")));
    }
    if let Some(id) = &taped.back_at {
        warnings.push(format!("The video ends where the course goes back to {}, which it had already shown.", name(id)));
    }
    let (tracks, silent, heard) = recorder.finish(&taped, progress)?;
    if silent > 0 {
        warnings.push(format!("{silent} sound file{} couldn't be read, so {} missing from the video.", if silent == 1 { "" } else { "s" }, if silent == 1 { "it is" } else { "they are" }));
    }
    let unseen: Vec<&str> = plan.course.slides().filter(|s| !plan.skip.contains(s.id()) && !taped.slides.iter().any(|(id, _)| id == s.id())).map(|s| s.base.name.as_str()).collect();
    if !unseen.is_empty() {
        let named: Vec<String> = unseen.iter().take(3).map(|n| format!("\"{}\"", crate::terminal::one_line(n))).collect();
        warnings.push(format!(
            "{} slide{} not in the video, because the course only goes there when a learner chooses to: {}{}.",
            unseen.len(),
            if unseen.len() == 1 { " is" } else { "s are" },
            named.join(", "),
            if unseen.len() > 3 { " and others" } else { "" }
        ));
    }

    save(out, tracks)?;
    let captions = match options.captions {
        Captions::File => captions(&plan.course, &taped, &spoken, &heard),
        _ => String::new(),
    };
    let beside = if captions.is_empty() {
        None
    } else {
        Some(save_captions(out, &captions)?)
    };
    progress(Progress { done: 1.0 });
    Ok(Made { seconds: taped.frames as f64 / f64::from(FPS), width, height, captions: beside, warnings, slides: taped.slides.into_iter().map(|(id, _)| id).collect() })
}

/// The course as written in one language: `language`, or its own.
fn in_language(course: &Course, language: Option<&str>) -> Result<Course, String> {
    let locale = match language {
        None => course.metadata.language.clone(),
        Some(l) => LocaleKey::try_from(l).ok().filter(|l| *l == course.metadata.language || course.metadata.supported_locales.contains(l)).ok_or_else(|| format!("the course has no language {l:?}"))?,
    };
    course.for_language(&locale).ok_or_else(|| "the course could not be cut down to one language".into())
}

/// The course packaged as a website, as files.
fn site(course: &Course, media: &HashMap<MediaSrc, Vec<u8>>, player: &[(String, Vec<u8>)]) -> Result<Files, String> {
    let zip = export_scorm(course, |src| media.get(src).cloned(), player, Version::Web).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(|e| e.to_string())?;
    let mut files = Files::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = f.name().map_err(|e| e.to_string())?.to_string();
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        files.insert(name, bytes);
    }
    Ok(files)
}

/// Write the movie beside `out`, then put it there in one step.
fn save(out: &Path, mut tracks: Vec<mp4::Track>) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("{}: {e}", out.display());
    let part = out.with_extension(format!("part-{}", Id::new()));
    let mut write = || -> std::io::Result<()> {
        let mut to = BufWriter::new(File::options().write(true).create_new(true).open(&part)?);
        mp4::write(&mut to, &mut tracks)?;
        to.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(&part, out)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&part);
        failed(e)
    })
}

/// Write the captions beside `out`, under its name. A file that is there and
/// says something else stays (someone may have corrected it by hand), and
/// these get a number. Always a new file: a link with that name, even one
/// that leads nowhere, is passed over and not written through.
fn save_captions(out: &Path, captions: &str) -> Result<PathBuf, String> {
    let mut path = out.with_extension("srt");
    let mut n = 2;
    loop {
        match File::options().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                f.write_all(captions.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                // Only an ordinary file of the same length is worth reading:
                // a link or a pipe with this name could go on for ever.
                let same_size = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() == captions.len() as u64);
                if same_size && std::fs::read_to_string(&path).is_ok_and(|there| there == captions) {
                    return Ok(path);
                }
                let stem = out.file_stem().unwrap_or_default().to_string_lossy();
                path = out.with_file_name(format!("{stem}-{n}.srt"));
                n += 1;
            }
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    }
}

// ---------------------------------------------------------------------------
// The page
// ---------------------------------------------------------------------------

/// The browser's one page.
struct Tab<'a> {
    session: &'a mut Session,
}

impl<'a> Tab<'a> {
    fn open(session: &'a mut Session) -> Result<Self, String> {
        let mut tab = Tab { session };
        let made = tab.ask("Target.createTarget", json!({ "url": "about:blank" }))?;
        let attached = tab.ask("Target.attachToTarget", json!({ "targetId": made["targetId"], "flatten": true }))?;
        tab.session.devtools.session = attached["sessionId"].as_str().map(str::to_owned);
        tab.ask("Page.enable", json!({}))?;
        // The page's requests stop here: the course's files are answered, and
        // anything else is refused. An embedded page can run in a process of
        // its own, whose requests aren't seen here; `Session::start` is what
        // keeps those from leaving the computer.
        tab.ask("Fetch.enable", json!({ "patterns": [{ "urlPattern": "*" }] }))?;
        Ok(tab)
    }

    fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.session.devtools.until = Instant::now() + STEP;
        self.session.devtools.ask(method, params)
    }

    fn serve(&mut self, files: Files) {
        self.session.devtools.site = Some(Box::new(move |request| answer(&files, request)));
    }

    /// Run `script`, in the page or in the `world` beside it, and return what
    /// it comes to.
    fn eval<T: for<'d> Deserialize<'d>>(&mut self, world: Option<i64>, script: &str) -> Result<T, String> {
        let mut params = json!({ "expression": script, "awaitPromise": true, "returnByValue": true });
        if let Some(w) = world {
            params["contextId"] = json!(w);
        }
        let mut got = self.ask("Runtime.evaluate", params)?;
        if let Some(e) = got.get("exceptionDetails") {
            let said = e.pointer("/exception/description").or_else(|| e.get("text")).and_then(Value::as_str).unwrap_or("unknown error");
            return Err(format!("the video couldn't be made: {}", said.lines().next().unwrap_or_default()));
        }
        serde_json::from_value(got["result"]["value"].take()).map_err(|e| format!("the browser gave an answer that makes no sense: {e}"))
    }

    fn go(&mut self, path: &str) -> Result<(), String> {
        let went = self.ask("Page.navigate", json!({ "url": format!("{SITE}{path}") }))?;
        match went["errorText"].as_str() {
            Some(e) => Err(format!("the browser couldn't open the course: {e}")),
            None => Ok(()),
        }
    }

    /// How long each file is, in ms. One the browser can't read is left out.
    fn lengths(&mut self, wanted: &[MediaSrc], media: &HashMap<MediaSrc, Vec<u8>>) -> Result<HashMap<MediaSrc, f64>, String> {
        let mut files = Files::from([(PROBE.to_owned(), b"<!DOCTYPE html><title>.</title>".to_vec())]);
        let mut named = Vec::new();
        for src in wanted {
            let Some(bytes) = media.get(src) else { continue };
            let ext = src.as_str().rsplit_once('.').map_or("bin", |(_, e)| e);
            let name = format!("{PROBE}{}.{ext}", named.len());
            files.insert(name.clone(), bytes.clone());
            named.push((src, name));
        }
        if named.is_empty() {
            return Ok(HashMap::new());
        }
        self.serve(files);
        self.go(PROBE)?;
        let mut out = HashMap::new();
        for (src, name) in named {
            let script = format!(
                "new Promise((done) => {{ const v = document.createElement('video'); v.preload = 'metadata'; \
                 v.onloadedmetadata = () => done(Number.isFinite(v.duration) ? v.duration * 1000 : null); v.onerror = () => done(null); \
                 setTimeout(() => done(null), 20000); v.src = {}; }})",
                json!(format!("{SITE}{name}"))
            );
            if let Some(ms) = self.eval::<Option<f64>>(None, &script)? {
                out.insert(src.clone(), ms);
            }
        }
        Ok(out)
    }
}

/// What the page gets for a request, as `Fetch.requestPaused` describes it.
fn answer(files: &Files, request: &Value) -> (&'static str, Value) {
    let id = &request["requestId"];
    let refuse = ("Fetch.failRequest", json!({ "requestId": id, "errorReason": "AddressUnreachable" }));
    let Some(path) = request.pointer("/request/url").and_then(Value::as_str).and_then(|u| u.strip_prefix(SITE)) else { return refuse };
    let path = unescape(path.split(['?', '#']).next().unwrap_or_default());
    let Some(bytes) = files.get(if path.is_empty() { "index.html" } else { path.as_str() }) else {
        return ("Fetch.fulfillRequest", json!({ "requestId": id, "responseCode": 404, "body": "" }));
    };
    let mime = if path.is_empty() || path == PROBE { "text/html" } else { scormcraft_scorm::mime_for(&path) };
    let mut headers = vec![json!({ "name": "Content-Type", "value": mime }), json!({ "name": "Accept-Ranges", "value": "bytes" }), json!({ "name": "Cache-Control", "value": "no-store" })];
    let range = request.pointer("/request/headers").and_then(Value::as_object).and_then(|h| h.iter().find(|(k, _)| k.eq_ignore_ascii_case("range"))).and_then(|(_, v)| v.as_str());
    let (code, body) = match range.and_then(|r| part(r, bytes.len())) {
        Some((from, to)) => {
            headers.push(json!({ "name": "Content-Range", "value": format!("bytes {from}-{}/{}", to - 1, bytes.len()) }));
            (206, &bytes[from..to])
        }
        None => (200, &bytes[..]),
    };
    headers.push(json!({ "name": "Content-Length", "value": body.len().to_string() }));
    ("Fetch.fulfillRequest", json!({ "requestId": id, "responseCode": code, "responseHeaders": headers, "body": BASE64.encode(body) }))
}

/// The bytes a `Range` header asks for, as from and to (not included), and
/// never more than [`PART`] of them.
fn part(range: &str, len: usize) -> Option<(usize, usize)> {
    let (from, to) = range.strip_prefix("bytes=")?.split_once('-')?;
    let from: usize = from.parse().ok()?;
    let to = if to.is_empty() { len } else { to.parse::<usize>().ok()?.saturating_add(1).min(len) };
    (from < to).then(|| (from, to.min(from.saturating_add(PART))))
}

/// `%20` and the like, undone.
fn unescape(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s.as_bytes();
    while let Some((&b, after)) = rest.split_first() {
        let hex = after.get(..2).filter(|_| b == b'%').and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b));
        rest = if hex.is_some() { &after[2..] } else { after };
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------------------------------------------------------------------
// The recording
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct Ready {
    ready: bool,
    error: Option<String>,
}

/// What `frames` in clock.js did.
#[derive(Deserialize)]
struct Went {
    frames: u64,
    skipped: u64,
    moved: bool,
    slide: Option<String>,
}

#[derive(Deserialize)]
struct Picture {
    /// Which frame it is.
    n: u64,
    key: bool,
    data: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Color {
    primaries: Option<String>,
    transfer: Option<String>,
    matrix: Option<String>,
    full_range: Option<bool>,
}

#[derive(Deserialize)]
struct PictureFormat {
    config: Option<String>,
    color: Option<Color>,
}

#[derive(Deserialize)]
struct LastPictures {
    samples: Vec<Picture>,
    format: Option<PictureFormat>,
}

#[derive(Deserialize)]
struct Packet {
    us: u64,
    data: String,
}

#[derive(Deserialize)]
struct SoundFormat {
    codec: String,
    config: Option<String>,
}

#[derive(Deserialize)]
struct Sound {
    samples: Vec<Packet>,
    format: Option<SoundFormat>,
    missing: Vec<String>,
}

/// What was recorded.
struct Taped {
    frames: u64,
    /// Each slide and the frame it began at, in the order they were seen.
    slides: Vec<(Id, u64)>,
    /// The slide it came back to, which ended it.
    back_at: Option<Id>,
}

/// A stretch of a sound or video that was heard, as clock.js wrote it down.
#[derive(Deserialize, serde::Serialize, Clone)]
struct Heard {
    src: String,
    video: bool,
    /// From when until when in the video being made, in ms.
    from: f64,
    until: f64,
    /// Where in the file it began, in seconds.
    at: f64,
    volume: f64,
}

struct Recorder<'a> {
    tab: Tab<'a>,
    /// Where encode.js lives.
    world: i64,
    pictures: File,
    /// Length, whether it stands on its own, and the frame, of each picture.
    index: Vec<(u32, bool, u64)>,
}

/// A file in the browser's scratch folder, which goes when it does.
fn scratch(session: &Session, name: &str) -> Result<File, String> {
    let path = session.dir.0.join(name);
    File::options().read(true).write(true).create_new(true).open(&path).map_err(|e| format!("{}: {e}", path.display()))
}

fn unpack(data: &str) -> Result<Vec<u8>, String> {
    BASE64.decode(data).map_err(|e| format!("the browser sent something damaged: {e}"))
}

impl<'a> Recorder<'a> {
    /// Open the course, at its first slide, with nothing having moved yet.
    fn start(mut tab: Tab<'a>, site: Files, stage: (f64, f64), size: (u32, u32), bitrate: u32) -> Result<Self, String> {
        tab.serve(site);
        tab.ask("Emulation.setDeviceMetricsOverride", json!({ "width": stage.0, "height": stage.1, "deviceScaleFactor": f64::from(size.0) / stage.0, "mobile": false }))?;
        tab.ask("Emulation.setFocusEmulationEnabled", json!({ "enabled": true }))?;
        // The slide fills the picture, without the frame the player gives it.
        let bare = "addEventListener('DOMContentLoaded', () => { const s = document.createElement('style'); s.textContent = \
            '.scormcraft-body,.scormcraft-viewport{padding:0!important;gap:0!important}.scormcraft-main{gap:0!important}.scormcraft-scaler{border-radius:0!important;box-shadow:none!important}\
            .scormcraft-stage video::-webkit-media-controls{display:none!important}*{caret-color:transparent!important}'; document.head.append(s); });";
        tab.ask("Page.addScriptToEvaluateOnNewDocument", json!({ "source": format!("{CLOCK}\nif (window === window.top) {bare}") }))?;
        tab.go("index.html")?;
        let until = Instant::now() + STEP;
        let mut tries = 0;
        loop {
            let r: Ready = tab.eval(None, &format!("window.__scormcraftVideo ? __scormcraftVideo.ready({}) : {{ ready: false, error: null }}", tries > 20))?;
            if r.ready {
                break;
            }
            if let Some(e) = r.error {
                return Err(format!("the course couldn't be played: {e}"));
            }
            if Instant::now() > until {
                return Err("the course took too long to open".into());
            }
            tries += 1;
            std::thread::sleep(Duration::from_millis(50));
        }
        let tree = tab.ask("Page.getFrameTree", json!({}))?;
        let world = tab.ask("Page.createIsolatedWorld", json!({ "frameId": tree.pointer("/frameTree/frame/id"), "worldName": "scormcraft-encode" }))?;
        let world = world["executionContextId"].as_i64().ok_or("the browser gave no place to encode in")?;
        tab.eval::<Value>(Some(world), &format!("{ENCODE}\nnull"))?;
        if !tab.eval::<bool>(Some(world), &format!("scormcraftEncode.start({}, {}, {FPS}, {bitrate})", size.0, size.1))? {
            return Err("this browser can't make H.264 video; Chrome, Edge and Brave can".into());
        }
        let pictures = scratch(tab.session, "pictures")?;
        Ok(Self { tab, world, pictures, index: Vec::new() })
    }

    fn keep(&mut self, pictures: Vec<Picture>) -> Result<(), String> {
        for p in pictures {
            if self.index.last().is_some_and(|(_, _, n)| *n >= p.n) {
                return Err("the browser put the pictures in the wrong order".into());
            }
            let bytes = unpack(&p.data)?;
            self.pictures.write_all(&bytes).map_err(|e| e.to_string())?;
            self.index.push((bytes.len() as u32, p.key, p.n));
        }
        Ok(())
    }

    /// Record frame `n`: as the page is now, or the last picture again.
    fn frame(&mut self, n: u64, look: bool, key: bool) -> Result<(), String> {
        let shot = if look {
            let mut shot = self.tab.ask("Page.captureScreenshot", json!({ "format": "jpeg", "quality": 95, "optimizeForSpeed": true }))?;
            shot["data"].take()
        } else {
            Value::Null
        };
        let made = self.tab.eval(Some(self.world), &format!("scormcraftEncode.frame({n}, {shot}, {key})"))?;
        self.keep(made)
    }

    /// Play the course through.
    fn play(&mut self, plan: &prepare::Plan, progress: &mut dyn FnMut(Progress) -> bool) -> Result<Taped, String> {
        let total: f64 = plan.stays.values().sum::<f64>().max(1.0);
        let skip = json!(plan.skip);
        let ms = 1000.0 / f64::from(FPS);
        let mut taped = Taped { frames: 0, slides: Vec::new(), back_at: None };
        let (mut key_at, mut moving) = (0, true);
        // The slide on screen, the frame its time runs out at, and how much
        // of that it has had (a slide left out has frames of its own).
        let (mut on, mut stays, mut had): (Option<Id>, u64, u64) = (None, 0, 0);
        let mut went = Went { frames: 0, skipped: 0, moved: true, slide: None };
        // Frame 0 is the course as it opened.
        self.frame(0, true, true)?;
        loop {
            let now = went.slide.as_deref().and_then(|s| Id::try_from(s).ok());
            if now.is_some() && now != on {
                let id = now.clone().ok_or("no slide")?;
                if taped.slides.iter().any(|(s, _)| *s == id) {
                    // Back where it has been: the course would go round for ever.
                    taped.back_at = Some(id);
                    break;
                }
                stays = (plan.stays.get(&id).copied().unwrap_or(0.0) / ms).ceil() as u64;
                had = 0;
                if !plan.skip.contains(&id) {
                    taped.slides.push((id, taped.frames));
                }
                on = now;
            }
            // The slide has had its time and the course hasn't gone on: this
            // is the end. Two frames' grace, for the clock's rounding.
            if on.is_some() && had > stays + 2 {
                taped.frames -= (had - stays).min(taped.frames.saturating_sub(1)) * u64::from(!on.as_ref().is_some_and(|id| plan.skip.contains(id)));
                break;
            }
            if taped.frames > MAX_MINUTES * 60 * u64::from(FPS) {
                return Err(format!("the video would be longer than {} hours", MAX_MINUTES / 60));
            }
            if !progress(Progress { done: 0.9 * (taped.frames as f64 * ms / total).min(1.0) }) {
                return Err(CANCELLED.into());
            }
            went = self.tab.eval(None, &format!("__scormcraftVideo.frames({}, {skip})", if moving { REST } else { REPEAT }))?;
            taped.frames += went.frames;
            had += went.frames + went.skipped;
            if went.frames > 0 {
                let key = whole(moving, went.moved, taped.frames - key_at);
                if key {
                    key_at = taped.frames;
                }
                moving = went.moved;
                self.frame(taped.frames, went.moved, key)?;
            }
        }
        // The last frame lasts until the end, not beyond it.
        taped.frames += 1;
        Ok(taped)
    }

    /// Finish the pictures, and mix what was heard. Returns the tracks, and
    /// how many sound files couldn't be read, and what was heard when.
    fn finish(mut self, taped: &Taped, progress: &mut dyn FnMut(Progress) -> bool) -> Result<(Vec<mp4::Track>, usize, Vec<Heard>), String> {
        let last: LastPictures = self.tab.eval(Some(self.world), "scormcraftEncode.finish()")?;
        self.keep(last.samples)?;
        let format = last.format.ok_or("the browser made no pictures")?;
        let config = unpack(&format.config.ok_or("the browser didn't describe the pictures")?)?;
        let size = self.tab.eval::<(u16, u16)>(Some(self.world), "scormcraftEncode.size()")?;
        // Those after the end were recorded while finding out it was the end.
        self.index.retain(|(_, _, n)| *n < taped.frames);
        let ends = self.index.iter().skip(1).map(|(_, _, n)| *n).chain([taped.frames]);
        let samples = self.index.iter().zip(ends).map(|((len, key, n), end)| mp4::Sample { len: *len, key: *key, duration: (end - n) as u32 * TICKS }).collect();
        let mut tracks = vec![mp4::Track {
            kind: mp4::Kind::H264 { width: size.0, height: size.1, config, color: format.color.and_then(color) },
            timescale: FPS * TICKS,
            samples,
            data: self.pictures,
        }];

        let heard: Vec<Heard> = self.tab.eval(None, "__scormcraftVideo.heard()")?;
        if !heard.iter().any(|l| l.volume > 0.0) {
            return Ok((tracks, 0, heard));
        }
        let lines = json!(heard);
        let seconds = taped.frames as f64 / f64::from(FPS);
        let mut data = scratch(self.tab.session, "sound")?;
        let mut samples = Vec::new();
        let mut kind = None;
        let mut missing = HashSet::new();
        let mut from = 0.0;
        while from < seconds {
            let to = (from + MIX_S).min(seconds);
            if !progress(Progress { done: 0.9 + 0.1 * from / seconds }) {
                return Err(CANCELLED.into());
            }
            let s: Sound = self.tab.eval(Some(self.world), &format!("scormcraftEncode.sound({lines}, {from}, {to}, {})", to >= seconds))?;
            for p in &s.samples {
                let bytes = unpack(&p.data)?;
                data.write_all(&bytes).map_err(|e| e.to_string())?;
                samples.push(mp4::Sample { len: bytes.len() as u32, duration: (p.us as f64 * 0.048).round() as u32, key: true });
            }
            missing.extend(s.missing);
            if let Some(f) = s.format {
                kind = Some(sound_kind(&f)?);
            }
            from = to;
        }
        tracks.push(mp4::Track { kind: kind.ok_or("the browser didn't describe the sound")?, timescale: 48_000, samples, data });
        Ok((tracks, missing.len(), heard))
    }
}

/// Whether a frame should be sent whole, not as what changed since the last.
/// What changed is only roughly right while a slide moves, and would stay so:
/// the slide before shows through. So the first frame at rest is whole.
fn whole(was_moving: bool, moved: bool, since: u64) -> bool {
    (was_moving && !moved) || since >= if moved { KEY_MOVING } else { KEY_STILL }
}

fn sound_kind(f: &SoundFormat) -> Result<mp4::Kind, String> {
    let config = f.config.as_deref().map(unpack).transpose()?;
    if f.codec == "opus" {
        // "OpusHead", a version, the channels, then what to skip.
        let pre_skip = config.as_deref().and_then(|c| c.get(10..12)).map_or(312, |b| u16::from_le_bytes([b[0], b[1]]));
        return Ok(mp4::Kind::Opus { pre_skip });
    }
    // AAC-LC, 48 kHz, stereo, if the browser didn't say.
    Ok(mp4::Kind::Aac { config: config.filter(|c| c.len() < 64).unwrap_or_else(|| vec![0x11, 0x90]) })
}

/// The colours' names in WebCodecs as their numbers in ISO/IEC 23091-2.
fn color(c: Color) -> Option<(u16, u16, u16, bool)> {
    let primaries = match c.primaries.as_deref()? {
        "bt709" => 1,
        "bt470bg" => 5,
        "smpte170m" => 6,
        _ => return None,
    };
    let transfer = match c.transfer.as_deref()? {
        "bt709" => 1,
        "smpte170m" => 6,
        "iec61966-2-1" => 13,
        _ => return None,
    };
    let matrix = match c.matrix.as_deref()? {
        "rgb" => 0,
        "bt709" => 1,
        "bt470bg" => 5,
        "smpte170m" => 6,
        _ => return None,
    };
    Some((primaries, transfer, matrix, c.full_range.unwrap_or(false)))
}

// ---------------------------------------------------------------------------
// Captions
// ---------------------------------------------------------------------------

/// The subtitles of videos and sounds on the slides, by the name of the file
/// they go with.
type Spoken = HashMap<String, Vec<CaptionCue>>;

/// The part of a file's address that is its name in the course's media.
fn media_name(address: &str) -> &str {
    address.split_once("media/").map_or(address, |(_, name)| name)
}

fn spoken(course: &Course, media: &HashMap<MediaSrc, Vec<u8>>) -> Spoken {
    let mut out = Spoken::new();
    let lang = &course.metadata.language;
    for block in course.slides().flat_map(|s| s.all_blocks()) {
        let (BlockKind::Video { src, captions: Some(captions), .. } | BlockKind::Audio { src, captions: Some(captions), .. }) = &block.kind else { continue };
        let Some(file) = captions.get(lang).or_else(|| captions.values().next()) else { continue };
        let Some(bytes) = MediaSrc::try_from(file.as_str()).ok().and_then(|f| media.get(&f)) else { continue };
        let cues = scormcraft_story::caption_cues(&String::from_utf8_lossy(bytes), f64::MAX);
        if !cues.is_empty() {
            out.insert(media_name(src.as_str()).to_owned(), cues);
        }
    }
    out
}

/// The subtitles of the narration, and of what was heard on the slides, as a
/// SubRip file at their times in the video. Empty when there are none.
fn captions(course: &Course, taped: &Taped, spoken: &Spoken, heard: &[Heard]) -> String {
    let slides: BTreeMap<&str, _> = course.slides().map(|s| (s.id().as_str(), s)).collect();
    let ms = |frame: u64| frame as f64 * 1000.0 / f64::from(FPS);
    let mut lines: Vec<(f64, f64, &str)> = Vec::new();
    for (i, (id, from)) in taped.slides.iter().enumerate() {
        let from = ms(*from);
        let end = taped.slides.get(i + 1).map_or(ms(taped.frames), |(_, f)| ms(*f));
        let Some(audio) = slides.get(id.as_str()).and_then(|s| s.base.audio.as_ref()) else { continue };
        let cues = audio.captions.get(&course.metadata.language).or_else(|| audio.captions.values().next());
        for c in cues.into_iter().flatten() {
            lines.push((from + c.start, (from + c.end).min(end), &c.text));
        }
    }
    let whole = ms(taped.frames);
    for h in heard {
        let address = unescape(h.src.split(['?', '#']).next().unwrap_or_default());
        let start = h.from - h.at * 1000.0;
        for c in spoken.get(media_name(address.strip_prefix(SITE).unwrap_or(&address))).into_iter().flatten() {
            lines.push(((start + c.start).max(h.from), (start + c.end).min(h.until).min(whole), &c.text));
        }
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = String::new();
    let mut n = 0;
    for (a, b, text) in lines {
        // An empty line ends a caption, so it can't have one inside.
        let text = text.split(['\n', '\r']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
        if a >= b || text.is_empty() {
            continue;
        }
        n += 1;
        out.push_str(&format!("{n}\n{} --> {}\n{text}\n\n", stamp(a), stamp(b)));
    }
    out
}

/// `01:02:03,456`.
fn stamp(ms: f64) -> String {
    let ms = ms.round() as u64;
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

// ---------------------------------------------------------------------------
// The command
// ---------------------------------------------------------------------------

/// `scormcraft video <course> --choices`: what can be chosen, with the ids
/// `--pick` wants.
pub fn list_choices(path: &str) -> Result<String, String> {
    let decisions = answers::decisions(&Target::at(path)?.load()?);
    if decisions.is_empty() {
        return Ok("nothing to choose: no multiple-choice questions, and no slide with more than one way on".into());
    }
    let mut out = String::new();
    for d in decisions {
        out.push_str(&match d.question {
            Some(q) => format!("{} (question on \"{}\"): {q}\n", d.id, d.slide),
            None => format!("{} (ways on from \"{}\")\n", d.id, d.slide),
        });
        for (id, label) in d.options {
            out.push_str(&format!("    {}={id}  {label}\n", d.id));
        }
    }
    Ok(out.trim_end().into())
}

/// `scormcraft video`: record the course at `path` to `out`.
pub fn run(path: &str, out: &str, options: &Options) -> Result<String, String> {
    if !out.to_ascii_lowercase().ends_with(".mp4") {
        return Err("name the file with .mp4".into());
    }
    let player = folder::player_dir().ok_or("no course player found: set SCORMCRAFT_PLAYER_DIR to a built player (apps/player-web, `dx build --platform web --profile player`), or install the SCORMCraft app")?;
    let player = folder::read_player(&player)?;
    let target = Target::at(path)?;
    let course = target.load()?;
    let media = target.media(&course, |_| true)?;
    let mut said = 0;
    let made = make(&course, media, &player, options, Path::new(out), &mut |p| {
        let percent = (p.done * 100.0) as u32;
        if percent >= said + 5 {
            said = percent;
            crate::terminal::complain(&format!("{percent}%"));
        }
        true
    })?;
    let seconds = made.seconds.round() as u64;
    let mut text = format!("wrote {out} ({}x{}, {}:{:02})", made.width, made.height, seconds / 60, seconds % 60);
    if let Some(c) = &made.captions {
        text.push_str(&format!("\nwrote {}", c.display()));
    }
    for w in &made.warnings {
        text.push_str(&format!("\nnote: {w}"));
    }
    Ok(text)
}

#[cfg(test)]
mod tests;
