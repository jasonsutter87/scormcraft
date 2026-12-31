//! The skin tools of `scormcraft mcp`: put a course inside artwork of its own,
//! from a skin that came with SCORMCraft, a `.scormcraftplayerskin` file, or a folder
//! an assistant wrote. All go through the checks of `scormcraft_theme_packs::skin`.
//! A picture of a skin is [`crate::picture`]'s.

use std::collections::BTreeMap;
use std::path::Path;

use scormcraft_core::schema::Course;
use scormcraft_core::Validate;
use scormcraft_theme_packs::font_registry;
use scormcraft_theme_packs::skin::{builtin, SkinPack, SkinPackage};
use serde_json::{json, Value};

use crate::authoring::{opt, s, tool, MAX_PACK_FILE};
use crate::folder;
use crate::target::Target;

const SKIN_JSON: &str = "skin.json";

pub fn tools() -> Vec<Value> {
    let skin = "A built-in skin's id (see skins_list), a .scormcraftplayerskin file, or a folder holding skin.json with media/ and fonts/ beside it (see guide topic \"skins\").";
    vec![
        tool("skins_list", "The player skins that come with SCORMCraft: artwork the course plays inside, with buttons of its own.", json!({}), &[]),
        tool(
            "skin_apply",
            "Put a course inside a player skin, or take its skin off with skin \"none\". Lists what is wrong with a skin that doesn't work, and what would be hard to use. Then look at it with skin_picture. To make a skin from a description, read guide topic \"skins\" first.",
            json!({
                "path": { "type": "string", "description": "A course folder, a course .json file, or app:<course id>." },
                "skin": { "type": "string", "description": format!("{skin} \"none\" removes the skin.") }
            }),
            &["path", "skin"],
        ),
        tool(
            "skin_check",
            "Check a player skin without a course, and with output pack it as a .scormcraftplayerskin file that File > Player opens.",
            json!({
                "skin": { "type": "string", "description": skin },
                "output": { "type": "string", "description": "The .scormcraftplayerskin file to write. Leave out to only check." },
                "overwrite": { "type": "boolean", "description": "Replace a skin file that is already there. Default false." }
            }),
            &["skin"],
        ),
    ]
}

/// Run a tool: `None` if there is no such tool.
pub fn call(name: &str, args: &Value) -> Option<Result<String, String>> {
    Some(match name {
        "skins_list" => Ok(builtin().iter().map(|p| format!("{}  \"{}\"  {}", p.pack.id, p.pack.skin.name, p.pack.description)).collect::<Vec<_>>().join("\n")),
        "skin_apply" => apply(args),
        "skin_check" => check(args),
        _ => return None,
    })
}

/// The skin `which` names, checked.
fn read(which: &str) -> Result<SkinPackage, String> {
    if let Some(p) = builtin().into_iter().find(|p| p.pack.id == which) {
        return Ok(p);
    }
    let path = Path::new(which);
    let package = if path.is_dir() {
        SkinPackage::from_files(folder_files(path)?)
    } else {
        let bytes = folder::read_capped(path, MAX_PACK_FILE).map_err(|e| format!("{which} is neither a built-in skin (see skins_list), a folder nor a skin file: {e}"))?;
        SkinPackage::from_zip(&bytes)
    };
    let package = package.map_err(|e| format!("{which} doesn't work as a skin:\n{}", e.issues().iter().map(|i| format!("  {i}")).collect::<Vec<_>>().join("\n")))?;
    for (file, bytes) in &package.files {
        if scormcraft_core::media::too_heavy(scormcraft_scorm::mime_for(file), bytes) {
            return Err(format!("{which}: {file} is too much to draw: it repeats its parts too many times, or can't be read"));
        }
    }
    Ok(package)
}

/// `skin.json` and the files it names, from inside `dir` only.
fn folder_files(dir: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let root = dir.canonicalize().map_err(|e| format!("{}: {e}", dir.display()))?;
    // Not a link to some other file: what is wrong in it is quoted.
    let listed = dir.join(SKIN_JSON).canonicalize().map_err(|e| format!("{}: {e}", dir.join(SKIN_JSON).display()))?;
    if !listed.starts_with(&root) {
        return Err(format!("{SKIN_JSON} is outside the skin's folder"));
    }
    let json = folder::read_capped(&listed, folder::MAX_COURSE_BYTES)?;
    let mut files = BTreeMap::from([(SKIN_JSON.to_owned(), json)]);
    let text = String::from_utf8_lossy(&files[SKIN_JSON]).into_owned();
    // What is wrong with it is said by the package's own checks.
    let Some(pack) = SkinPack::from_json(&text).ok().filter(|p| p.check().is_ok()) else { return Ok(files) };
    let mut left = MAX_PACK_FILE;
    for file in pack.files() {
        // One that isn't there is reported with the rest.
        let Ok(path) = dir.join(file).canonicalize() else { continue };
        if !path.starts_with(&root) {
            return Err(format!("{file} is outside the skin's folder"));
        }
        let bytes = folder::read_capped(&path, left)?;
        left -= bytes.len() as u64;
        files.insert(file.to_owned(), bytes);
    }
    Ok(files)
}

