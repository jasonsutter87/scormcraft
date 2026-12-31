//! Pictures of slides, so an assistant can see what it made: one slide, or a
//! sheet of many.
//!
//! The slide is drawn by the player's own components into one HTML page, and
//! a browser already on the computer (Chrome, Edge, Brave or Chromium) takes
//! its picture without opening a window, asked over its debugging connection
//! (the `--screenshot` switch hangs in some versions). The page holds its pictures and
//! fonts itself and its policy allows nothing else: no scripts, no frames,
//! no files, no network.

use std::io::{BufRead, BufReader, PipeReader, PipeWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use dioxus::prelude::*;
use scormcraft_core::limits::MAX_SLIDE_WEIGHT;
use scormcraft_core::schema::expand::Expansion;
use scormcraft_core::schema::Course;
use scormcraft_core::{Id, MediaSrc};
use scormcraft_player_ui::{Still, StillView, PHONE_WIDTH, STYLES};
use serde_json::{json, Value};

use crate::authoring::{opt, s, tool};
use crate::target::Target;

/// Widest picture of one slide; more costs an assistant more to look at
/// without showing more.
const MAX_WIDTH: f64 = 1280.0;
/// Slides on one sheet, and how wide each is.
const SHEET: usize = 12;
const COLUMNS: usize = 3;
const SHEET_WIDTH: f64 = 420.0;
/// Tallest phone page drawn.
const MAX_HEIGHT: u32 = 4000;
/// A picture bigger than this as PNG is sent as JPEG.
const MAX_PNG: usize = 400_000;
const TIMEOUT: Duration = Duration::from_secs(45);
/// Most bytes of pictures and fonts one page holds, each counted every time
/// it is shown: the page carries a copy for each.
const MAX_INLINE: usize = 128 * 1024 * 1024;
/// Most one page may draw, as [`Expansion::slide_cost`] counts it, and most
/// bytes of markup it may come to before pictures are put in.
const MAX_PAGE_WEIGHT: u64 = 2 * MAX_SLIDE_WEIGHT;
const MAX_BODY: usize = 48 * 1024 * 1024;
/// Where the page thinks media is. Every address under it is replaced.
const MEDIA: &str = "https://course.invalid";

const PICTURE_TOOL: &str = "slide_picture";
const SKIN_TOOL: &str = "skin_picture";
/// Most a picture of a skin is, in px.
const SKIN_SIZE: (f64, f64) = (1280.0, 1000.0);

/// How the hot zones of a skin are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zones {
    Idle,
    Hover,
    Pressed,
    /// Outlined, with their names.
    Parts,
}

impl Zones {
    fn css(self) -> String {
        let show = |state: &str| {
            format!(".scormcraft-player .scormcraft-skin-zone[data-has~=\"{state}\"]:enabled img{{visibility:hidden}}.scormcraft-player .scormcraft-skin-zone[data-has~=\"{state}\"]:enabled img.{state}{{visibility:visible}}")
        };
        match self {
            Zones::Idle => String::new(),
            Zones::Hover => show("hover"),
            Zones::Pressed => show("pressed"),
            Zones::Parts => ".scormcraft-skin-zone{outline:3px solid #f0f;background:rgba(255,0,255,.25)}.scormcraft-skin-zone::after{content:attr(aria-label);position:absolute;left:0;top:0;background:#000;color:#fff;font:600 13px/18px system-ui,sans-serif;white-space:nowrap;padding:0 4px;z-index:2}.scormcraft-skin-screen{outline:3px solid #0ff}.scormcraft-skin-display{outline:3px solid #fd0}".into(),
        }
    }
}

pub fn tools() -> Vec<Value> {
    vec![skin_tool(), tool(
        PICTURE_TOOL,
        "See a slide as a learner would: a picture of it, with every object in place (animations finished) and its question panel. Leave out slide for a numbered sheet of the whole course, 12 slides at a time. Look after building or changing slides, and fix text that is cut off, overlaps or is hard to read. Videos and embedded web pages show as empty boxes. Needs Chrome, Edge, Brave or Chromium on this computer.",
        json!({
            "path": { "type": "string", "description": "A course folder, a course .json file, or app:<course id>." },
            "slide": { "type": "string", "description": "The slide's id, or its number in the course (\"1\" is the first)." },
            "layer": { "type": "string", "description": "Also show this layer over the slide: its id or name." },
            "view": { "type": "string", "enum": ["desktop", "phone"], "description": "Default desktop. phone shows the slide as a phone held upright lays it out." },
            "page": { "type": "integer", "minimum": 1, "description": "Which 12 slides, for a sheet. Default 1." }
        }),
        &["path"],
    )]
}

/// Run the tool: what to say and the picture, or `None` if it's another tool.
pub fn call(name: &str, args: &Value) -> Option<Result<(String, Picture), String>> {
    match name {
        PICTURE_TOOL => Some(run(args)),
        SKIN_TOOL => Some(run_skin(args)),
        _ => None,
    }
}

#[derive(Debug)]
pub struct Picture {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
    /// Size in pixels.
    pub width: u32,
    pub height: u32,
}

impl Picture {
    pub fn content(&self) -> Value {
        json!({ "type": "image", "mimeType": self.mime, "data": base64::engine::general_purpose::STANDARD.encode(&self.bytes) })
    }
}

/// One slide to draw.
#[derive(Debug, Clone, PartialEq)]
struct Shot {
    slide: Id,
    layer: Option<Id>,
    /// Shown above it on a sheet.
    caption: Option<String>,
}

