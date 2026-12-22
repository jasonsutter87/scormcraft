//! Assembles the course: reads the package, converts each scene's slides
//! and fills in the course-level settings.

use std::collections::HashMap;

use scormcraft_core::schema::{Course, GlossaryEntry, PlayerConfig, Resource, ResourceType, Scene, Slide, Variable, VariableScope, VariableType};
use scormcraft_core::schema::ScalarValue;
use scormcraft_core::{Id, LocaleKey, MediaSrc, Validate};
use roxmltree::Document;
use serde_json::json;

use crate::archive::{resolve_target, Package};
use crate::ctx::{Layout, Layouts, Notes, Shared};
use crate::error::ImportError;
use crate::media::MediaFiles;
use crate::slide;
use crate::story::{Story, VarType, MAX_SCENES, MAX_SLIDES};
use crate::text::{self, Scheme};
use crate::xml::{self, attr, child, children, descendants};
use crate::Imported;

/// Most XML nodes of all slides, layouts and masters together: they are all
/// kept parsed until the import is done. Real courses have a few thousand a slide.
const MAX_TOTAL_NODES: usize = 4_000_000;
/// Most bytes of JSON the converted course may take.
pub(crate) const MAX_COURSE_BYTES: usize = 64 * 1024 * 1024;
/// Most relationships of one kind read from one file.
const MAX_RELATED: usize = 5_000;
/// Most resources the player lists.
const MAX_RESOURCES: usize = 100;

