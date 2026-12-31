//! `scormcraft mcp`: a Model Context Protocol server on stdin and stdout, so
//! an AI assistant (Claude Code, Claude Desktop, …) can build and change
//! SCORMCraft courses.
//!
//! It works on course folders on disk ([`crate::folder`]): create, inspect,
//! edit with the studio's own edit operations, validate, import Storyline,
//! PowerPoint or SCORM, export for an LMS, and package for the studio's
//! **Import course**. It doesn't start or talk to the app.
//!
//! The protocol is JSON-RPC 2.0, one message per line. Only what tools need
//! is implemented: `initialize`, `ping`, `tools/list` and `tools/call`.

use crate::terminal::complain;
use std::io::{BufRead, Read, Write};
use std::path::Path;

use scormcraft_core::schema::Course;
use scormcraft_core::{Id, Validate};
use scormcraft_edit::Op;
use serde_json::{json, Value};

use crate::folder::{self, Folder};
use crate::target::{Target, APP_PREFIX};

const PROTOCOLS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
/// Longest line read from the client.
const MAX_LINE: usize = 32 * 1024 * 1024;

const INSTRUCTIONS: &str = "SCORMCraft builds eLearning courses (slides, quizzes, triggers) and exports them for an LMS. \
A course is a folder holding course.json and its files in media/. \
Work on a course folder, or on the courses in the SCORMCraft app on this computer: app_courses lists them, and app:<id> as a path works on one there (changes show in the app as they're made). \
Start with course_create or course_import. Add slides with slide_add (give the words; a design lays them out) and \
quiz_add, pictures with media_add, a look with theme_apply, a player inside artwork of its own with skin_apply (guide topic \"skins\"), voiceover with narrate; interactivity with variable_add, layer_add, state_add and trigger_add. Read it with course_inspect and course_get, and see it with slide_picture: look at each slide you make, and fix what is cut off, overlaps or is hard to read; \
for anything else use course_edit (read the guide tool first: topic \"edits\" for the operations, \"authoring\" for slide JSON). \
Check with a11y_check, then course_export for an LMS and export_check to confirm the zip is ready to upload (e.g. to SCORM Cloud), \
or course_package to open it in the SCORMCraft app (File > Import course).";

const AUTHORING: &str = include_str!("../../../docs/ai-authoring.md");

const SKINS: &str = include_str!("../../../docs/player-skins.md");

const EDITS: &str = r#"# Editing a course with course_edit

`ops` is a list of operations, applied in order as one change: if any fails, or the
result doesn't validate, nothing is saved. Each is an object with an "op" field;
other field names are camelCase. Ids are UUIDs (get fresh ones from new_ids); every
id in a course must be unique. Use course_get to read the exact JSON of a slide or
block before replacing it.

Scenes
  {"op":"insertScene","index":0,"scene":{"id":"<id>","name":"Intro","slides":[]}}
  {"op":"removeScene","id":"<sceneId>"}
  {"op":"renameScene","id":"<sceneId>","name":"New name"}

Slides
  {"op":"insertSlide","scene":"<sceneId>","index":0,"slide":{ ...slide JSON... }}
  {"op":"replaceSlide","slide":{ ...the whole slide, same id... }}
  {"op":"removeSlide","id":"<slideId>"}
  {"op":"moveSlide","id":"<slideId>","scene":"<sceneId>","index":2}

Blocks (text, image, shape, button, container, ...)
  parent is {"kind":"slide","id":"<slideId>"}, {"kind":"layer","id":"<layerId>"}
  or {"kind":"block","id":"<containerId>"}
  {"op":"insertBlock","parent":{"kind":"slide","id":"<slideId>"},"index":0,"block":{ ...block JSON... }}
  {"op":"replaceBlock","block":{ ...the whole block, same id... }}
  {"op":"removeBlock","id":"<blockId>"}
  {"op":"moveBlock","id":"<blockId>","parent":{...},"index":0}

Course settings (each replaces the whole value; read it with course_get first)
  setMetadata {metadata}, setTheme {theme}, setFonts {fonts}, setStageSize {size},
  setNavigation {navigation}, setScoring {scoring}, setVariables {variables},
  setCompletion {completion},
  setBranchingPaths {paths}, setQuestionPools {pools}, setPlayer {player},
  setSlideMasters {masters}, setComponents {components}

A slide is {"id","name","type":"content"|"quiz"|..., "blocks":[...], ...}; see the
guide topic "authoring" for blocks, layout, triggers and quizzes, and the JSON
Schema in the repository (schema/course.schema.json) for every field.
"#;

