//! The studio's features as MCP tools, beyond plain edits: slides laid out
//! by a design from their words, quizzes, media, theme packs, the
//! accessibility check, voiceover, review copies, and a check that an
//! export is ready for an LMS such as SCORM Cloud.
//!
//! Each works on a course folder ([`crate::folder`]) and saves only a course
//! that validates.

use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use scormcraft_core::schema::{Course, Slide};
use scormcraft_core::{Id, LocaleKey, MediaSrc, Validate};
use scormcraft_edit::Op;
use serde_json::{json, Value};

use crate::folder::{self, Folder, MEDIA_DIR};
use crate::target::Target;

/// Largest file `media_add` copies in.
const MAX_MEDIA_FILE: u64 = 512 * 1024 * 1024;
/// Largest zip `export_check` reads.
const MAX_CHECK_ZIP: u64 = 512 * 1024 * 1024;
/// The most `export_check` unpacks to look at.
const MAX_CHECK_READ: u64 = 256 * 1024 * 1024;
/// The most problems, and things that are right, it lists.
const MAX_CHECK_LINES: usize = 50;
/// Largest theme pack file read.
pub(crate) const MAX_PACK_FILE: u64 = 64 * 1024 * 1024;

pub(crate) fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required, "additionalProperties": false },
    })
}

pub fn tools() -> Vec<Value> {
    let path = json!({ "type": "string", "description": "A course folder (holding course.json and media/), or a course .json file." });
    let overwrite = json!({ "type": "boolean", "description": "Replace what is already there. Default false." });
    let placement = |p: Value| {
        let mut m = p.as_object().cloned().unwrap_or_default();
        m.insert("scene".into(), json!({ "type": "string", "description": "Scene id. Default: the last scene." }));
        m.insert("index".into(), json!({ "type": "integer", "minimum": 0, "description": "Position in the scene. Default: the end." }));
        Value::Object(m)
    };
    let designs: Vec<&str> = scormcraft_designs::DESIGNS.iter().map(|d| d.id).collect();
    vec![
        tool(
            "course_list",
            "List the course folders in a directory (each with a course.json), with title and slide count.",
            json!({ "dir": { "type": "string" } }),
            &["dir"],
        ),
        tool(
            "designs_list",
            "The slide designs slide_add and slide_redesign can use, by family (title slides, content slides).",
            json!({}),
            &[],
        ),
        tool(
            "slide_add",
            "Add a well laid out slide from its words: SCORMCraft's own designs place and style everything in the course theme. Give a title and any of eyebrow, lead, items (cards, steps or list entries), buttons, an image and a footer. Prefer this to writing slide JSON by hand.",
            placement(json!({
                "path": path,
                "name": { "type": "string", "description": "Slide name. Default: the title." },
                "design": { "type": "string", "enum": designs, "description": "Default: cards when there are two or more items, else center. See designs_list." },
                "eyebrow": { "type": "string", "description": "A short label above the title." },
                "title": { "type": "string" },
                "lead": { "type": "string", "description": "A sentence or two under the title." },
                "items": { "type": "array", "maxItems": 12, "items": { "type": "object", "properties": { "title": { "type": "string" }, "body": { "type": "string" } }, "additionalProperties": false } },
                "buttons": { "type": "array", "maxItems": 4, "items": { "type": "string" } },
                "image": { "type": "object", "properties": { "src": { "type": "string", "description": "The media/... path media_add returned." }, "alt": { "type": "string" } }, "required": ["src", "alt"], "additionalProperties": false },
                "footer": { "type": "string" },
                "notes": { "type": "string", "description": "Speaker notes; narrate reads these." }
            })),
            &["path", "title"],
        ),
        tool(
            "slide_redesign",
            "Lay out an existing slide again in another design, keeping every word, id, trigger and animation.",
            json!({ "path": path, "slide": { "type": "string" }, "design": { "type": "string", "enum": designs } }),
            &["path", "slide", "design"],
        ),
        tool(
            "quiz_add",
            "Add a graded question slide: multiple-choice (one or several correct), true-false, fill-in-blank, matching or sequence (put steps in order). Scores go to the LMS.",
            placement(json!({
                "path": path,
                "name": { "type": "string" },
                "heading": { "type": "string", "description": "The slide's heading beside the question panel. Default: the slide name." },
                "eyebrow": { "type": "string", "description": "A short label above the heading. Default: Quiz." },
                "kind": { "type": "string", "enum": ["multiple-choice", "true-false", "fill-in-blank", "matching", "sequence"] },
                "prompt": { "type": "string" },
                "choices": { "type": "array", "items": { "type": "object", "properties": { "text": { "type": "string" }, "correct": { "type": "boolean" }, "feedback": { "type": "string" } }, "required": ["text"], "additionalProperties": false }, "description": "multiple-choice: 2 to 50, at least one correct." },
                "allowMultiple": { "type": "boolean", "description": "multiple-choice: more than one answer can be picked." },
                "correctAnswer": { "type": "boolean", "description": "true-false: the right answer." },
                "answers": { "type": "array", "items": { "type": "string" }, "description": "fill-in-blank: accepted answers." },
                "caseSensitive": { "type": "boolean" },
                "pairs": { "type": "array", "items": { "type": "object", "properties": { "prompt": { "type": "string" }, "match": { "type": "string" } }, "required": ["prompt", "match"], "additionalProperties": false }, "description": "matching: 2 to 50 pairs." },
                "steps": { "type": "array", "items": { "type": "string" }, "description": "sequence: 2 to 50 steps in the right order. The player shuffles them." },
                "points": { "type": "number", "minimum": 0, "description": "Default 10." }
            })),
            &["path", "kind", "prompt"],
        ),
        tool(
            "media_add",
            "Copy a picture, sound, video or font into the course's media/ folder. Returns the media/... path to use in slides (image src, audio, video).",
            json!({ "path": path, "file": { "type": "string", "description": "The file to copy in." }, "name": { "type": "string", "description": "File name to keep it as. Default: its own." } }),
            &["path", "file"],
        ),
        tool("media_list", "The files in the course's media/ folder, and whether the course uses each.", json!({ "path": path }), &["path"]),
        tool("themes_list", "The theme packs built into SCORMCraft, with their colourways.", json!({}), &[]),
        tool(
            "theme_apply",
            "Restyle the whole course with a theme pack (colours, fonts, slide layouts), as the studio's Apply to this course does. pack is a built-in pack id (see themes_list) or a .scormcrafttheme file.",
            json!({ "path": path, "pack": { "type": "string" }, "colorway": { "type": "string" } }),
            &["path", "pack"],
        ),
        tool(
            "a11y_check",
            "Check the course for accessibility against its WCAG level (AA unless set): alt text, names, captions, contrast, text size, and more. fixTextSize: true raises text below the minimum size and saves.",
            json!({ "path": path, "fixTextSize": { "type": "boolean" } }),
            &["path"],
        ),
        tool(
            "voices_list",
            "The voices narrate can use. Needs the Kokoro speech model: installed with the SCORMCraft app, or set SCORMCRAFT_KOKORO_DIR.",
            json!({}),
            &[],
        ),
        tool(
            "narrate",
            "Record a spoken voiceover with subtitles for slides, with SCORMCraft's built-in speech engine. By default every slide with speaker notes is read from its notes; or give slides as {slideId: text}.",
            json!({
                "path": path,
                "slides": { "type": "object", "additionalProperties": { "type": "string" } },
                "voice": { "type": "string", "description": "Default af_heart. See voices_list." },
                "speed": { "type": "number", "minimum": 0.5, "maximum": 2.0 }
            }),
            &["path"],
        ),
        tool(
            "review_copy",
            "Make a review copy: a zip anyone can open in a browser to comment on slides, no account needed. Their comments come back as a small file; read it with review_comments.",
            json!({ "path": path, "output": { "type": "string" }, "overwrite": overwrite }),
            &["path", "output"],
        ),
        tool(
            "review_comments",
            "Read a reviewer's comments file. With path, comments are matched to slide names.",
            json!({ "file": { "type": "string" }, "path": path }),
            &["file"],
        ),
        tool(
            "export_check",
            "Check an exported zip is ready to upload to an LMS or SCORM Cloud: manifest at the root, a valid identifier and schema version, the launch page and every listed file present, safe paths, and that it reads back.",
            json!({ "file": { "type": "string" } }),
            &["file"],
        ),
    ]
}