fn apply(args: &Value) -> Result<String, String> {
    let target = Target::at(s(args, "path")?)?;
    let mut c = target.load()?;
    let which = s(args, "skin")?;
    if which == "none" {
        let had = c.theme.player.as_mut().and_then(|p| p.skin.take()).ok_or("the course has no skin")?;
        target.save(&c)?;
        return Ok(format!("Took the skin \"{}\" off. The course has its usual player again.", had.name));
    }
    let package = read(which)?;
    let mut paths = BTreeMap::new();
    for (file, bytes) in &package.files {
        let name = format!("{}-{}", package.pack.id, file.rsplit('/').next().unwrap_or(file));
        paths.insert(file.clone(), target.add_media(&name, bytes)?);
    }
    wear(&mut c, &package.pack, &paths);
    target.save(&c)?;
    Ok(format!("The course plays inside the skin \"{}\" now. See it with skin_picture.\n\n{}", package.pack.skin.name, advice(&c)))
}

/// Give the course the skin, its files at `paths`, and the fonts it lacks.
fn wear(c: &mut Course, pack: &SkinPack, paths: &BTreeMap<String, String>) {
    c.theme.player.get_or_insert_with(Default::default).skin = Some(Box::new(pack.skin.with_files(paths)));
    let mut fonts = pack.fonts.clone();
    fonts.retain(|f| c.fonts.values().all(|have| !have.family.eq_ignore_ascii_case(&f.family)));
    for f in &mut fonts {
        f.url = f.url.take().map(|u| paths.get(&u).cloned().unwrap_or(u));
    }
    c.fonts.extend(font_registry(&fonts));
}

/// What would make the course's skin hard to use.
fn advice(c: &Course) -> String {
    let Some(skin) = c.theme.player.as_ref().and_then(|p| p.skin.as_deref()) else { return String::new() };
    let mut out: Vec<String> = scormcraft_a11y::check_skin(c).into_iter().map(|f| f.message).collect();
    let k = skin.least_scale();
    out.push(format!("It is used where the window has room for {:.0} by {:.0} px; in less, and on phones, learners get the usual player.", (skin.width * k).ceil(), (skin.height * k).ceil()));
    let (screen, stage) = (skin.screen.width / skin.screen.height, f64::from(c.stage_size.width) / f64::from(c.stage_size.height));
    if (screen / stage - 1.0).abs() > 0.02 {
        out.push(format!("The screen isn't the slides' shape ({} by {}), so there are bars beside the slide.", c.stage_size.width, c.stage_size.height));
    }
    if skin.filter.is_some() {
        out.push("Its filter changes how the slides look: a11y_check says where text is too small or too faint to read through it.".into());
    }
    out.iter().map(|x| format!("- {x}")).collect::<Vec<_>>().join("\n")
}

