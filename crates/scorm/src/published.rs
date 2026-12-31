//! Slides out of a package published from Articulate Storyline.
//!
//! Storyline's player draws the slides from data files, one for each slide
//! (`html5/data/js/<slide>.js`) with one for the course (`data.js`) and one
//! with the drawings (`paths.js`). Each is a script that hands over JSON in a
//! string; it is read here, never run. The format isn't documented: anything
//! unknown is left out and counted, and a package that can't be read at all
//! goes to `preserve::storyline_output`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;

use scormcraft_core::deadline;
use scormcraft_core::limits::{MAX_BLOCK_BLOB, MAX_BLOCK_CONTENT, MAX_SLIDE_WEIGHT};
use scormcraft_core::Id;
use serde_json::{json, Map, Value};

use crate::archive::Package;
use crate::build::{self, Built, Ctx, Kind};
use crate::manifest::Manifest;
use crate::model::{self, Draft};

/// The course's own file, wherever the package keeps it.
const DATA: &str = "html5/data/js/data.js";
/// Groups inside groups, and actions that run other actions.
const MAX_DEPTH: usize = 12;
/// Objects on one slide or layer, layers and triggers on one slide.
const MAX_OBJECTS: usize = 200;
const MAX_LAYERS: usize = 50;
/// Objects in one course, over all its slides and layers. Each takes memory
/// long before the course is checked as a whole.
const MAX_COURSE_OBJECTS: usize = 20_000;
/// Bytes of one file of data: reading it takes some twenty times as much.
const MAX_DATA: usize = 16 * 1024 * 1024;
/// Bytes of all slides' files that are read.
const MAX_READ: usize = 128 * 1024 * 1024;
const MAX_TRIGGERS: usize = 200;
const MAX_DRAWING: usize = 200_000;
/// Actions read in one course: a group of actions can run itself.
const MAX_ACTIONS: usize = 200_000;
/// Text and drawings written out for one course: many objects can share one
/// drawing, so a small package could ask for any amount.
const MAX_WRITTEN: usize = 32 * 1024 * 1024;
/// Pieces of one text that can each have a look of their own.
const MAX_RUNS: usize = 1_000;

pub(crate) struct Published {
    root: String,
    data: Value,
    drawings: Value,
}

/// The slides' data, if this package has them in a form that can be read.
pub(crate) fn detect(pkg: &Package) -> Option<Published> {
    let path = pkg.paths().filter(|p| *p == DATA || p.ends_with(&format!("/{DATA}"))).min_by_key(|p| p.len())?.to_owned();
    let root = path[..path.len() - DATA.len()].to_owned();
    let data = provided(pkg.get(&path)?)?;
    data["scenes"].as_array()?;
    let drawings = pkg.get(&format!("{root}html5/data/js/paths.js")).and_then(provided).unwrap_or(Value::Null);
    Some(Published { root, data, drawings })
}

/// The JSON in `window.globalProvideData('slide', '…')`.
fn provided(file: &[u8]) -> Option<Value> {
    if file.len() > MAX_DATA {
        return None;
    }
    let text = crate::xml::decode(file);
    let call = &text[text.find("globalProvideData")?..];
    let rest = &call[call.find(',')? + 1..];
    let open = rest.find(['\'', '"'])?;
    let close = rest.rfind(rest[open..].chars().next()?)?;
    serde_json::from_str(&unescaped(rest.get(open + 1..close)?)).ok()
}

/// What a JavaScript string literal says.
fn unescaped(literal: &str) -> String {
    let mut out = String::with_capacity(literal.len());
    let mut chars = literal.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.clone().next() {
            // The same in JSON, which is read next and knows pairs of them.
            Some('u') => out.push('\\'),
            Some('x') => {
                chars.next();
                let code = u32::from_str_radix(&chars.by_ref().take(2).collect::<String>(), 16).ok().and_then(char::from_u32);
                out.push(code.unwrap_or('\u{fffd}'));
            }
            next => {
                chars.next();
                match next {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('\n') | None => {}
                    Some(c) => out.push(c),
                }
            }
        }
    }
    out
}

pub(crate) fn build(pkg: &Package, from: &Published, manifest: Option<&Manifest>) -> Option<Built> {
    let none = Manifest::empty();
    let manifest = manifest.unwrap_or(&none);
    let mut cx = Ctx::new(pkg, manifest);
    let mut course = Course::read(from);
    let mut scenes = Vec::new();
    let mut total = 0;
    for (n, scene) in arr(&from.data, "scenes").iter().filter(|s| s["isMessageScene"] != true).enumerate() {
        let mut slides = Vec::new();
        for listed in arr(scene, "slides") {
            deadline::check();
            if total >= build::MAX_IMPORT_SLIDES {
                course.count("slides past the most a course can have");
                continue;
            }
            total += 1;
            slides.push(course.slide(&mut cx, listed));
        }
        if scenes.len() < build::MAX_SCENES {
            let name = plain(s(scene, "title"));
            let name = if name.is_empty() { format!("Scene {}", n + 1) } else { name };
            build::push_scene(&mut cx.notes, &mut scenes, &name, slides);
        }
    }
    if scenes.is_empty() {
        return None;
    }
    cx.notes.push("This course was published from Articulate Storyline, and was rebuilt from what its player draws: slides, text, pictures, shapes, layers, triggers and questions. If you still have the .story file, import that: it keeps more.");
    if scenes.iter().any(|s| holds_private(s, 0)) {
        cx.notes.push("Some letters were stored as signs of Storyline's own and show as empty boxes: look for them in the texts.");
    }
    for (what, n) in std::mem::take(&mut course.left_out) {
        cx.notes.push(format!("Not brought over from the published course: {what} (x{n})."));
    }
    let scoring = &from.data["scoring"];
    let title = [manifest.title.as_deref().unwrap_or_default(), s(scoring, "lmstext")].into_iter().map(plain).find(|t| !t.is_empty()).unwrap_or_default();
    let mut made = model::course(Draft {
        title,
        description: manifest.description.clone(),
        locale: cx.locale.clone(),
        scenes,
        pools: Vec::new(),
        pass_percent: scoring["passPercent"].as_f64().filter(|_| course.has_quiz).or(manifest.mastery),
        has_quiz: course.has_quiz,
    });
    made["stageSize"] = json!({ "width": course.stage.0 as u32, "height": course.stage.1 as u32 });
    made["variables"] = course.variables();
    Some(Built { course: made, assets: cx.assets.into_assets(), notes: cx.notes })
}

/// One variable of the author's.
struct Variable {
    id: Id,
    kind: &'static str,
    value: Value,
    used: bool,
}

struct Course<'a> {
    from: &'a Published,
    assets: HashMap<u64, &'a str>,
    slides: HashMap<&'a str, Id>,
    vars: BTreeMap<&'a str, Variable>,
    stage: (f64, f64),
    left_out: BTreeMap<&'static str, usize>,
    has_quiz: bool,
    /// The quiz score as variables, those that something uses.
    scores: BTreeMap<&'static str, Id>,
    actions_read: usize,
    objects_made: usize,
    /// The rest of the slides stay empty.
    stopped: bool,
    read: usize,
    written: usize,
    /// Slides' files already read: each is one slide's.
    files: HashSet<String>,
    /// Drawings too long for a block, by what is drawn and its size.
    pictures: HashMap<(String, u64, u64, u64), String>,
    /// What the present slide holds so far, as the course format weighs it.
    weight: u64,
}

/// What the actions on one slide can refer to.
struct Scope<'a> {
    /// Objects brought over: the package's id and ours.
    objects: HashMap<&'a str, Id>,
    layers: HashMap<&'a str, Id>,
    groups: &'a Value,
    /// Layers something shows.
    shown: HashSet<&'a str>,
}

impl<'a> Course<'a> {
    fn read(from: &'a Published) -> Self {
        let data = &from.data;
        let listed = || arr(data, "scenes").iter().filter(|s| s["isMessageScene"] != true).flat_map(|s| arr(s, "slides"));
        let size = |k: &str, least: f64, most: f64| listed().find_map(|s| s[k].as_f64()).unwrap_or(0.0).clamp(least, most);
        let vars = arr(data, "variables").iter().filter_map(|v| {
            let name = s(v, "name");
            // Storyline's own begin with a sign, or end in the project's id.
            let own = name.is_empty() || name.starts_with(['_', '#', '$']) || ["LastSlideViewed_", "PrevSlide_", "CurrentSlideID"].iter().any(|p| name.starts_with(p));
            let kind = match s(v, "type") {
                "boolean" => "boolean",
                "number" => "number",
                "string" => "string",
                _ => return None,
            };
            (!own && name.chars().count() <= 100).then(|| (name, Variable { id: Id::new(), kind, value: scalar(kind, &v["value"]), used: false }))
        });
        Course {
            from,
            assets: arr(data, "assetLib").iter().filter_map(|a| Some((a["id"].as_u64()?, a["url"].as_str()?))).collect(),
            slides: listed().map(|v| (s(v, "id"), Id::new())).collect(),
            vars: vars.take(500).collect(),
            stage: (size("width", 320.0, 7680.0), size("height", 240.0, 4320.0)),
            left_out: BTreeMap::new(),
            has_quiz: false,
            scores: BTreeMap::new(),
            actions_read: 0,
            objects_made: 0,
            stopped: false,
            read: 0,
            written: 0,
            files: HashSet::new(),
            pictures: HashMap::new(),
            weight: 0,
        }
    }

    fn is_full(&self) -> bool {
        self.written > MAX_WRITTEN || self.objects_made >= MAX_COURSE_OBJECTS
    }

    fn count(&mut self, what: &'static str) {
        *self.left_out.entry(what).or_default() += 1;
    }

    fn variables(&self) -> Value {
        let own = self.vars.iter().filter(|(_, v)| v.used).map(|(name, v)| json!({ "id": v.id, "name": name, "type": v.kind, "defaultValue": v.value }));
        own.chain(self.scores.iter().map(|(name, id)| json!({ "id": id, "name": name, "type": "number", "defaultValue": 0, "system": true }))).collect()
    }

    /// What `_player.Name` or a quiz's `_player.quiz.$Score` is here: its name
    /// and id. It is used from now on.
    fn named(&mut self, path: &str) -> Option<(String, Id)> {
        if let Some((_, score)) = path.rsplit_once(".$") {
            let name = match score {
                "Score" => "Quiz.ScorePoints",
                "PercentScore" => "Quiz.ScorePercent",
                "MaxScore" => "Quiz.MaxPoints",
                "PassScore" => "Quiz.PassPoints",
                "PassPercent" => "Quiz.PassPercent",
                _ => return None,
            };
            return Some((name.into(), self.scores.entry(name).or_default().clone()));
        }
        let name = own_variable(path)?;
        let v = self.vars.get_mut(name)?;
        v.used = true;
        Some((name.into(), v.id.clone()))
    }

    /// `%_player.Name%` in a text as `%Name%`; `^%^` is a percent sign.
    fn variables_in(&mut self, text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = rest.find("%_player.") {
            let (before, from) = rest.split_at(at);
            out.push_str(before);
            let Some(end) = from[1..].find('%') else {
                rest = from;
                break;
            };
            match self.named(&from[1..=end]) {
                Some((name, _)) => {
                    let _ = write!(out, "%{name}%");
                }
                None => out.push_str(&from[..end + 2]),
            }
            rest = &from[end + 2..];
        }
        out.push_str(rest);
        out.replace("^%^", "%")
    }