pub fn build(mut package: Package) -> Result<Imported, ImportError> {
    let pkg = &package;
    let story = Story::read(pkg)?;
    let files = MediaFiles::build(&story, pkg);
    let locale = story.locale.as_deref().and_then(|l| LocaleKey::try_from(l).ok()).unwrap_or_else(|| LocaleKey::try_from("en").expect("valid"));

    // Every slide's text, then its parsed form, so ids can be given out before any is converted.
    let texts: Vec<Vec<String>> =
        story.scenes.iter().map(|s| s.slides.iter().map(|p| pkg.get(p).map(xml::text).unwrap_or_default()).collect()).collect();
    let mut docs: Vec<Vec<Option<Document>>> = Vec::new();
    let mut nodes = 0usize;
    for scene in &texts {
        let mut parsed = Vec::new();
        for t in scene {
            match crate::xml::parse(t) {
                Ok(d) => {
                    count_nodes(&mut nodes, &d, t)?;
                    parsed.push(Some(d));
                }
                Err(roxmltree::Error::NodesLimitReached) => return Err(ImportError::Limit("slide size or nesting")),
                Err(_) => parsed.push(None),
            }
        }
        docs.push(parsed);
    }

    // Slide layouts, whose objects show behind every slide that uses one, and
    // the colour scheme of the master each belongs to. They are counted with
    // the slides, before anything else reads them.
    let master_texts: Vec<(&str, String)> =
        pkg.paths_under("story/slideMasters/").filter(|p| p.ends_with(".xml")).filter_map(|p| Some((p, xml::text(pkg.get(p)?)))).collect();
    let master_docs: HashMap<&str, Document> = parse_counted(&master_texts, &mut nodes)?.into_iter().collect();
    let layout_texts: Vec<(&str, String)> =
        pkg.paths_under("story/slideLayouts/").filter(|p| p.ends_with(".xml")).filter_map(|p| Some((p, xml::text(pkg.get(p)?)))).collect();
    let layout_docs: Vec<(&str, Document)> = parse_counted(&layout_texts, &mut nodes)?;
    let mut schemes = master_schemes(&master_docs);
    let layout_masters = layout_masters(pkg);
    let mut layout_paths: HashMap<String, &str> = HashMap::new();
    for (path, doc) in &layout_docs {
        let root = doc.root_element();
        if root.tag_name().name() == "layout" {
            for g in ["g", "internalG"].iter().filter_map(|k| xml::guid(root, k)) {
                layout_paths.insert(g.to_owned(), path);
            }
        }
    }

    // The course theme is the master most slides are built on; its colours
    // are the theme's palette, and any other master with the same colours
    // writes them as the theme's too.
    let main_master = main_master(&docs, &layout_paths, &layout_masters, &schemes);
    let main_scheme = main_master.as_ref().and_then(|m| schemes.get(m)).or_else(|| schemes.values().min_by(|a, b| a.master.cmp(&b.master))).cloned();
    if let Some(main) = &main_scheme {
        for scheme in schemes.values_mut() {
            scheme.link = scheme.colors == main.colors;
            // Storyline's own feedback master can come without text styles:
            // its layouts' texts then use the project's.
            if scheme.styles.is_empty() {
                scheme.styles.clone_from(&main.styles);
            }
        }
    }
    let main_scheme = main_scheme.map(std::rc::Rc::new);
    let schemes: HashMap<String, std::rc::Rc<Scheme>> = schemes.into_iter().map(|(p, s)| (p, s.into())).collect();
    // A layout's scheme is its master's, shared rather than copied.
    let scheme_of = |path: &str| schemes.get(path).or_else(|| schemes.get(layout_masters.get(path)?));
    let mut layouts: Layouts = HashMap::new();
    for (path, doc) in &layout_docs {
        let root = doc.root_element();
        if root.tag_name().name() != "layout" {
            continue;
        }
        let master = layout_masters.get(*path).and_then(|m| master_docs.get(m.as_str())).map(|d| d.root_element());
        let placeholders = std::rc::Rc::new(crate::slide::placeholders_of(root));
        for g in ["g", "internalG"].iter().filter_map(|k| xml::guid(root, k)) {
            layouts.insert(g.to_owned(), Layout { node: root, scheme: scheme_of(path).cloned(), master, placeholders: placeholders.clone() });
        }
    }

    let mut slide_ids: HashMap<String, Id> = HashMap::new();
    for scene in &docs {
        for doc in scene.iter().flatten() {
            if let Some(g) = attr(doc.root_element(), "g") {
                slide_ids.insert(g.to_owned(), Id::with_prefix("slide"));
            }
        }
    }

    // Which slide comes before and after each, to tell a Next or Previous button trigger that only goes on from one that branches.
    let order: Vec<String> = docs.iter().flatten().flatten().filter_map(|d| attr(d.root_element(), "g").map(str::to_owned)).collect();
    let neighbours = order
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let id = |k: usize| order.get(k).and_then(|g| slide_ids.get(g)).cloned();
            (g.clone(), (i.checked_sub(1).and_then(id), id(i + 1)))
        })
        .collect();

    let mut sh = Shared {
        pkg,
        files: &files,
        media: story.media.iter().map(|m| (m.guid.as_str(), m)).collect(),
        assets: Default::default(),
        notes: Notes::default(),
        locale: locale.clone(),
        vars: story.vars.iter().filter(|v| !v.score).map(|v| (v.guid.clone(), (Id::with_prefix("var"), v.kind))).collect(),
        score_vars: story.vars.iter().filter(|v| v.score).map(|v| (v.guid.clone(), Id::with_prefix("var"))).collect(),
        slides: slide_ids,
        backgrounds: layout_backgrounds(layout_docs.iter().map(|(p, d)| (*p, d)).chain(master_docs.iter().map(|(p, d)| (*p, d))), scheme_of, &layouts),
        pass_score: story.pass_score,
        slide_names: summary_names(pkg),
        slide_media: Vec::new(),
        stand_ins: HashMap::new(),
        neighbours,
        lightbox_slides: Default::default(),
        layout_budget: crate::ctx::MAX_LAYOUT_COPIES,
        layout_work: crate::ctx::MAX_LAYOUT_WORK,
        layout_costs: Default::default(),
        layout_bytes: crate::ctx::MAX_LAYOUT_BYTES,
        layout_sizes: Default::default(),
        behind: Default::default(),
    };

    let mut scenes: Vec<Scene> = Vec::new();
    let mut number = 0;
    for (si, scene) in story.scenes.iter().enumerate() {
        let mut slides: Vec<Slide> = Vec::new();
        for (li, doc) in docs[si].iter().enumerate() {
            number += 1;
            let Some(doc) = doc else {
                sh.notes.add(format!("A slide in \"{}\" could not be read and was skipped.", scene.name));
                continue;
            };
            if doc.root_element().tag_name().name() != "sld" {
                sh.notes.add(format!("{} is not a slide and was skipped.", scene.slides[li]));
                continue;
            }
            sh.slide_media = slide_media(pkg, &scene.slides[li]);
            let root = doc.root_element();
            let layout = attr(root, "layoutG").and_then(|g| layouts.get(g));
            // Theme colours and fonts are the slide's master's.
            slides.extend(text::with_scheme(layout.and_then(|l| l.scheme.as_ref()).or(main_scheme.as_ref()), || slide::convert(&mut sh, root, layout, &layouts, number)));
        }
        if slides.is_empty() {
            continue;
        }
        let name = if scene.name.trim().is_empty() { format!("Scene {}", scenes.len() + 1) } else { scene.name.trim().to_owned() };
        scenes.push(Scene {
            id: Id::with_prefix("scene"),
            name: name.chars().take(scormcraft_core::limits::MAX_NAME).collect(),
            description: None,
            slides,
            transition: None,
            background: None,
            locked: false,
            position: None,
        });
    }
    if scenes.is_empty() {
        return Err(ImportError::Empty);
    }
    if story.cut {
        sh.notes.add(format!("This project is very large: only its first {MAX_SCENES} scenes and {MAX_SLIDES} slides were imported."));
    }
    if story.repeated_slides > 0 {
        sh.notes.add(format!("{} slides are listed more than once in the project and were imported once.", story.repeated_slides));
    }

    // A slide that only shows in a lightbox isn't a stop in the menu.
    for slide in scenes.iter_mut().flat_map(|s| s.slides.iter_mut()).filter(|s| sh.lightbox_slides.contains(s.id())) {
        slide.base.show_in_menu = false;
    }

    let masters = crate::masters::make(&mut scenes, &std::mem::take(&mut sh.behind));
    general_notes(&mut sh, &story, pkg, &texts, &scenes, !schemes.is_empty());
    let mut variables = story.vars.iter().filter_map(|v| variable(&sh, v)).collect::<Vec<_>>();
    // Every quiz course has the score variables; keep the ones a trigger tests.
    let tested = tested_variables(&scenes);
    let mut quizzes = std::collections::BTreeSet::new();
    for v in story.vars.iter().filter(|v| v.score) {
        let Some(id) = sh.score_vars.get(&v.guid).filter(|id| tested.contains(id)) else { continue };
        quizzes.insert(v.name.rsplit_once('.').map_or("", |(quiz, _)| quiz));
        variables.push(Variable { id: id.clone(), name: v.name.clone(), kind: VariableType::Number, default_value: ScalarValue::Number(0.0), scope: VariableScope::Course, system: true });
    }
    if quizzes.len() > 1 {
        sh.notes.add("Triggers test the score of more than one quiz. SCORMCraft keeps one score for the whole course, so they all read that one: check them.".to_owned());
    }
    let player = player_config(&mut sh, pkg);
    let props = core_properties(pkg);

    let (width, height) = story.stage.unwrap_or((960.0, 540.0));
    let title = props.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| "Imported Storyline course".to_owned());
    let mut metadata = json!({
        "title": { (locale.as_str()): title.chars().take(1000).collect::<String>() },
        "language": locale,
        "supportedLocales": [locale],
    });
    if let Some(author) = props.author.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        metadata["author"] = json!(author.chars().take(scormcraft_core::limits::MAX_NAME).collect::<String>());
    }
    for (key, value) in [("createdAt", &props.created), ("updatedAt", &props.modified)] {
        if let Some(v) = value.as_ref().filter(|v| chrono::DateTime::parse_from_rfc3339(v).is_ok()) {
            metadata[key] = json!(v);
        }
    }
    let mut course = json!({
        "id": Id::new(),
        "metadata": metadata,
        "stageSize": { "width": width.round().clamp(320.0, 7680.0) as u32, "height": height.round().clamp(240.0, 4320.0) as u32 },
        "scenes": scenes,
        "slideMasters": masters,
        "variables": variables,
        "player": player,
    });
    if let Some(p) = story.pass_score {
        course["scoring"] = json!({ "passingScore": p });
    }

    if let Some(scheme) = &main_scheme {
        course["theme"] = theme(pkg, scheme);
    }
    let fonts = crate::fonts::attach(&course, &mut sh.assets, &mut sh.notes);
    if !fonts.is_empty() {
        sh.notes.add(format!("Fonts the course uses were added to it from SCORMCraft's open-licence fonts: {}.", fonts.values().filter_map(|f| f["family"].as_str()).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(", ")));
        course["fonts"] = serde_json::Value::Object(fonts);
    }
    // Whatever the file's shape, the converted course must stay storable.
    if serde_json::to_vec(&course)
        .map(|v| v.len())
        .unwrap_or(usize::MAX)
        > MAX_COURSE_BYTES
    {
        return Err(ImportError::Limit("converted course size"));
    }
    let mut notes = std::mem::take(&mut sh.notes);
    let assets = std::mem::take(&mut sh.assets);
    match Course::from_value(course) {
        Ok(course) => {
            let course = readable_text(course, &mut notes);
            Ok(Imported { course, assets: assets.into_assets_from(&mut package), notes: notes.finish() })
        }
        Err(error) => {
            let mut notes = notes.finish();
            notes.push("The converted course failed validation.".into());
            Err(ImportError::Invalid { error, notes })
        }
    }
}