fn check(args: &Value) -> Result<String, String> {
    let which = s(args, "skin")?;
    let package = read(which)?;
    // The accessibility check is a course's, so it is given an empty one.
    let mut c = folder::blank("Skin", "en")?;
    wear(&mut c, &package.pack, &BTreeMap::new());
    let p = &package.pack;
    let mut said = format!("\"{}\" ({} {}) works: {} hot zones, {} displays, {} files.\n\n{}", p.skin.name, p.id, p.version, p.skin.zones.len(), p.skin.displays.len(), package.files.len(), advice(&c));
    if let Some(out) = opt(args, "output") {
        let path = Path::new(out);
        folder::check_output(path, folder::Output::Skin, args.get("overwrite").and_then(Value::as_bool).unwrap_or(false))?;
        folder::write_new(path, &package.to_zip())?;
        said.push_str(&format!("\n\nWrote {out}. In SCORMCraft, open it on File > Player."));
    }
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("scormcraft-skin-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn run(name: &str, args: Value) -> Result<String, String> {
        call(name, &args).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn a_skin_folder_reads_nothing_outside_itself() {
        let d = std::env::temp_dir().join(format!("scormcraft-skin-{}", scormcraft_core::Id::new()));
        std::fs::create_dir_all(d.join("skin")).unwrap();
        std::fs::write(d.join("secret.json"), "{\"secret\":1}").unwrap();
        std::os::unix::fs::symlink(d.join("secret.json"), d.join("skin").join(SKIN_JSON)).unwrap();
        let e = folder_files(&d.join("skin")).unwrap_err();
        assert!(e.contains("outside the skin's folder") && !e.contains("secret"), "{e}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_folder_becomes_a_course_s_skin_and_a_file() {
        let dir = scratch("made");
        let course = dir.join("course");
        folder::create(&folder::Folder::at(course.to_str().unwrap()), "Radio course", "en", false).unwrap();
        let skin = dir.join("radio");
        std::fs::create_dir_all(skin.join("media")).unwrap();
        let write = |art: &str| {
            let doc = json!({ "scormcraftPlayerSkin": 1, "id": "radio", "version": "1.0.0", "skin": {
                "name": "Radio", "art": art, "width": 1600.0, "height": 1000.0,
                "screen": { "x": 200.0, "y": 60.0, "width": 1200.0, "height": 675.0 },
                "zones": [{ "action": "next", "rect": { "x": 1200.0, "y": 840.0, "width": 30.0, "height": 30.0 } }]
            } });
            std::fs::write(skin.join("skin.json"), doc.to_string()).unwrap();
        };
        let args = json!({ "path": course, "skin": skin });
        write("media/art.svg");
        assert!(run("skin_apply", args.clone()).unwrap_err().contains("media/art.svg"), "it isn't there yet");
        std::fs::write(skin.join("media/art.svg"), "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1600 1000'><rect width='1600' height='1000'/></svg>").unwrap();
        let said = run("skin_apply", args.clone()).unwrap();
        assert!(said.contains("Radio") && said.contains("hot zone is only 12 px"), "the small button is noted: {said}");
        let saved = Target::at(course.to_str().unwrap()).unwrap().load().unwrap();
        let worn = saved.theme.player.unwrap().skin.unwrap();
        assert!(course.join(worn.art.as_str()).is_file() && worn.art.as_str().starts_with("media/radio-art"));

        // Packed, and read back.
        let out = dir.join("radio.scormcraftplayerskin");
        run("skin_check", json!({ "skin": skin, "output": out })).unwrap();
        assert!(run("skin_check", json!({ "skin": out })).unwrap().contains("1 hot zones"));
        assert!(run("skin_check", json!({ "skin": skin, "output": out })).is_err(), "it is there already");
        run("skin_check", json!({ "skin": skin, "output": out, "overwrite": true })).unwrap();
        std::fs::write(dir.join("mine.scormcraftplayerskin"), "something else").unwrap();
        assert!(run("skin_check", json!({ "skin": skin, "output": dir.join("mine.scormcraftplayerskin"), "overwrite": true })).is_err());
        assert!(run("skin_check", json!({ "skin": skin, "output": dir.join("skin.txt") })).is_err());

        // Off again, once.
        run("skin_apply", json!({ "path": course, "skin": "none" })).unwrap();
        assert!(run("skin_apply", json!({ "path": course, "skin": "none" })).is_err());
        // One that came with SCORMCraft.
        assert!(run("skins_list", json!({})).unwrap().contains("pocket"));
        run("skin_apply", json!({ "path": course, "skin": "pocket" })).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_skin_s_folder_can_t_reach_outside_itself() {
        let dir = scratch("link");
        let pocket = builtin().remove(0);
        std::fs::create_dir_all(dir.join("skin/media")).unwrap();
        std::fs::write(dir.join("skin/skin.json"), pocket.pack.to_json()).unwrap();
        for (file, bytes) in &pocket.files {
            std::fs::write(dir.join("skin").join(file), bytes).unwrap();
        }
        let which = dir.join("skin");
        assert!(read(which.to_str().unwrap()).is_ok());
        std::fs::rename(which.join("media/shell.svg"), dir.join("private.svg")).unwrap();
        std::os::unix::fs::symlink(dir.join("private.svg"), which.join("media/shell.svg")).unwrap();
        assert!(read(which.to_str().unwrap()).unwrap_err().contains("outside"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