pub fn run() -> std::process::ExitCode {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    let mut reader = stdin.lock();
    let mut line = String::new();
    loop {
        line.clear();
        match reader.by_ref().take(MAX_LINE as u64 + 1).read_line(&mut line) {
            Ok(0) => return std::process::ExitCode::SUCCESS,
            Ok(n) if n > MAX_LINE => {
                let _ = send(&mut stdout, &error(Value::Null, -32600, "message too large"));
                // Skip the rest of the oversized line.
                let mut sink = Vec::new();
                let _ = reader.read_until(b'\n', &mut sink);
                continue;
            }
            Ok(_) => {}
            Err(e) => {
                complain(&format!("scormcraft mcp: {e}"));
                return std::process::ExitCode::FAILURE;
            }
        }
        let text = line.trim();
        if text.is_empty() {
            continue;
        }
        if let Some(reply) = handle(text) {
            if send(&mut stdout, &reply).is_err() {
                return std::process::ExitCode::SUCCESS;
            }
        }
    }
}

fn send(out: &mut impl Write, msg: &Value) -> std::io::Result<()> {
    serde_json::to_writer(&mut *out, msg)?;
    out.write_all(b"\n")?;
    out.flush()
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// The reply to one message, or `None` for a notification.
pub fn handle(text: &str) -> Option<Value> {
    let msg: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => return Some(error(Value::Null, -32700, &format!("parse error: {e}"))),
    };
    let method = msg.get("method").and_then(Value::as_str);
    let id = msg.get("id").cloned();
    let (Some(method), Some(id)) = (method, id) else {
        // A notification (no id), or a response to us: nothing to say.
        return None;
    };
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    Some(match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOLS[0]);
            let version = PROTOCOLS.iter().find(|v| **v == asked).copied().unwrap_or(PROTOCOLS[0]);
            ok(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "scormcraft", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": INSTRUCTIONS,
                }),
            )
        }
        "ping" => ok(id, json!({})),
        "tools/list" => ok(id, json!({ "tools": tools().into_iter().chain(crate::authoring::tools()).chain(crate::interact::tools()).chain(crate::skin::tools()).chain(crate::picture::tools()).collect::<Vec<_>>() })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            if let Some(result) = crate::picture::call(name, &args) {
                return Some(match result {
                    Ok((text, picture)) => ok(id, json!({ "content": [{ "type": "text", "text": text }, picture.content()], "isError": false })),
                    Err(text) => ok(id, json!({ "content": [{ "type": "text", "text": text }], "isError": true })),
                });
            }
            match call(name, &args).or_else(|| crate::authoring::call(name, &args)).or_else(|| crate::interact::call(name, &args)).or_else(|| crate::skin::call(name, &args)) {
                Some(Ok(text)) => ok(id, json!({ "content": [{ "type": "text", "text": text }], "isError": false })),
                Some(Err(text)) => ok(id, json!({ "content": [{ "type": "text", "text": text }], "isError": true })),
                None => error(id, -32602, &format!("unknown tool {name:?}")),
            }
        }
        _ => error(id, -32601, &format!("method not found: {method}")),
    })
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required, "additionalProperties": false },
    })
}