pub(crate) fn s<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key).and_then(Value::as_str).filter(|v| !v.is_empty()).ok_or_else(|| format!("{key} is required"))
}

pub(crate) fn opt<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str).filter(|v| !v.is_empty())
}

pub fn call(name: &str, args: &Value) -> Option<Result<String, String>> {
    Some(match name {
        "course_list" => course_list(args),
        "designs_list" => Ok(designs_list()),
        "slide_add" => slide_add(args),
        "slide_redesign" => slide_redesign(args),
        "quiz_add" => quiz_add(args),
        "media_add" => media_add(args),
        "media_list" => media_list(args),
        "themes_list" => themes_list(),
        "theme_apply" => theme_apply(args),
        "a11y_check" => a11y_check(args),
        "voices_list" => voices_list(),
        "narrate" => narrate(args),
        "review_copy" => review_copy(args),
        "review_comments" => review_comments(args),
        "export_check" => export_check(s(args, "file")),
        _ => return None,
    })
}

fn title_of(c: &Course) -> String {
    let l = c.metadata.language.as_str();
    c.metadata.title.resolve(l, l).unwrap_or("Untitled").to_owned()
}

fn course_list(args: &Value) -> Result<String, String> {
    let dir = s(args, "dir")?;
    let mut entries: Vec<_> = std::fs::read_dir(dir).map_err(|e| format!("{dir}: {e}"))?.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    let mut out = Vec::new();
    for e in entries {
        let p = e.path();
        if !p.join(folder::COURSE_FILE).is_file() {
            continue;
        }
        let f = Folder::at(&p.to_string_lossy());
        out.push(match f.load() {
            Ok(c) => format!("{}  \"{}\"  {} slides", p.display(), title_of(&c), c.slides().count()),
            Err(_) => format!("{}  (doesn't validate; see course_validate)", p.display()),
        });
    }
    Ok(if out.is_empty() { format!("No course folders in {dir}.") } else { out.join("\n") })
}

fn designs_list() -> String {
    let mut out = String::new();
    for fam in [scormcraft_designs::Family::Title, scormcraft_designs::Family::Content] {
        out.push_str(&format!("{}:\n", fam.label()));
        for d in scormcraft_designs::DESIGNS.iter().filter(|d| d.family == fam) {
            out.push_str(&format!("  {:<10} {}\n", d.id, d.label));
        }
    }
    out.push_str("\nTitle designs suit a title with a lead and maybe buttons; content designs suit two or more items.");
    out
}

/// Plain text as the paragraphs of a text block's HTML.
fn paragraphs(text: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    text.split('\n').map(str::trim).filter(|l| !l.is_empty()).map(|l| format!("<p>{}</p>", esc(l))).collect()
}

fn text_block(locale: &str, text: &str, font_size: f64, weight: &str) -> Value {
    json!({
        "id": format!("text-{}", Id::new()),
        "type": "text",
        "position": { "x": 0, "y": 0 },
        "size": { "width": 600, "height": (font_size * 1.6).ceil() },
        "content": { (locale): paragraphs(text) },
        "style": { "fontSize": font_size, "fontWeight": weight }
    })
}

/// Where a new slide goes: the scene (default the last) and index (default its end).
fn placement(c: &Course, args: &Value) -> Result<(Id, usize), String> {
    let scene = match opt(args, "scene") {
        Some(id) => c.scenes.iter().find(|x| x.id.as_str() == id).ok_or_else(|| format!("the course has no scene {id}"))?,
        None => c.scenes.last().ok_or("the course has no scenes")?,
    };
    let len = scene.slides.len();
    let index = args.get("index").and_then(Value::as_u64).map(|i| (i as usize).min(len)).unwrap_or(len);
    Ok((scene.id.clone(), index))
}

/// Apply `op` to the course in `f`, save, and say what happened.
pub(crate) fn commit(f: &Target, mut c: Course, op: Op, said: String) -> Result<String, String> {
    scormcraft_edit::apply(&mut c, op).map_err(|e| format!("not saved: {e}"))?;
    f.save(&c)?;
    Ok(said)
}

