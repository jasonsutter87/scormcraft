//! Saving part of a course as a theme: the slide on screen as a template, the
//! course's components, and its colours and fonts. It goes into a new theme,
//! or one the organisation imported or made before, whose version goes up.
//! The theme is built here as a `.scormcrafttheme` file and imported like any
//! other, so it meets the same checks, and the file can be shared.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use scormcraft_core::schema::{BlockKind, ButtonActionType, Course, FontSource, HotspotActionType, Slide, ThemePackRef};
use scormcraft_core::{Id, Validate};
use scormcraft_edit::{for_each_block_mut, with_fresh_ids, Op};
use scormcraft_theme_packs::{from_locale, parse_version, preview_course, archive::to_zip, Package, PackTemplate, TemplateCategory, ThemePack, FORMAT_VERSION};

use super::dialog::Dialog;
use super::themes::{PackState, Packs};
use super::ui::Ui;
use super::Doc;
use crate::api;
use crate::i18n::tr;
use crate::trf;

/// A theme id from `name`, and one no theme in `taken` has.
fn free_id(name: &str, taken: &[String]) -> String {
    let mut id = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c);
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    id.truncate(50);
    let id = id.trim_matches('-');
    let id = if id.is_empty() { "theme" } else { id };
    (1..).map(|n| if n == 1 { id.to_owned() } else { format!("{id}-{n}") }).find(|i| !taken.contains(i)).unwrap_or_default()
}

/// `slide` as it can stand in any course: without its notes and sound, its
/// master's objects made its own, and nothing pointing at other slides.
fn template_slide(course: &Course, slide: &Slide) -> Slide {
    let mut s = slide.clone();
    if let Some(m) = s.base.slide_master_id.take().and_then(|id| course.slide_masters.iter().find(|m| m.id == id)) {
        let mut blocks: Vec<_> = m.blocks.iter().map(with_fresh_ids).collect();
        blocks.append(&mut s.base.blocks);
        s.base.blocks = blocks;
        if s.base.background.is_none() && s.base.background_stack.is_none() {
            s.base.background = m.background.clone();
        }
    }
    s.base.notes = None;
    s.base.audio = None;
    s.base.tts = None;
    s.base.screen_recording = None;
    s.base.navigation = None;
    s.base.completion_rule = None;
    // A layout (`Layout: steps`) lays out whole courses; this is a template.
    for b in &mut s.base.blocks {
        if b.base.name.as_deref().is_some_and(|n| scormcraft_theme_packs::layout::category_named(n).is_some()) {
            b.base.name = None;
        }
    }
    let mut alone = preview_course(&s, &course.theme, &course.fonts, course.components.clone(), course.stage_size);
    unlink(&mut alone);
    let mut out = alone.slides().next().cloned().unwrap_or(s);
    // What is left to point elsewhere is in its triggers (other slides, the
    // course's variables).
    if alone.check().is_err() {
        out.base.triggers.clear();
    }
    out
}

/// Let go of other slides and variables in the buttons, hotspots and sliders.
fn unlink(course: &mut Course) {
    for_each_block_mut(course, &mut |b| match &mut b.kind {
        BlockKind::Button { action, .. } if action.as_ref().is_some_and(|a| a.kind == ButtonActionType::GoToSlide) => *action = None,
        BlockKind::Hotspot { action, .. } if action.as_ref().is_some_and(|a| a.kind == HotspotActionType::GoToSlide) => *action = None,
        BlockKind::Slider { variable_id, .. } | BlockKind::Dial { variable_id, .. } => *variable_id = None,
        _ => {}
    });
}

/// What goes into the theme.
struct Picked {
    /// The slide, its name and what kind it is.
    slide: Option<(Id, String, TemplateCategory)>,
    components: Vec<Id>,
}

/// `base` with the picked parts of `course` in it.
fn fill(mut pack: ThemePack, course: &Course, picked: &Picked) -> ThemePack {
    let locale = course.metadata.language.to_string();
    let mut own = course.clone();
    unlink(&mut own);
    let wanted = own.components.iter().filter(|c| picked.components.contains(&c.id)).cloned();
    let mut components: Vec<_> = wanted.collect();
    let mut slide = None;
    if let Some((id, name, category)) = &picked.slide {
        if let Some(s) = course.find_slide(id) {
            slide = Some((template_slide(course, s), name.trim(), *category));
        }
    }
    // Components the slide and the picked ones are made of come along.
    let all = ThemePack { components: own.components.clone(), ..pack.clone() };
    let inside = components.iter().flat_map(|c| &c.blocks).chain(slide.iter().flat_map(|(s, ..)| s.all_blocks()));
    for c in all.components_in(inside) {
        if components.iter().all(|x| x.id != c.id) {
            components.push(c);
        }
    }
    for c in components {
        let c = from_locale(&c, &locale);
        match pack.components.iter_mut().find(|x| x.id == c.id) {
            Some(old) => *old = c,
            None => pack.components.push(c),
        }
    }
    if let Some((s, name, category)) = slide {
        let name = if name.is_empty() { s.base.name.clone() } else { name.to_owned() };
        let taken: Vec<String> = pack.templates.iter().map(|t| t.id.clone()).collect();
        pack.templates.push(PackTemplate { id: free_id(&name, &taken), name, category, description: String::new(), slide: from_locale(&s, &locale) });
    }
    pack
}