    fn file(&self, cx: &mut Ctx, id: &Value) -> Option<String> {
        let url = self.assets.get(&id.as_u64()?)?;
        cx.assets.intern(cx.pkg, &format!("{}{url}", self.from.root))
    }

    fn slide(&mut self, cx: &mut Ctx, listed: &'a Value) -> Value {
        // A question's slide is called by the whole question: its first line will do.
        let name = s(listed, "title").lines().map(plain).find(|l| !l.is_empty()).unwrap_or_else(|| "Slide".into());
        let id = self.slides.get(s(listed, "id")).cloned().unwrap_or_default();
        let mut out = model::content_slide(&name, &[], None);
        out["id"] = json!(id);
        if self.is_full() || self.read > MAX_READ {
            if !self.stopped {
                self.stopped = true;
                cx.notes.push(format!("This course is larger than an import takes. From the slide “{name}” on, slides are empty, their questions too: publish it in parts, or import the .story file."));
            }
            self.count("what is on the slides after the most an import takes");
            return out;
        }
        deadline::check_now();
        // The slide's own file; a small one can be in the course's.
        let file = format!("{}{}", self.from.root, s(listed, "html5url"));
        let own = cx.pkg.get(&file).filter(|_| self.files.insert(file.clone())).and_then(|f| {
            self.read += f.len();
            provided(f)
        });
        if own.is_none() && arr(listed, "slideLayers").iter().all(|l| arr(l, "objects").is_empty()) {
            self.count("slides whose data is missing or can't be read");
            return out;
        }
        let slide = own.as_ref().unwrap_or(listed);
        // Everything below borrows from this slide only.
        self.fill(cx, slide, listed, &mut out);
        out
    }

    fn fill(&mut self, cx: &mut Ctx, slide: &Value, listed: &Value, out: &mut Value) {
        self.weight = 0;
        let layers = arr(slide, "slideLayers");
        let mut scope = Scope { objects: HashMap::new(), layers: HashMap::new(), groups: &slide["actionGroups"], shown: HashSet::new() };
        for l in layers.iter().filter(|l| l["isBaseLayer"] != true).take(MAX_LAYERS) {
            scope.layers.insert(s(l, "id"), Id::with_prefix("layer"));
        }
        if let Some((color, stack)) = background(&slide["background"]) {
            out["background"] = json!({ "color": color });
            if let Some(fill) = stack {
                out["backgroundStack"] = json!({ "layers": [{ "kind": "gradient", "fill": fill }] });
            }
        }
        if s(slide, "transition") != "appear" && !s(slide, "transition").is_empty() {
            out["transition"] = json!({ "type": "fade", "duration": slide["transDuration"].as_f64().unwrap_or(500.0).clamp(100.0, 3000.0) });
        }

        let question = self.question(cx, slide, listed, &mut scope);
        let asked: HashSet<&str> = question.as_ref().map(|q| q.choices.iter().copied().collect()).unwrap_or_default();

        // Objects first, all of them, so that triggers can name them.
        let mut made: Vec<(&Value, Vec<Value>, Vec<Drawn>)> = Vec::new();
        for l in layers {
            let mut drawn = Vec::new();
            self.objects(cx, arr(l, "objects"), (0.0, 0.0), 0, &asked, &shown_at(l), &mut drawn);
            if drawn.len() > MAX_OBJECTS {
                drawn.truncate(MAX_OBJECTS);
                self.count("objects past the most a slide can have");
            }
            for d in &drawn {
                scope.objects.insert(s(d.from, "id"), d.id.clone());
            }
            made.push((l, drawn.iter().map(|d| d.block.clone()).collect(), drawn));
        }

        let mut triggers = Vec::new();
        self.events(slide, None, &mut scope, &mut triggers, &json!({ "type": "slideStart" }));
        for (l, _, drawn) in &made {
            let layer = scope.layers.get(s(l, "id")).cloned();
            if let Some(id) = &layer {
                self.events(l, layer.as_ref(), &mut scope, &mut triggers, &json!({ "type": "layerStart", "layerId": id }));
            }
            for d in drawn {
                self.events(d.from, layer.as_ref(), &mut scope, &mut triggers, &Value::Null);
            }
        }
        if triggers.len() > MAX_TRIGGERS {
            triggers.truncate(MAX_TRIGGERS);
            self.count("triggers past the most a slide can have");
        }

        let mut others = Vec::new();
        // What stays behind with its layer.
        let mut gone: HashSet<String> = HashSet::new();
        for (l, blocks, drawn) in made {
            let timeline = timeline(l, &drawn);
            if l["isBaseLayer"] == true {
                out["blocks"] = json!(blocks);
                out["timeline"] = timeline;
                if let Some(src) = arr(l, "audiolib").iter().find_map(|a| self.file(cx, &a["assetId"])) {
                    out["audio"] = json!({ "src": { cx.locale.as_str(): src } });
                }
                continue;
            }
            // Review layers and the like, which nothing shows, stay behind.
            let key = s(l, "id");
            let Some(id) = scope.layers.get(key).filter(|_| scope.shown.contains(key)) else {
                gone.extend(scope.layers.get(key).map(Id::to_string));
                gone.extend(drawn.iter().map(|d| d.id.to_string()));
                continue;
            };
            let called = question.as_ref().and_then(|q| q.layer_name(key)).map(str::to_owned);
            let first = drawn.iter().find_map(|d| (!d.words.is_empty()).then(|| model::clip(&d.words, 40)));
            let name = called.or(first).unwrap_or_else(|| format!("Layer {}", others.len() + 1));
            others.push(json!({
                "id": id, "name": name, "blocks": blocks, "timeline": timeline,
                "hideOtherLayers": true, "preventBaseInteraction": l["modal"] == true, "pauseBaseTimeline": l["pauseParent"] == true,
            }));
        }
        triggers.retain(|t| !names(t, &gone));
        out["layers"] = json!(others);
        out["triggers"] = json!(triggers);
        if let Some(q) = question {
            out["type"] = "quiz".into();
            out["question"] = q.json;
            self.has_quiz = true;
        }
        if out["timeline"].is_null() {
            out.as_object_mut().map(|o| o.remove("timeline"));
        }
        for l in out["layers"].as_array_mut().into_iter().flatten() {
            if l["timeline"].is_null() {
                l.as_object_mut().map(|o| o.remove("timeline"));
            }
        }
    }
}

/// An object brought over.
struct Drawn<'a> {
    from: &'a Value,
    id: Id,
    block: Value,
    words: String,
}

impl<'a> Course<'a> {
    #[allow(clippy::too_many_arguments)] // one walk; a struct would only rename them
    fn objects<'s>(&mut self, cx: &mut Ctx, objects: &'s [Value], at: (f64, f64), depth: usize, asked: &HashSet<&str>, shown: &HashMap<&str, f64>, out: &mut Vec<Drawn<'s>>) {
        for o in objects {
            // Each can have a large drawing.
            deadline::check_now();
            let id = s(o, "id");
            if asked.contains(id) || out.len() > MAX_OBJECTS {
                continue;
            }
            let here = (at.0 + n(o, "xPos"), at.1 + n(o, "yPos"));
            let inside = arr(o, "objects");
            if !inside.is_empty() {
                if depth < MAX_DEPTH {
                    self.objects(cx, inside, here, depth + 1, asked, shown, out);
                }
                continue;
            }
            // What the timeline never shows is there for reviewing a quiz.
            if !shown.is_empty() && !shown.contains_key(id) && depth == 0 {
                continue;
            }
            if self.is_full() {
                self.count("objects past the most an import takes");
                continue;
            }
            match self.object(cx, o, here) {
                Some(d) => {
                    self.objects_made += 1;
                    out.push(d);
                }
                None => {
                    let nothing = s(o, "kind") == "vectorshape";
                    if !nothing {
                        self.count("objects of a kind that can't be read");
                    }
                }
            }
        }
    }

    fn object<'s>(&mut self, cx: &mut Ctx, o: &'s Value, at: (f64, f64)) -> Option<Drawn<'s>> {
        let (w, h) = (n(o, "width"), n(o, "height"));
        if !(w >= 1.0 && h >= 1.0 && w < 50_000.0 && h < 50_000.0) {
            return None;
        }
        let id = Id::with_prefix("sl");
        let vector = &o["data"]["vectorData"];
        let alt = s(vector, "altText").trim();
        let base = |id: &Id, kind: &str, x: f64, y: f64| json!({ "id": id, "type": kind, "position": { "x": round(x), "y": round(y) }, "size": { "width": round(w), "height": round(h) } });
        let mut words = String::new();
        let mut block = if let Some(src) = arr(o, "imagelib").iter().find_map(|i| self.file(cx, &i["assetId"])) {
            let mut b = base(&id, "image", at.0, at.1);
            b["src"] = src.into();
            // A file's name says nothing to a learner.
            let named = alt.rsplit_once('.').is_some_and(|(_, e)| e.len() <= 4 && e.chars().all(|c| c.is_ascii_alphanumeric()));
            b["alt"] = json!({ cx.locale.as_str(): if named { "" } else { alt } });
            b["fit"] = "fill".into();
            b
        } else if let Some((kind, src)) = self.media(cx, o) {
            let mut b = base(&id, kind, at.0, at.1);
            b["src"] = src.into();
            b
        } else if s(o, "kind") == "vectorshape" {
            let drawing = self.drawing(&vector["pr"]);
            let face = drawing.map(|d| face(d, w, h)).unwrap_or(Face::Nothing);
            let text = arr(o, "textLib").first().and_then(|t| self.words(t, alt, w, h));
            let holds = text.as_ref().map_or(0, |t| t.html.len() + t.plain.len()) + if let Face::Drawn(m) = &face { m.len() } else { 0 };
            self.written += holds;
            let face = match face {
                Face::Drawn(m) if m.len() > MAX_BLOCK_BLOB => {
                    let pr = &vector["pr"];
                    let key = (s(pr, "l").to_owned(), pr["i"].as_u64().unwrap_or(0), w.to_bits(), h.to_bits());
                    let picture = self.pictures.entry(key).or_insert_with(|| cx.assets.add("drawing.svg", m.into_bytes()));
                    Face::Picture(picture.clone())
                }
                face => {
                    // Well under the most a slide may weigh: its words and tags
                    // count for more than their letters.
                    self.weight += holds as u64 * 4;
                    if self.weight > MAX_SLIDE_WEIGHT / 2 {
                        self.count("objects past the most a slide can hold");
                        return None;
                    }
                    face
                }
            };
            let clicks = arr(o, "events").iter().any(|e| matches!(s(e, "kind"), "onrelease" | "onrollover"));
            words = text.as_ref().map(|t| t.plain.clone()).unwrap_or_default();
            let body = |b: &mut Value, t: Words| {
                b["content"] = json!({ cx.locale.as_str(): t.html });
                b["style"] = t.style;
            };
            match (face, text) {
                (Face::Nothing, None) if !clicks => return None,
                // Something to click with nothing to see.
                (Face::Nothing, None) => {
                    let mut b = base(&id, "shape", at.0, at.1);
                    b["shape"] = "rectangle".into();
                    b["fill"] = "transparent".into();
                    b
                }
                (Face::Nothing, Some(t)) => {
                    let mut b = base(&id, "text", at.0, at.1);
                    body(&mut b, t);
                    b
                }
                (Face::Box(look), t) => {
                    let mut b = base(&id, if t.is_some() { "text" } else { "shape" }, at.0, at.1);
                    match t {
                        Some(t) => body(&mut b, t),
                        None => {
                            b["shape"] = "rectangle".into();
                            b["fill"] = "transparent".into();
                        }
                    }
                    for (k, v) in look {
                        b[k] = v;
                    }
                    b
                }
                (face @ (Face::Drawn(_) | Face::Picture(_)), t) => {
                    let mut shape = base(&id, "svg", at.0, at.1);
                    match face {
                        Face::Drawn(markup) => {
                            shape["src"] = "".into();
                            shape["markup"] = markup.into();
                        }
                        Face::Picture(src) => {
                            shape["type"] = "image".into();
                            shape["src"] = src.into();
                            shape["alt"] = json!({ cx.locale.as_str(): "" });
                            shape["fit"] = "fill".into();
                        }
                        _ => {}
                    }
                    match t {
                        None => shape,
                        Some(t) => {
                            shape["id"] = json!(Id::with_prefix("svg"));
                            shape["position"] = json!({ "x": 0, "y": 0 });
                            let mut over = base(&Id::with_prefix("text"), "text", 0.0, 0.0);
                            over["layerOrder"] = 1.into();
                            body(&mut over, t);
                            let mut b = base(&id, "group", at.0, at.1);
                            b["children"] = json!([shape, over]);
                            b
                        }
                    }
                }
            }
        } else {
            return None;
        };
        block["rotation"] = round(n(o, "rotation").rem_euclid(360.0)).into();
        block["opacity"] = round((o["alpha"].as_f64().unwrap_or(100.0) / 100.0).clamp(0.0, 1.0)).into();
        block["layerOrder"] = o["depth"].as_u64().unwrap_or(0).min(9_999).into();
        let label = [words.as_str(), alt, s(o, "accType")].into_iter().find(|t| !t.is_empty()).unwrap_or("Object");
        block["name"] = model::clip(&label.replace('\n', " "), 60).into();
        Some(Drawn { from: o, id, block, words })
    }

    /// A video or sound the object plays, however deep its data names it.
    fn media(&self, cx: &mut Ctx, o: &Value) -> Option<(&'static str, String)> {
        if s(o, "kind") == "vectorshape" {
            return None;
        }
        fn asset(v: &Value, depth: usize, out: &mut Vec<u64>) {
            match v {
                Value::Object(m) if depth < MAX_DEPTH => {
                    out.extend(m.get("assetId").and_then(Value::as_u64));
                    m.iter().filter(|(k, _)| *k != "events").for_each(|(_, v)| asset(v, depth + 1, out));
                }
                Value::Array(a) if depth < MAX_DEPTH => a.iter().for_each(|v| asset(v, depth + 1, out)),
                _ => {}
            }
        }
        let mut ids = Vec::new();
        asset(o, 0, &mut ids);
        ids.into_iter().find_map(|id| {
            let kind = match build::classify_path(self.assets.get(&id)?) {
                Kind::Video => "video",
                Kind::Audio => "audio",
                _ => return None,
            };
            Some((kind, self.file(cx, &json!(id))?))
        })
    }

    fn drawing(&self, at: &Value) -> Option<&'a Value> {
        let lib = self.from.drawings.get(at["l"].as_str()?)?;
        lib.get(format!("commandset-{}", at["i"].as_u64()?))
    }
}