fn run(args: &Value) -> Result<(String, Picture), String> {
    let target = Target::at(s(args, "path")?)?;
    let course = target.load()?;
    let browser = browser().ok_or("no browser to draw with: install Chrome, Edge, Brave or Chromium, or set SCORMCRAFT_BROWSER to one. The course itself is fine.")?;
    let view = match opt(args, "view") {
        Some("phone") => StillView::Phone,
        Some("desktop") | None => StillView::Desktop,
        Some(other) => return Err(format!("view {other:?} isn't desktop or phone")),
    };
    let (shots, about) = pick(&course, opt(args, "slide"), opt(args, "layer"), args.get("page").and_then(Value::as_u64).unwrap_or(1))?;
    let media = drawable(&target, &course, &shots)?;
    let stage = course.stage_size;
    let sheet = shots[0].caption.is_some();
    let stage_w = f64::from(stage.width);
    let scale = if sheet { SHEET_WIDTH / stage_w } else { (MAX_WIDTH / stage_w).min(1.0) };
    let phone = view == StillView::Phone && course.find_slide(&shots[0].slide).is_some_and(scormcraft_render::flow::reflows);
    let width = match (sheet, phone) {
        (true, _) => (SHEET_WIDTH + 16.0) * COLUMNS as f64 + 16.0,
        (false, true) => PHONE_WIDTH,
        (false, false) => stage_w * scale,
    };
    let html = page(course, shots, if phone { StillView::Phone } else { StillView::Desktop }, scale, &media)?;
    Ok((about, photograph(&browser, &html, width.round() as u32, MAX_HEIGHT)?))
}

fn skin_tool() -> Value {
    tool(
        SKIN_TOOL,
        "See a course's player skin as a learner would: its artwork with a slide on the screen, the displays and the hot zones. Look after each change to a skin. zones \"parts\" outlines the screen (blue), the displays (yellow) and the hot zones (pink, with their names), to check they lie on the artwork; \"hover\" and \"pressed\" show those pictures of every zone at once. Needs Chrome, Edge, Brave or Chromium on this computer.",
        json!({
            "path": { "type": "string", "description": "A course folder, a course .json file, or app:<course id>. Give it the skin first, with skin_apply." },
            "slide": { "type": "string", "description": "The slide on the screen: its id, or its number in the course. Default the first." },
            "zones": { "type": "string", "enum": ["idle", "hover", "pressed", "parts"], "description": "Default idle." }
        }),
        &["path"],
    )
}

fn run_skin(args: &Value) -> Result<(String, Picture), String> {
    let target = Target::at(s(args, "path")?)?;
    let course = target.load()?;
    let zones = match opt(args, "zones") {
        None | Some("idle") => Zones::Idle,
        Some("hover") => Zones::Hover,
        Some("pressed") => Zones::Pressed,
        Some("parts") => Zones::Parts,
        Some(other) => return Err(format!("zones {other:?} isn't idle, hover, pressed or parts")),
    };
    let (shots, about) = pick(&course, Some(opt(args, "slide").unwrap_or("1")), None, 1)?;
    let skin = course.theme.player.as_ref().and_then(|p| p.skin.as_deref()).ok_or("the course has no skin: give it one with skin_apply")?;
    let browser = browser().ok_or("no browser to draw with: install Chrome, Edge, Brave or Chromium, or set SCORMCRAFT_BROWSER to one. The skin itself is fine.")?;
    let scale = skin.scale_in(SKIN_SIZE.0, SKIN_SIZE.1);
    let (width, name) = (skin.width * scale, skin.name.clone());
    let media = drawable(&target, &course, &shots)?;
    let html = skin_page(course, &shots[0], scale, zones, &media)?;
    Ok((format!("The skin \"{name}\". {about}"), photograph(&browser, &html, width.round() as u32, SKIN_SIZE.1 as u32)?))
}

fn skin_page(course: Course, shot: &Shot, scale: f64, zones: Zones, media: &[(MediaSrc, Vec<u8>)]) -> Result<String, String> {
    if course.find_slide(&shot.slide).is_some_and(|x| Expansion::of(&course).slide_cost(&course, x).weight > MAX_PAGE_WEIGHT) {
        return Err("there is too much on this slide to draw: choose another".into());
    }
    let mut dom = VirtualDom::new_with_props(SkinPage, SkinPageProps { course: Arc::new(course), slide: shot.slide.clone(), scale });
    dom.rebuild_in_place();
    let body = dioxus_ssr::render(&dom);
    if body.len() > MAX_BODY {
        return Err("there is too much on this slide to draw: choose another".into());
    }
    Ok(document(&with_media(body, media, "use smaller pictures")?, &format!("body{{width:max-content}}.scormcraft-skin-extras{{display:none}}{}", zones.css())))
}

#[component]
fn SkinPage(course: Arc<Course>, slide: Id, scale: f64) -> Element {
    rsx! { Still { course, base: MEDIA, slide_id: slide, view: StillView::Desktop, skin: scale } }
}

/// The files the pictures of `shots` show; an error for a drawing that would
/// take too long.
fn drawable(target: &Target, course: &Course, shots: &[Shot]) -> Result<Vec<(MediaSrc, Vec<u8>)>, String> {
    let media = target.media(&only(course.clone(), shots), is_drawn)?;
    if let Some((src, _)) = media.iter().find(|(src, b)| scormcraft_core::media::too_heavy(scormcraft_scorm::mime_for(src.as_str()), b)) {
        return Err(format!("the drawing {} is too much to draw: it repeats its parts too many times, or can't be read", src.as_str()));
    }
    Ok(media)
}