/// The variables a trigger tests or listens to.
fn tested_variables(scenes: &[Scene]) -> std::collections::HashSet<&Id> {
    let mut out = std::collections::HashSet::new();
    for t in scenes.iter().flat_map(|s| &s.slides).flat_map(|s| &s.base.triggers) {
        if let scormcraft_core::schema::TriggerEvent::VariableChange { variable_id } = &t.event {
            out.insert(variable_id);
        }
        for c in &t.conditions {
            out.insert(&c.variable_id);
            out.extend(&c.compare_variable_id);
        }
    }
    out
}

fn variable(sh: &Shared, v: &crate::story::StoryVar) -> Option<Variable> {
    let (id, _) = sh.vars.get(&v.guid)?.clone();
    let (kind, default_value) = match v.kind {
        VarType::Number => (VariableType::Number, ScalarValue::Number(v.value.trim().parse().ok().filter(|n: &f64| n.is_finite()).unwrap_or(0.0))),
        VarType::Text => (VariableType::String, ScalarValue::String(v.value.chars().take(scormcraft_core::limits::MAX_TEXT).collect())),
        VarType::Bool => (VariableType::Boolean, ScalarValue::Bool(v.value.trim().eq_ignore_ascii_case("true"))),
    };
    Some(Variable { id, name: v.name.chars().take(scormcraft_core::limits::MAX_NAME).collect(), kind, default_value, scope: VariableScope::Course, system: false })
}