// ---------------------------------------------------------------------------
// Drawings
// ---------------------------------------------------------------------------

enum Face {
    Nothing,
    /// A plain rectangle: the block's own fill and border.
    Box(Vec<(&'static str, Value)>),
    /// Anything else, as SVG.
    Drawn(String),
    /// The same, kept as a file.
    Picture(String),
}

fn face(drawing: &Value, w: f64, h: f64) -> Face {
    let mut paths = Vec::new();
    collect(drawing, "path", 0, &mut paths);
    paths.retain(|p| painted(p, "fill") || painted(p, "stroke"));
    match paths.as_slice() {
        [] => return Face::Nothing,
        [p] if is_box(s(p, "d"), w, h) => {
            let mut look = Vec::new();
            match s(p, "fill") {
                "" | "none" => {}
                f if f.starts_with("url(") => match gradient(drawing, f) {
                    Some(g) => look.push(("background", g)),
                    None => return drawn(drawing, w, h),
                },
                f => match color(f, p["fill-opacity"].as_f64()) {
                    Some(c) => look.push(("fill", c.into())),
                    None => return Face::Nothing,
                },
            }
            if painted(p, "stroke") {
                if let Some(c) = color(s(p, "stroke"), p["stroke-opacity"].as_f64()) {
                    look.push(("border", json!({ "width": num(&p["stroke-width"]).unwrap_or(1.0).clamp(0.0, 100.0), "color": c, "style": "solid" })));
                }
            }
            return Face::Box(look);
        }
        _ => {}
    }
    drawn(drawing, w, h)
}

fn painted(p: &Value, what: &str) -> bool {
    let c = s(p, what);
    !c.is_empty() && c != "none" && p.get(format!("{what}-opacity")).and_then(Value::as_f64) != Some(0.0)
}

fn collect<'v>(node: &'v Value, kind: &str, depth: usize, out: &mut Vec<&'v Value>) {
    if s(node, "nodeType") == kind {
        out.push(node);
    }
    if depth < MAX_DEPTH {
        arr(node, "children").iter().for_each(|c| collect(c, kind, depth + 1, out));
    }
}

/// Whether a path is a rectangle of about the object's size, with sharp corners.
fn is_box(d: &str, w: f64, h: f64) -> bool {
    if d.len() > 1_000 {
        return false;
    }
    let numbers: Vec<f64> = d.split(|c: char| c.is_ascii_alphabetic() || c == ',' || c.is_whitespace()).filter_map(|t| t.parse().ok()).collect();
    if d.contains(|c: char| c.is_ascii_alphabetic() && !matches!(c, 'M' | 'L' | 'z' | 'Z')) || !matches!(numbers.len(), 8 | 10) {
        return false;
    }
    let near = |a: f64, b: f64| (a - b).abs() <= 2.0;
    numbers.chunks(2).all(|p| (near(p[0], 0.0) || near(p[0], w)) && (near(p[1], 0.0) || near(p[1], h)))
        && numbers.chunks(2).any(|p| near(p[0], w) && near(p[1], h))
        && numbers.chunks(2).any(|p| near(p[0], 0.0) && near(p[1], 0.0))
}

fn gradient(drawing: &Value, url: &str) -> Option<Value> {
    let id = url.strip_prefix("url(#")?.strip_suffix(')')?;
    let mut all = Vec::new();
    collect(drawing, "linearGradient", 0, &mut all);
    let g = all.into_iter().find(|g| s(g, "id") == id)?;
    let turn: f64 = arr(g, "gradientTransform").iter().filter(|t| s(t, "type") == "rotate").filter_map(|t| t["args"][0].as_f64()).sum();
    let stops: Vec<Value> = arr(g, "children")
        .iter()
        .filter_map(|st| Some(json!({ "color": color(s(st, "stop-color"), st["stop-opacity"].as_f64())?, "offset": round((s(st, "offset").trim_end_matches('%').parse::<f64>().ok().filter(|o| o.is_finite())? / 100.0).clamp(0.0, 1.0)) })))
        .collect();
    (stops.len() >= 2).then(|| json!({ "kind": "linear-gradient", "angle": (turn + 90.0).rem_euclid(360.0), "stops": stops }))
}

fn drawn(drawing: &Value, w: f64, h: f64) -> Face {
    let mut paths = Vec::new();
    collect(drawing, "path", 0, &mut paths);
    // Before any of it is copied: the same drawing can be asked for again and again.
    if paths.iter().map(|p| s(p, "d").len()).sum::<usize>() > MAX_DRAWING {
        return Face::Nothing;
    }
    let mut inside = String::new();
    markup(drawing, 0, &mut inside);
    if inside.is_empty() || inside.len() > MAX_DRAWING {
        return Face::Nothing;
    }
    Face::Drawn(format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\" overflow=\"visible\">{inside}</svg>"))
}

/// Shapes and gradients only: text is read apart, pictures are objects of
/// their own, and shadows (filters) are left out.
fn markup(node: &Value, depth: usize, out: &mut String) {
    let kind = s(node, "nodeType");
    let tag = match kind {
        "g" | "defs" | "path" | "linearGradient" | "radialGradient" | "stop" => kind,
        _ => return,
    };
    if depth >= MAX_DEPTH || out.len() > MAX_DRAWING {
        return;
    }
    let from = out.len();
    let _ = write!(out, "<{tag}");
    for (k, v) in node.as_object().into_iter().flatten() {
        let known = matches!(k.as_str(), "id" | "d" | "fill" | "fill-opacity" | "fill-rule" | "stroke" | "stroke-width" | "stroke-opacity" | "stroke-linecap" | "stroke-linejoin" | "stroke-dasharray" | "offset" | "stop-color" | "stop-opacity" | "transform" | "gradientTransform" | "gradientUnits" | "cx" | "cy" | "r" | "fx" | "fy" | "x1" | "y1" | "x2" | "y2");
        let value = match v {
            Value::String(t) if t.len() <= MAX_DRAWING => t.clone(),
            Value::Number(x) => x.to_string(),
            Value::Array(_) => transform(v),
            _ => continue,
        };
        if known && !value.is_empty() {
            let _ = write!(out, " {k}=\"{}\"", model::escape(&value).replace('"', "&quot;"));
        }
    }
    out.push('>');
    let empty = out.len();
    arr(node, "children").iter().for_each(|c| markup(c, depth + 1, out));
    if out.len() == empty && matches!(tag, "g" | "defs") {
        out.truncate(from);
        return;
    }
    let _ = write!(out, "</{tag}>");
}

/// `[{type: rotate, args: [90, 0.5, 0.5]}]` as SVG writes it.
fn transform(list: &Value) -> String {
    let one = |t: &Value| {
        let kind = s(t, "type");
        let args: Vec<String> = arr(t, "args").iter().filter_map(Value::as_f64).map(|a| a.to_string()).collect();
        (matches!(kind, "rotate" | "translate" | "scale" | "matrix" | "skewX" | "skewY") && !args.is_empty()).then(|| format!("{kind}({})", args.join(" ")))
    };
    list.as_array().into_iter().flatten().filter_map(one).collect::<Vec<_>>().join(" ")
}