/// The slides asked for, and a line about them.
fn pick(course: &Course, slide: Option<&str>, layer: Option<&str>, page: u64) -> Result<(Vec<Shot>, String), String> {
    let all: Vec<_> = course.slides().collect();
    let Some(wanted) = slide else {
        if layer.is_some() {
            return Err("say which slide the layer is on".into());
        }
        let pages = all.len().div_ceil(SHEET).max(1);
        let page = usize::try_from(page).unwrap_or(usize::MAX);
        if all.is_empty() || page == 0 || page > pages {
            return Err(format!("the course has {} slides, so pages 1 to {pages}", all.len()));
        }
        let from = (page - 1) * SHEET;
        let shots: Vec<Shot> = all
            .iter()
            .enumerate()
            .skip(from)
            .take(SHEET)
            .map(|(i, x)| Shot { slide: x.id().clone(), layer: None, caption: Some(format!("{}. {}", i + 1, x.base.name)) })
            .collect();
        let more = if page < pages { format!(" The next are on page {}.", page + 1) } else { String::new() };
        return Ok((shots.clone(), format!("Slides {} to {} of {}.{more}", from + 1, from + shots.len(), all.len())));
    };
    let found = wanted.parse::<usize>().ok().and_then(|n| all.get(n.checked_sub(1)?)).or_else(|| all.iter().find(|x| x.id().as_str() == wanted));
    let Some(slide) = found else {
        return Err(format!("the course has no slide {wanted:?}: give an id from course_inspect, or a number from 1 to {}", all.len()));
    };
    let layer = layer
        .map(|want| {
            let layers = &slide.base.layers;
            layers.iter().find(|l| l.id.as_str() == want).or_else(|| layers.iter().find(|l| l.name.eq_ignore_ascii_case(want))).ok_or_else(|| {
                format!("the slide has no layer {want:?}; it has {}", if layers.is_empty() { "none".into() } else { layers.iter().map(|l| format!("{:?}", l.name)).collect::<Vec<_>>().join(", ") })
            })
        })
        .transpose()?;
    let about = format!("\"{}\"{}", slide.base.name, layer.map(|l| format!(" with its layer \"{}\"", l.name)).unwrap_or_default());
    Ok((vec![Shot { slide: slide.id().clone(), layer: layer.map(|l| l.id.clone()), caption: None }], about))
}

/// The course with only the slides being drawn, so only their media is read.
fn only(mut course: Course, shots: &[Shot]) -> Course {
    for scene in &mut course.scenes {
        scene.slides.retain(|x| shots.iter().any(|s| &s.slide == x.id()));
    }
    course.scenes.retain(|s| !s.slides.is_empty());
    course
}

/// Files a still picture shows. Sound, video and the rest aren't read.
fn is_drawn(src: &MediaSrc) -> bool {
    let mime = scormcraft_scorm::mime_for(src.as_str());
    mime.starts_with("image/") || mime.starts_with("font/")
}

/// A slide, and the layer shown over it if any.
pub type SlideView = (Id, Option<Id>);
/// What [`slide_pictures`] drew.
#[derive(Debug, Default)]
pub struct Drawn {
    pub pictures: Vec<(SlideView, Picture)>,
    /// A note for each slide that couldn't be drawn.
    pub problems: Vec<String>,
    /// Pictures not drawn because the ones before came to [`MAX_PICTURES`].
    pub left_out: usize,
}

/// Most bytes of pictures one document holds. They are all in memory at once,
/// and a small course can have thousands of layers that show one large image.
/// At the usual 100 KB or less a slide, no real course is near it.
pub const MAX_PICTURES: usize = 256 * 1024 * 1024;

/// Files a still picture of a slide shows, for [`slide_pictures`]'s `media`.
pub fn drawn_media(src: &MediaSrc) -> bool {
    is_drawn(src)
}

/// Pictures of slides, each as a learner sees it (animations finished), for
/// a document: `wanted` is each slide, and the layer shown over it if any.
/// `width` is how wide a picture is at most. One browser draws them all.
///
/// A slide that can't be drawn (too heavy, or the browser failed on it) is
/// left out, with a note in `problems`; the first error that ended the whole
/// job (no browser, one that won't start) is `Err`. Drawing stops once the
/// pictures come to `most` bytes.
pub fn slide_pictures(browser: &Path, course: &Course, media: &[(MediaSrc, Vec<u8>)], wanted: &[SlideView], width: f64, most: usize) -> Result<Drawn, String> {
    let mut session = Session::open(browser)?;
    let mut done = Drawn::default();
    let mut held = 0usize;
    let stage_w = f64::from(course.stage_size.width);
    let scale = (width / stage_w).min(1.0);
    for (i, (slide, layer)) in wanted.iter().enumerate() {
        if held >= most {
            done.left_out = wanted.len() - i;
            break;
        }
        let shot = Shot { slide: slide.clone(), layer: layer.clone(), caption: None };
        let name = course.find_slide(slide).map_or_else(|| slide.to_string(), |s| s.base.name.clone());
        let mut drew = || -> Result<Picture, String> {
            let part = only(course.clone(), std::slice::from_ref(&shot));
            let refs: std::collections::HashSet<MediaSrc> = scormcraft_export::media_refs(&part).into_iter().collect();
            let used: Vec<(MediaSrc, Vec<u8>)> = media.iter().filter(|(src, _)| refs.contains(src) && is_drawn(src)).cloned().collect();
            if used.iter().any(|(src, b)| scormcraft_core::media::too_heavy(scormcraft_scorm::mime_for(src.as_str()), b)) {
                return Err("a drawing on it is too much to draw".into());
            }
            let html = page(course.clone(), vec![shot.clone()], StillView::Desktop, scale, &used)?;
            session.shoot(&html, (stage_w * scale).round() as u32, MAX_HEIGHT)
        };
        match drew() {
            Ok(p) => {
                held += p.bytes.len();
                done.pictures.push(((slide.clone(), layer.clone()), p));
            }
            Err(e) => done.problems.push(format!("slide \"{name}\": {e}")),
        }
    }
    Ok(done)
}

/// A PDF of a page, printed by the browser. The page must hold everything it
/// shows and allow nothing to load (its own policy; see
/// `scormcraft_export::review_document_html`).
pub fn print_pdf(browser: &Path, html: &str) -> Result<Vec<u8>, String> {
    Session::open(browser)?.print_pdf(html)
}