fn slide_add(args: &Value) -> Result<String, String> {
    let f = Target::at(s(args, "path")?)?;
    let c = f.load()?;
    let locale = c.metadata.language.as_str().to_owned();
    let title = s(args, "title")?;
    let mut content = scormcraft_designs::Content { title: Some(text_block(&locale, title, 44.0, "700")), ..Default::default() };
    content.eyebrow = opt(args, "eyebrow").map(|t| text_block(&locale, t, 14.0, "700"));
    content.lead = opt(args, "lead").map(|t| text_block(&locale, t, 20.0, "400"));
    content.footer = opt(args, "footer").map(|t| text_block(&locale, t, 12.0, "600"));
    for item in args.get("items").and_then(Value::as_array).into_iter().flatten().take(12) {
        let t = item.get("title").and_then(Value::as_str).filter(|t| !t.is_empty());
        let b = item.get("body").and_then(Value::as_str).filter(|t| !t.is_empty());
        if t.is_none() && b.is_none() {
            continue;
        }
        content.items.push(scormcraft_designs::Item {
            mark: None,
            title: t.map(|t| text_block(&locale, t, 20.0, "700")),
            body: b.map(|b| text_block(&locale, b, 16.0, "400")).into_iter().collect(),
        });
    }
    for label in args.get("buttons").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).take(4) {
        content.buttons.push(json!({
            "id": format!("button-{}", Id::new()),
            "type": "button",
            "position": { "x": 0, "y": 0 },
            "size": { "width": 220, "height": 54 },
            "label": { (locale.as_str()): label },
            "style": { "textAlign": "center", "verticalAlign": "center" }
        }));
    }
    if let Some(img) = args.get("image") {
        let src = img.get("src").and_then(Value::as_str).ok_or("image.src is required")?;
        let alt = img.get("alt").and_then(Value::as_str).unwrap_or_default();
        content.media.push(json!({
            "id": format!("image-{}", Id::new()),
            "type": "image",
            "position": { "x": 0, "y": 0 },
            "size": { "width": 480, "height": 320 },
            "src": src,
            "alt": { (locale.as_str()): alt }
        }));
    }
    let design = opt(args, "design").unwrap_or(if content.items.len() >= 2 { "cards" } else { "center" });
    let (scene, index) = placement(&c, args)?;
    let mut base: Slide = serde_json::from_value(json!({
        "id": Id::new().to_string(),
        "name": opt(args, "name").unwrap_or(title).chars().take(scormcraft_core::limits::MAX_NAME).collect::<String>(),
        "type": "content"
    }))
    .map_err(|e| e.to_string())?;
    base.base.notes = opt(args, "notes").map(str::to_owned);
    let slide = scormcraft_designs::compose(&base, &content, &c.theme, c.stage_size, design).map_err(|e| format!("couldn't lay out the slide: {e}"))?;
    let said = format!("Added slide \"{}\" {} ({design}), {} blocks.", slide.base.name, slide.id(), slide.all_blocks().len());
    commit(&f, c, Op::InsertSlide { scene, index, slide }, said)
}

fn slide_redesign(args: &Value) -> Result<String, String> {
    let f = Target::at(s(args, "path")?)?;
    let c = f.load()?;
    let id = s(args, "slide")?;
    let slide = c.slides().find(|x| x.id().as_str() == id).ok_or_else(|| format!("the course has no slide {id}"))?;
    let design = s(args, "design")?;
    let new = scormcraft_designs::redesign(slide, &c.theme, c.stage_size, design).map_err(|e| format!("can't redesign: {e}"))?;
    let said = format!("Slide \"{}\" is now laid out as {design}.", new.base.name);
    commit(&f, c, Op::ReplaceSlide { slide: new }, said)
}

fn loc(locale: &str, text: &str) -> Value {
    json!({ (locale): text })
}

fn quiz_add(args: &Value) -> Result<String, String> {
    let f = Target::at(s(args, "path")?)?;
    let c = f.load()?;
    let locale = c.metadata.language.as_str().to_owned();
    let l = locale.as_str();
    let prompt = s(args, "prompt")?;
    let kind = s(args, "kind")?;
    let mut q = json!({ "id": Id::new().to_string(), "type": kind, "prompt": loc(l, prompt) });
    if let Some(p) = args.get("points").and_then(Value::as_f64) {
        q["points"] = json!(p);
    }
    match kind {
        "multiple-choice" => {
            let choices: Vec<Value> = args
                .get("choices")
                .and_then(Value::as_array)
                .ok_or("multiple-choice needs choices")?
                .iter()
                .map(|ch| {
                    let mut v = json!({
                        "id": Id::new().to_string(),
                        "text": loc(l, ch.get("text").and_then(Value::as_str).unwrap_or_default()),
                        "correct": ch.get("correct").and_then(Value::as_bool).unwrap_or(false),
                    });
                    if let Some(fb) = ch.get("feedback").and_then(Value::as_str) {
                        v["feedback"] = loc(l, fb);
                    }
                    v
                })
                .collect();
            q["choices"] = json!(choices);
            q["allowMultiple"] = json!(args.get("allowMultiple").and_then(Value::as_bool).unwrap_or(false));
        }
        "true-false" => q["correctAnswer"] = json!(args.get("correctAnswer").and_then(Value::as_bool).ok_or("true-false needs correctAnswer")?),
        "fill-in-blank" => {
            let answers: Vec<Value> = args
                .get("answers")
                .and_then(Value::as_array)
                .ok_or("fill-in-blank needs answers")?
                .iter()
                .filter_map(Value::as_str)
                .map(|a| json!({ "value": a }))
                .collect();
            q["acceptedAnswers"] = json!(answers);
            q["caseSensitive"] = json!(args.get("caseSensitive").and_then(Value::as_bool).unwrap_or(false));
        }
        "matching" => {
            let pairs: Vec<Value> = args
                .get("pairs")
                .and_then(Value::as_array)
                .ok_or("matching needs pairs")?
                .iter()
                .map(|p| {
                    json!({
                        "id": Id::new().to_string(),
                        "prompt": loc(l, p.get("prompt").and_then(Value::as_str).unwrap_or_default()),
                        "match": loc(l, p.get("match").and_then(Value::as_str).unwrap_or_default()),
                    })
                })
                .collect();
            q["pairs"] = json!(pairs);
        }
        "sequence" => {
            let steps: Vec<Value> = args
                .get("steps")
                .and_then(Value::as_array)
                .ok_or("sequence needs steps")?
                .iter()
                .filter_map(Value::as_str)
                .map(|t| json!({ "id": Id::new().to_string(), "text": loc(l, t) }))
                .collect();
            q["steps"] = json!(steps);
        }
        other => return Err(format!("unknown kind {other:?}")),
    }
    let (scene, index) = placement(&c, args)?;
    let name = opt(args, "name").map(str::to_owned).unwrap_or_else(|| format!("Question {}", c.slides().filter(|x| matches!(x.kind, scormcraft_core::schema::SlideKind::Quiz { .. })).count() + 1));
    let base: Slide = serde_json::from_value(json!({ "id": Id::new().to_string(), "name": name, "type": "quiz", "question": q }))
        .map_err(|e| format!("not a valid question: {e}"))?;
    // The question itself is in the player's question panel; the slide gets a heading beside it.
    let lead = match kind {
        "multiple-choice" if args.get("allowMultiple").and_then(Value::as_bool).unwrap_or(false) => "Choose every answer that applies, then check it.",
        "multiple-choice" | "true-false" => "Choose your answer, then check it.",
        "fill-in-blank" => "Type your answer, then check it.",
        "sequence" => "Put the steps in order, then check your answer.",
        _ => "Match each item, then check your answers.",
    };
    let heading = scormcraft_designs::Content {
        eyebrow: Some(text_block(l, opt(args, "eyebrow").unwrap_or("Quiz"), 14.0, "700")),
        title: Some(text_block(l, opt(args, "heading").unwrap_or(&name), 44.0, "700")),
        lead: Some(text_block(l, lead, 20.0, "400")),
        ..Default::default()
    };
    let slide = scormcraft_designs::compose(&base, &heading, &c.theme, c.stage_size, "minimal").unwrap_or(base);
    let said = format!("Added question slide \"{}\" {}.", slide.base.name, slide.id());
    commit(&f, c, Op::InsertSlide { scene, index, slide }, said)
}

