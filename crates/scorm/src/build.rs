//! Turns a parsed manifest and its package into a SCORMCraft course.
//!
//! The organization tree becomes scenes: every top-level item that has
//! children is a scene of its own (its descendants flattened in course
//! order), and consecutive top-level items without children share one scene
//! named after the course. Each launchable resource then becomes one or more
//! slides, depending on what it holds.

use scormcraft_core::limits::MAX_ITEMS;
use serde_json::Value;

use crate::notes::Notes;
use crate::archive::Package;
use crate::assets::{AssetSink, ImportAsset};
use crate::error::ImportError;
use crate::html::{self, Outcome};
use crate::manifest::{Item, Manifest, Resource};
use crate::model::{self, Draft};
use crate::preserve;
use crate::qti;

/// The most scenes a course may hold.
pub(crate) const MAX_SCENES: usize = 100;

/// The most slides an import converts. Past this the remaining items are left
/// out, so a manifest with thousands of items costs no more than one with
/// this many.
pub const MAX_IMPORT_SLIDES: usize = 1_000;

/// The most launch-page bytes an import converts, counted once per item that
/// points at a page, however many items share it. Items past it keep their
/// title and lose their content. Real courses use a small fraction of it.
pub const MAX_CONVERT_BYTES: u64 = 64 * 1024 * 1024;

/// What a finished conversion produced, before validation.
pub struct Built {
    pub course: Value,
    pub assets: Vec<ImportAsset>,
    pub notes: Notes,
}

/// Conversion state shared by every resource converter.
pub(crate) struct Ctx<'a> {
    pub pkg: &'a Package,
    pub manifest: &'a Manifest,
    pub locale: String,
    pub assets: AssetSink,
    pub notes: Notes,
    pub pools: Vec<Value>,
    pub has_quiz: bool,
    /// Recently parsed launch pages, by path.
    pub parsed: Vec<(String, std::rc::Rc<html::Parsed>)>,
    /// Pages parsed so far.
    pub parses: usize,
    /// Bytes of launch pages converted so far, counted per item.
    pub work: u64,
    /// Set once the work budget ran out, so it is said once.
    pub work_said: bool,
}