/// The media files a slide lists in its relationships.
fn slide_media(pkg: &Package, slide_path: &str) -> Vec<String> {
    related(pkg, slide_path, "media")
}

/// Slide names from `docProps/summary.xml`, by slide guid.
fn summary_names(pkg: &Package) -> HashMap<String, String> {
    let Some(bytes) = pkg.get("docProps/summary.xml") else { return HashMap::new() };
    let text = xml::text(bytes);
    let Ok(doc) = crate::xml::parse(&text) else { return HashMap::new() };
    descendants(doc.root_element(), "slide").filter_map(|s| Some((attr(s, "g")?.to_owned(), attr(s, "name")?.to_owned()))).collect()
}

/// Dark text on a dark background turned white, and which slides that was
/// on. Some projects count on Storyline's player or theme to keep such text
/// readable. The backgrounds stay as they are.
fn readable_text(course: Course, notes: &mut Notes) -> Course {
    /// The most slide numbers a note lists.
    const LISTED: usize = 20;
    let mut white = course.clone();
    let slides = scormcraft_a11y::whiten_dark_text(&mut white);
    // Never at the price of a course that can't be opened (a text at its
    // longest has no room for a longer colour).
    if slides.is_empty() || white.check().is_err() {
        return course;
    }
    let mut list = slides.iter().take(LISTED).map(usize::to_string).collect::<Vec<_>>().join(", ");
    if slides.len() > LISTED {
        list.push_str(&format!(" and {} more", slides.len() - LISTED));
    }
    notes.add(format!("Dark text on a dark background was made white so it can be read (slides: {list}). The backgrounds were kept."));
    white
}