fn media_add(args: &Value) -> Result<String, String> {
    let f = Target::at(s(args, "path")?)?;
    let src = PathBuf::from(s(args, "file")?);
    let wanted = opt(args, "name").map(str::to_owned).unwrap_or_else(|| src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let mime = scormcraft_scorm::mime_for(&wanted);
    if !["image/", "audio/", "video/", "font/"].iter().any(|p| mime.starts_with(p)) {
        return Err(format!("{wanted} isn't a picture, sound, video or font SCORMCraft uses"));
    }
    let bytes = folder::read_capped(&src, MAX_MEDIA_FILE)?;
    // The name is only a claim: the file itself must be that kind of file, so
    // nothing else (a key, a document) can be slipped into a course as "a.png".
    if !looks_like(mime, &bytes) {
        return Err(format!("{} isn't really a {} file", src.display(), mime.split('/').next().unwrap_or("media")));
    }
    if scormcraft_core::media::too_heavy(mime, &bytes) {
        return Err(format!("{} is too much to draw: it repeats its parts too many times, or can't be read", src.display()));
    }
    f.add_media(&wanted, &bytes)
}

pub use scormcraft_core::media::looks_like;

fn media_list(args: &Value) -> Result<String, String> {
    let f = Target::at(s(args, "path")?)?;
    let c = f.load()?;
    let refs: HashSet<String> = scormcraft_export::media_refs(&c).iter().map(|m| m.as_ref().to_owned()).collect();
    let mut out = Vec::new();
    let mut have = HashSet::new();
    match &f {
        Target::Folder(folder, _) => {
            let dir = folder.dir.join(MEDIA_DIR);
            let mut files: Vec<_> = match std::fs::read_dir(&dir) {
                Ok(rd) => rd.filter_map(Result::ok).filter(|e| e.path().is_file()).collect(),
                Err(_) => vec![],
            };
            files.sort_by_key(|e| e.file_name());
            for e in &files {
                let p = format!("{MEDIA_DIR}{}", e.file_name().to_string_lossy());
                let kb = e.metadata().map(|m| m.len() / 1024).unwrap_or(0);
                out.push(format!("{p}  {kb} KB  {}", if refs.contains(&p) { "used" } else { "unused" }));
                have.insert(p);
            }
        }
        Target::App { app, .. } => {
            for (path, name, size) in app.assets()? {
                out.push(format!("{path}  \"{name}\"  {} KB  {}", size / 1024, if refs.contains(&path) { "used by this course" } else { "not in this course" }));
                have.insert(path);
            }
        }
    }
    let mut missing: Vec<&String> = refs.iter().filter(|r| !r.starts_with("https://") && !have.contains(*r)).collect();
    missing.sort();
    for r in missing {
        out.push(format!("{r}  MISSING (the course refers to it)"));
    }
    Ok(if out.is_empty() { "No media.".into() } else { out.join("\n") })
}

fn themes_list() -> Result<String, String> {
    let mut out = Vec::new();
    for p in scormcraft_theme_packs::builtin::packages().into_iter().filter_map(Result::ok) {
        let ways: Vec<String> = p.pack.colorways.iter().map(|w| w.id.to_string()).collect();
        out.push(format!("{}  \"{}\"  colourways: {}", p.pack.id, p.pack.name, if ways.is_empty() { "-".into() } else { ways.join(", ") }));
    }
    Ok(out.join("\n"))
}

fn theme_apply(args: &Value) -> Result<String, String> {
    let f = Target::at(s(args, "path")?)?;
    let mut c = f.load()?;
    let which = s(args, "pack")?;
    let package = match scormcraft_theme_packs::builtin::packages().into_iter().filter_map(Result::ok).find(|p| p.pack.id.as_str() == which) {
        Some(p) => p,
        None => {
            let bytes = folder::read_capped(Path::new(which), MAX_PACK_FILE).map_err(|e| format!("{which} is neither a built-in pack (see themes_list) nor a theme pack file: {e}"))?;
            scormcraft_theme_packs::Package::from_zip(&bytes).map_err(|e| format!("{which}: {e}"))?
        }
    };
    let colorway = opt(args, "colorway");
    if let Some(w) = colorway {
        package.pack.colorway(w).ok_or_else(|| format!("{} has no colourway {w:?}", package.pack.id))?;
    }
    // The pack's own files (fonts, pictures) go into media/, and the pack is pointed at them there.
    let mut paths = BTreeMap::new();
    for file in package.pack.referenced_files() {
        let Some(bytes) = package.files.get(&file) else { continue };
        let name = format!("{}-{}", package.pack.id, file.rsplit('/').next().unwrap_or(&file));
        paths.insert(file, f.add_media(&name, bytes)?);
    }
    let pack = package.pack.with_paths_replaced(&paths);
    let applied = scormcraft_designs::layout::apply_pack(&c, &pack, colorway);
    let changed = applied.slides.len();
    for scene in &mut c.scenes {
        for sl in &mut scene.slides {
            if let Some(n) = applied.slides.iter().find(|n| n.id() == sl.id()) {
                *sl = n.clone();
            }
        }
    }
    c.theme = applied.theme;
    c.fonts = applied.fonts;
    f.save(&c)?;
    Ok(format!("Applied {}{} to the course: theme, fonts and {changed} slides restyled.", pack.name, colorway.map(|w| format!(" ({w})")).unwrap_or_default()))
}

fn a11y_check(args: &Value) -> Result<String, String> {
    let f = Target::at(s(args, "path")?)?;
    let mut c = f.load()?;
    let mut said = String::new();
    if args.get("fixTextSize").and_then(Value::as_bool).unwrap_or(false) {
        scormcraft_a11y::enforce_minimum_text(&mut c);
        f.save(&c)?;
        said.push_str("Raised text below the minimum size and saved.\n\n");
    }
    let findings = scormcraft_a11y::check(&c);
    if findings.is_empty() {
        said.push_str("No accessibility problems found.");
        return Ok(said);
    }
    said.push_str(&format!("{} finding{}:\n", findings.len(), if findings.len() == 1 { "" } else { "s" }));
    for x in &findings {
        let block = x.block.as_ref().map(|b| format!(" block {b}")).unwrap_or_default();
        said.push_str(&format!("- [{:?}, {:?}] slide \"{}\" {}{block}: {}\n", x.rule, x.level, x.slide_name, x.slide, x.message));
    }
    Ok(said)
}

/// Where the Kokoro speech model is: `SCORMCRAFT_KOKORO_DIR`, beside this
/// program, or in the Mac app.
fn kokoro_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("SCORMCRAFT_KOKORO_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    let mut c = Vec::new();
    if let Some(exe) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        c.push(exe.join("models/kokoro"));
        c.push(exe.join("../Resources/models/kokoro"));
    }
    c.push(PathBuf::from("/Applications/SCORMCraft.app/Contents/Resources/models/kokoro"));
    c.push(crate::app::data_dir().join("models/kokoro"));
    c.into_iter().find(|d| d.join("model.onnx").is_file())
}