fn tools() -> Vec<Value> {
    let path = json!({ "type": "string", "description": "A course folder (holding course.json and media/), a course .json file, or app:<course id> for a course in the SCORMCraft app (see app_courses)." });
    let overwrite = json!({ "type": "boolean", "description": "Replace what is already there. Default false." });
    vec![
        tool(
            "app_courses",
            "The courses in the SCORMCraft app on this computer, with their ids: use app:<id> as a tool's path to work on one there. Changes show in the app as they are made. Needs the app open with AI assistants turned on.",
            json!({}),
            &[],
        ),
        tool(
            "guide",
            "How to build SCORMCraft courses. topic \"authoring\": slide JSON, layout, text, images, buttons, triggers, quizzes. topic \"edits\": the operations course_edit takes. topic \"skins\": how to make a player skin, the artwork a course plays inside. Read it before writing slides or a skin.",
            json!({ "topic": { "type": "string", "enum": ["authoring", "edits", "skins"] } }),
            &["topic"],
        ),
        tool(
            "new_ids",
            "Fresh unique ids (UUIDs) for new scenes, slides, blocks, triggers and variables.",
            json!({ "count": { "type": "integer", "minimum": 1, "maximum": 200 } }),
            &["count"],
        ),
        tool(
            "course_create",
            "Create a new course with one scene and one empty slide: in a folder, or in the SCORMCraft app with path \"app:\".",
            json!({ "path": path, "title": { "type": "string" }, "language": { "type": "string", "description": "Locale such as en or fr-CA. Default en." }, "overwrite": overwrite }),
            &["path", "title"],
        ),
        tool(
            "course_inspect",
            "An outline of a course: title, stage size, and each scene and slide with its id, type and blocks. Also says whether it validates.",
            json!({ "path": path }),
            &["path"],
        ),
        tool(
            "course_get",
            "The JSON of a whole course, or of one scene, slide or block by id.",
            json!({ "path": path, "id": { "type": "string", "description": "A scene, slide or block id. Leave out for the whole course." } }),
            &["path"],
        ),
        tool(
            "course_edit",
            "Change a course with a list of edit operations (see guide topic \"edits\"). All or nothing: if one fails or the result doesn't validate, nothing is saved and the problems are listed.",
            json!({ "path": path, "ops": { "type": "array", "items": { "type": "object" } } }),
            &["path", "ops"],
        ),
        tool("course_validate", "Check a course and list every problem.", json!({ "path": path }), &["path"]),
        tool(
            "course_import",
            "Convert a Storyline (.story), PowerPoint (.pptx), SCORM package (.zip) or SCORMCraft .json file into a new course folder, its pictures, audio and video in media/. Lists anything that didn't carry over.",
            json!({ "source": { "type": "string", "description": "The file to import." }, "path": { "type": "string", "description": "The course folder to create, or \"app:\" to import into the SCORMCraft app." }, "overwrite": overwrite }),
            &["source", "path"],
        ),
        tool(
            "course_export",
            "Export a course as a zip for an LMS (scorm12, scorm2004, xapi or cmi5), as a Common Cartridge (imscc: pages and quizzes of the LMS's own, without animations, triggers or branching), as a website (web), as a folder to show it inside another web app with no LMS (embed), or as a project to go on with in another tool: PowerPoint (pptx) or Articulate Storyline (story, experimental), listing anything that didn't carry over. All but pptx and story need the course player: set SCORMCRAFT_PLAYER_DIR, or have the SCORMCraft app installed.",
            json!({ "path": path, "format": { "type": "string", "enum": ["scorm12", "scorm2004", "xapi", "cmi5", "imscc", "web", "embed", "story", "pptx"] }, "output": { "type": "string", "description": "The .zip to write (.imscc for a Common Cartridge, .story or .pptx for a project)." }, "overwrite": overwrite }),
            &["path", "format", "output"],
        ),
        tool(
            "course_package",
            "Pack a course and its files into one .zip that the SCORMCraft app opens with File > Import course.",
            json!({ "path": path, "output": { "type": "string", "description": "The .zip to write." }, "overwrite": overwrite }),
            &["path", "output"],
        ),
    ]
}

fn s<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key).and_then(Value::as_str).filter(|v| !v.is_empty()).ok_or_else(|| format!("{key} is required"))
}