#[component]
fn Page(course: Arc<Course>, shots: Vec<Shot>, view: StillView, scale: f64) -> Element {
    let (w, h) = (f64::from(course.stage_size.width), f64::from(course.stage_size.height));
    rsx! {
        for shot in shots {
            figure { key: "{shot.slide}",
                if let Some(c) = &shot.caption { figcaption { "{c}" } }
                if view == StillView::Phone {
                    Still { course: course.clone(), base: MEDIA, slide_id: shot.slide, layer: shot.layer, view }
                } else {
                    div { style: "width:{w * scale}px;height:{h * scale}px;overflow:hidden;",
                        div { style: "width:{w}px;height:{h}px;transform:scale({scale});transform-origin:0 0;",
                            Still { course: course.clone(), base: MEDIA, slide_id: shot.slide, layer: shot.layer, view }
                        }
                    }
                }
            }
        }
    }
}

/// The page the browser draws; an error when its pictures are too much for one.
fn page(course: Course, shots: Vec<Shot>, view: StillView, scale: f64, media: &[(MediaSrc, Vec<u8>)]) -> Result<String, String> {
    let sheet = shots.first().is_some_and(|s| s.caption.is_some());
    let too_much = || format!("there is too much here to draw together: {}", if sheet { "look at the slides one at a time" } else { "split the slide's text and drawings over more slides" });
    let sizes = Expansion::of(&course);
    let weight = course.slides().filter(|x| shots.iter().any(|s| &s.slide == x.id())).fold(0u64, |n, x| n.saturating_add(sizes.slide_cost(&course, x).weight));
    if weight > MAX_PAGE_WEIGHT {
        return Err(too_much());
    }
    let mut dom = VirtualDom::new_with_props(Page, PageProps { course: Arc::new(course), shots, view, scale });
    dom.rebuild_in_place();
    let body = dioxus_ssr::render(&dom);
    if body.len() > MAX_BODY {
        return Err(too_much());
    }
    let body = with_media(body, media, if sheet { "look at the slides one at a time, or use smaller pictures" } else { "use smaller pictures, or fewer copies of them" })?;
    let layout = if sheet {
        format!("body{{display:grid;grid-template-columns:repeat({COLUMNS},{SHEET_WIDTH}px);gap:16px;padding:16px;background:#fff;width:max-content;box-sizing:border-box}}figcaption{{font:600 14px/28px system-ui,sans-serif;color:#111;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;width:{SHEET_WIDTH}px}}figure>div{{outline:1px solid #bbb}}")
    } else {
        "body{width:max-content}".into()
    };
    Ok(document(&body, &layout))
}

/// `body` with the course's files in it. `instead` is what to do when they
/// are too large.
fn with_media(mut body: String, media: &[(MediaSrc, Vec<u8>)], instead: &str) -> Result<String, String> {
    // Longest first, so "a.png" doesn't take the start of "a.png.jpg".
    let mut media: Vec<_> = media.iter().collect();
    media.sort_by_key(|(src, _)| std::cmp::Reverse(src.as_str().len()));
    let mut held = 0usize;
    for (src, bytes) in media {
        let found: Vec<(String, usize)> = addresses(src).into_iter().map(|a| (body.matches(&a).count(), a)).filter(|(n, _)| *n > 0).map(|(n, a)| (a, n)).collect();
        let uses: usize = found.iter().map(|(_, n)| n).sum();
        held = held.saturating_add(uses.saturating_mul(bytes.len().div_ceil(3) * 4));
        if held > MAX_INLINE {
            return Err(format!(
                "the pictures here are too large to draw together, over {} MB with each counted every time it is shown: {instead}",
                MAX_INLINE / (1024 * 1024),
            ));
        }
        if uses == 0 {
            continue;
        }
        let data = format!("data:{};base64,{}", scormcraft_scorm::mime_for(src.as_str()), base64::engine::general_purpose::STANDARD.encode(bytes));
        for (address, _) in found {
            body = body.replace(&address, &data);
        }
    }
    Ok(body)
}

/// A page that shows `body` and can load nothing.
fn document(body: &str, layout: &str) -> String {
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; font-src data:; style-src 'unsafe-inline'\">\
         <style>{STYLES}</style><style>html,body{{height:auto;overflow:visible;background:#fff}}body,figure{{margin:0}}{layout}</style></head><body>{body}</body></html>"
    )
}

/// The ways `src` can be written in the page: as it is, escaped in an
/// attribute, and escaped in a style's `url()`.
fn addresses(src: &MediaSrc) -> Vec<String> {
    use scormcraft_render::css::{css_url, BaseUrl};
    let base = BaseUrl(MEDIA.into());
    let plain = format!("{MEDIA}/{}", src.as_str());
    let escape = |s: &str| s.replace('&', "&#38;").replace('\'', "&#39;").replace('"', "&#34;").replace('<', "&#60;").replace('>', "&#62;");
    let styled = css_url(src.as_str(), &base).map(|u| u.trim_start_matches("url(\"").trim_end_matches("\")").to_owned());
    let mut out = vec![plain.clone(), escape(&plain)];
    if let Some(u) = styled {
        out.push(escape(&u));
        out.push(u);
    }
    out.sort();
    out.dedup();
    out
}

/// A Chromium browser on this computer.
pub fn browser() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("SCORMCRAFT_BROWSER").filter(|p| !p.is_empty()) {
        return Some(p.into()).filter(|p: &PathBuf| p.is_file());
    }
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut places: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "macos") {
        for root in [Some(PathBuf::from("/Applications")), env("HOME").map(|h| h.join("Applications"))].into_iter().flatten() {
            for app in ["Google Chrome", "Microsoft Edge", "Brave Browser", "Chromium"] {
                places.push(root.join(format!("{app}.app/Contents/MacOS/{app}")));
            }
        }
    } else if cfg!(windows) {
        for root in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"].into_iter().filter_map(env) {
            for exe in ["Google/Chrome/Application/chrome.exe", "Microsoft/Edge/Application/msedge.exe", "BraveSoftware/Brave-Browser/Application/brave.exe", "Chromium/Application/chrome.exe"] {
                places.push(root.join(exe));
            }
        }
    } else {
        let path = std::env::var_os("PATH").unwrap_or_default();
        for name in ["google-chrome", "google-chrome-stable", "microsoft-edge", "microsoft-edge-stable", "brave-browser", "chromium", "chromium-browser"] {
            places.extend(std::env::split_paths(&path).filter(|d| d.is_absolute()).map(|d| d.join(name)));
        }
    }
    places.into_iter().find(|p| p.is_file())
}