/// A new theme called `name` with the course's look. The theme the course
/// uses, if any, gives it its colourways, templates and components.
fn start(course: &Course, name: &str, used: Option<&ThemePack>, taken: &[String]) -> ThemePack {
    let mut theme = course.theme.clone();
    theme.pack = None;
    let mut fonts: Vec<_> = course.fonts.values().filter(|f| f.source == FontSource::Uploaded && f.url.is_some()).cloned().collect();
    for f in &mut fonts {
        f.asset_id = None;
    }
    ThemePack {
        schema: None,
        scormcraft_theme_pack: FORMAT_VERSION,
        id: free_id(name, taken),
        name: name.trim().to_owned(),
        version: "1.0.0".into(),
        description: String::new(),
        theme,
        colorways: used.map(|p| p.colorways.clone()).unwrap_or_default(),
        fonts,
        templates: used.map(|p| p.templates.clone()).unwrap_or_default(),
        components: used.map(|p| p.components.clone()).unwrap_or_default(),
    }
}

/// The version after `v`: `1.2.3` becomes `1.2.4`.
fn next_version(v: &str) -> String {
    parse_version(v).map_or_else(|| "1.0.0".into(), |(a, b, c)| format!("{a}.{b}.{}", c + 1))
}

/// `pack` with the organisation's files it uses, named as a theme file has
/// them: fonts in `fonts/`, pictures in `media/`.
fn packaged(pack: &ThemePack, files: BTreeMap<String, Vec<u8>>) -> Package {
    let is_font = |p: &str| p.rsplit('.').next().is_some_and(|e| matches!(e, "woff2" | "woff" | "ttf" | "otf"));
    let moved: BTreeMap<String, String> = files.keys().filter(|p| is_font(p)).filter_map(|p| Some((p.clone(), format!("fonts/{}", p.rsplit('/').next()?)))).collect();
    let files = files.into_iter().map(|(p, b)| (moved.get(&p).cloned().unwrap_or(p), b)).collect();
    Package { pack: pack.with_paths_replaced(&moved), files }
}

/// Build the theme's file and import it. Returns the file.
async fn save(tenant: &Id, pack: &ThemePack) -> Result<Vec<u8>, String> {
    let mut files = BTreeMap::new();
    for path in pack.referenced_files() {
        let bytes = api::media_bytes(tenant, &path).await.map_err(|e| format!("{path}: {}", e.describe()))?;
        files.insert(path, bytes);
    }
    let package = packaged(pack, files);
    if let Err(issues) = package.check() {
        return Err(issues.first().map(ToString::to_string).unwrap_or_default());
    }
    let zip = to_zip(&package);
    api::import_theme_pack(tenant, zip.clone()).await.map_err(|e| e.describe())?;
    Ok(zip)
}

/// The theme's file, once it is saved.
#[derive(Clone, PartialEq)]
struct Saved {
    name: String,
    file: Vec<u8>,
}