fn flag(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// Run a tool: `None` if there is no such tool.
pub fn call(name: &str, args: &Value) -> Option<Result<String, String>> {
    Some(match name {
        "guide" => match args.get("topic").and_then(Value::as_str) {
            Some("authoring") => Ok(AUTHORING.to_owned()),
            Some("edits") => Ok(EDITS.to_owned()),
            Some("skins") => Ok(SKINS.to_owned()),
            _ => Err("topic must be \"authoring\", \"edits\" or \"skins\"".into()),
        },
        "new_ids" => {
            let n = args.get("count").and_then(Value::as_u64).unwrap_or(1).clamp(1, 200);
            Ok((0..n).map(|_| Id::new().to_string()).collect::<Vec<_>>().join("\n"))
        }
        "app_courses" => (|| {
            let app = crate::app::App::connect()?;
            let list = app.courses()?;
            if list.is_empty() {
                return Ok("The app's library is empty. Create one with course_create, path \"app:\".".into());
            }
            Ok(list.iter().map(|(id, title, slides, _)| format!("{APP_PREFIX}{id}  \"{title}\"  {slides} slides")).collect::<Vec<_>>().join("\n"))
        })(),
        "course_create" => (|| {
            let path = s(args, "path")?;
            let language = args.get("language").and_then(Value::as_str).unwrap_or("en");
            let title = s(args, "title")?;
            if path.trim() == APP_PREFIX || path.trim() == "app" {
                let app = crate::app::App::connect()?;
                let (c, _) = app.create(&folder::blank(title, language)?)?;
                return Ok(format!("Created {APP_PREFIX}{} in the SCORMCraft app.\n\n{}", c.id, outline(&c)));
            }
            let f = Folder::at(path);
            let c = folder::create(&f, title, language, flag(args, "overwrite"))?;
            Ok(format!("Created {}\n\n{}", f.file.display(), outline(&c)))
        })(),
        "course_inspect" => (|| {
            let f = Target::at(s(args, "path")?)?;
            Ok(outline(&f.load()?))
        })(),
        "course_get" => (|| {
            let c = Target::at(s(args, "path")?)?.load()?;
            let value = match args.get("id").and_then(Value::as_str) {
                None | Some("") => serde_json::to_value(&c),
                Some(id) => {
                    let id = Id::try_from(id).map_err(|e| format!("{id:?} isn't an id: {e}"))?;
                    if let Some(scene) = c.scenes.iter().find(|x| x.id == id) {
                        serde_json::to_value(scene)
                    } else if let Some(slide) = c.find_slide(&id) {
                        serde_json::to_value(slide)
                    } else if let Some(block) = scormcraft_edit::find_block(&c, &id) {
                        serde_json::to_value(block)
                    } else {
                        return Err(format!("the course has no scene, slide or block {id}"));
                    }
                }
            };
            serde_json::to_string_pretty(&value.map_err(|e| e.to_string())?).map_err(|e| e.to_string())
        })(),
        "course_edit" => (|| {
            let f = Target::at(s(args, "path")?)?;
            let ops: Vec<Op> = serde_json::from_value(args.get("ops").cloned().unwrap_or(Value::Null))
                .map_err(|e| format!("ops isn't a list of edit operations: {e}\nSee the guide tool, topic \"edits\"."))?;
            if ops.is_empty() {
                return Err("ops is empty".into());
            }
            let n = ops.len();
            let mut c = f.load()?;
            scormcraft_edit::apply(&mut c, Op::Batch { ops }).map_err(|e| format!("not saved: {e}"))?;
            f.save(&c)?;
            Ok(format!("Applied {n} edit{} and saved.\n\n{}", if n == 1 { "" } else { "s" }, outline(&c)))
        })(),
        "course_validate" => (|| {
            let f = Target::at(s(args, "path")?)?;
            let c = f.load()?;
            Ok(format!("{} is valid: {} scenes, {} slides.", f.describe(), c.scenes.len(), c.slides().count()))
        })(),
        "course_import" => (|| {
            let path = s(args, "path")?;
            if path.trim() == APP_PREFIX || path.trim() == "app" {
                let source = s(args, "source")?;
                let bytes = folder::read_capped(Path::new(source), 200 * 1024 * 1024)?;
                // Converted here first, for the same checks a folder import gets.
                folder::convert(&bytes, source)?;
                let (c, notes) = crate::app::App::connect()?.import(&bytes)?;
                let mut out = format!("Imported into the SCORMCraft app as {APP_PREFIX}{}.\n", c.id);
                if !notes.is_empty() {
                    out.push_str("\nWhat changed on the way in:\n");
                    for n in &notes {
                        out.push_str(&format!("- {n}\n"));
                    }
                }
                out.push('\n');
                out.push_str(&outline(&c));
                return Ok(out);
            }
            let f = Folder::at(path);
            let i = folder::import(s(args, "source")?, &f, flag(args, "overwrite"))?;
            let mut out = format!("Imported a {} file into {} ({} files in media/).\n", i.format, f.file.display(), i.files);
            if !i.notes.is_empty() {
                out.push_str("\nWhat changed on the way in:\n");
                for n in &i.notes {
                    out.push_str(&format!("- {n}\n"));
                }
            }
            out.push('\n');
            out.push_str(&outline(&i.course));
            Ok(out)
        })(),
        "course_export" => (|| {
            let target = Target::at(s(args, "path")?)?;
            if let Some(tool) = scormcraft_handoff::Tool::parse(s(args, "format")?) {
                let (out, over) = (s(args, "output")?, flag(args, "overwrite"));
                let (len, notes) = if let Target::App { app, id, .. } = &target {
                    folder::check_output(Path::new(out), folder::Output::Project(tool), over)?;
                    let (bytes, notes) = app.export(id, tool.name())?;
                    if !bytes.starts_with(b"PK\x03\x04") {
                        return Err(format!("the app's answer wasn't a .{} file: it may be an older SCORMCraft", tool.name()));
                    }
                    folder::write_new(Path::new(out), &bytes)?;
                    (bytes.len() as u64, notes)
                } else {
                    folder::hand_off(target.folder().ok_or("not a course folder")?, tool, Path::new(out), over)?
                };
                let mut said = format!("Wrote {out} ({}, {:.1} MB).", tool.name(), len as f64 / 1e6);
                if !notes.is_empty() {
                    said.push_str("\n\nWhat changed on the way out:\n");
                    for n in &notes {
                        said.push_str(&format!("- {n}\n"));
                    }
                }
                return Ok(said);
            }
            if let Target::App { app, id, .. } = &target {
                let out = s(args, "output")?;
                folder::check_output(Path::new(out), folder::Output::Zip, flag(args, "overwrite"))?;
                let format = s(args, "format")?;
                let version = scormcraft_export::Version::parse(format).ok_or_else(|| format!("unknown format {format:?}: use scorm12, scorm2004, xapi, cmi5, imscc, web, embed, story or pptx"))?;
                folder::check_ending(Path::new(out), version)?;
                let (zip, _) = app.export(id, format)?;
                if !zip.starts_with(b"PK\x03\x04") {
                    return Err("the app's answer wasn't a zip".into());
                }
                folder::write_new(Path::new(out), &zip)?;
                return Ok(format!("Wrote {out} ({format}, {:.1} MB), exported by the SCORMCraft app.", zip.len() as f64 / 1e6));
            }
            let f = target.folder().cloned().ok_or("not a course folder")?;
            let player = folder::player_dir().ok_or("no course player found: set SCORMCRAFT_PLAYER_DIR to a built player (apps/player-web, `dx build --platform web --profile player`), or install the SCORMCraft app")?;
            let out = s(args, "output")?;
            let (_, version, files, len) = folder::export(&f, s(args, "format")?, Path::new(out), &player, flag(args, "overwrite"))?;
            Ok(format!("Wrote {out} ({}, {files} media files, {:.1} MB).", version.name(), len as f64 / 1e6))
        })(),
        "course_package" => (|| {
            let target = Target::at(s(args, "path")?)?;
            let f = target.folder().cloned().ok_or("this course is already in the SCORMCraft app; course_package is for course folders")?;
            let out = s(args, "output")?;
            let (files, len) = folder::package(&f, Path::new(out), flag(args, "overwrite"))?;
            Ok(format!("Wrote {out} ({files} media files, {:.1} MB). Open it in SCORMCraft with File > Import course.", len as f64 / 1e6))
        })(),
        _ => return None,
    })
}

/// The course at a glance, with the ids edits need.
fn outline(c: &Course) -> String {
    let language = c.metadata.language.as_str();
    let title = c.metadata.title.resolve(language, language).unwrap_or("Untitled");
    let mut out = format!(
        "\"{title}\" ({language}), course {}\nStage {}x{}, {} scenes, {} slides, {} variables\n",
        c.id,
        c.stage_size.width,
        c.stage_size.height,
        c.scenes.len(),
        c.slides().count(),
        c.variables.len(),
    );
    for scene in &c.scenes {
        out.push_str(&format!("\nScene \"{}\" {}\n", scene.name, scene.id));
        for (i, slide) in scene.slides.iter().enumerate() {
            let kind = serde_json::to_value(slide).ok().and_then(|v| v.get("type").and_then(Value::as_str).map(str::to_owned)).unwrap_or_default();
            out.push_str(&format!("  {}. \"{}\" {} [{kind}] {} blocks\n", i + 1, slide.base.name, slide.id(), slide.all_blocks().len()));
        }
    }
    if let Err(e) = c.check() {
        out.push_str(&format!("\nProblems:\n{}\n", e.0.iter().map(|i| format!("  {i}")).collect::<Vec<_>>().join("\n")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rpc(text: &str) -> Value {
        handle(text).expect("a reply")
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("scormcraft-mcp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn tool_call(name: &str, args: Value) -> (bool, String) {
        let msg = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
        let r = rpc(&msg.to_string());
        let res = &r["result"];
        (res["isError"].as_bool().unwrap(), res["content"][0]["text"].as_str().unwrap().to_owned())
    }

    #[test]
    fn initialize_agrees_a_protocol_and_lists_tools() {
        let r = rpc(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#);
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(r["result"]["serverInfo"]["name"], "scormcraft");
        let r = rpc(r#"{"jsonrpc":"2.0","id":"x","method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#);
        assert_eq!(r["result"]["protocolVersion"], PROTOCOLS[0]);
        assert_eq!(r["id"], "x");

        assert!(handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        let list = rpc(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#);
        let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"course_edit") && names.contains(&"course_export"));
        for t in list["result"]["tools"].as_array().unwrap() {
            assert_eq!(t["inputSchema"]["type"], "object", "{}", t["name"]);
        }
    }

    #[test]
    fn bad_messages_get_errors_not_crashes() {
        assert_eq!(rpc("{not json")["error"]["code"], -32700);
        assert_eq!(rpc(r#"{"jsonrpc":"2.0","id":3,"method":"nope"}"#)["error"]["code"], -32601);
        assert_eq!(rpc(r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"nope"}}"#)["error"]["code"], -32602);
        let (err, text) = tool_call("course_inspect", json!({}));
        assert!(err && text.contains("path is required"));
    }

    #[test]
    fn create_edit_and_read_back() {
        let d = scratch("edit");
        let path = d.join("c").to_str().unwrap().to_owned();
        let (err, text) = tool_call("course_create", json!({ "path": path, "title": "Fire safety" }));
        assert!(!err, "{text}");
        let c = Folder::at(&path).load().unwrap();
        let scene = c.scenes[0].id.to_string();
        let slide = c.scenes[0].slides[0].id().to_string();

        let (_, ids) = tool_call("new_ids", json!({ "count": 2 }));
        let ids: Vec<&str> = ids.lines().collect();
        let ops = json!([
            { "op": "renameScene", "id": scene, "name": "Basics" },
            { "op": "insertBlock", "parent": { "kind": "slide", "id": slide }, "index": 0, "block": {
                "id": ids[0], "type": "text", "position": { "x": 80, "y": 80 }, "size": { "width": 600, "height": 80 },
                "content": { "en": "<p>Know your exits</p>" }
            }},
            { "op": "insertSlide", "scene": scene, "index": 1, "slide": { "id": ids[1], "name": "Second", "type": "content" } }
        ]);
        let (err, text) = tool_call("course_edit", json!({ "path": path, "ops": ops }));
        assert!(!err, "{text}");
        assert!(text.contains("Scene \"Basics\"") && text.contains("\"Second\""), "{text}");

        let (err, text) = tool_call("course_get", json!({ "path": path, "id": ids[0] }));
        assert!(!err && text.contains("Know your exits"), "{text}");
    }

    #[test]
    fn a_failing_edit_saves_nothing() {
        let d = scratch("atomic");
        let path = d.join("c").to_str().unwrap().to_owned();
        tool_call("course_create", json!({ "path": path, "title": "T" }));
        let before = std::fs::read_to_string(Folder::at(&path).file).unwrap();
        let scene = Folder::at(&path).load().unwrap().scenes[0].id.to_string();
        let ops = json!([
            { "op": "renameScene", "id": scene, "name": "Changed" },
            { "op": "removeSlide", "id": Id::new().to_string() }
        ]);
        let (err, text) = tool_call("course_edit", json!({ "path": path, "ops": ops }));
        assert!(err && text.contains("not saved"), "{text}");
        assert_eq!(std::fs::read_to_string(Folder::at(&path).file).unwrap(), before);

        let (err, text) = tool_call("course_edit", json!({ "path": path, "ops": [{ "op": "flyToTheMoon" }] }));
        assert!(err && text.contains("guide"), "{text}");
    }

    #[test]
    fn the_guide_has_both_topics() {
        assert!(tool_call("guide", json!({ "topic": "authoring" })).1.contains("flow"));
        assert!(tool_call("guide", json!({ "topic": "edits" })).1.contains("insertSlide"));
        assert!(tool_call("guide", json!({ "topic": "x" })).0);
    }

    #[test]
    fn the_edit_guide_matches_the_real_operations() {
        // Every example in the guide must parse as an Op, so the guide can't drift.
        for line in EDITS.lines().map(str::trim).filter(|l| l.starts_with("{\"op\"")) {
            let id = Id::new().to_string();
            let filled = ["<id>", "<sceneId>", "<slideId>", "<blockId>", "<layerId>", "<containerId>"].iter().fold(line.to_owned(), |l, p| l.replace(p, &id));
            if filled.contains("...") {
                continue;
            }
            serde_json::from_str::<Op>(&filled).unwrap_or_else(|e| panic!("{line}: {e}"));
        }
    }
}