impl<'a> Ctx<'a> {
    pub(crate) fn new(pkg: &'a Package, manifest: &'a Manifest) -> Self {
        Ctx {
            pkg,
            manifest,
            locale: model::locale_or_en(manifest.language.as_deref().unwrap_or("")),
            assets: AssetSink::default(),
            notes: manifest.notes.clone().into(),
            pools: Vec::new(),
            has_quiz: false,
            parsed: Vec::new(),
            parses: 0,
            work: 0,
            work_said: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn for_tests(pkg: &'a Package, manifest: &'a Manifest) -> Self {
        Ctx { pkg, manifest, locale: "en".into(), assets: AssetSink::default(), notes: Notes::default(), pools: Vec::new(), has_quiz: false, parsed: Vec::new(), parses: 0, work: 0, work_said: false }
    }
}

pub fn build(pkg: &Package, manifest: &Manifest) -> Result<Built, ImportError> {
    let mut cx = Ctx::new(pkg, manifest);
    let course_title = manifest.title.clone().unwrap_or_default();

    let mut scenes: Vec<Value> = Vec::new();
    let mut loose: Vec<Value> = Vec::new();
    let mut produced = 0usize;
    for item in &manifest.items {
        if produced >= MAX_IMPORT_SLIDES {
            cx.notes.push(format!("Only the first {MAX_IMPORT_SLIDES} slides were imported."));
            break;
        }
        let slides = cx.item_slides(item, &mut produced);
        if item.children.is_empty() {
            loose.extend(slides);
        } else {
            flush_loose(&mut scenes, &mut loose, &course_title);
            push_scene(&mut cx.notes, &mut scenes, &item.title, slides);
        }
    }
    flush_loose(&mut scenes, &mut loose, &course_title);
    if scenes.is_empty() {
        return Err(ImportError::Empty);
    }
    if scenes.len() > MAX_SCENES {
        cx.notes.push(format!("Only the first {MAX_SCENES} scenes were imported."));
        scenes.truncate(MAX_SCENES);
    }

    let pass_percent = manifest.mastery.or_else(|| first_mastery(&manifest.items));
    let course = model::course(Draft {
        title: course_title,
        description: manifest.description.clone(),
        locale: cx.locale.clone(),
        scenes,
        pools: std::mem::take(&mut cx.pools),
        pass_percent,
        has_quiz: cx.has_quiz,
    });
    Ok(Built { course, assets: cx.assets.into_assets(), notes: cx.notes })
}

fn first_mastery(items: &[Item]) -> Option<f64> {
    items.iter().find_map(|i| i.mastery.or_else(|| first_mastery(&i.children)))
}

fn flush_loose(scenes: &mut Vec<Value>, loose: &mut Vec<Value>, course_title: &str) {
    if !loose.is_empty() {
        let name = if course_title.trim().is_empty() { "Course" } else { course_title };
        let slides = std::mem::take(loose);
        scenes.push(model::scene(name, cap(slides)));
    }
}

pub(crate) fn push_scene(notes: &mut Notes, scenes: &mut Vec<Value>, name: &str, slides: Vec<Value>) {
    if slides.is_empty() {
        return;
    }
    if slides.len() > MAX_ITEMS {
        notes.push(format!("Scene \"{}\" was cut to its first {MAX_ITEMS} slides.", model::clip(name, 80)));
    }
    scenes.push(model::scene(name, cap(slides)));
}

fn cap(mut slides: Vec<Value>) -> Vec<Value> {
    slides.truncate(MAX_ITEMS);
    slides
}

/// How a resource's launch file is converted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Qti,
    Html,
    Image,
    Video,
    Audio,
    Other,
}

pub(crate) fn classify(res: &Resource) -> Kind {
    if res.kind.to_ascii_lowercase().contains("qti") {
        return Kind::Qti;
    }
    res.href.as_deref().map_or(Kind::Other, classify_path)
}

/// What a file is, by its extension.
pub(crate) fn classify_path(href: &str) -> Kind {
    let ext = href.split(['?', '#']).next().and_then(|h| h.rsplit_once('.')).map(|(_, e)| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("html" | "htm" | "xhtml") => Kind::Html,
        Some("png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "avif") => Kind::Image,
        Some("mp4" | "m4v" | "webm" | "ogv" | "mov") => Kind::Video,
        Some("mp3" | "wav" | "oga" | "m4a" | "aac") => Kind::Audio,
        _ => Kind::Other,
    }
}

impl Ctx<'_> {
    /// Slides for an item and, in order, everything beneath it.
    fn item_slides(&mut self, item: &Item, produced: &mut usize) -> Vec<Value> {
        let mut slides = Vec::new();
        if *produced >= MAX_IMPORT_SLIDES {
            return slides;
        }
        if let Some(res) = item.resource_ref.as_deref().and_then(|r| self.manifest.resource(r)) {
            let own = self.resource_slides(&item.title, res, MAX_IMPORT_SLIDES - *produced);
            *produced += own.len();
            slides.extend(own);
        }
        for child in &item.children {
            scormcraft_core::deadline::check();
            if *produced >= MAX_IMPORT_SLIDES {
                break;
            }
            slides.extend(self.item_slides(child, produced));
        }
        slides
    }

    /// The launch file as a package path that exists.
    fn launch_path(&self, res: &Resource) -> Option<String> {
        let href = res.href.as_deref()?.split(['?', '#']).next()?;
        self.pkg.resolve_key(href).map(str::to_owned)
    }

    /// One quiz slide per QTI question in the resource, at most `room`.
    fn qti_slides(&mut self, title: &str, res: &Resource, room: usize) -> Vec<Value> {
        // A Common Cartridge gives a quiz no address, only its file.
        let Some(href) = res.href.as_deref().or_else(|| res.files.iter().map(String::as_str).find(|f| f.to_ascii_lowercase().ends_with(".xml"))) else {
            self.notes.push(format!("QTI resource {} has no launch file.", res.identifier));
            return Vec::new();
        };
        // What the files it lists take comes out of the same budget as the pages.
        let parsed = qti::load(self.pkg, href, &self.locale, MAX_CONVERT_BYTES.saturating_sub(self.work));
        self.work = self.work.saturating_add(parsed.bytes);
        self.notes.append(parsed.notes);
        let many = parsed.questions.len() > 1;
        let slides: Vec<Value> = parsed
            .questions
            .iter()
            .take(room)
            .enumerate()
            .map(|(i, q)| {
                let name = if many && q.name == "Question" { format!("{title} {}", i + 1) } else { q.name.clone() };
                model::quiz_slide(&name, &q.question)
            })
            .collect();
        self.has_quiz |= !slides.is_empty();
        slides
    }

    /// Counts a page against the work budget; true when it is spent.
    fn over_budget(&mut self, path: &str) -> bool {
        self.work = self.work.saturating_add(self.pkg.get(path).map_or(0, |b| b.len() as u64));
        if self.work <= MAX_CONVERT_BYTES {
            return false;
        }
        if !self.work_said {
            self.work_said = true;
            self.notes.push("This package is very large, so the pages after the first few were kept as titles only.");
        }
        true
    }

    /// Slides for one launchable resource, at most `room` of them.
    fn resource_slides(&mut self, title: &str, res: &Resource, room: usize) -> Vec<Value> {
        if res.kind.to_ascii_lowercase().contains("basiclti") {
            // A Common Cartridge's link to another tool: nothing of the course.
            self.notes.push(format!("\"{}\" is a link that only an LMS can open, so it was left out.", model::clip(title, 80)));
            return Vec::new();
        }
        let kind = classify(res);
        let over = matches!(kind, Kind::Html | Kind::Qti) && self.launch_path(res).is_some_and(|p| self.over_budget(&p));
        let slides = match (kind, self.launch_path(res)) {
            _ if over => Vec::new(),
            (Kind::Qti, _) => {
                let slides = self.qti_slides(title, res, room);
                match (slides.is_empty(), self.launch_path(res)) {
                    (true, Some(path)) => preserve::unsupported_file(self, title, &path),
                    _ => slides,
                }
            }
            (Kind::Html, Some(_)) if preserve::is_storyline_output(self.pkg) => preserve::storyline_output(self, title),
            (Kind::Html, Some(path)) => match html::convert(self, title, &path, room) {
                Outcome::Slides(slides) => slides,
                Outcome::Preserve(why) => {
                    self.notes.push(format!("\"{}\" could not be converted natively: {why}.", model::clip(title, 60)));
                    preserve::page(self, title, &path)
                }
            },
            (Kind::Image | Kind::Video | Kind::Audio, Some(path)) => preserve::media(self, title, &path, kind),
            (_, Some(path)) => preserve::unsupported_file(self, title, &path),
            (_, None) => {
                if res.href.is_some() {
                    self.notes.push(format!("\"{}\" refers to a file that is not in the package.", model::clip(title, 60)));
                }
                Vec::new()
            }
        };
        if slides.is_empty() {
            let block = model::centered(model::title_block(&self.locale, title));
            return vec![model::content_slide(title, &[block], None)];
        }
        slides
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::archive::testing::zip_of;

    pub const MANIFEST: &str = r#"<?xml version="1.0"?>
<manifest xmlns="http://www.imsproject.org/xsd/imscp_rootv1p1p2" xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_rootv1p2">
 <metadata><schema>ADL SCORM</schema><schemaversion>1.2</schemaversion></metadata>
 <organizations default="o"><organization identifier="o"><title>Safety 101</title>
  <item identifier="i1" identifierref="r1"><title>Welcome</title></item>
  <item identifier="mod"><title>Module A</title>
    <item identifier="i2" identifierref="r2"><title>Lesson</title></item>
    <item identifier="i3" identifierref="r2"><title>Again</title></item>
  </item>
 </organization></organizations>
 <resources>
  <resource identifier="r1" type="webcontent" adlcp:scormtype="sco" href="a.html"><file href="a.html"/></resource>
  <resource identifier="r2" type="webcontent" adlcp:scormtype="sco" href="b.html"><file href="b.html"/></resource>
 </resources>
</manifest>"#;

    pub fn package(extra: &[(&str, &[u8])]) -> Vec<u8> {
        let mut files: Vec<(&str, &[u8])> = vec![("imsmanifest.xml", MANIFEST.as_bytes())];
        files.extend_from_slice(extra);
        zip_of(&files)
    }

    #[test]
    fn a_storyline_published_package_keeps_its_media_and_says_to_import_the_story_file() {
        let imported = crate::import(&package(&[
            ("a.html", b"<html><script src=\"html5/lib/scripts/bootstrapper.min.js\"></script></html>"),
            ("b.html", b"<html></html>"),
            ("html5/lib/scripts/bootstrapper.min.js", b"js"),
            ("html5/data/css/output.min.css", b"css"),
            ("story_content/user.js", b"js"),
            ("story_content/intro.mp4", b"video"),
            ("story_content/logo.png", b"png"),
            ("lms/scormdriver.js", b"js"),
        ]))
        .unwrap();
        let mut kept: Vec<&str> = imported.assets.iter().map(|a| a.source_path.as_str()).collect();
        kept.sort();
        assert_eq!(kept, ["story_content/intro.mp4", "story_content/logo.png"], "no scripts or styles are carried over");
        let said: Vec<&String> = imported.notes.iter().filter(|n| n.contains("published from Articulate Storyline")).collect();
        assert_eq!(said.len(), 1, "{:?}", imported.notes);
        assert!(said[0].contains("import the .story file") && said[0].contains("2 picture, video and audio"), "{}", said[0]);
        let json = serde_json::to_string(&imported.course).unwrap();
        assert!(json.contains("original .story file") && !json.contains("bootstrapper"), "{json}");
    }

    #[test]
    fn items_become_scenes_and_slides() {
        let imported = crate::import(&package(&[("a.html", b"<p>a</p>"), ("b.html", b"<p>b</p>")])).unwrap();
        let c = &imported.course;
        assert_eq!(c.scenes.len(), 2);
        assert_eq!(c.scenes[0].name, "Safety 101");
        assert_eq!(c.scenes[0].slides.len(), 1);
        assert_eq!(c.scenes[1].name, "Module A");
        assert_eq!(c.scenes[1].slides.len(), 2);
    }

    #[test]
    fn qti_resources_become_quiz_slides() {
        let manifest = MANIFEST.replace(r#"type="webcontent" adlcp:scormtype="sco" href="b.html""#, r#"type="imsqti_item_xmlv2p1" href="b.xml""#);
        let q = r#"<assessmentItem identifier="q" title="Q"><responseDeclaration identifier="R"><correctResponse><value>A</value></correctResponse></responseDeclaration>
          <itemBody><choiceInteraction responseIdentifier="R"><prompt>Pick</prompt><simpleChoice identifier="A">x</simpleChoice><simpleChoice identifier="B">y</simpleChoice></choiceInteraction></itemBody></assessmentItem>"#;
        let z = zip_of(&[("imsmanifest.xml", manifest.as_bytes()), ("a.html", b"<p>a</p>"), ("b.xml", q.as_bytes())]);
        let got = crate::import(&z).unwrap();
        let quiz = got.course.scenes[1].slides.iter().filter(|s| matches!(s.kind, scormcraft_core::schema::SlideKind::Quiz { .. })).count();
        assert_eq!(quiz, 2);
    }

    #[test]
    fn html_pages_become_text_slides() {
        let z = package(&[("a.html", b"<body><h1>Hi</h1><p>First page</p></body>"), ("b.html", b"<body><p>Second</p></body>")]);
        let got = crate::import(&z).unwrap();
        let json = serde_json::to_string(&got.course).unwrap();
        assert!(json.contains("First page") && json.contains("Second"));
        assert!(got.assets.is_empty());
    }

    #[test]
    fn interactive_pages_are_embedded_and_unknown_files_kept() {
        let manifest = MANIFEST.replace(r#"href="b.html""#, r#"href="b.swf""#);
        let z = zip_of(&[
            ("imsmanifest.xml", manifest.as_bytes()),
            ("a.html", b"<body><script>run()</script><img src=\"i.png\"></body>"),
            ("i.png", b"p"),
            ("b.swf", b"f"),
        ]);
        let got = crate::import(&z).unwrap();
        let json = serde_json::to_string(&got.course).unwrap();
        assert!(json.contains("\"embed\""));
        assert!(json.contains("b.swf"));
        let names: Vec<_> = got.assets.iter().map(|a| a.name.as_str()).collect();
        assert!(names.contains(&"i.png") && names.contains(&"b.swf"), "{names:?}");
        assert!(got.notes.len() >= 3);
    }

    fn many_items_package(items: usize, page: &str) -> Vec<u8> {
        let mut m = String::from(r#"<?xml version="1.0"?><manifest xmlns="http://www.imsproject.org/xsd/imscp_rootv1p1p2"><organizations default="o"><organization identifier="o"><title>Big</title>"#);
        for i in 0..items {
            m.push_str(&format!(r#"<item identifier="i{i}" identifierref="r"><title>Item {i}</title></item>"#));
        }
        m.push_str(r#"</organization></organizations><resources><resource identifier="r" type="webcontent" href="p.html"><file href="p.html"/></resource></resources></manifest>"#);
        zip_of(&[("imsmanifest.xml", m.as_bytes()), ("p.html", page.as_bytes())])
    }

    #[test]
    fn an_import_ends_when_its_time_is_up() {
        let z = many_items_package(500, "<body><p>Some text.</p></body>");
        let got = scormcraft_core::deadline::within(std::time::Duration::ZERO, || crate::import(&z));
        assert!(matches!(got, Err(scormcraft_core::deadline::TooSlow)));
    }

    #[test]
    fn thousands_of_items_over_one_page_stop_at_the_slide_limit_in_bounded_time() {
        let page = format!("<body>{}</body>", "<p>Some paragraph of text for the page.</p>".repeat(8_000));
        let z = many_items_package(5_000, &page);
        let start = std::time::Instant::now();
        let got = crate::import(&z).unwrap();
        let slides: usize = got.course.scenes.iter().map(|s| s.slides.len()).sum();
        assert!(slides <= super::MAX_IMPORT_SLIDES, "{slides}");
        assert!(got.notes.iter().any(|n| n.contains("Only the first")), "{:?}", got.notes);
        assert!(start.elapsed().as_secs() < 30, "took {:?}", start.elapsed());
    }

    #[test]
    fn items_that_share_a_page_parse_it_once() {
        let page = "<body><p>Shared</p></body>";
        let z = many_items_package(40, page);
        let pkg = crate::archive::Package::read(&z).unwrap();
        let manifest = crate::manifest::read(&pkg).unwrap();
        let mut cx = super::Ctx::for_tests(&pkg, &manifest);
        let mut produced = 0;
        for item in &manifest.items {
            let _ = cx.item_slides(item, &mut produced);
        }
        assert_eq!(cx.parses, 1);
        assert_eq!(produced, 40);
    }

    #[test]
    fn pages_past_the_work_budget_keep_their_titles_only() {
        let z = many_items_package(3, "<body><p>Hello</p></body>");
        let pkg = crate::archive::Package::read(&z).unwrap();
        let manifest = crate::manifest::read(&pkg).unwrap();
        let mut cx = super::Ctx::for_tests(&pkg, &manifest);
        cx.work = super::MAX_CONVERT_BYTES;
        let mut produced = 0;
        let slides = cx.item_slides(&manifest.items[0], &mut produced);
        assert_eq!(slides.len(), 1);
        assert_eq!(cx.parses, 0);
        assert!(cx.notes.iter().any(|n| n.contains("titles only")));
    }

    /// Imports, with the time it took; far above what it needs, so a slow machine passes.
    fn quick(z: &[u8]) -> crate::Imported {
        let start = std::time::Instant::now();
        let got = crate::import(z).unwrap();
        assert!(start.elapsed().as_secs() < 30, "took {:?}", start.elapsed());
        got
    }

    #[test]
    fn one_page_makes_no_more_slides_than_an_import_may_have() {
        let z = package(&[("a.html", format!("<body>{}</body>", "<img src=i.png>".repeat(50_000)).as_bytes()), ("b.html", b"<p>b</p>"), ("i.png", b"p")]);
        let got = quick(&z);
        assert!(got.course.slides().count() <= super::MAX_IMPORT_SLIDES);
        assert!(got.notes.iter().any(|n| n.contains("a.html is very long")), "{:?}", got.notes);
    }

    #[test]
    fn a_page_that_names_many_missing_files_adds_few_notes() {
        let page: String = (0..20_000).map(|i| format!("<img src=gone{i}.png>")).collect();
        let got = quick(&package(&[("a.html", format!("<p>x</p>{page}").as_bytes()), ("b.html", b"<p>b</p>")]));
        assert!(got.notes.len() < 200, "{}", got.notes.len());
    }

    #[test]
    fn a_tag_with_an_endless_list_of_attributes_is_not_parsed() {
        let attrs: String = (0..200_000).map(|i| format!(" a{i}")).collect();
        let got = quick(&package(&[("a.html", format!("<p{attrs}>x</p>").as_bytes()), ("b.html", b"<p>b</p>")]));
        assert!(got.notes.iter().any(|n| n.contains("a.html")), "{:?}", got.notes);
    }

    #[test]
    fn empty_package_is_refused() {
        let z = zip_of(&[("imsmanifest.xml", br#"<manifest><organizations><organization><title>T</title></organization></organizations></manifest>"#)]);
        assert!(matches!(crate::import(&z), Err(crate::ImportError::Empty)));
    }
}
