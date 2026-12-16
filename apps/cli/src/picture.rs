//! Pictures of slides, so an assistant can see what it made: one slide, or a
//! sheet of many.
//!
//! The slide is drawn by the player's own components into one HTML page, and
//! a browser already on the computer (Chrome, Edge, Brave or Chromium) takes
//! its picture without opening a window, asked over its debugging connection
//! (the `--screenshot` switch hangs in some versions). The page holds its pictures and
//! fonts itself and its policy allows nothing else: no scripts, no frames,
//! no files, no network.

use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use dioxus::prelude::*;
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
/// Where the page thinks media is. Every address under it is replaced.
const MEDIA: &str = "https://course.invalid";

const PICTURE_TOOL: &str = "slide_picture";

pub fn tools() -> Vec<Value> {
    vec![tool(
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
    (name == PICTURE_TOOL).then(|| run(args))
}

#[derive(Debug)]
pub struct Picture {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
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
    let media = target.media(&only(course.clone(), &shots), is_drawn)?;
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
    let html = page(course, shots, if phone { StillView::Phone } else { StillView::Desktop }, scale, &media);
    Ok((about, photograph(&browser, &html, width.round() as u32, MAX_HEIGHT)?))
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

/// The page the browser draws.
fn page(course: Course, shots: Vec<Shot>, view: StillView, scale: f64, media: &[(MediaSrc, Vec<u8>)]) -> String {
    let sheet = shots.first().is_some_and(|s| s.caption.is_some());
    let mut dom = VirtualDom::new_with_props(Page, PageProps { course: Arc::new(course), shots, view, scale });
    dom.rebuild_in_place();
    let mut body = dioxus_ssr::render(&dom);
    // Longest first, so "a.png" doesn't take the start of "a.png.jpg".
    let mut media: Vec<_> = media.iter().collect();
    media.sort_by_key(|(src, _)| std::cmp::Reverse(src.as_str().len()));
    for (src, bytes) in media {
        let data = format!("data:{};base64,{}", scormcraft_scorm::mime_for(src.as_str()), base64::engine::general_purpose::STANDARD.encode(bytes));
        for address in addresses(src) {
            body = body.replace(&address, &data);
        }
    }
    let layout = if sheet {
        format!("body{{display:grid;grid-template-columns:repeat({COLUMNS},{SHEET_WIDTH}px);gap:16px;padding:16px;background:#fff;width:max-content;box-sizing:border-box}}figcaption{{font:600 14px/28px system-ui,sans-serif;color:#111;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;width:{SHEET_WIDTH}px}}figure>div{{outline:1px solid #bbb}}")
    } else {
        "body{width:max-content}".into()
    };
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
fn browser() -> Option<PathBuf> {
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
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self, String> {
        let dir = std::env::temp_dir().join(format!("scormcraft-picture-{}", Id::new()));
        let mut make = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
        // Not recursive: it must not exist already.
        make.create(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(Self(dir))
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

/// Open `html` in `browser`, `width` wide, and take the whole page, down to
/// `max_height`.
fn photograph(browser: &Path, html: &str, width: u32, max_height: u32) -> Result<Picture, String> {
    let dir = Scratch::new()?;
    let until = Instant::now() + TIMEOUT;
    let page = dir.0.join("slide.html");
    std::fs::write(&page, html).map_err(|e| format!("{}: {e}", page.display()))?;
    let profile = dir.0.join("profile");
    let mut command = Command::new(browser);
    command
        .args(["--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--disable-sync", "--mute-audio"])
        // Nothing leaves the computer, the browser's own errands included.
        .args(["--disable-background-networking", "--disable-component-update", "--host-resolver-rules=MAP * ~NOTFOUND"])
        // Don't ask for the keychain: this profile has nothing to keep.
        .args(["--use-mock-keychain", "--password-store=basic", "--force-prefers-reduced-motion", "--remote-debugging-port=0"])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("about:blank")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = Running(command.spawn().map_err(|e| format!("couldn't start {}: {e}", browser.display()))?);
    let mut devtools = loop {
        // It writes where it listens, and a secret path, into its profile.
        let told = std::fs::read_to_string(profile.join("DevToolsActivePort")).unwrap_or_default();
        if let Some((port, path)) = told.split_once('\n').and_then(|(a, b)| Some((a.parse::<u16>().ok()?, b.trim()))).filter(|(_, p)| !p.is_empty()) {
            break Devtools::connect(port, path, until)?;
        }
        if let Ok(Some(status)) = child.0.try_wait() {
            return Err(format!("{} closed again ({status})", browser.display()));
        }
        if Instant::now() > until {
            return Err(format!("{} took too long to start", browser.display()));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let path = page.to_string_lossy().replace('\\', "/").replace('%', "%25").replace(' ', "%20").replace('#', "%23").replace('?', "%3F");
    let url = format!("file://{}{path}", if path.starts_with('/') { "" } else { "/" });
    let tab = devtools.ask("Target.createTarget", json!({ "url": url }))?;
    let tab = devtools.ask("Target.attachToTarget", json!({ "targetId": tab["targetId"], "flatten": true }))?;
    devtools.session = tab["sessionId"].as_str().map(str::to_owned);
    devtools.ask("Emulation.setDeviceMetricsOverride", json!({ "width": width, "height": 100, "deviceScaleFactor": 1, "mobile": false }))?;
    // Loaded, with its fonts.
    let ready = format!("new Promise(done => {{ const go = () => document.fonts.ready.then(() => done(1)); location.href !== {} ? done(0) : document.readyState === 'complete' ? go() : addEventListener('load', go) }})", json!(url));
    while devtools.ask("Runtime.evaluate", json!({ "expression": ready, "awaitPromise": true, "returnByValue": true }))?.pointer("/result/value") != Some(&json!(1)) {
        if Instant::now() > until {
            return Err(format!("{} took too long to open the slide", browser.display()));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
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
    let png = take("png")?;
    if png.len() <= MAX_PNG {
        return Ok(Picture { mime: "image/png", bytes: png });
    }
    Ok(Picture { mime: "image/jpeg", bytes: take("jpeg")? })
}

/// The browser's debugging connection.
struct Devtools {
    socket: tungstenite::WebSocket<TcpStream>,
    session: Option<String>,
    next: u64,
    until: Instant,
}

impl Devtools {
    fn connect(port: u16, path: &str, until: Instant) -> Result<Self, String> {
        let stream = TcpStream::connect(("127.0.0.1", port)).map_err(|e| format!("couldn't reach the browser: {e}"))?;
        // So a browser that says nothing can't hold us past `until`.
        stream.set_read_timeout(Some(Duration::from_secs(10))).map_err(|e| e.to_string())?;
        let (socket, _) = tungstenite::client(format!("ws://127.0.0.1:{port}{path}"), stream).map_err(|e| format!("couldn't talk to the browser: {e}"))?;
        Ok(Self { socket, session: None, next: 0, until })
    }

    /// Send a command and wait for its answer, passing over events.
    fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next += 1;
        let mut message = json!({ "id": self.next, "method": method, "params": params });
        if let Some(s) = &self.session {
            message["sessionId"] = json!(s);
        }
        let failed = |e: tungstenite::Error| format!("the browser stopped answering ({method}): {e}");
        self.socket.send(tungstenite::Message::text(message.to_string())).map_err(failed)?;
        while Instant::now() < self.until {
            let tungstenite::Message::Text(text) = self.socket.read().map_err(failed)? else { continue };
            let Ok(mut answer) = serde_json::from_str::<Value>(text.as_str()) else { continue };
            if answer["id"] != json!(self.next) {
                continue;
            }
            return match answer.pointer("/error/message").and_then(Value::as_str) {
                Some(e) => Err(format!("the browser couldn't draw the slide ({method}): {e}")),
                None => Ok(answer["result"].take()),
            };
        }
        Err("the browser took too long to draw the slide".into())
    }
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
        page(course.clone(), shots, view, 1.0, &[])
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
        let out = page(c, shots, StillView::Desktop, 1.0, &[(MediaSrc::try_from(tricky).unwrap(), b"hi".to_vec())]);
        assert_eq!(out.matches("data:image/png;base64,aGk=").count(), 2, "the picture and the background");
        assert!(!out.contains(MEDIA));
        assert!(out.contains("default-src 'none'; img-src data:"));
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
}