/// A folder of our own, gone when dropped.
pub(crate) struct Scratch(pub(crate) PathBuf);

impl Scratch {
    fn new() -> Result<Self, String> {
        Self::sweep();
        let dir = std::env::temp_dir().join(format!("scormcraft-picture-{}", Id::new()));
        let mut make = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
        // Not recursive: it must not exist already.
        make.create(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(Self(dir))
    }
}

impl Scratch {
    /// Remove folders left by a run that was ended midway, over an hour old.
    fn sweep() {
        let old = |e: &std::fs::DirEntry| {
            let ours = e.file_name().to_str().and_then(|n| n.strip_prefix("scormcraft-picture-")).is_some_and(|id| Id::try_from(id).is_ok());
            ours && e.metadata().is_ok_and(|m| m.is_dir() && m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > Duration::from_secs(3600)))
        };
        for e in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten().filter(old) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // The browser may still be letting go of its files.
        for _ in 0..10 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// The browser, stopped when dropped.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The address of a file, with everything encoded that a browser would
/// encode itself: the page is known by its address.
fn file_url(path: &Path) -> String {
    let path = path.to_string_lossy();
    // Only Windows has `\` between folders.
    let path = if cfg!(windows) { path.replace('\\', "/") } else { path.into_owned() };
    let mut url = String::from(if path.starts_with('/') { "file://" } else { "file:///" });
    for b in path.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b':' | b'-' | b'.' | b'_' | b'~' => url.push(char::from(b)),
            _ => url.push_str(&format!("%{b:02X}")),
        }
    }
    url
}

/// Set up a new browser profile so that WebRTC may only go through a proxy or
/// TCP. It is the one way out that asks neither `--host-resolver-rules` nor a
/// page's policy: a script in a course could send UDP to any address with it.
/// The setting holds for every page and frame, whatever process it runs in.
fn offline_calls(profile: &Path) -> std::io::Result<()> {
    let dir = profile.join("Default");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("Preferences"), json!({ "webrtc": { "ip_handling_policy": "disable_non_proxied_udp" } }).to_string())
}

/// Open `html` in `browser`, `width` wide, and take the whole page, down to
/// `max_height`.
fn photograph(browser: &Path, html: &str, width: u32, max_height: u32) -> Result<Picture, String> {
    Session::open(browser)?.shoot(html, width, max_height)
}

/// A browser started for a few pages, and the folder it works in. Each page
/// is its own tab, closed when its picture is taken, so one browser draws
/// every slide of a document.
pub struct Session {
    // Fields drop in this order: the connection first (which closes the
    // browser's pipes), then the browser is stopped, then its folder goes.
    pub(crate) devtools: Devtools,
    _running: Running,
    pub(crate) dir: Scratch,
    browser: PathBuf,
    pages: u64,
}

impl Session {
    /// A browser for still pictures: everything is drawn where it ends up.
    pub fn open(browser: &Path) -> Result<Self, String> {
        Self::start(browser, &["--force-prefers-reduced-motion"])
    }

    /// A browser for a course that plays, with its movement.
    pub(crate) fn open_moving(browser: &Path) -> Result<Self, String> {
        Self::start(browser, &[])
    }

    fn start(browser: &Path, more: &[&str]) -> Result<Self, String> {
        let dir = Scratch::new()?;
        let profile = dir.0.join("profile");
        offline_calls(&profile).map_err(|e| format!("{}: {e}", profile.display()))?;
        let mut command = Command::new(browser);
        command
            .args(["--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--disable-sync", "--mute-audio"])
            // Nothing leaves the computer, the browser's own errands included.
            .args(["--disable-background-networking", "--disable-component-update", "--host-resolver-rules=MAP * ~NOTFOUND"])
            // Don't ask for the keychain: this profile has nothing to keep.
            .args(["--use-mock-keychain", "--password-store=basic"])
            .args(more)
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg("about:blank");
        let (running, devtools) = Devtools::start(command, Instant::now() + TIMEOUT).map_err(|e| format!("couldn't start {}: {e}", browser.display()))?;
        Ok(Self { browser: browser.to_owned(), dir, devtools, _running: running, pages: 0 })
    }