/// `#rrggbb` with how solid it is.
fn color(c: &str, opacity: Option<f64>) -> Option<String> {
    let hex = c.strip_prefix('#').or_else(|| c.strip_prefix("0x"))?;
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let solid = (opacity.unwrap_or(1.0).clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(if solid == 255 { format!("#{hex}") } else { format!("#{hex}{solid:02x}") })
}

/// A slide's background: its first colour, and the gradient if it is one.
fn background(b: &Value) -> Option<(String, Option<Value>)> {
    let of = |c: &Value| color(s(c, "rgb"), c["alpha"].as_f64().map(|a| a / 100.0));
    let colors = arr(&b["fill"], "colors");
    let first = colors.first().and_then(of)?;
    let stops: Vec<Value> = colors.iter().filter_map(|c| Some(json!({ "color": of(c)?, "offset": round((n(c, "stop") / 255.0).clamp(0.0, 1.0)) }))).collect();
    let fill = (stops.len() >= 2).then(|| json!({ "kind": "linear-gradient", "angle": (n(&b["fill"], "rotation") + 90.0).rem_euclid(360.0), "stops": stops }));
    Some((first, fill))
}

// ---------------------------------------------------------------------------
// Text
// ---------------------------------------------------------------------------

struct Words {
    html: String,
    plain: String,
    style: Value,
}

#[derive(Clone, PartialEq)]
struct Look {
    family: String,
    size: f64,
    color: String,
    bold: bool,
    italic: bool,
    underline: bool,
}

/// A paragraph: its runs, whether it is an item of a list, and its alignment.
#[derive(Default)]
struct Paragraph {
    runs: Vec<(String, Look)>,
    item: bool,
    align: Option<&'static str>,
}

impl<'a> Course<'a> {
    /// An object's words: from its styled text, or from the letters drawn.
    /// `alt` is what a screen reader is told, most often the same words.
    fn words(&mut self, t: &Value, alt: &str, w: f64, h: f64) -> Option<Words> {
        let (mut paragraphs, room) = match t["vartext"]["blocks"].as_array() {
            Some(blocks) => {
                let mut all = typed(blocks, &t["vartext"]["defaultBlockStyle"]);
                all.iter_mut().flat_map(|p| &mut p.runs).for_each(|r| r.0 = self.variables_in(&r.0));
                (all, None)
            }
            None => {
                let v = &t["vectortext"];
                match self.drawing(&v["pr"]) {
                    Some(d) => {
                        let (lines, room) = drawn_lines(d, w - n(v, "right"), h);
                        (mended(&lines, alt).unwrap_or_else(|| paragraphs(lines)), Some(room))
                    }
                    None if alt.is_empty() => return None,
                    None => {
                        self.count("the look of texts whose drawing is missing: their words are there");
                        let look = Look { family: "Arial".into(), size: 18.0, color: "#000000".into(), bold: false, italic: false, underline: false };
                        (alt.lines().map(|l| Paragraph { runs: vec![(l.trim().to_owned(), look.clone())], ..Default::default() }).collect(), None)
                    }
                }
            }
        };
        let mut left = MAX_RUNS;
        paragraphs.retain_mut(|p| {
            p.runs.truncate(left);
            left -= p.runs.len();
            !p.runs.is_empty() || left > 0
        });
        paragraphs.truncate(MAX_RUNS);
        let looks: Vec<&(String, Look)> = paragraphs.iter().flat_map(|p| &p.runs).collect();
        // The look most of the letters have is the block's.
        let main = looks.iter().map(|(_, l)| (looks.iter().filter(|(_, o)| o == l).map(|(t, _)| t.len()).sum::<usize>(), l)).max_by_key(|(n, _)| *n)?.1.clone();
        let plain = paragraphs.iter().map(|p| p.runs.iter().map(|r| r.0.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n").trim().to_owned();
        if plain.is_empty() {
            return None;
        }
        let mut html = String::new();
        let mut list = false;
        for p in &paragraphs {
            if p.item != list {
                html.push_str(if p.item { "<ul>" } else { "</ul>" });
                list = p.item;
            }
            let inside: String = p.runs.iter().map(|(t, l)| run(t, l, &main)).collect();
            let _ = if p.item { write!(html, "<li>{inside}</li>") } else { write!(html, "<p>{inside}</p>") };
        }
        if list {
            html.push_str("</ul>");
        }
        if html.chars().count() > MAX_BLOCK_CONTENT {
            // Without its looks it may fit whole.
            html = plain.lines().map(|l| format!("<p>{}</p>", model::escape(l))).collect();
            self.count("the looks of parts of very long texts");
            if html.chars().count() > MAX_BLOCK_CONTENT {
                html = model::escape(&model::clip(&plain, MAX_BLOCK_CONTENT / 6));
                self.count("the end of texts longer than one object can hold");
            }
        }
        // Where the letters are in the object says how they are aligned.
        let vertical = match (s(t, "valign"), &room) {
            ("middle" | "center", _) => "center",
            ("bottom", _) => "bottom",
            (_, Some(r)) if r.above > 8.0 && (r.above - r.below).abs() < main.size * 0.6 => "center",
            (_, Some(r)) if r.above > 24.0 && r.below < 12.0 => "bottom",
            _ => "top",
        };
        let align = paragraphs.iter().find_map(|p| p.align).unwrap_or_else(|| match &room {
            Some(r) if r.left > 16.0 && (r.left - r.right).abs() < 16.0 => "center",
            Some(r) if r.left > 24.0 && r.right < 16.0 => "right",
            _ => "left",
        });
        let style = json!({
            "fontFamily": main.family, "fontSize": round(main.size), "color": main.color,
            "fontWeight": if main.bold { "700" } else { "400" }, "fontStyle": if main.italic { "italic" } else { "normal" },
            "textAlign": align, "verticalAlign": vertical, "lineHeight": 1.2,
            "inset": { "top": 0, "right": 4, "bottom": 0, "left": 10 },
        });
        Some(Words { html, plain, style })
    }
}

fn run(text: &str, look: &Look, main: &Look) -> String {
    let mut out = model::escape(text).replace('\n', "<br>");
    let mut css = String::new();
    if look.color != main.color {
        let _ = write!(css, "color:{};", look.color);
    }
    if (look.size - main.size).abs() > 0.5 {
        let _ = write!(css, "font-size:{}px;", round(look.size));
    }
    if !css.is_empty() {
        out = format!("<span style=\"{css}\">{out}</span>");
    }
    for (on, tag) in [(look.bold && !main.bold, "strong"), (look.italic && !main.italic, "em"), (look.underline, "u")] {
        if on {
            out = format!("<{tag}>{out}</{tag}>");
        }
    }
    out
}

/// `"Open Sans Charset1_ 5YE9Zr…"` is Open Sans, cut down to the letters used.
fn family(raw: &str) -> (String, bool, bool) {
    let first = raw.split(',').next().unwrap_or_default().trim_matches(['"', '\'', ' ']);
    let name = first.split(" Charse").next().unwrap_or_default().trim();
    let (bold, italic) = (name.contains("Bold"), name.contains("Italic"));
    let name = name.trim_end_matches("Italic").trim_end_matches("Bold").trim();
    let safe = !name.is_empty() && name.len() <= 60 && name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'));
    (if safe { name.to_owned() } else { "Arial".into() }, bold, italic)
}

/// Text that is kept as text, with its styles.
fn typed(blocks: &[Value], usual: &Value) -> Vec<Paragraph> {
    let base = &usual["baseSpanStyle"];
    let one = |b: &Value| {
        let mut p = Paragraph { item: !matches!(s(&b["style"]["listStyle"], "listType"), "" | "none"), ..Default::default() };
        p.align = match [&b["style"], usual].map(|st| s(st, "justification")).into_iter().find(|j| !j.is_empty()).unwrap_or_default() {
            "center" => Some("center"),
            "right" => Some("right"),
            "left" => Some("left"),
            _ => None,
        };
        for span in arr(b, "spans") {
            let st = &span["style"];
            let (family, bold, italic) = family(s(st, "fontFamily"));
            // Points, on a slide of 96 to the inch.
            let size = num(&st["fontSize"]).or_else(|| num(&base["fontSize"])).unwrap_or(18.0) * 96.0 / 72.0;
            let is = |k: &str| st.get(k).unwrap_or(&base[k]) == true;
            let color = [st, base].into_iter().find_map(|st| color(s(st, "foregroundColor"), None)).unwrap_or_else(|| "#000000".into());
            p.runs.push((s(span, "text").trim_end_matches(['\n', '\r']).to_owned(), Look { family, size: size.clamp(4.0, 400.0), color, bold: bold || is("fontIsBold"), italic: italic || is("fontIsItalic"), underline: is("fontIsUnderline") }));
        }
        p
    };
    blocks.iter().map(one).collect()
}

/// One line of text as it is drawn.
struct Line {
    y: f64,
    left: f64,
    runs: Vec<(String, Look)>,
}

/// How much of the object is free around the letters.
struct Room {
    left: f64,
    right: f64,
    above: f64,
    below: f64,
}

const BULLETS: [char; 5] = ['•', '▪', '◦', '○', '■'];

/// A sign with no meaning outside its font: Storyline stores "ffi" and the
/// like as one.
fn private(c: char) -> bool {
    ('\u{e000}'..='\u{f8ff}').contains(&c)
}

fn holds_private(v: &Value, depth: usize) -> bool {
    match v {
        Value::String(t) => t.contains(private),
        Value::Array(a) => depth < 40 && a.iter().any(|v| holds_private(v, depth + 1)),
        Value::Object(m) => depth < 40 && m.values().any(|v| holds_private(v, depth + 1)),
        _ => false,
    }
}

/// Text that is drawn letter by letter: each piece says its words, its look
/// and where it stands. Pieces on one height are a line.
fn drawn_lines(drawing: &Value, right: f64, h: f64) -> (Vec<Line>, Room) {
    let mut texts = Vec::new();
    collect(drawing, "text", 0, &mut texts);
    let mut lines: Vec<Line> = Vec::new();
    // A shadow or a link draws its words twice, at one place.
    let mut before = HashSet::new();
    for t in texts {
        let (family, bold, italic) = family(s(t, "font-family"));
        let size = num(&t["font-size"]).unwrap_or(16.0).clamp(4.0, 400.0);
        let color = color(s(t, "fill"), t["fill-opacity"].as_f64()).unwrap_or_else(|| "#000000".into());
        let look = Look { family, size, color, bold, italic, underline: false };
        for span in arr(t, "children") {
            let words: String = arr(span, "children").iter().filter_map(Value::as_str).collect();
            let y = num(&span["y"]).unwrap_or(0.0);
            let left = match &span["x"] {
                Value::String(x) => x.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(0.0),
                x => num(x).unwrap_or(0.0),
            };
            if !before.insert((y.to_bits(), left.to_bits(), words.clone())) {
                continue;
            }
            match lines.last_mut().filter(|l| (l.y - y).abs() < 0.5) {
                Some(l) => match l.runs.last_mut().filter(|r| r.1 == look) {
                    Some(r) => r.0.push_str(&words),
                    None => l.runs.push((words, look.clone())),
                },
                None => lines.push(Line { y, left, runs: vec![(words, look.clone())] }),
            }
        }
    }
    let size = |l: Option<&Line>| l.and_then(|l| l.runs.first()).map_or(16.0, |r| r.1.size);
    let room = Room {
        left: lines.iter().map(|l| l.left).fold(f64::INFINITY, f64::min),
        right,
        above: lines.first().map_or(0.0, |l| l.y - size(Some(l))),
        below: lines.last().map_or(0.0, |l| h - l.y - size(Some(l)) * 0.3),
    };
    (lines, room)
}

fn is_item(l: &Line) -> bool {
    l.runs.first().is_some_and(|r| r.0.starts_with(BULLETS))
}

/// The lines as paragraphs, from the lines alone: one that ends in a space
/// goes on in the next.
fn paragraphs(lines: Vec<Line>) -> Vec<Paragraph> {
    let mut out: Vec<Paragraph> = Vec::new();
    let mut goes_on = false;
    for mut l in lines {
        let item = is_item(&l);
        if item {
            if let Some(first) = l.runs.first_mut() {
                first.0 = first.0.trim_start_matches(|c: char| BULLETS.contains(&c) || c.is_whitespace()).to_owned();
            }
            l.runs.retain(|r| !r.0.is_empty());
        }
        let ends_open = l.runs.last().is_some_and(|r| r.0.ends_with(' '));
        match out.last_mut().filter(|_| goes_on && !item) {
            Some(p) => p.runs.extend(l.runs),
            None => out.push(Paragraph { runs: l.runs, item, align: None }),
        }
        goes_on = ends_open;
    }
    out
}

/// The text as a screen reader is told it, when it is the one drawn: its
/// letters are right and its paragraphs are known. The looks are the drawing's.
fn mended(lines: &[Line], alt: &str) -> Option<Vec<Paragraph>> {
    // Every letter drawn, with its look and whether it begins an item.
    let mut drawn: Vec<(char, &Look, bool)> = Vec::new();
    for l in lines {
        let mut item = is_item(l);
        let mut start = item;
        for (text, look) in &l.runs {
            for c in text.chars().filter(|c| !c.is_whitespace()) {
                if start && BULLETS.contains(&c) {
                    continue;
                }
                start = false;
                drawn.push((c, look, std::mem::take(&mut item)));
            }
        }
    }
    let mut at = 0;
    // Letters of the text that one drawn sign still stands for.
    let mut open = false;
    let mut out = vec![Paragraph::default()];
    let mut line_start = true;
    let put = |c: char, look: &Look, out: &mut Vec<Paragraph>| {
        if let Some(p) = out.last_mut() {
            match p.runs.last_mut().filter(|r| r.1 == *look) {
                Some(r) => r.0.push(c),
                None => p.runs.push((c.into(), look.clone())),
            }
        }
    };
    for c in alt.trim().chars() {
        if c == '\n' {
            out.push(Paragraph::default());
            line_start = true;
            continue;
        }
        if line_start && BULLETS.contains(&c) {
            continue;
        }
        if c.is_whitespace() {
            let look = drawn.get(at.max(1) - 1).map(|d| d.1)?;
            if !line_start {
                put(' ', look, &mut out);
            }
            continue;
        }
        let next = drawn.get(at);
        if open && next.is_none_or(|d| d.0 != c) {
            put(c, drawn[at - 1].1, &mut out);
            continue;
        }
        let d = next.filter(|d| d.0 == c || private(d.0))?;
        open = private(d.0);
        if line_start {
            if let Some(p) = out.last_mut() {
                p.item = d.2;
            }
        }
        line_start = false;
        put(c, d.1, &mut out);
        at += 1;
    }
    out.retain(|p| !p.runs.is_empty());
    (at == drawn.len() && at > 0).then_some(out)
}

// ---------------------------------------------------------------------------
// Time
// ---------------------------------------------------------------------------

/// When a layer's timeline shows each object, in milliseconds.
fn shown_at(layer: &Value) -> HashMap<&str, f64> {
    let mut out = HashMap::new();
    for e in arr(&layer["timeline"], "events") {
        for a in arr(e, "actions").iter().filter(|a| s(a, "kind") == "show") {
            out.entry(target(a)).or_insert_with(|| n(e, "time"));
        }
    }
    out
}

fn timeline(layer: &Value, drawn: &[Drawn]) -> Value {
    let from = &layer["timeline"];
    let length = n(from, "duration").clamp(0.0, 3_600_000.0);
    let mut entries = Vec::new();
    let mut objects: HashMap<&str, &Drawn> = HashMap::new();
    for d in drawn {
        objects.entry(s(d.from, "id")).or_insert(d);
    }
    // Each object's animations, read once however often they are played.
    let mut entrances: HashMap<&str, HashMap<&str, (&'static str, f64)>> = HashMap::new();
    for e in arr(from, "events") {
        let time = n(e, "time").clamp(0.0, length);
        for a in arr(e, "actions") {
            deadline::check();
            let Some((id, d)) = objects.get_key_value(target(a)) else { continue };
            let known = entrances.entry(id).or_insert_with(|| entrances_of(d.from));
            let (animation, lasts) = known.get(s(a, "animationId")).copied().unwrap_or(("fadeIn", 0.0));
            match s(a, "kind") {
                "show" if time > 0.0 || lasts > 0.0 => entries.push(json!({ "objectId": d.id, "startTime": time, "duration": lasts, "animation": animation })),
                "hide" if time < length => entries.push(json!({ "objectId": d.id, "startTime": time, "duration": 0, "animation": "fadeOut" })),
                _ => {}
            }
        }
    }
    if entries.is_empty() {
        return Value::Null;
    }
    json!({ "duration": length.max(1000.0), "entries": entries })
}

fn entrances_of(o: &Value) -> HashMap<&str, (&'static str, f64)> {
    let mut out = HashMap::new();
    for a in arr(o, "animations").iter().filter(|a| !s(a, "id").is_empty()) {
        deadline::check();
        out.entry(s(a, "id")).or_insert_with(|| entrance(a));
    }
    out
}

/// How an object comes in: it flies from where its animation starts, or fades.
fn entrance(a: &Value) -> (&'static str, f64) {
    let from = |t: &Value| (num(&t["position"]["path"][0]["anchora"]["dx"]).unwrap_or(0.0), num(&t["position"]["path"][0]["anchora"]["dy"]).unwrap_or(0.0));
    let (dx, dy) = arr(a, "tweens").iter().map(from).find(|p| *p != (0.0, 0.0)).unwrap_or_default();
    let name = match (dx, dy) {
        (0.0, 0.0) => "fadeIn",
        (x, y) if x.abs() >= y.abs() => if x < 0.0 { "slideRight" } else { "slideLeft" },
        (_, y) => if y < 0.0 { "slideDown" } else { "slideUp" },
    };
    (name, n(a, "duration").clamp(0.0, 20_000.0))
}

// ---------------------------------------------------------------------------
// Triggers
// ---------------------------------------------------------------------------

/// What an action is done to: the last part of `_player.scene.slide`.
fn target(action: &Value) -> &str {
    let r = &action["objRef"];
    r["value"].as_str().unwrap_or_default().rsplit('.').next().unwrap_or_default()
}

/// Whether a trigger is about one of these layers or objects.
fn names(trigger: &Value, ids: &HashSet<String>) -> bool {
    std::iter::once(&trigger["event"]).chain(arr(trigger, "actions")).any(|v| ["layerId", "targetId"].iter().any(|k| ids.contains(s(v, k))))
}

impl<'a> Course<'a> {
    /// The triggers of a slide, a layer or an object. `start` is the event
    /// for what is done as it begins.
    fn events<'s>(&mut self, of: &'s Value, layer: Option<&Id>, scope: &mut Scope<'s>, out: &mut Vec<Value>, start: &Value) {
        let id = scope.objects.get(s(of, "id")).cloned();
        for e in arr(of, "events") {
            let event = match (s(e, "kind"), &id) {
                ("onrelease" | "onlinkrelease", Some(id)) => json!({ "type": "click", "targetId": id }),
                ("onrollover", Some(id)) => json!({ "type": "hover", "targetId": id }),
                ("onslidestart" | "ontransitionin" | "onbeforeslidein", None) if !start.is_null() => start.clone(),
                ("onnextslide", None) => json!({ "type": "nextButton" }),
                ("onprevslide", None) => json!({ "type": "prevButton" }),
                _ => continue,
            };
            self.actions(arr(e, "actions"), of, layer, scope, &event, &[], 0, out);
        }
    }

    /// One trigger for the actions, and one more for each side of a condition.
    #[allow(clippy::too_many_arguments)] // recursion over one trigger's parts
    fn actions<'s>(&mut self, list: &'s [Value], of: &'s Value, layer: Option<&Id>, scope: &mut Scope<'s>, event: &Value, when: &[Value], depth: usize, out: &mut Vec<Value>) {
        if depth > MAX_DEPTH || out.len() > MAX_TRIGGERS {
            return;
        }
        let mut done: Vec<Value> = Vec::new();
        for a in list {
            deadline::check();
            self.actions_read += 1;
            if self.actions_read > MAX_ACTIONS {
                break;
            }
            let to = target(a);
            let slide = self.slides.get(to).cloned();
            match s(a, "kind") {
                "gotoplay" | "goto" => match slide {
                    Some(id) if s(a, "wndtype") == "lightbox" => done.push(json!({ "type": "openLightbox", "slideId": id })),
                    Some(id) => done.push(json!({ "type": "goToSlide", "slideId": id })),
                    None => {}
                },
                "history_prev" | "goto_prev" => done.push(json!({ "type": "prevSlide" })),
                "goto_next" => done.push(json!({ "type": "nextSlide" })),
                "close_player" => done.push(json!({ "type": "exitCourse" })),
                "eval_interaction" => done.push(json!({ "type": "submitResults" })),
                k @ ("show_slidelayer" | "hide_slidelayer") => {
                    let id = scope.layers.get_key_value(to).map(|(k, id)| (*k, id.clone()));
                    let kind = if k.starts_with("show") { "showLayer" } else { "hideLayer" };
                    if let Some((key, id)) = id {
                        if kind == "showLayer" {
                            scope.shown.insert(key);
                        }
                        done.push(json!({ "type": kind, "layerId": id }));
                    } else if let (true, Some(id)) = (matches!(to, "_parent" | "_this"), layer) {
                        done.push(json!({ "type": kind, "layerId": id }));
                    }
                }
                k @ ("show" | "hide") => {
                    if let Some(id) = scope.objects.get(to).or_else(|| scope.objects.get(s(of, "id")).filter(|_| to == "_this")) {
                        // An object that begins with the slide is shown already.
                        if k == "hide" || event["type"] == "click" {
                            done.push(json!({ "type": "setState", "targetId": id, "state": if k == "show" { "normal" } else { "hidden" } }));
                        }
                    }
                }
                "open_url" => {
                    // A course only opens secure addresses; nearly every site has one.
                    let url = s(a, "url").trim().replacen("http://", "https://", 1);
                    // `example.com`, as an author may type it.
                    let bare = !url.contains(':') && url.split('/').next().is_some_and(|host| host.contains('.') && !host.starts_with('.'));
                    let url = if bare { format!("https://{url}") } else { url };
                    if !url.starts_with("https://") || !scormcraft_core::schema::is_safe_action_target(true, &url) || url.len() > 2000 {
                        self.count("links to other than web pages");
                    } else {
                        done.push(json!({ "type": "openUrl", "url": url, "target": if s(a, "window") == "_self" { "_self" } else { "_blank" } }));
                    }
                }
                "adjustvar" => {
                    let Some(name) = own_variable(s(a, "variable")) else { continue };
                    let operator = match s(a, "operator") {
                        "set" => "set",
                        "add" => "add",
                        "subtract" => "subtract",
                        "multiply" => "multiply",
                        "toggle" => "toggle",
                        _ => continue,
                    };
                    // To another variable's value: there is no such action.
                    if matches!(s(&a["value"], "type"), "var" | "property") {
                        if self.vars.contains_key(name) {
                            self.count("triggers that set a variable to another one");
                        }
                        continue;
                    }
                    if let Some(v) = self.vars.get_mut(name) {
                        v.used = true;
                        done.push(json!({ "type": "setVariable", "variableId": v.id, "operator": operator, "value": scalar(v.kind, &a["value"]["value"]) }));
                    }
                }
                "exe_javascript" => self.count("JavaScript"),
                "exe_actiongroup" => {
                    let id = s(a, "id").trim_start_matches("_this.");
                    // Looks (hover, down, visited) and the player's own housekeeping.
                    if ["ActGrpSet", "ActGrpClear", "ActGrpUnchecked", "SetLayout", "Review"].iter().any(|p| id.starts_with(p)) || id.contains("_setstates") {
                        continue;
                    }
                    let group = of["actionGroups"].get(id).or_else(|| scope.groups.get(id));
                    if let Some(g) = group {
                        self.actions(arr(g, "actions"), of, layer, scope, event, when, depth + 1, out);
                    }
                }
                "if_action" => {
                    let test = &a["condition"]["statement"];
                    let (yes, no) = (arr(a, "thenActions"), arr(a, "elseActions"));
                    match self.condition(test) {
                        Test::Always => self.actions(yes, of, layer, scope, event, when, depth + 1, out),
                        Test::On(c) => {
                            let with = |more: Vec<Value>| when.iter().cloned().chain(more).collect::<Vec<_>>();
                            if let [one] = c.as_slice() {
                                if let Some(not) = opposite(one) {
                                    self.actions(no, of, layer, scope, event, &with(vec![not]), depth + 1, out);
                                }
                            } else if !no.is_empty() {
                                self.count("the \"otherwise\" side of triggers with several conditions");
                            }
                            self.actions(yes, of, layer, scope, event, &with(c), depth + 1, out);
                        }
                        // Only what submits a question is worth having without its test.
                        Test::Unknown => {
                            let submits = yes.iter().any(|a| s(a, "kind") == "eval_interaction");
                            if submits {
                                done.push(json!({ "type": "submitResults" }));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        done.dedup();
        done.truncate(50);
        if !done.is_empty() && when.len() <= 20 {
            out.push(json!({ "id": Id::with_prefix("trigger"), "event": event, "conditions": when, "actions": done }));
        }
    }

    fn condition(&mut self, test: &Value) -> Test {
        match s(test, "kind") {
            "compare" => {
                let operator = match s(test, "operator") {
                    "eq" => "==",
                    "noteq" | "neq" | "ne" => "!=",
                    "gt" => ">",
                    "lt" => "<",
                    "gte" => ">=",
                    "lte" => "<=",
                    _ => return Test::Unknown,
                };
                let is_name = |of: &str| matches!(s(test, of), "var" | "property");
                if !is_name("typea") {
                    return Test::Unknown;
                }
                let kind = own_variable(s(test, "valuea")).and_then(|n| self.vars.get(n)).map_or("number", |v| v.kind);
                let Some((_, id)) = self.named(s(test, "valuea")) else { return Test::Unknown };
                if !is_name("typeb") {
                    return Test::On(vec![json!({ "variableId": id, "operator": operator, "value": scalar(kind, &test["valueb"]) })]);
                }
                match self.named(s(test, "valueb")) {
                    Some((_, with)) => Test::On(vec![json!({ "variableId": id, "operator": operator, "value": scalar(kind, &Value::Null), "compareVariableId": with })]),
                    None => Test::Unknown,
                }
            }
            "and" => {
                let mut all = Vec::new();
                for t in arr(test, "statements").iter().take(20) {
                    match self.condition(t) {
                        Test::On(c) => all.extend(c),
                        Test::Always => {}
                        Test::Unknown => return Test::Unknown,
                    }
                }
                if all.is_empty() { Test::Always } else { Test::On(all) }
            }
            _ => Test::Unknown,
        }
    }
}

enum Test {
    Always,
    On(Vec<Value>),
    Unknown,
}

fn opposite(c: &Value) -> Option<Value> {
    let not = match s(c, "operator") {
        "==" => "!=",
        "!=" => "==",
        ">" => "<=",
        "<=" => ">",
        "<" => ">=",
        ">=" => "<",
        _ => return None,
    };
    let mut c = c.clone();
    c["operator"] = not.into();
    Some(c)
}

/// A variable of the course, by the name the author gave it: `_player.#Name`
/// or `_player.Name`.
fn own_variable(path: &str) -> Option<&str> {
    let name = path.strip_prefix("_player.")?;
    Some(name.strip_prefix('#').unwrap_or(name))
}

fn scalar(kind: &str, v: &Value) -> Value {
    match kind {
        "number" => json!(num(v).unwrap_or(0.0)),
        "boolean" => json!(v == true || v.as_str() == Some("true")),
        _ => match v {
            Value::String(t) => json!(model::clip(t, 1000)),
            Value::Null | Value::Object(_) | Value::Array(_) => json!(""),
            v => json!(v.to_string()),
        },
    }
}

// ---------------------------------------------------------------------------
// Questions
// ---------------------------------------------------------------------------

struct Asked<'a> {
    json: Value,
    /// The objects its answers were.
    choices: Vec<&'a str>,
    correct: Option<&'a str>,
    incorrect: Option<&'a str>,
}

impl Asked<'_> {
    fn layer_name(&self, key: &str) -> Option<&'static str> {
        if Some(key) == self.correct {
            Some("Correct")
        } else if Some(key) == self.incorrect {
            Some("Incorrect")
        } else {
            None
        }
    }
}

impl<'a> Course<'a> {
    fn question<'s>(&mut self, cx: &mut Ctx, slide: &'s Value, listed: &'s Value, scope: &mut Scope<'s>) -> Option<Asked<'s>> {
        let q = [listed, slide].into_iter().find_map(|v| arr(v, "interactions").first())?;
        let many = match s(q, "type") {
            "truefalse" | "multiplechoice" => false,
            "multipleresponse" => true,
            _ => {
                self.count("questions that aren't true or false, one choice or several choices (their slide came over without the question)");
                return None;
            }
        };
        let ids: Vec<&str> = arr(q, "choices").iter().map(|c| s(c, "id")).collect();
        let answers = arr(q, "answers");
        let right = answers.iter().find(|a| s(a, "status") == "correct")?;
        let mut wanted = HashSet::new();
        equals(&right["evaluate"], 0, &mut wanted);
        let mut boxes = HashMap::new();
        for l in arr(slide, "slideLayers").iter().filter(|l| l["isBaseLayer"] == true) {
            places(arr(l, "objects"), (0.0, 0.0), 0, &mut boxes);
        }
        let objects: Vec<&'s str> = ids.iter().map(|id| id.strip_prefix("choice_").unwrap_or(id)).collect();
        let choices: Vec<Value> = arr(q, "choices")
            .iter()
            .map(|c| json!({ "id": Id::with_prefix("choice"), "text": { cx.locale.as_str(): model::clip(&plain(s(c, "lmstext")), 2000) }, "correct": wanted.contains(s(c, "id")) }))
            .collect();
        let spoken = choices.iter().all(|c| c["text"][cx.locale.as_str()].as_str().is_some_and(|t| !t.is_empty()));
        if !(2..=50).contains(&choices.len()) || wanted.is_empty() || !spoken {
            self.count("questions whose answers can't be read (their slide came over without the question)");
            return None;
        }
        let feedback = |status: &str| {
            let a = answers.iter().find(|a| s(a, "status") == status)?;
            shows(arr(a, "actions"), 0).filter(|l| scope.layers.contains_key(l))
        };
        let (correct, incorrect) = (feedback("correct"), feedback("incorrect"));
        let prompt = plain(s(q, "lmstext"));
        let prompt = if prompt.is_empty() { plain(s(listed, "title")) } else { prompt };
        let mut json = json!({
            "id": Id::with_prefix("question"), "type": "multiple-choice", "allowMultiple": many, "choices": choices,
            "prompt": { cx.locale.as_str(): if prompt.is_empty() { "Question".into() } else { model::clip(&prompt, 4000) } },
            "points": q["maxpoints"].as_f64().unwrap_or(10.0).clamp(0.0, 10_000.0),
        });
        let mut told = Map::new();
        for (key, layer) in [("correctLayer", correct), ("incorrectLayer", incorrect)] {
            if let Some((l, id)) = layer.and_then(|l| Some((l, scope.layers.get(l)?))) {
                scope.shown.insert(l);
                told.insert(key.into(), json!(id));
            }
        }
        if !told.is_empty() {
            json["feedback"] = Value::Object(told);
        }
        // Each answer stands where it was drawn, when that is known of all.
        let placed: Option<Vec<Value>> = objects.iter().map(|o| boxes.get(o).map(|p| p.0.clone())).collect();
        if let Some(p) = placed {
            json["placement"] = json!({ "choices": p });
            let look = objects.iter().find_map(|o| {
                let from = boxes.get(o)?.1;
                self.words(arr(from, "textLib").first()?, s(&from["data"]["vectorData"], "altText"), n(from, "width"), n(from, "height"))
            });
            if let Some(t) = look {
                json["placement"]["style"] = t.style;
            }
        }
        Some(Asked { json, choices: objects, correct, incorrect })
    }
}

/// Where each object is on the slide, those inside others too.
fn places<'v>(objects: &'v [Value], at: (f64, f64), depth: usize, out: &mut HashMap<&'v str, (Value, &'v Value)>) {
    for o in objects {
        let (x, y) = (at.0 + n(o, "xPos"), at.1 + n(o, "yPos"));
        if n(o, "width") > 0.0 && n(o, "height") > 0.0 {
            out.insert(s(o, "id"), (json!({ "position": { "x": round(x), "y": round(y) }, "size": { "width": round(n(o, "width")), "height": round(n(o, "height")) } }), o));
        }
        if depth < MAX_DEPTH {
            places(arr(o, "objects"), (x, y), depth + 1, out);
        }
    }
}

/// The choices an answer is made of.
fn equals<'v>(test: &'v Value, depth: usize, out: &mut HashSet<&'v str>) {
    if s(test, "kind") == "equals" {
        out.insert(s(test, "choiceid").trim_start_matches("choices."));
    }
    if depth < MAX_DEPTH && s(test, "kind") != "not" {
        arr(test, "statements").iter().for_each(|t| equals(t, depth + 1, out));
    }
}