/// Notes about the file as a whole.
fn general_notes(sh: &mut Shared, story: &Story, pkg: &Package, texts: &[Vec<String>], scenes: &[Scene], schemed: bool) {
    if story.bank_slides > 0 {
        sh.notes.add(format!("{} slides in question banks were not imported.", story.bank_slides));
    }
    if pkg.paths_under("story/slideMasters/").next().is_some() {
        sh.notes.add("Slide masters: a layout that several slides share became a master (Slides > Slide Master), so changing it changes all of them. Layers, and slides alone on their layout, show its objects as locked copies; so do all slides for objects that do something, such as buttons and what triggers act on.");
    }
    let themed = texts.iter().flatten().any(|t| t.contains("schemeClr") || t.contains("=&quot;dk") || t.contains("=&quot;lt") || t.contains("=&quot;accent"));
    if themed && !schemed {
        sh.notes.add("Colours Storyline takes from the theme were replaced with approximate fixed colours.");
    } else if themed {
        sh.notes.add("Colours Storyline takes from the theme became the course theme's colours, so they follow it; lighter and darker variants, and the colours of other masters, are fixed colours.");
    }
    let generated = scenes.iter().flat_map(|s| &s.slides).any(|s| s.base.audio.as_ref().is_some_and(|a| !a.generated.is_empty()));
    if generated {
        sh.notes.add("AI narration was kept as audio, with its script and ElevenLabs voice id, so it can be regenerated.");
    }
}

#[derive(Default)]
struct CoreProps {
    title: Option<String>,
    author: Option<String>,
    created: Option<String>,
    modified: Option<String>,
}

fn core_properties(pkg: &Package) -> CoreProps {
    let mut props = CoreProps::default();
    let Some(rels) = pkg.get("_rels/.rels") else { return props };
    let text = xml::text(rels);
    let Ok(doc) = crate::xml::parse(&text) else { return props };
    let path = descendants(doc.root_element(), "Relationship")
        .find(|r| r.attribute("Type").is_some_and(|t| t.ends_with("core-properties")))
        .and_then(|r| resolve_target("_rels/.rels", r.attribute("Target")?));
    let Some(bytes) = path.and_then(|p| pkg.get(&p)) else { return props };
    let text = xml::text(bytes);
    let Ok(doc) = crate::xml::parse(&text) else { return props };
    let read = |name: &str| doc.root_element().children().find(|c| c.is_element() && c.tag_name().name() == name).and_then(|c| c.text()).map(|t| t.trim().to_owned());
    props.title = read("title");
    props.author = read("creator");
    props.created = read("created");
    props.modified = read("modified");
    props
}

/// Adds a parsed file to the count of nodes (and attributes, which take as
/// much) kept for the whole import.
fn count_nodes(nodes: &mut usize, doc: &Document, text: &str) -> Result<(), ImportError> {
    *nodes = nodes.saturating_add(doc.root().descendants().len()).saturating_add(scormcraft_core::xml_guard::xml_extra(text));
    if *nodes > MAX_TOTAL_NODES {
        return Err(ImportError::Limit("number of objects in the project"));
    }
    Ok(())
}