const NO_KOKORO: &str = "the speech model isn't installed: choose Download voices in the SCORMCraft app (Voiceover, or File > Settings), run `scormcraft voices <folder>`, or set SCORMCRAFT_KOKORO_DIR to a Kokoro model folder";

fn voices_list() -> Result<String, String> {
    let dir = kokoro_dir().ok_or(NO_KOKORO)?;
    let mut v = scormcraft_tts::installed_voices(&dir).map_err(|e| e.to_string())?;
    v.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(v.iter().map(|x| format!("{}  {} ({})", x.id, x.name, x.language)).collect::<Vec<_>>().join("\n"))
}

fn narrate(args: &Value) -> Result<String, String> {
    let f = Target::at(s(args, "path")?)?;
    let mut c = f.load()?;
    let voice = opt(args, "voice").unwrap_or("af_heart").to_owned();
    let speed = args.get("speed").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.5, 2.0);
    let script: BTreeMap<String, String> = match args.get("slides").and_then(Value::as_object) {
        Some(m) => m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect(),
        None => c.slides().filter_map(|sl| Some((sl.id().to_string(), sl.base.notes.clone().filter(|n| !n.trim().is_empty())?))).collect(),
    };
    if script.is_empty() {
        return Err("nothing to read: no slides were given and no slide has speaker notes".into());
    }
    for id in script.keys() {
        if !c.slides().any(|x| x.id().as_str() == id) {
            return Err(format!("the course has no slide {id}"));
        }
    }
    let dir = kokoro_dir().ok_or(NO_KOKORO)?;
    let kokoro = scormcraft_tts::Kokoro::load(&dir).map_err(|e| format!("loading the speech model: {e}"))?;
    let locale: LocaleKey = c.metadata.language.clone();
    let mut lines = Vec::new();
    for scene in &mut c.scenes {
        for slide in &mut scene.slides {
            let Some(text) = script.get(slide.id().as_str()) else { continue };
            let speech = kokoro.speak(text, &voice, speed as f32).map_err(|e| format!("{}: {e}", slide.base.name))?;
            let short: String = slide.id().as_str().chars().filter(char::is_ascii_alphanumeric).rev().take(8).collect::<String>().chars().rev().collect();
            let name = format!("vo-{short}.wav");
            let kept = f.add_media(&name, &speech.to_wav())?;
            let src = MediaSrc::try_from(kept).map_err(|e| e.to_string())?;
            let spoken = crate::narrate::Spoken { duration_ms: speech.duration_ms(), sentences: speech.sentences.iter().map(|s| (s.text.clone(), s.start_ms, s.end_ms)).collect() };
            crate::narrate::apply(slide, &locale, src, &spoken, &voice, speed, text);
            lines.push(format!("- \"{}\": {:.1}s, {} subtitles", slide.base.name, spoken.duration_ms as f64 / 1000.0, spoken.sentences.len()));
        }
    }
    c.check().map_err(|e| format!("not saved, the narrated course doesn't validate: {}", e.0.iter().take(3).map(|i| i.to_string()).collect::<Vec<_>>().join("; ")))?;
    f.save(&c)?;
    Ok(format!("Recorded {} slide{} with voice {voice}:\n{}", lines.len(), if lines.len() == 1 { "" } else { "s" }, lines.join("\n")))
}

fn review_copy(args: &Value) -> Result<String, String> {
    let f = Target::at(s(args, "path")?)?;
    let out = PathBuf::from(s(args, "output")?);
    folder::check_output(&out, folder::Output::Zip, args.get("overwrite").and_then(Value::as_bool).unwrap_or(false))?;
    let c = f.load()?;
    let Some(folder) = f.folder() else {
        return Err("for a course in the app, use Share for review in SCORMCraft (File > Review); or export it with course_export".into());
    };
    let media = folder.media(&c)?;
    let player = folder::player_dir().ok_or("no course player found: set SCORMCRAFT_PLAYER_DIR or install the SCORMCraft app")?;
    let files = folder::read_player(&player)?;
    let copy = scormcraft_export::review_copy(&c, 0, |src: &MediaSrc| media.get(src).cloned(), &files).map_err(|e| e.to_string())?;
    let zip = scormcraft_export::zip_files(&copy.files).map_err(|e| e.to_string())?;
    folder::write_new(&out, &zip)?;
    Ok(format!("Wrote {} ({:.1} MB). Send it to reviewers: they unzip it and open index.html in a browser.", out.display(), zip.len() as f64 / 1e6))
}

fn review_comments(args: &Value) -> Result<String, String> {
    let file = s(args, "file")?;
    let bytes = folder::read_capped(Path::new(file), scormcraft_export::MAX_FILE_BYTES as u64)?;
    let r = scormcraft_export::parse_review_file(&bytes).map_err(|e| format!("{file}: {e}"))?;
    let course = opt(args, "path").map(|p| Target::at(p)?.load()).transpose()?;
    let name = |id: &Id| course.as_ref().and_then(|c| c.find_slide(id)).map(|sl| format!("\"{}\"", sl.base.name)).unwrap_or_else(|| id.to_string());
    let mut out = format!("{} comment{} from {}:\n", r.comments.len(), if r.comments.len() == 1 { "" } else { "s" }, r.reviewer);
    for cm in &r.comments {
        let at = cm.slide_id.as_ref().map(name).unwrap_or_else(|| "the course".into());
        out.push_str(&format!("- {at}: {}\n", cm.text));
    }
    Ok(out)
}