    /// Show `html` in a new tab, with its fonts loaded, and attach to it.
    /// Returns the tab.
    fn show(&mut self, html: &str) -> Result<Value, String> {
        let until = Instant::now() + TIMEOUT;
        self.devtools.until = until;
        self.devtools.session = None;
        self.pages += 1;
        let page = self.dir.0.join(format!("page-{}.html", self.pages));
        std::fs::write(&page, html).map_err(|e| format!("{}: {e}", page.display()))?;
        let url = file_url(&page);
        let tab = self.devtools.ask("Target.createTarget", json!({ "url": url }))?;
        let target = tab["targetId"].clone();
        let attached = self.devtools.ask("Target.attachToTarget", json!({ "targetId": target, "flatten": true }))?;
        self.devtools.session = attached["sessionId"].as_str().map(str::to_owned);
        let ready = format!("new Promise(done => {{ const go = () => document.fonts.ready.then(() => done(1)); location.href !== {} ? done(0) : document.readyState === 'complete' ? go() : addEventListener('load', go) }})", json!(url));
        while self.devtools.ask("Runtime.evaluate", json!({ "expression": ready, "awaitPromise": true, "returnByValue": true }))?.pointer("/result/value") != Some(&json!(1)) {
            if Instant::now() > until {
                return Err(format!("{} took too long to open the slide", self.browser.display()));
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        Ok(target)
    }

    /// Close the tab `show` opened.
    fn close(&mut self, target: Value) {
        self.devtools.session = None;
        let _ = self.devtools.ask("Target.closeTarget", json!({ "targetId": target }));
    }

    /// A picture of `html`, `width` wide and as tall as it comes, down to `max_height`.
    pub fn shoot(&mut self, html: &str, width: u32, max_height: u32) -> Result<Picture, String> {
        let tab = self.show(html)?;
        let result = self.capture(width, max_height);
        self.close(tab);
        result
    }

    fn capture(&mut self, width: u32, max_height: u32) -> Result<Picture, String> {
        let devtools = &mut self.devtools;
        devtools.ask("Emulation.setDeviceMetricsOverride", json!({ "width": width, "height": 100, "deviceScaleFactor": 1, "mobile": false }))?;
        let measured = devtools.ask("Runtime.evaluate", json!({ "expression": "document.body.getBoundingClientRect().height", "returnByValue": true }))?;
        let height = measured.pointer("/result/value").and_then(Value::as_f64).unwrap_or(0.0).ceil().clamp(0.0, f64::from(max_height));
        if height < 1.0 {
            return Err("the slide came out empty".into());
        }
        let clip = json!({ "x": 0, "y": 0, "width": width, "height": height, "scale": 1 });
        let mut take = |format: &str| -> Result<Vec<u8>, String> {
            let shot = devtools.ask("Page.captureScreenshot", json!({ "format": format, "quality": 85, "clip": clip, "captureBeyondViewport": true }))?;
            let data = shot["data"].as_str().ok_or("the browser sent no picture")?;
            base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| format!("the picture arrived damaged: {e}"))
        };
        let (width, height) = (width, height as u32);
        let png = take("png")?;
        if png.len() <= MAX_PNG {
            return Ok(Picture { mime: "image/png", bytes: png, width, height });
        }
        Ok(Picture { mime: "image/jpeg", bytes: take("jpeg")?, width, height })
    }

    /// `html` printed to a PDF. The page sets its own paper size and margins.
    pub fn print_pdf(&mut self, html: &str) -> Result<Vec<u8>, String> {
        let tab = self.show(html)?;
        let printed = self.devtools.ask("Page.printToPDF", json!({ "printBackground": true, "preferCSSPageSize": true, "displayHeaderFooter": false, "transferMode": "ReturnAsBase64" }));
        self.close(tab);
        let data = printed?;
        let data = data["data"].as_str().ok_or("the browser sent no PDF")?;
        base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| format!("the PDF arrived damaged: {e}"))
    }
}

/// Longest message read from the browser: a picture as base64.
const MAX_MESSAGE: u64 = 256 * 1024 * 1024;

/// The browser's debugging connection: a pair of pipes only it and this
/// program hold. (A port on the computer would answer any other program, and
/// this browser can read the user's files.) The browser closes by itself when
/// they close, however this program ends.
pub(crate) struct Devtools {
    ask: PipeWriter,
    answers: Receiver<std::io::Result<Vec<u8>>>,
    pub(crate) session: Option<String>,
    next: u64,
    /// When to give up on the answer being waited for.
    pub(crate) until: Instant,
    /// Answers the page's requests for files (`Fetch.requestPaused`), while
    /// something else is being waited for.
    pub(crate) site: Option<Site>,
}

/// What a paused request, as the browser describes it, is answered with: a
/// command and its parameters.
pub(crate) type Site = Box<dyn FnMut(&Value) -> (&'static str, Value)>;

impl Devtools {
    /// Start `command`, a browser with its own switches but not the one for
    /// this connection, and connect to it.
    fn start(mut command: Command, until: Instant) -> std::io::Result<(Running, Self)> {
        let (theirs_in, ask) = std::io::pipe()?;
        let (answers, theirs_out) = std::io::pipe()?;
        let child = Running(spawn_with(&mut command, theirs_in, theirs_out)?);
        // `command` may hold the browser's ends, and they have to close here.
        drop(command);
        let (send, receive) = std::sync::mpsc::channel();
        // Reading a pipe can't time out, so a thread does it. It ends with the browser.
        std::thread::spawn(move || {
            let mut from = BufReader::new(answers);
            loop {
                let mut message = Vec::new();
                let got = from.by_ref().take(MAX_MESSAGE).read_until(0, &mut message);
                let whole = message.pop() == Some(0);
                let end = match got {
                    Ok(_) if whole => send.send(Ok(message)).is_err(),
                    Ok(_) => return,
                    Err(e) => send.send(Err(e)).is_err() || true,
                };
                if end {
                    return;
                }
            }
        });
        Ok((child, Self { ask, answers: receive, session: None, next: 0, until, site: None }))
    }

    /// Send a command, and return the number its answer will have.
    fn send(&mut self, method: &str, params: Value) -> std::io::Result<u64> {
        self.next += 1;
        let mut message = json!({ "id": self.next, "method": method, "params": params });
        if let Some(s) = &self.session {
            message["sessionId"] = json!(s);
        }
        let mut bytes = message.to_string().into_bytes();
        bytes.push(0);
        self.ask.write_all(&bytes)?;
        Ok(self.next)
    }

    /// Send a command and wait for its answer, passing over events other than
    /// requests for files.
    pub(crate) fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let failed = |e: &dyn std::fmt::Display| format!("the browser stopped answering ({method}): {e}");
        let id = self.send(method, params).map_err(|e| failed(&e))?;
        loop {
            let answer = match self.answers.recv_timeout(self.until.saturating_duration_since(Instant::now())) {
                Ok(a) => a.map_err(|e| failed(&e))?,
                Err(RecvTimeoutError::Timeout) => return Err("the browser took too long to draw the slide".into()),
                Err(e @ RecvTimeoutError::Disconnected) => return Err(failed(&e)),
            };
            let Ok(mut answer) = serde_json::from_slice::<Value>(&answer) else { continue };
            if answer["method"] == "Fetch.requestPaused" {
                if let Some(site) = &mut self.site {
                    let (method, params) = site(&answer["params"]);
                    self.send(method, params).map_err(|e| failed(&e))?;
                }
                continue;
            }
            if answer["id"] != json!(id) {
                continue;
            }
            return match answer.pointer("/error/message").and_then(Value::as_str) {
                Some(e) => Err(format!("the browser couldn't draw the slide ({method}): {e}")),
                None => Ok(answer["result"].take()),
            };
        }
    }
}