/// Parses layouts or masters, stopping at the limit; a file that can't be read is left out.
fn parse_counted<'a>(texts: &'a [(&'a str, String)], nodes: &mut usize) -> Result<Vec<(&'a str, Document<'a>)>, ImportError> {
    let mut out = Vec::new();
    for (path, text) in texts {
        let Ok(doc) = crate::xml::parse(text) else { continue };
        count_nodes(nodes, &doc, text)?;
        out.push((*path, doc));
    }
    Ok(out)
}

/// Slide background colours by layout guid. A layout that paints none has
/// its master's.
fn layout_backgrounds<'a>(docs: impl Iterator<Item = (&'a str, &'a Document<'a>)>, scheme_of: impl Fn(&str) -> Option<&'a std::rc::Rc<Scheme>>, layouts: &Layouts) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for (path, doc) in docs {
        text::with_scheme(scheme_of(path), || {
            for n in doc.descendants().filter(|n| n.is_element() && matches!(n.tag_name().name(), "layout" | "master")) {
                out.extend(slide::layout_background(n));
            }
        });
    }
    for (g, layout) in layouts {
        if out.contains_key(g) {
            continue;
        }
        let inherited = layout.master.and_then(|m| ["g", "internalG"].iter().filter_map(|k| xml::guid(m, k)).find_map(|mg| out.get(mg).cloned()));
        if let Some(c) = inherited {
            out.insert(g.clone(), c);
        }
    }
    out
}

/// Each master's colour scheme, by the master's path.
fn master_schemes(masters: &HashMap<&str, Document>) -> HashMap<String, Scheme> {
    let scheme = |doc: &Document| doc.descendants().find(|n| n.is_element() && n.tag_name().name() == "master").and_then(Scheme::of_master);
    masters.iter().filter_map(|(path, doc)| Some(((*path).to_owned(), Scheme { master: (*path).to_owned(), ..scheme(doc)? }))).collect()
}

/// The master each layout belongs to, by the paths of both.
fn layout_masters(pkg: &Package) -> HashMap<String, String> {
    let masters: Vec<&str> = pkg.paths_under("story/slideMasters/").filter(|p| p.ends_with(".xml")).collect();
    masters.into_iter().flat_map(|m| related(pkg, m, "slideLayout").into_iter().map(move |l| (l, m.to_owned()))).collect()
}

/// The master the most slides are built on (the first, when they tie).
fn main_master(docs: &[Vec<Option<Document>>], layout_paths: &HashMap<String, &str>, masters: &HashMap<String, String>, schemes: &HashMap<String, Scheme>) -> Option<String> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for doc in docs.iter().flatten().flatten() {
        let scheme = attr(doc.root_element(), "layoutG").and_then(|g| layout_paths.get(g)).and_then(|p| schemes.get(masters.get(*p)?));
        if let Some(s) = scheme {
            *count.entry(s.master.as_str()).or_default() += 1;
        }
    }
    count.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(a.0))).map(|(m, _)| m.to_owned())
}

/// The course theme: the master's colours as the palette (`var(--pd-accent1)`
/// and the like reach them), the roles filled from the ones a Storyline theme
/// uses for them, and the heading and body fonts.
fn theme(pkg: &Package, scheme: &Scheme) -> serde_json::Value {
    let name = pkg
        .paths_under("story/theme/")
        .filter(|p| p.ends_with(".xml"))
        .find_map(|p| {
            let text = xml::text(pkg.get(p)?);
            let doc = crate::xml::parse(&text).ok()?;
            attr(doc.root_element(), "name").map(|n| n.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|n| !n.is_empty())
        })
        .unwrap_or_else(|| "Storyline theme".to_owned());
    let mut palette = serde_json::Map::new();
    for (k, v) in &scheme.colors {
        let key = k.to_ascii_lowercase();
        if scormcraft_core::types::is_theme_color_key(&key) && palette.len() < scormcraft_core::schema::MAX_PALETTE {
            palette.insert(key, json!(v));
        }
    }
    let mut colors = serde_json::Map::new();
    let roles = [
        ("primary", "accent1"),
        ("secondary", "accent2"),
        ("accent", "accent3"),
        ("background", "lt1"),
        ("surface", "lt2"),
        ("text", "dk1"),
        ("textLight", "dk2"),
        ("success", "correct"),
        ("error", "incorrect"),
    ];
    for (role, from) in roles {
        if let Some(c) = scheme.colors.get(from) {
            colors.insert(role.to_owned(), json!(c));
        }
    }
    colors.insert("palette".to_owned(), serde_json::Value::Object(palette));
    let mut fonts = serde_json::Map::new();
    let family = |f: &Option<String>| f.as_deref().map(|f| f.chars().take(scormcraft_core::limits::MAX_NAME).collect::<String>());
    if let Some(f) = family(&scheme.major) {
        fonts.insert("heading".to_owned(), json!(f));
    }
    if let Some(f) = family(&scheme.minor) {
        fonts.insert("body".to_owned(), json!(f));
    }
    let mut theme = json!({ "id": "storyline", "name": name.chars().take(scormcraft_core::limits::MAX_NAME).collect::<String>(), "colors": colors });
    if !fonts.is_empty() {
        // The theme's two fonts are both set, or neither.
        let body = fonts.get("body").or_else(|| fonts.get("heading")).cloned();
        let heading = fonts.get("heading").or(body.as_ref()).cloned();
        theme["fonts"] = json!({ "heading": heading, "body": body });
    }
    theme
}