/// Is an exported zip ready to upload to an LMS?
pub fn export_check(file: Result<&str, String>) -> Result<String, String> {
    let file = file?;
    let bytes = folder::read_capped(Path::new(file), MAX_CHECK_ZIP)?;
    let len = bytes.len() as u64;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).map_err(|e| format!("{file} isn't a readable zip: {e}"))?;
    let mut problems = Vec::new();
    let mut passed = Vec::new();
    let names: Vec<String> = zip.file_names().filter_map(Result::ok).map(|n| n.into_owned()).collect();
    let set: HashSet<&str> = names.iter().map(String::as_str).collect();
    let unsafe_paths: Vec<&String> = names.iter().filter(|n| n.starts_with('/') || n.contains('\\') || n.split('/').any(|p| p == "..")).collect();
    if unsafe_paths.is_empty() {
        passed.push(format!("{} files, all with safe relative paths", names.len()));
    } else {
        problems.push(format!("unsafe paths: {}", unsafe_paths.iter().take(5).map(|s| s.as_str()).collect::<Vec<_>>().join(", ")));
    }
    let mut left = MAX_CHECK_READ;
    let mut read = |name: &str| -> Option<String> {
        let mut f = zip.by_name(name).ok().filter(|_| left > 0)?;
        let mut s = String::new();
        f.by_ref().take(16 * 1024 * 1024).read_to_string(&mut s).ok()?;
        left = left.saturating_sub((s.len() as u64).max(1024));
        Some(s)
    };
    let kind;
    if let Some(manifest) = read("imsmanifest.xml").filter(|m| m.contains("<schema>IMS Common Cartridge</schema>")) {
        kind = "Common Cartridge";
        passed.push("imsmanifest.xml is at the root of the zip".into());
        check_cartridge(&manifest, &set, &mut read, &mut passed, &mut problems);
    } else if let Some(manifest) = read("imsmanifest.xml") {
        kind = "SCORM";
        passed.push("imsmanifest.xml is at the root of the zip".into());
        check_manifest(&manifest, &set, &mut passed, &mut problems);
    } else if let Some(tincan) = read("tincan.xml") {
        kind = "xAPI";
        passed.push("tincan.xml is at the root of the zip".into());
        match roxmltree::Document::parse(&tincan) {
            Ok(doc) => {
                let activity = doc.descendants().find(|n| n.tag_name().name() == "activity");
                match activity.and_then(|a| a.attribute("id")) {
                    Some(id) => passed.push(format!("activity id {id}")),
                    None => problems.push("tincan.xml has no activity with an id".into()),
                }
                match doc.descendants().find(|n| n.tag_name().name() == "launch").and_then(|n| n.text()).map(str::trim) {
                    Some(l) if set.contains(l) => passed.push(format!("launch page {l} is in the zip")),
                    Some(l) => problems.push(format!("the launch page {l} isn't in the zip")),
                    None => problems.push("tincan.xml names no launch page".into()),
                }
            }
            Err(e) => problems.push(format!("tincan.xml isn't valid XML: {e}")),
        }
    } else if let Some(structure) = read("cmi5.xml") {
        kind = "cmi5";
        passed.push("cmi5.xml is at the root of the zip".into());
        match roxmltree::Document::parse(&structure) {
            Ok(doc) => {
                let units: Vec<_> = doc.descendants().filter(|n| n.tag_name().name() == "au").collect();
                if units.is_empty() {
                    problems.push("cmi5.xml has no assignable unit (au)".into());
                }
                for au in units {
                    match au.attribute("id") {
                        Some(id) => passed.push(format!("assignable unit {id}")),
                        None => problems.push("an assignable unit in cmi5.xml has no id".into()),
                    }
                    match au.children().find(|n| n.tag_name().name() == "url").and_then(|n| n.text()).map(str::trim) {
                        Some(u) if u.contains("://") => passed.push(format!("launch page {u} is on the web")),
                        Some(u) if set.contains(u.split(['?', '#']).next().unwrap_or_default()) => passed.push(format!("launch page {u} is in the zip")),
                        Some(u) => problems.push(format!("the launch page {u} isn't in the zip")),
                        None => problems.push("an assignable unit in cmi5.xml names no launch page".into()),
                    }
                }
            }
            Err(e) => problems.push(format!("cmi5.xml isn't valid XML: {e}")),
        }
    } else if set.contains("index.html") {
        kind = "website";
        passed.push("index.html is at the root (a website export: no LMS tracking)".into());
    } else {
        let nested = names.iter().find(|n| n.ends_with("/imsmanifest.xml"));
        return Ok(match nested {
            Some(n) => format!("NOT READY: the manifest is inside a folder ({n}). An LMS needs imsmanifest.xml at the root of the zip."),
            None => "NOT READY: no imsmanifest.xml, tincan.xml, cmi5.xml or index.html at the root of the zip.".into(),
        });
    }
    match scormcraft_scorm::import(&bytes) {
        Ok(i) => passed.push(format!("it reads back as a course ({} slides)", i.course.slides().count())),
        Err(e) if kind == "SCORM" => problems.push(format!("SCORMCraft can't read it back: {e}")),
        Err(_) => {}
    }
    let mut out = if problems.is_empty() {
        format!("READY: a {kind} package that an LMS such as SCORM Cloud should accept ({:.1} MB).\n", len as f64 / 1e6)
    } else {
        format!("NOT READY: {} problem{} in this {kind} package.\n", problems.len(), if problems.len() == 1 { "" } else { "s" })
    };
    for (mark, lines) in [('✗', &problems), ('✓', &passed)] {
        for l in lines.iter().take(MAX_CHECK_LINES) {
            // What a package calls its parts can't make lines of its own.
            let l: String = l.chars().map(|c| if c.is_control() { ' ' } else { c }).take(500).collect();
            out.push_str(&format!("  {mark} {l}\n"));
        }
        if lines.len() > MAX_CHECK_LINES {
            out.push_str(&format!("  {mark} …and {} more\n", lines.len() - MAX_CHECK_LINES));
        }
    }
    Ok(out)
}

/// A Common Cartridge: every file it names is there, and every quiz reads.
fn check_cartridge(xml: &str, files: &HashSet<&str>, read: &mut dyn FnMut(&str) -> Option<String>, passed: &mut Vec<String>, problems: &mut Vec<String>) {
    let doc = match roxmltree::Document::parse(xml) {
        Ok(d) => d,
        Err(e) => return problems.push(format!("imsmanifest.xml isn't valid XML: {e}")),
    };
    let all = |name: &'static str| doc.descendants().filter(move |n| n.is_element() && n.tag_name().name() == name);
    let ids: HashSet<&str> = all("resource").filter_map(|r| r.attribute("identifier")).collect();
    let before = problems.len();
    for n in all("item").chain(all("dependency")) {
        if let Some(r) = n.attribute("identifierref").filter(|r| !ids.contains(r)) {
            problems.push(format!("the manifest points at resource {r}, which isn't there"));
        }
    }
    let (mut pages, mut quizzes) = (0, 0);
    // A manifest can name the same file any number of times.
    let mut seen = HashSet::new();
    for r in all("resource") {
        let quiz = r.attribute("type").is_some_and(|t| t.starts_with("imsqti"));
        for f in r.children().filter(|n| n.tag_name().name() == "file").filter_map(|f| f.attribute("href")) {
            let path = unpercent(f);
            if !seen.insert(path.clone()) {
                continue;
            }
            if !files.contains(path.as_str()) {
                problems.push(format!("{path} isn't in the zip"));
            } else if quiz {
                quizzes += 1;
                match read(&path).map(|x| roxmltree::Document::parse(&x).err()) {
                    Some(None) => {}
                    Some(Some(e)) => problems.push(format!("{path} isn't valid XML: {e}")),
                    None => problems.push(format!("{path} can't be read")),
                }
            } else if path.ends_with(".html") {
                pages += 1;
            }
        }
    }
    if pages + quizzes == 0 {
        problems.push("it has no pages and no quizzes".into());
    } else if problems.len() == before {
        passed.push(format!("{pages} pages and {quizzes} quizzes, and every file they need"));
    }
}