/// The layer some actions show.
fn shows(actions: &[Value], depth: usize) -> Option<&str> {
    actions.iter().find_map(|a| match s(a, "kind") {
        "show_slidelayer" => Some(target(a)),
        "if_action" if depth < MAX_DEPTH => shows(arr(a, "thenActions"), depth + 1),
        _ => None,
    })
}

// ---------------------------------------------------------------------------
// Reading JSON
// ---------------------------------------------------------------------------

fn s<'v>(v: &'v Value, key: &str) -> &'v str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn arr<'v>(v: &'v Value, key: &str) -> &'v [Value] {
    v.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
}

fn n(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(num).unwrap_or(0.0)
}

/// A number, also one written as text (`"48px"`).
fn num(v: &Value) -> Option<f64> {
    let x = match v {
        Value::Number(x) => x.as_f64()?,
        Value::String(t) => t.trim_end_matches(|c: char| c.is_ascii_alphabetic()).trim().parse().ok()?,
        _ => return None,
    };
    x.is_finite().then_some(x.clamp(-1e7, 1e7))
}

fn round(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// A title without its markup, on one line.
fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in html.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            c if !tag => out.push(if c.is_whitespace() { ' ' } else { c }),
            _ => {}
        }
    }
    out.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use scormcraft_core::schema::{BlockKind, QuestionKind, Slide, TriggerAction, TriggerEvent};
    use serde_json::{json, Value};

    use super::{build, detect, unescaped};
    use crate::archive::testing::zip_of;
    use crate::archive::Package;

    fn js(v: &Value) -> Vec<u8> {
        let text = v.to_string().replace('\\', "\\\\").replace('\'', "\\'");
        format!("window.globalProvideData('slide', '{text}');").into_bytes()
    }

    fn action(kind: &str, to: &str) -> Value {
        json!({ "kind": kind, "objRef": { "type": "string", "value": to } })
    }

    /// An object drawn by `drawing`, with `text` drawn letter by letter.
    fn object(id: &str, kind: &str, (x, y, w, h): (i32, i32, i32, i32), drawing: u32, text: Option<u32>, events: Value) -> Value {
        json!({
            "kind": "vectorshape", "accType": kind, "id": id, "xPos": x, "yPos": y, "width": w, "height": h, "rotation": 0, "alpha": 100, "depth": 1,
            "data": { "vectorData": { "altText": "", "pr": { "l": "Lib", "i": drawing } } },
            "textLib": text.map(|i| vec![json!({ "kind": "textdata", "type": "vectortext", "vectortext": { "right": 60, "bottom": 20, "pr": { "l": "Lib", "i": i } } })]),
            "events": events,
        })
    }

    fn package() -> Vec<u8> {
        let click = |actions: Value| json!([{ "kind": "onrelease", "actions": actions }]);
        let show = |ids: &[&str]| json!({ "duration": 5000, "events": [{ "kind": "ontimelinetick", "time": 0, "actions": ids.iter().map(|i| action("show", i)).collect::<Vec<_>>() }] });
        let equal = |id: &str| json!({ "statements": [{ "kind": "equals", "choiceid": format!("choices.choice_{id}") }] });
        let answer = |id: &str, status: &str, layer: &str| json!({ "status": status, "evaluate": equal(id), "actions": [{ "kind": "if_action", "thenActions": [action("show_slidelayer", layer)] }] });
        let data = json!({
            "scenes": [
                { "isMessageScene": true, "slides": [{ "id": "Prompt", "title": "Prompt" }] },
                { "slides": [
                    { "id": "one", "title": "<p>First \"one\"</p>", "html5url": "html5/data/js/one.js", "width": 720, "height": 540 },
                    { "id": "two", "title": "Ask", "html5url": "html5/data/js/two.js", "width": 720, "height": 540, "interactions": [{
                        "type": "truefalse", "lmstext": "Is it?", "maxpoints": 5,
                        "choices": [{ "id": "choice_yes", "lmstext": "True" }, { "id": "choice_no", "lmstext": "False" }],
                        "answers": [answer("no", "correct", "good"), answer("yes", "incorrect", "bad")],
                    }] },
                    { "id": "gone", "title": "Lost", "html5url": "html5/data/js/gone.js", "width": 720, "height": 540 },
                ] },
            ],
            "variables": [{ "name": "Seen", "type": "boolean", "value": false }, { "name": "Unused", "type": "number", "value": 1 }],
            "assetLib": [{ "id": 0, "url": "mobile/pic.png" }],
            "scoring": { "lmstext": "It's a course", "passPercent": 60 },
        });
        let text = |x: &str, y: f64, color: &str, words: &str| json!({ "nodeType": "text", "font-family": "Open SansBold Charset1_ 5YE", "font-size": "24px", "fill": color, "children": [{ "nodeType": "tspan", "x": x, "y": y, "children": [words] }] });
        let paths = json!({ "Lib": {
            "commandset-0": { "nodeType": "path", "d": "M0,0L200,0 200,40 0,40z", "fill": "#112233" },
            "commandset-1": { "nodeType": "path", "d": "M10,0C20,0 200,40 0,40z", "fill": "#445566", "onclick": "alert(1)" },
            "commandset-2": { "nodeType": "g", "children": [text("10 20", 20.0, "#FFFFFF", "Goes on & "), text("10 20", 44.0, "#FFFFFF", "on"), text("10 20", 68.0, "#FFFFFF", "New line")] },
            "commandset-3": { "nodeType": "path", "d": "M0,0L9,9", "fill": "none" },
        } });
        let one = json!({
            "title": "One", "background": { "fill": { "colors": [{ "rgb": "0x102030", "alpha": 100, "stop": 0 }] } },
            "slideLayers": [
                { "isBaseLayer": true, "timeline": show(&["box", "round", "pic", "bare"]), "objects": [
                    object("box", "button", (10, 20, 200, 40), 0, Some(2), click(json!([
                        action("gotoplay", "_player.scene.two"), action("show_slidelayer", "_parent.more"), { "kind": "open_url", "url": "http://example.com/a\n" }, { "kind": "open_url", "url": "javascript:alert(1)" },
                        { "kind": "if_action", "condition": { "statement": { "kind": "compare", "operator": "eq", "valuea": "_player.#Seen", "typea": "var", "valueb": false, "typeb": "boolean" } },
                          "thenActions": [{ "kind": "adjustvar", "variable": "_player.Seen", "operator": "set", "value": { "type": "boolean", "value": true } }], "elseActions": [{ "kind": "close_player" }] },
                    ]))),
                    object("round", "text", (0, 100, 200, 40), 1, Some(2), Value::Null),
                    { "kind": "vectorshape", "accType": "image", "id": "pic", "xPos": 5, "yPos": 5, "width": 50, "height": 50, "imagelib": [{ "assetId": 0 }], "data": { "vectorData": { "altText": "photo.png" } } },
                    object("bare", "text", (0, 0, 10, 10), 3, None, Value::Null),
                    object("review", "text", (0, 0, 10, 10), 0, None, Value::Null),
                ] },
                { "id": "more", "modal": true, "timeline": show(&["close"]), "objects": [object("close", "button", (0, 0, 200, 40), 0, None, click(json!([action("hide_slidelayer", "_parent")])))] },
                { "id": "never", "objects": [object("lost", "button", (0, 0, 200, 40), 0, None, click(json!([action("hide_slidelayer", "_parent")])))] },
            ],
        });
        let two = json!({ "slideLayers": [
            { "isBaseLayer": true, "objects": [{ "kind": "scrollarea", "id": "list", "xPos": 100, "yPos": 200, "width": 300, "height": 200, "objects": [
                object("yes", "radio", (10, 0, 200, 40), 3, Some(2), Value::Null), object("no", "radio", (10, 50, 200, 40), 3, Some(2), Value::Null)] }] },
            { "id": "good", "objects": [object("g", "text", (0, 0, 200, 40), 0, None, Value::Null)] },
            { "id": "bad", "objects": [object("b", "text", (0, 0, 200, 40), 0, None, Value::Null)] },
        ] });
        zip_of(&[
            ("out/story_content/user.js", b""),
            ("out/mobile/pic.png", b"\x89PNG\r\n\x1a\n"),
            ("out/html5/data/js/data.js", &js(&data)),
            ("out/html5/data/js/paths.js", &js(&paths)),
            ("out/html5/data/js/one.js", &js(&one)),
            ("out/html5/data/js/two.js", &js(&two)),
        ])
    }

    #[test]
    fn a_published_course_is_rebuilt() {
        let got = crate::import(&package()).unwrap();
        let c = &got.course;
        assert_eq!(c.metadata.title.resolve("en", "en"), Some("It's a course"));
        assert_eq!((c.stage_size.width, c.stage_size.height), (720, 540));
        assert_eq!(c.variables.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["Seen"]);
        let slides: Vec<_> = c.slides().collect();
        assert_eq!(slides.iter().map(|s| s.base.name.as_str()).collect::<Vec<_>>(), ["First \"one\"", "Ask", "Lost"]);
        assert!(got.notes.iter().any(|n| n.contains("missing or can't be read (x1)")), "{:?}", got.notes);
        assert!(got.notes.iter().any(|n| n.contains("links to other than web pages (x1)")), "{:?}", got.notes);

        let one = &slides[0].base;
        assert_eq!(one.background.as_ref().unwrap().color.as_ref().unwrap().as_str(), "#102030");
        let [boxed, round, pic] = one.blocks.as_slice() else { panic!("{:?}", one.blocks) };
        let BlockKind::Text { content, style } = &boxed.kind else { panic!("{boxed:?}") };
        assert_eq!(content.resolve("en", "en"), Some("<p>Goes on &amp; on</p><p>New line</p>"));
        assert_eq!((style.font_family.as_str(), style.color.as_str()), ("Open Sans", "#FFFFFF"));
        assert_eq!(boxed.base.fill.as_ref().unwrap().as_str(), "#112233");
        let BlockKind::Group { children } = &round.kind else { panic!("{round:?}") };
        let BlockKind::Svg { markup, .. } = &children[0].kind else { panic!("{children:?}") };
        assert!(markup.as_ref().unwrap().contains("fill=\"#445566\"") && !markup.as_ref().unwrap().contains("onclick"));
        assert!(matches!(&pic.kind, BlockKind::Image { .. }));
        assert_eq!(got.assets.len(), 1);

        assert_eq!(one.layers.len(), 1, "a layer nothing shows stays behind");
        let clicks: Vec<_> = one.triggers.iter().filter(|t| matches!(&t.event, TriggerEvent::Click { target_id } if *target_id == boxed.base.id)).collect();
        assert_eq!(clicks.len(), 3);
        assert!(clicks.iter().any(|t| t.conditions.len() == 1 && t.actions == [TriggerAction::ExitCourse]));
        let main = clicks.iter().find(|t| t.conditions.is_empty()).unwrap();
        assert!(matches!(main.actions.as_slice(), [TriggerAction::GoToSlide { slide_id }, TriggerAction::ShowLayer { layer_id }, TriggerAction::OpenUrl { url, .. }]
            if *slide_id == slides[1].base.id && *layer_id == one.layers[0].id && url == "https://example.com/a"), "{main:?}");
        assert!(one.triggers.iter().any(|t| t.actions == [TriggerAction::HideLayer { layer_id: one.layers[0].id.clone() }]));
    }

    #[test]
    fn a_question_stands_where_it_was_with_its_feedback() {
        let got = crate::import(&package()).unwrap();
        let slide: &Slide = got.course.slides().nth(1).unwrap();
        let v = serde_json::to_value(slide).unwrap();
        let q: scormcraft_core::schema::Question = serde_json::from_value(v["question"].clone()).unwrap();
        let QuestionKind::MultipleChoice { choices, allow_multiple } = &q.kind else { panic!("{q:?}") };
        assert_eq!((choices[0].correct, choices[1].correct, *allow_multiple, q.base.points), (false, true, false, 5.0));
        let at = &q.base.placement.as_ref().unwrap().choices;
        assert_eq!((at[1].position.x, at[1].position.y), (110.0, 250.0));
        let told = q.base.feedback.as_ref().unwrap();
        let named = |id: &Option<scormcraft_core::Id>| slide.base.layers.iter().find(|l| Some(&l.id) == id.as_ref()).unwrap().name.clone();
        assert_eq!((named(&told.correct_layer), named(&told.incorrect_layer)), ("Correct".into(), "Incorrect".into()));
        assert!(slide.base.blocks.is_empty(), "the answers are the question's now");
        assert_eq!(got.course.scoring.passing_score, 60.0);
    }

    #[test]
    fn letters_are_mended_from_what_a_screen_reader_is_told() {
        let look = super::Look { family: "Arial".into(), size: 10.0, color: "#000000".into(), bold: false, italic: false, underline: false };
        let bold = super::Look { bold: true, ..look.clone() };
        let line = |runs: &[(&str, &super::Look)]| super::Line { y: 0.0, left: 0.0, runs: runs.iter().map(|(t, l)| ((*t).to_owned(), (*l).clone())).collect() };
        let told = |lines: &[super::Line], alt: &str| super::mended(lines, alt).map(|ps| ps.iter().map(|p| (p.item, p.runs.iter().map(|r| format!("{}{}", if r.1.bold { "*" } else { "" }, r.0)).collect::<String>())).collect::<Vec<_>>());
        let lines = [line(&[("E\u{e002}cient o\u{e000} ", &look), ("self-", &bold)]), line(&[("made", &bold)]), line(&[("• An item", &look)])];
        assert_eq!(told(&lines, "Efficient of self-made\nAn item").unwrap(), [(false, "Efficient of *self-made".into()), (true, "An item".into())]);
        assert_eq!(told(&lines, "• other words"), None);
        assert_eq!(told(&lines[..1], "Efficient of self- and more"), None);
        assert_eq!(told(&[], ""), None);
    }

    #[test]
    fn one_drawing_shared_by_many_objects_stays_small() {
        let path = |curves: usize| format!("M 0 0 {}", "C 1 1 2 2 3 3 ".repeat(curves));
        let drawings = json!({ "Lib": {
            "commandset-1": { "nodeType": "g", "children": [{ "nodeType": "path", "d": path(3_000), "fill": "#ff0000" }] },
            "commandset-2": { "nodeType": "g", "children": [{ "nodeType": "path", "d": path(10_000), "fill": "#00ff00" }] } } });
        let objects: Vec<Value> = (0..200).map(|i| object(&format!("o{i}"), "vectorshape", (0, 0, 50, 50), 1 + i % 2, None, json!([]))).collect();
        let layers = json!([{ "isBaseLayer": true, "objects": objects }]);
        // A file each, and one file that every other slide names.
        let slides: Vec<Value> = (0..20).map(|i| json!({ "id": format!("s{i}"), "title": "S", "html5url": format!("html5/data/js/{}.js", i.min(10)) })).collect();
        let files: Vec<(String, Vec<u8>)> = (0..=10).map(|i| (format!("html5/data/js/{i}.js"), js(&json!({ "slideLayers": layers })))).collect();
        let (data, paths) = (js(&json!({ "scenes": [{ "slides": slides }] })), js(&drawings));
        let mut all: Vec<(&str, &[u8])> = vec![("story.html", b""), ("html5/data/js/data.js", &data), ("html5/data/js/paths.js", &paths)];
        all.extend(files.iter().map(|(p, b)| (p.as_str(), b.as_slice())));
        let got = crate::import(&zip_of(&all)).unwrap();
        let notes = got.notes.join("\n");
        assert!(serde_json::to_vec(&got.course).unwrap().len() < super::MAX_WRITTEN);
        assert_eq!(got.assets.len(), 1, "the long drawing is one file, however often it is used");
        assert!(got.assets[0].bytes.starts_with(b"<svg") && got.assets[0].mime_type == "image/svg+xml");
        assert!(notes.contains("objects past the most an import takes (x") && notes.contains("on the slides after the most an import takes (x18)"), "{notes}");
        let one = got.course.slides().next().unwrap();
        assert!(one.base.blocks.len() >= 100, "{}", one.base.blocks.len());
    }

    #[test]
    fn a_file_that_many_slides_name_is_read_once() {
        let file = js(&json!({ "slideLayers": [{ "isBaseLayer": true, "objects": [object("a", "vectorshape", (0, 0, 50, 50), 1, None, json!([]))] }] }));
        let slides: Vec<Value> = (0..10).map(|i| json!({ "id": format!("s{i}"), "title": "S", "html5url": "html5/data/js/one.js" })).collect();
        let data = js(&json!({ "scenes": [{ "slides": slides }] }));
        let got = crate::import(&zip_of(&[("story.html", b""), ("html5/data/js/data.js", &data), ("html5/data/js/one.js", &file)])).unwrap();
        assert!(got.notes.join("\n").contains("data is missing or can't be read (x9)"), "{:?}", got.notes);
    }

    #[test]
    fn a_small_package_of_endless_objects_stops_at_what_a_course_can_have() {
        let drawings = json!({ "Lib": { "commandset-1": { "nodeType": "path", "d": "M0,0L50,0 50,50 0,50z", "fill": "#ff0000" } } });
        let layers: Vec<Value> = (0..6)
            .map(|l| json!({ "id": format!("l{l}"), "isBaseLayer": l == 0, "objects": (0..200).map(|i| object(&format!("o{l}-{i}"), "vectorshape", (0, 0, 50, 50), 1, None, json!([]))).collect::<Vec<_>>() }))
            .collect();
        let file = js(&json!({ "slideLayers": layers }));
        let slides: Vec<Value> = (0..50).map(|i| json!({ "id": format!("s{i}"), "title": format!("Slide {i}"), "html5url": format!("html5/data/js/{i}.js") })).collect();
        let names: Vec<String> = (0..50).map(|i| format!("html5/data/js/{i}.js")).collect();
        let (data, paths) = (js(&json!({ "scenes": [{ "slides": slides }] })), js(&drawings));
        let mut all: Vec<(&str, &[u8])> = vec![("story.html", b""), ("html5/data/js/data.js", &data), ("html5/data/js/paths.js", &paths)];
        all.extend(names.iter().map(|p| (p.as_str(), file.as_slice())));
        let got = crate::import(&zip_of(&all)).unwrap();
        let made: usize = got.course.slides().map(|s| s.base.blocks.len() + s.base.layers.iter().map(|l| l.blocks.len()).sum::<usize>()).sum();
        assert!((1..=super::MAX_COURSE_OBJECTS).contains(&made), "{made}");
        assert_eq!(got.notes.iter().filter(|n| n.contains("From the slide “Slide 1")).count(), 1, "{:?}", got.notes);
        assert!(got.notes.join("\n").contains("what is on the slides after the most an import takes (x"), "{:?}", got.notes);
    }

    #[test]
    fn a_file_of_data_too_large_to_read_is_refused() {
        let mut long = b"window.globalProvideData('data', '{\"scenes\":[]}');".to_vec();
        assert!(super::provided(&long).is_some());
        long.resize(super::MAX_DATA + 1, b' ');
        assert!(super::provided(&long).is_none());
    }

    #[test]
    fn a_long_timeline_of_many_animations_is_quick_and_stops_in_time() {
        let mut o = object("a", "vectorshape", (0, 0, 50, 50), 1, None, json!([{ "kind": "onrelease" }]));
        o["animations"] = (0..30_000).map(|i| json!({ "id": format!("n{i}") })).collect();
        let mut act = action("show", "a");
        act["animationId"] = json!("none");
        let events: Vec<Value> = (0..30_000).map(|_| json!({ "time": 0, "actions": [act] })).collect();
        let layer = json!({ "isBaseLayer": true, "objects": [o], "timeline": { "duration": 1000, "events": events } });
        let data = js(&json!({ "scenes": [{ "slides": [{ "id": "s", "title": "S", "slideLayers": [layer] }] }] }));
        let zip = zip_of(&[("story.html", b""), ("html5/data/js/data.js", &data)]);
        let start = std::time::Instant::now();
        crate::import(&zip).unwrap();
        assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
    }

    #[test]
    fn a_drawing_too_long_is_left_out_and_quotes_stay_inside() {
        let path = |d: &str| json!({ "nodeType": "g", "children": [{ "nodeType": "path", "d": d, "fill": "#ff0000" }] });
        assert!(matches!(super::drawn(&path(&"L 1 1".repeat(super::MAX_DRAWING / 4)), 5.0, 5.0), super::Face::Nothing));
        let super::Face::Drawn(m) = super::drawn(&path("M 0 0\" onload=\"x"), 5.0, 5.0) else { panic!("drawn") };
        assert!(m.contains("M 0 0&quot; onload=&quot;x\""), "{m}");
    }

    #[test]
    fn a_text_of_endless_looks_is_cut() {
        let spans: Vec<Value> = (0..60_000).map(|i| json!({ "text": "ab ", "style": { "fontSize": 10 + i % 50, "foregroundColor": format!("#{i:06x}") } })).collect();
        let mut o = object("a", "vectorshape", (0, 0, 50, 50), 1, None, json!([]));
        o["textLib"] = json!([{ "vartext": { "blocks": [{ "spans": spans }] } }]);
        let data = js(&json!({ "scenes": [{ "slides": [{ "id": "s", "title": "S", "slideLayers": [{ "isBaseLayer": true, "objects": [o] }] }] }] }));
        let got = crate::import(&zip_of(&[("story.html", b""), ("html5/data/js/data.js", &data)])).unwrap();
        let block = serde_json::to_value(&got.course.slides().next().unwrap().base.blocks[0]).unwrap();
        assert!(block["content"]["en"].as_str().unwrap().starts_with("<p>ab ab "), "{block}");
        assert!(got.notes.iter().any(|n| n.contains("the looks of parts of very long texts")), "{:?}", got.notes);
    }

    #[test]
    fn strings_are_read_as_a_script_writes_them() {
        assert_eq!(unescaped(r#"it\'s \\n \x41 \/ \u00e9"#), "it's \\n A / \\u00e9");
        assert_eq!(unescaped("ends\\"), "ends");
    }

    #[test]
    fn data_that_makes_no_sense_is_refused_or_survived() {
        for bad in ["", "globalProvideData", "globalProvideData('slide', '", "globalProvideData('slide', '{')", "globalProvideData('slide', '[1,2]')", "globalProvideData('é"] {
            assert!(detect(&Package::read(&zip_of(&[("html5/data/js/data.js", bad.as_bytes())])).unwrap()).is_none(), "{bad}");
        }
        // Groups in groups, and actions that run themselves.
        let mut deep = json!({ "id": "x", "width": 5, "height": 5 });
        for _ in 0..40 {
            deep = json!({ "id": "x", "objects": [deep], "width": 5, "height": 5, "xPos": 1e300 });
        }
        let round = json!([{ "kind": "exe_actiongroup", "id": "Again" }, { "kind": "exe_actiongroup", "id": "Again" }]);
        let slide = json!({ "id": "s", "title": "S", "width": 1e12, "actionGroups": { "Again": { "actions": round } }, "events": [{ "kind": "onslidestart", "actions": round }], "slideLayers": [{ "isBaseLayer": true, "objects": [deep] }] });
        let z = zip_of(&[("html5/data/js/data.js", &js(&json!({ "scenes": [{ "slides": [slide] }] })))]);
        let pkg = Package::read(&z).unwrap();
        let built = build(&pkg, &detect(&pkg).unwrap(), None).unwrap();
        assert_eq!(scormcraft_core::schema::Course::from_value(built.course).unwrap().slides().count(), 1);
    }

    /// `PUBLISHED=a.zip,b.zip cargo test -p scormcraft-scorm real_packages -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a package published from Storyline"]
    fn real_packages() {
        for path in std::env::var("PUBLISHED").unwrap().split(',') {
            let pkg = Package::read(&std::fs::read(path).unwrap()).unwrap();
            let built = build(&pkg, &detect(&pkg).unwrap(), None).unwrap();
            if let Err(e) = scormcraft_core::schema::Course::from_value(built.course) {
                panic!("{path}: {e}");
            }
            let got = crate::import(&std::fs::read(path).unwrap()).unwrap();
            println!("== {path}: {} slides, {} files", got.course.slides().count(), got.assets.len());
            for note in &got.notes {
                println!("   {note}");
            }
            // For `cargo run -p scormcraft-export --example export_course`.
            let out = std::path::PathBuf::from(format!("{path}.out"));
            std::fs::create_dir_all(out.join("media")).unwrap();
            let mut media = std::collections::BTreeMap::new();
            for (n, a) in got.assets.iter().enumerate() {
                let to = format!("media/{n}-{}", a.name.replace(' ', "-"));
                std::fs::write(out.join(&to), &a.bytes).unwrap();
                media.insert(a.placeholder.clone(), to);
            }
            let mut course = got.course;
            crate::resolve(&mut course, &media, &Default::default()).unwrap();
            std::fs::write(out.join("course.json"), serde_json::to_vec_pretty(&course).unwrap()).unwrap();
        }
    }
}