/// The targets of a part's relationships of one type.
fn related(pkg: &Package, part: &str, kind: &str) -> Vec<String> {
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    let Some(bytes) = pkg.get(&format!("{dir}/_rels/{file}.rels")) else { return Vec::new() };
    let text = xml::text(bytes);
    let Ok(doc) = crate::xml::parse(&text) else { return Vec::new() };
    descendants(doc.root_element(), "Relationship")
        .filter(|r| r.attribute("Type") == Some(kind))
        .take(MAX_RELATED)
        .filter_map(|r| resolve_target(part, r.attribute("Target")?))
        .collect()
}

/// Player settings: which controls show, the resources list and the glossary.
fn player_config(sh: &mut Shared, pkg: &Package) -> PlayerConfig {
    let mut cfg = PlayerConfig::default();
    let Some(bytes) = pkg.get("story/playerProps.xml") else { return cfg };
    let text = xml::text(bytes);
    let Ok(doc) = crate::xml::parse(&text) else { return cfg };
    let root = doc.root_element();
    let flag = |name: &str| {
        root.descendants()
            .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case(name))
            .and_then(|n| n.text())
            .and_then(|t| match t.trim().to_ascii_lowercase().as_str() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            })
    };
    cfg.show_captions = flag("showclosedcaptionscontrol").unwrap_or(cfg.show_captions);
    cfg.show_volume = flag("showvolumecontrol").unwrap_or(cfg.show_volume);
    cfg.show_seekbar = flag("showseekbar").unwrap_or(cfg.show_seekbar);
    cfg.show_playback_speed = flag("showplaybackspeedcontrol").unwrap_or(cfg.show_playback_speed);
    let tab = |name: &str| descendants(root, "listitem").find(|n| n.attribute("name") == Some(name)).and_then(|n| n.attribute("value")).map(|v| v == "true");
    cfg.show_resources = tab("resources").unwrap_or(false);
    cfg.show_glossary = tab("glossary").unwrap_or(false);

    if let Some(items) = child(root, "resources").and_then(|r| child(r, "items")) {
        for item in children(items, "item") {
            let title = attr(item, "title").unwrap_or_default().to_owned();
            let url = attr(item, "url").filter(|u| u.starts_with("https://"));
            match (url.and_then(|u| MediaSrc::try_from(u).ok()), title.is_empty()) {
                (Some(url), false) if cfg.resources.len() < MAX_RESOURCES => cfg.resources.push(Resource {
                    id: Id::with_prefix("resource"),
                    title: title.chars().take(scormcraft_core::limits::MAX_NAME).collect(),
                    url: Some(url),
                    asset_id: None,
                    kind: ResourceType::Link,
                }),
                _ => sh.notes.count("resources that are not titled https:// links were skipped"),
            }
        }
    }
    if let Some(terms) = child(root, "glossary").and_then(|g| child(g, "terms")) {
        for term in children(terms, "term") {
            let (Some(name), Some(def)) = (attr(term, "name"), attr(term, "definition")) else { continue };
            if cfg.glossary.len() < scormcraft_core::limits::MAX_ITEMS {
                cfg.glossary.push(GlossaryEntry {
                    term: name.chars().take(scormcraft_core::limits::MAX_NAME).collect(),
                    definition: def.chars().take(scormcraft_core::limits::MAX_TEXT).collect(),
                });
            }
        }
    }
    cfg
}