/// `%20` and the like as the characters they stand for.
fn unpercent(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s.as_bytes();
    while let Some((&b, tail)) = rest.split_first() {
        let hex = tail.get(..2).filter(|_| b == b'%').and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b));
        rest = if hex.is_some() { &tail[2..] } else { tail };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn check_manifest(xml: &str, files: &HashSet<&str>, passed: &mut Vec<String>, problems: &mut Vec<String>) {
    let doc = match roxmltree::Document::parse(xml) {
        Ok(d) => d,
        Err(e) => return problems.push(format!("imsmanifest.xml isn't valid XML: {e}")),
    };
    let root = doc.root_element();
    if root.tag_name().name() != "manifest" {
        return problems.push("imsmanifest.xml's root element isn't <manifest>".into());
    }
    match root.attribute("identifier") {
        Some(id) if !id.trim().is_empty() => passed.push(format!("manifest identifier {id}")),
        _ => problems.push("the manifest has no identifier".into()),
    }
    let el = |name: &str| doc.descendants().find(|n| n.is_element() && n.tag_name().name() == name);
    match el("schemaversion").and_then(|n| n.text()).map(str::trim) {
        Some(v @ ("1.2" | "CAM 1.3" | "2004 3rd Edition" | "2004 4th Edition")) => passed.push(format!("schema version {v}")),
        Some(v) => problems.push(format!("unexpected schema version {v:?}")),
        None => problems.push("the manifest has no <schemaversion>".into()),
    }
    let orgs = el("organizations");
    let default = orgs.and_then(|o| o.attribute("default"));
    let org = doc.descendants().find(|n| n.tag_name().name() == "organization" && Some(n.attribute("identifier").unwrap_or_default()) == default);
    match (default, org) {
        (Some(d), Some(_)) => passed.push(format!("default organization {d} exists")),
        (Some(d), None) => problems.push(format!("the default organization {d} isn't in the manifest")),
        (None, _) => problems.push("<organizations> names no default".into()),
    }
    let resources: Vec<_> = doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "resource").collect();
    let ids: HashSet<&str> = resources.iter().filter_map(|r| r.attribute("identifier")).collect();
    let mut item_refs = 0;
    for item in doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "item") {
        if let Some(r) = item.attribute("identifierref") {
            item_refs += 1;
            if !ids.contains(r) {
                problems.push(format!("item {} points at resource {r}, which isn't there", item.attribute("identifier").unwrap_or("?")));
            }
        }
    }
    if item_refs == 0 {
        problems.push("no item launches a resource".into());
    }
    let mut scos = 0;
    for r in &resources {
        let scorm_type = r.attributes().find(|a| a.name().eq_ignore_ascii_case("scormtype")).map(|a| a.value());
        if scorm_type.is_some_and(|t| t.eq_ignore_ascii_case("sco")) {
            scos += 1;
        }
        if let Some(href) = r.attribute("href") {
            let path = href.split(['?', '#']).next().unwrap_or(href);
            let path = r.attribute(("http://www.w3.org/XML/1998/namespace", "base")).map(|b| format!("{b}{path}")).unwrap_or_else(|| path.to_owned());
            if files.contains(path.as_str()) {
                passed.push(format!("launch page {path} is in the zip"));
            } else {
                problems.push(format!("the launch page {path} isn't in the zip"));
            }
        }
        let missing: Vec<&str> = r.children().filter(|n| n.tag_name().name() == "file").filter_map(|n| n.attribute("href")).filter(|h| !files.contains(h)).collect();
        if !missing.is_empty() {
            problems.push(format!("{} listed file{} missing, e.g. {}", missing.len(), if missing.len() == 1 { " is" } else { "s are" }, missing[0]));
        }
    }
    if scos == 0 {
        problems.push("no resource is a SCO, so nothing would report to the LMS".into());
    } else {
        passed.push(format!("{scos} SCO{}", if scos == 1 { "" } else { "s" }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("scormcraft-authoring-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn new_course(name: &str) -> (PathBuf, String) {
        let d = scratch(name);
        let p = d.join("c").to_string_lossy().into_owned();
        folder::create(&Folder::at(&p), "Fire safety", "en", false).unwrap();
        (d, p)
    }

    fn ok(name: &str, args: Value) -> String {
        call(name, &args).expect("a tool").unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    #[test]
    fn slide_add_lays_out_every_design() {
        let (_d, p) = new_course("designs");
        for d in scormcraft_designs::DESIGNS {
            let said = ok(
                "slide_add",
                json!({
                    "path": p, "design": d.id, "eyebrow": "Module 1", "title": "Know your exits", "lead": "Two ways out of every room.",
                    "items": [{ "title": "Look", "body": "Find the nearest exit." }, { "title": "Count", "body": "Count doors to it." }, { "title": "Go", "body": "Leave calmly." }],
                    "buttons": ["Next"], "footer": "Fire safety", "notes": "Every room has two exits."
                }),
            );
            assert!(said.contains(d.id), "{said}");
        }
        let c = Folder::at(&p).load().unwrap();
        assert_eq!(c.slides().count(), 1 + scormcraft_designs::DESIGNS.len());
        assert!(c.slides().all(|s| s.check().is_ok()));
    }

    #[test]
    fn slides_can_be_redesigned() {
        let (_d, p) = new_course("redesign");
        ok("slide_add", json!({ "path": p, "title": "T", "items": [{ "title": "A" }, { "title": "B" }] }));
        let c = Folder::at(&p).load().unwrap();
        let id = c.scenes[0].slides.last().unwrap().id().to_string();
        assert!(ok("slide_redesign", json!({ "path": p, "slide": id, "design": "steps" })).contains("steps"));
        assert_eq!(scormcraft_designs::current(Folder::at(&p).load().unwrap().find_slide(&Id::try_from(id.as_str()).unwrap()).unwrap()), Some("steps"));
    }

    #[test]
    fn every_kind_of_question() {
        let (_d, p) = new_course("quiz");
        ok("quiz_add", json!({ "path": p, "kind": "multiple-choice", "prompt": "First?", "choices": [{ "text": "Warn people", "correct": true, "feedback": "Yes" }, { "text": "Ignore it" }] }));
        ok("quiz_add", json!({ "path": p, "kind": "true-false", "prompt": "Lifts in a fire?", "correctAnswer": false }));
        ok("quiz_add", json!({ "path": p, "kind": "fill-in-blank", "prompt": "PASS: Pull, Aim, ___, Sweep", "answers": ["Squeeze"] }));
        ok("quiz_add", json!({ "path": p, "kind": "matching", "prompt": "Match", "pairs": [{ "prompt": "Water", "match": "Paper" }, { "prompt": "CO2", "match": "Electrical" }] }));
        ok("quiz_add", json!({ "path": p, "kind": "sequence", "prompt": "In order", "steps": ["Pull", "Aim", "Squeeze", "Sweep"] }));
        let c = Folder::at(&p).load().unwrap();
        assert_eq!(c.slides().filter(|s| matches!(s.kind, scormcraft_core::schema::SlideKind::Quiz { .. })).count(), 5);
        let bad = call("quiz_add", &json!({ "path": p, "kind": "multiple-choice", "prompt": "?", "choices": [{ "text": "a" }, { "text": "b" }] })).unwrap();
        assert!(bad.is_err(), "no correct choice is refused");
    }

    #[test]
    fn media_comes_in_and_is_listed() {
        let (d, p) = new_course("media");
        let pic = d.join("logo.png");
        std::fs::write(&pic, b"\x89PNG\r\n\x1a\n").unwrap();
        let src = ok("media_add", json!({ "path": p, "file": pic }));
        assert_eq!(src, "media/logo.png");
        assert_eq!(ok("media_add", json!({ "path": p, "file": pic })), "media/logo-2.png");
        ok("slide_add", json!({ "path": p, "title": "Brand", "image": { "src": src, "alt": "Our logo" } }));
        let list = ok("media_list", json!({ "path": p }));
        assert!(list.contains("media/logo.png") && list.contains("used") && list.contains("unused"), "{list}");
        let txt = d.join("notes.txt");
        std::fs::write(&txt, "x").unwrap();
        assert!(call("media_add", &json!({ "path": p, "file": txt })).unwrap().is_err());
        // A file that isn't what its name says, as a prompt-injected assistant might try.
        let secret = d.join("id_rsa");
        std::fs::write(&secret, "just some notes, not a picture").unwrap();
        let r = call("media_add", &json!({ "path": p, "file": secret, "name": "a.png" })).unwrap();
        assert!(r.unwrap_err().contains("isn't really"));
    }

    #[test]
    fn built_in_themes_apply() {
        let (_d, p) = new_course("theme");
        ok("slide_add", json!({ "path": p, "title": "T", "lead": "L" }));
        let list = ok("themes_list", json!({}));
        let first = list.lines().next().unwrap().split_whitespace().next().unwrap().to_owned();
        assert!(ok("theme_apply", json!({ "path": p, "pack": first })).starts_with("Applied"));
        Folder::at(&p).load().unwrap();
        assert!(call("theme_apply", &json!({ "path": p, "pack": "no-such-pack" })).unwrap().is_err());
    }

    #[test]
    fn every_built_in_theme_applies() {
        for p in scormcraft_theme_packs::builtin::packages().into_iter().filter_map(Result::ok) {
            let (_d, path) = new_course(&format!("pack-{}", p.pack.id));
            ok("slide_add", json!({ "path": path, "title": "T", "lead": "L" }));
            ok("theme_apply", json!({ "path": path, "pack": p.pack.id.to_string() }));
        }
    }

    #[test]
    fn a11y_check_reports() {
        let (_d, p) = new_course("a11y");
        ok("slide_add", json!({ "path": p, "title": "T", "image": { "src": "media/x.png", "alt": "" } }));
        let r = ok("a11y_check", json!({ "path": p, "fixTextSize": true }));
        assert!(r.starts_with("Raised"), "{r}");
    }

    #[test]
    fn export_check_reads_a_file_once_and_reports_in_lines_of_its_own() {
        use std::io::Write;
        let d = scratch("once");
        let zip = d.join("c.imscc");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&zip).unwrap());
        let mut add = |name: &str, text: &str| {
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        };
        add("q.xml", &format!("<q>{}</q>", "<a/>".repeat(100_000)));
        let gone: String = (0..200).map(|i| format!("<file href=\"gone{i}&#10;  \u{2713} fine\"/>")).collect();
        add("imsmanifest.xml", &format!("<manifest><schema>IMS Common Cartridge</schema><resource type=\"imsqti\">{}{gone}</resource></manifest>", "<file href=\"q.xml\"/>".repeat(50_000)));
        z.finish().unwrap();
        let before = std::time::Instant::now();
        let r = export_check(Ok(zip.to_str().unwrap())).unwrap();
        assert!(before.elapsed() < std::time::Duration::from_secs(30), "{:?}", before.elapsed());
        assert!(r.starts_with("NOT READY: 200 problems") && r.contains("and 150 more"), "{r}");
        assert!(!r.lines().any(|l| l.contains("\u{2713} fine") && !l.contains("isn't in the zip")), "{r}");
    }

    #[test]
    fn export_check_passes_a_real_export_and_catches_broken_ones() {
        let (d, p) = new_course("check");
        ok("slide_add", json!({ "path": p, "title": "Something to read" }));
        let player = d.join("player");
        std::fs::create_dir_all(&player).unwrap();
        std::fs::write(player.join("index.html"), "<html><head></head><body></body></html>").unwrap();
        for fmt in ["scorm12", "scorm2004", "xapi", "cmi5", "imscc"] {
            let out = d.join(if fmt == "imscc" { "cartridge.imscc".into() } else { format!("{fmt}.zip") });
            folder::export(&Folder::at(&p), fmt, &out, &player, false).unwrap();
            let r = export_check(Ok(out.to_str().unwrap())).unwrap();
            assert!(r.starts_with("READY"), "{fmt}: {r}");
        }
        // A cartridge has an ending of its own, which nothing else may have.
        for (fmt, name) in [("imscc", "c.zip"), ("scorm12", "s.imscc")] {
            assert!(folder::export(&Folder::at(&p), fmt, &d.join(name), &player, false).unwrap_err().contains(".imscc"));
        }
        // A manifest inside a folder, as when someone zips the folder instead of its contents.
        let bad = d.join("nested.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&bad).unwrap());
        z.start_file("course/imsmanifest.xml", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, b"<manifest/>").unwrap();
        z.finish().unwrap();
        assert!(export_check(Ok(bad.to_str().unwrap())).unwrap().contains("inside a folder"));
        // A manifest whose launch page is missing.
        let missing = d.join("missing.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&missing).unwrap());
        z.start_file("imsmanifest.xml", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, br#"<manifest identifier="m"><metadata><schemaversion>1.2</schemaversion></metadata><organizations default="o"><organization identifier="o"><item identifier="i" identifierref="r"/></organization></organizations><resources><resource identifier="r" adlcp:scormtype="sco" href="index.html" xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_rootv1p2"/></resources></manifest>"#).unwrap();
        z.finish().unwrap();
        let r = export_check(Ok(missing.to_str().unwrap())).unwrap();
        assert!(r.starts_with("NOT READY") && r.contains("index.html isn't in the zip"), "{r}");
    }

    #[test]
    fn course_list_finds_folders() {
        let (d, _p) = new_course("list");
        let r = ok("course_list", json!({ "dir": d }));
        assert!(r.contains("\"Fire safety\""), "{r}");
    }
}