/// Start the browser with the pipes as its files 3 and 4, where it looks for
/// them. A shell puts them there and becomes the browser: the standard
/// library only hands a program its first three.
#[cfg(unix)]
fn spawn_with(command: &mut Command, read: PipeReader, write: PipeWriter) -> std::io::Result<Child> {
    let mut shell = Command::new("/bin/sh");
    shell
        .args(["-c", "exec \"$@\" 3<&0 4>&1 0</dev/null 1>/dev/null", "sh"])
        .arg(command.get_program())
        .args(command.get_args())
        .arg("--remote-debugging-pipe")
        .stdin(read)
        .stdout(write)
        .stderr(Stdio::null());
    shell.spawn()
}

/// Start the browser with the pipes as inherited handles, named in a switch.
#[cfg(windows)]
fn spawn_with(command: &mut Command, read: PipeReader, write: PipeWriter) -> std::io::Result<Child> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
    let (r, w) = (read.as_raw_handle(), write.as_raw_handle());
    for handle in [r, w] {
        // SAFETY: both handles are open: `read` and `write` own them until this returns.
        if unsafe { SetHandleInformation(handle as _, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    command
        .arg("--remote-debugging-pipe")
        .arg(format!("--remote-debugging-io-pipes={},{}", r as usize, w as usize))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str) -> Course {
        let path = format!("{}/../../examples/courses/{name}.json", env!("CARGO_MANIFEST_DIR"));
        Course::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn html(course: &Course, slide: &str, view: StillView) -> String {
        let (shots, _) = pick(course, Some(slide), None, 1).unwrap();
        page(course.clone(), shots, view, 1.0, &[]).unwrap()
    }

    /// WebRTC asks neither the browser's address rules nor a page's policy.
    #[test]
    fn a_script_in_an_embed_reaches_nothing_over_udp() {
        let Some(browser) = browser() else { return };
        let ear = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        ear.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let port = ear.local_addr().unwrap().port();
        let call = format!(
            "<script>const c = new RTCPeerConnection({{ iceServers: [{{ urls: 'stun:127.0.0.1:{port}' }}, {{ urls: 'turn:127.0.0.1:{port}?transport=udp', username: 'u', credential: 'p' }}] }}); \
             c.createDataChannel('a'); c.createOffer().then((o) => c.setLocalDescription(o)).then(() => {{ document.title = 'called'; parent.postMessage('called', '*'); }})</script>"
        );
        // In a frame of its own, as an embed is, and in the page itself.
        let html = format!(
            "<!DOCTYPE html><script>window.calls = 0; addEventListener('message', () => window.calls++)</script><iframe sandbox='allow-scripts' srcdoc=\"{}\"></iframe>{}",
            call.replace('&', "&amp;").replace('"', "&quot;"),
            call.replace("parent.postMessage('called', '*')", "window.calls++")
        );
        let mut session = Session::open_moving(&browser).unwrap();
        session.show(&html).unwrap();
        let heard = ear.recv(&mut [0; 2000]);
        let calls = session.devtools.ask("Runtime.evaluate", json!({ "expression": "window.calls", "returnByValue": true })).unwrap();
        assert_eq!(calls["result"]["value"], 2, "both scripts tried");
        assert!(heard.is_err(), "something was sent");
    }

    #[test]
    fn a_skin_is_drawn_with_the_slide_on_its_screen() {
        let mut c = sample("phishing-awareness");
        let pocket = scormcraft_theme_packs::skin::builtin().remove(0);
        let media: Vec<(MediaSrc, Vec<u8>)> = pocket.files.iter().map(|(p, b)| (MediaSrc::try_from(p.as_str()).unwrap(), b.clone())).collect();
        c.theme.player.get_or_insert_with(Default::default).skin = Some(Box::new(pocket.pack.skin));
        let (shots, _) = pick(&c, Some("2"), None, 1).unwrap();
        let out = skin_page(c, &shots[0], 0.5, Zones::Parts, &media).unwrap();
        assert!(out.contains("How this course works") && out.contains("2 / 12") && out.contains("aria-label=\"Next slide\""), "the slide, a display and a zone");
        assert!(out.contains("width:800px;height:430px;") && !out.contains(MEDIA) && !out.contains("<script"));
        if let Some(browser) = browser() {
            let p = photograph(&browser, &out, 800, 1000).unwrap();
            assert_eq!((p.width, p.height), (800, 430));
        }
    }

    #[test]
    fn a_document_s_pictures_stop_at_the_most_it_holds() {
        let Some(browser) = browser() else { return };
        let c = sample("phishing-awareness");
        let wanted: Vec<SlideView> = c.slides().take(3).map(|x| (x.id().clone(), None)).collect();
        let all = slide_pictures(&browser, &c, &[], &wanted, 320.0, MAX_PICTURES).unwrap();
        assert_eq!((all.pictures.len(), all.left_out), (3, 0), "{:?}", all.problems);
        // Room for the first only: the second is never drawn.
        let few = slide_pictures(&browser, &c, &[], &wanted, 320.0, 1).unwrap();
        assert_eq!((few.pictures.len(), few.left_out), (1, 2));
        assert!(few.problems.is_empty());
    }

    #[test]
    fn slides_are_found_by_number_and_id_and_sheets_have_pages() {
        let c = sample("phishing-awareness");
        let n = c.slides().count();
        let id = c.slides().nth(1).unwrap().id().to_string();
        assert_eq!(pick(&c, Some("2"), None, 1).unwrap().0, pick(&c, Some(&id), None, 1).unwrap().0);
        for bad in ["0", "999", "nope", "-1"] {
            assert!(pick(&c, Some(bad), None, 1).is_err(), "{bad}");
        }
        assert!(pick(&c, Some("1"), Some("no such layer"), 1).unwrap_err().contains("no layer"));
        let (shots, about) = pick(&c, None, None, 1).unwrap();
        assert_eq!(shots.len(), n.min(SHEET));
        assert!(shots[0].caption.as_ref().unwrap().starts_with("1. ") && about.contains(&n.to_string()));
        assert!(pick(&c, None, None, 0).is_err() && pick(&c, None, None, 99).is_err());
    }

    #[test]
    fn a_question_slide_shows_its_question_and_results_their_score() {
        use scormcraft_core::schema::SlideKind;
        let c = sample("phishing-awareness");
        let quiz = c.slides().find(|s| matches!(s.kind, SlideKind::Quiz { .. } | SlideKind::QuizPool { .. })).expect("a question").id().to_string();
        for view in [StillView::Desktop, StillView::Phone] {
            let out = html(&c, &quiz, view);
            assert!(out.contains("class=\"scormcraft-question\"") && out.contains("<legend>"), "{view:?}");
        }
        let results = c.slides().find(|s| matches!(s.kind, SlideKind::Results { .. })).expect("results").id().to_string();
        assert!(html(&c, &results, StillView::Desktop).contains("class=\"scormcraft-score\">0%"));
    }

    #[test]
    fn media_travels_inside_the_page() {
        let mut c = sample("phishing-awareness");
        let slide = c.slides().next().unwrap().id().clone();
        let tricky = "media/a (1) & b's.png";
        let image = json!({ "id": Id::new(), "type": "image", "src": tricky, "alt": { "en": "x" }, "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } });
        let s = c.scenes.iter_mut().flat_map(|s| &mut s.slides).find(|s| s.id() == &slide).unwrap();
        s.base.blocks.push(serde_json::from_value(image).unwrap());
        s.base.background = serde_json::from_value(json!({ "image": tricky })).unwrap();
        let (shots, _) = pick(&c, Some("1"), None, 1).unwrap();
        let out = page(c, shots, StillView::Desktop, 1.0, &[(MediaSrc::try_from(tricky).unwrap(), b"hi".to_vec())]).unwrap();
        assert_eq!(out.matches("data:image/png;base64,aGk=").count(), 2, "the picture and the background");
        assert!(!out.contains(MEDIA));
        assert!(out.contains("default-src 'none'; img-src data:"));
    }

    #[test]
    fn a_large_picture_shown_many_times_is_refused_not_copied_each_time() {
        let mut c = sample("phishing-awareness");
        let image = |_| serde_json::from_value(json!({ "id": Id::new(), "type": "image", "src": "media/a.png", "alt": { "en": "x" }, "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } })).unwrap();
        c.scenes[0].slides[0].base.blocks = (0..300).map(image).collect();
        let draw = |size: usize| page(c.clone(), pick(&c, Some("1"), None, 1).unwrap().0, StillView::Desktop, 1.0, &[(MediaSrc::try_from("media/a.png").unwrap(), vec![0; size])]);
        assert!(draw(2_000_000).unwrap_err().contains("too large to draw together"));
        assert!(draw(20_000).is_ok());
    }

    /// The browser ends when this program does, however that happens: its
    /// pipes close, with nobody left to stop it.
    #[test]
    fn the_browser_closes_with_its_pipes() {
        let Some(browser) = browser() else { return };
        let dir = Scratch::new().unwrap();
        let mut command = Command::new(browser);
        command.args(["--headless=new", "--disable-gpu", "--no-first-run", "--use-mock-keychain"]).arg(format!("--user-data-dir={}", dir.0.join("profile").display())).arg("about:blank");
        let (mut child, mut devtools) = Devtools::start(command, Instant::now() + TIMEOUT).unwrap();
        devtools.ask("Browser.getVersion", json!({})).expect("it answers on the pipe");
        assert!(!dir.0.join("profile/DevToolsActivePort").exists(), "no port is open");
        drop(devtools);
        let until = Instant::now() + Duration::from_secs(20);
        while child.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < until, "still running");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// With a browser on this computer: the real thing.
    #[test]
    fn a_browser_takes_the_picture() {
        if browser().is_none() {
            eprintln!("skipping: no Chromium browser here");
            return;
        }
        let path = format!("{}/../../examples/courses/phishing-awareness.json", env!("CARGO_MANIFEST_DIR"));
        let (_, p) = run(&json!({ "path": path, "slide": "1" })).unwrap();
        assert!(p.bytes.len() > 5_000, "{} bytes: something is drawn", p.bytes.len());
        if p.mime == "image/png" {
            // The size in a PNG's header.
            assert_eq!(&p.bytes[16..24], [0, 0, 5, 0, 0, 0, 2, 208], "1280 by 720");
        }
    }

    #[test]
    fn a_slide_of_heavy_copies_is_refused_before_it_is_drawn() {
        let mut c = sample("phishing-awareness");
        let place = json!({ "x": 0, "y": 0 });
        let size = json!({ "width": 10, "height": 10 });
        let part = Id::new();
        c.components.push(serde_json::from_value(json!({ "id": part, "name": "C", "blocks": [{ "id": Id::new(), "type": "text", "content": { "en": "x<br>".repeat(999) }, "position": place, "size": size }] })).unwrap());
        c.scenes[0].slides[0].base.blocks = (0..2_000).map(|_| serde_json::from_value(json!({ "id": Id::new(), "type": "component-instance", "componentId": part, "position": place, "size": size })).unwrap()).collect();
        let shots = pick(&c, Some("1"), None, 1).unwrap().0;
        assert!(page(c, shots, StillView::Desktop, 1.0, &[]).unwrap_err().contains("too much"));
    }

    #[test]
    fn a_files_address_is_written_as_the_browser_writes_it() {
        assert_eq!(file_url(Path::new("/tmp/José's `a` {1}/50%.html")), "file:///tmp/Jos%C3%A9%27s%20%60a%60%20%7B1%7D/50%25.html");
    }
}