#[component]
pub fn SaveThemeDialog() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let packs = use_context::<Packs>();
    use_effect(move || packs.ensure(doc.tenant));
    let course = doc.course.read().clone();
    let slide = doc.current_slide();
    // A question pool's slide draws on a pool only this course has.
    let can_slide = slide.as_ref().is_some_and(|s| !matches!(s.kind, scormcraft_core::schema::SlideKind::QuizPool { .. }));
    let mut into = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut with_slide = use_signal(|| can_slide);
    let mut slide_name = use_signal(|| slide.as_ref().map(|s| s.base.name.clone()).unwrap_or_default());
    let mut category = use_signal(|| TemplateCategory::Other);
    let mut left_out = use_signal(Vec::<Id>::new);
    let mut busy = use_signal(|| false);
    let mut problem = use_signal(|| None::<String>);
    let mut saved = use_signal(|| None::<Saved>);
    let mut close = move |_: ()| ui.save_theme.set(false);
    if let Some(s) = saved() {
        let file = format!("{}.scormcrafttheme", s.name.replace(['/', '\\', ':'], "-"));
        return rsx! {
            Dialog { title: tr("Save to a theme"), on_close: close,
                p { role: "status", {trf!("Saved to {name}. Its slides are under New slide in every course that uses it.", name = s.name)} }
                div { class: "dialog-actions",
                    button { r#type: "button", class: "studio-button ghost", onclick: move |_| {
                        let (file, bytes) = (file.clone(), s.file.clone());
                        spawn(async move { crate::page::save_file(&file, "application/zip", bytes).await; });
                    }, {tr("Download the theme file")} }
                    button { r#type: "button", class: "studio-button", onclick: move |_| close(()), {tr("Close")} }
                }
            }
        };
    }
    let list = match packs.state() {
        PackState::Ready(list) => list,
        PackState::Failed(e) => {
            return rsx! {
                Dialog { title: tr("Save to a theme"), on_close: move |_| ui.save_theme.set(false),
                    p { role: "alert", {trf!("Couldn't load themes: {error}", error = e)} }
                }
            };
        }
        _ => {
            return rsx! {
                Dialog { title: tr("Save to a theme"), on_close: move |_| ui.save_theme.set(false),
                    p { role: "status", {tr("Loading themes…")} }
                }
            };
        }
    };
    let mine: Vec<(String, String)> = list.iter().filter(|p| !p.builtin).map(|p| (p.pack.id.clone(), p.pack.name.clone())).collect();
    let nothing = !with_slide() && course.components.iter().all(|c| left_out.read().contains(&c.id));
    let is_new = into.read().is_empty();
    let go = move |_| {
        let course = doc.course.peek().clone();
        let picked = Picked {
            slide: with_slide().then(|| (doc.slide.peek().clone(), slide_name.peek().clone(), category())),
            components: course.components.iter().map(|c| c.id.clone()).filter(|id| !left_out.peek().contains(id)).collect(),
        };
        let used = course.theme.pack.as_ref();
        let pack = if is_new {
            let taken: Vec<String> = list.iter().map(|p| p.pack.id.clone()).collect();
            start(&course, &name.peek(), used.and_then(|u| list.iter().find(|p| p.pack.id == u.id)).map(|p| &p.pack), &taken)
        } else {
            let Some(p) = list.iter().find(|p| p.pack.id == *into.peek()) else { return };
            ThemePack { version: next_version(&p.pack.version), ..p.pack.clone() }
        };
        let pack = fill(pack, &course, &picked);
        // The course now uses the new theme, or the new version of its own.
        let colorway = used.and_then(|u| u.colorway.clone()).filter(|c| pack.colorway(c).is_some());
        let follow = is_new || used.is_some_and(|u| u.id == pack.id);
        busy.set(true);
        problem.set(None);
        spawn(async move {
            let tenant = doc.tenant.peek().clone();
            match save(&tenant, &pack).await {
                Ok(file) => {
                    packs.refresh(doc.tenant).await;
                    if follow {
                        let mut theme = doc.course.peek().theme.clone();
                        theme.pack = Some(ThemePackRef { id: pack.id.clone(), version: pack.version.clone(), colorway });
                        doc.edit(Op::SetTheme { theme }, None);
                        doc.seal();
                    }
                    saved.set(Some(Saved { name: pack.name.clone(), file }));
                }
                Err(e) => problem.set(Some(e)),
            }
            busy.set(false);
        });
    };
    rsx! {
        Dialog { title: tr("Save to a theme"), on_close: close,
            p { class: "studio-muted", {tr("A theme’s slides and components can be used in any course.")} }
            label { class: "studio-field wide",
                span { {tr("Theme")} }
                select { onchange: move |e| into.set(e.value()),
                    option { value: "", selected: is_new, {tr("A new theme")} }
                    for (id, n) in mine {
                        option { key: "{id}", value: "{id}", selected: *into.read() == id, "{n}" }
                    }
                }
            }
            if is_new {
                label { class: "studio-field wide",
                    span { {tr("Theme name")} }
                    input { r#type: "text", maxlength: "100", value: "{name}", oninput: move |e| name.set(e.value()) }
                }
                p { class: "studio-muted", {tr("It takes this course’s colours, text styles and uploaded fonts.")} }
            }
            label { class: "studio-check",
                input { r#type: "checkbox", disabled: !can_slide, checked: with_slide(), onchange: move |e| with_slide.set(e.checked()) }
                span { {tr("This slide, without its notes and sound")} }
            }
            if with_slide() {
                div { class: "studio-grid",
                    label { class: "studio-field",
                        span { {tr("Name")} }
                        input { r#type: "text", maxlength: "100", value: "{slide_name}", oninput: move |e| slide_name.set(e.value()) }
                    }
                    label { class: "studio-field",
                        span { {tr("Kind")} }
                        select { onchange: move |e| category.set(TemplateCategory::ALL.into_iter().find(|c| c.key() == e.value()).unwrap_or(TemplateCategory::Other)),
                            for c in TemplateCategory::ALL {
                                option { key: "{c.key()}", value: c.key(), selected: c == category(), {tr(c.label())} }
                            }
                        }
                    }
                }
            }
            if !course.components.is_empty() {
                fieldset { class: "copy-part",
                    legend { {tr("Components")} }
                    for c in course.components.iter() {
                        label { key: "{c.id}", class: "studio-check",
                            input { r#type: "checkbox", checked: !left_out.read().contains(&c.id), onchange: { let id = c.id.clone(); move |e: FormEvent| {
                                let mut out = left_out.write();
                                out.retain(|x| x != &id);
                                if !e.checked() { out.push(id.clone()); }
                            } } }
                            span { "{c.name}" }
                        }
                    }
                }
            }
            if let Some(e) = problem() {
                p { class: "studio-error", role: "alert", {trf!("Couldn't save the theme: {error}", error = e)} }
            }
            div { class: "dialog-actions",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| close(()), {tr("Cancel")} }
                button { r#type: "button", class: "studio-button", disabled: busy() || nothing || (is_new && name.read().trim().is_empty()), onclick: go, if busy() { {tr("Saving…")} } else { {tr("Save")} } }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{actions, components};
    use scormcraft_core::schema::{Block, ButtonAction, Position, ShapeKind, Size, SlideMaster};
    use scormcraft_edit::apply;

    fn at(kind: BlockKind) -> Block {
        Block::new(Position { x: 0.0, y: 0.0 }, Size { width: 100.0, height: 50.0 }, kind)
    }

    #[test]
    fn a_slide_and_its_component_become_a_theme_another_course_can_use() {
        let mut course = crate::library::blank_course("T", "es");
        let mut button = at(actions::new_button("es"));
        let other = course.scenes[0].slides[0].id().clone();
        if let BlockKind::Button { action, .. } = &mut button.kind {
            *action = Some(ButtonAction { kind: ButtonActionType::GoToSlide, target: Some(other.to_string()) });
        }
        let shape = at(actions::new_shape(ShapeKind::Circle));
        let words = at(actions::new_text("es", "<p>Hola</p>", 20.0));
        course.scenes[0].slides[0].base.blocks = vec![shape.clone(), words, button];
        course.scenes[0].slides[0].base.notes = Some("Privado".into());
        let (op, _) = components::make_op(&course, &[shape.id().clone()]).unwrap();
        apply(&mut course, op).unwrap();
        let master = SlideMaster { id: Id::new(), name: "M".into(), blocks: vec![at(actions::new_shape(ShapeKind::Rectangle))], background: None, a11y: None, placeholders: vec![] };
        course.scenes[0].slides[0].base.slide_master_id = Some(master.id.clone());
        course.slide_masters.push(master);
        assert!(course.check().is_ok(), "{:?}", course.check().err());

        let pack = start(&course, "Mi tema", None, &["mi-tema".into()]);
        assert_eq!(pack.id, "mi-tema-2");
        let picked = Picked { slide: Some((other, "Portada".into(), TemplateCategory::Cover)), components: vec![] };
        let pack = fill(pack, &course, &picked);
        let package = Package::from_zip(&to_zip(&packaged(&pack, BTreeMap::new()))).expect("a theme any studio imports");
        let t = &package.pack.templates[0];
        assert_eq!((t.id.as_str(), t.slide.base.blocks.len()), ("portada", 4), "the master's object is the slide's own");
        assert!(t.slide.base.notes.is_none() && t.slide.base.slide_master_id.is_none());
        assert_eq!(package.pack.components.len(), 1, "the slide's component comes along");
        assert_eq!(package.pack.components_of(&t.slide).len(), 1);
        let json = serde_json::to_string(&t.slide).unwrap();
        assert!(json.contains(r#""en":"<p>Hola</p>""#) && !json.contains("goToSlide"), "{json}");
    }

    #[test]
    fn fonts_move_to_their_folder_in_the_file() {
        let mut pack = start(&crate::library::blank_course("T", "en"), "A", None, &[]);
        pack.fonts = vec![serde_json::from_value(serde_json::json!({ "id": Id::new(), "family": "F", "source": "uploaded", "url": "media/x.woff2" })).unwrap()];
        let p = packaged(&pack, [("media/x.woff2".to_owned(), b"wOF2....".to_vec()), ("media/a.png".to_owned(), b"\x89PNG".to_vec())].into());
        assert_eq!(p.pack.fonts[0].url.as_deref(), Some("fonts/x.woff2"));
        assert_eq!(p.files.keys().collect::<Vec<_>>(), ["fonts/x.woff2", "media/a.png"]);
        assert!(p.check().is_ok(), "{:?}", p.check());
        assert_eq!(next_version("1.2.9"), "1.2.10");
        assert_eq!(free_id("¡¡!!", &[]), "theme");
    }
}
