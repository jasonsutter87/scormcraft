//! Theme packs in the editor: the library of packs, applying one to the
//! course, switching its colourway, and inserting its slide templates.
//!
//! A course keeps a copy of what it takes from a pack (the theme, with the
//! colourway's palette merged in, and the fonts), plus `theme.pack`, which
//! says where it came from. So the course keeps working if the pack changes
//! or goes away; the pack is only needed to switch colourway or to offer its
//! templates.
//!
//! Applying a pack also restyles the slides
//! (`podium_theme_packs::restyle_slide`): fixed colours and fonts become the
//! theme's, and text and buttons take the pack's text and button styles, so
//! a course built before themes changes too. A colourway switch changes only
//! colours; slides already refer to them by name.

use std::sync::Arc;

use dioxus::prelude::*;
use podium_api::ThemePackResponse;
use podium_core::schema::{Course, FontRegistry, Slide, StageSize, Theme};
use podium_core::Id;
use podium_edit::Op;
use podium_render::components::{Env, Stage, View};
use podium_render::css::BaseUrl;
use podium_theme_packs::{font_registry, preview_course, restyle_slide, Colorway, PackTemplate, TemplateCategory, ThemePack};

use super::actions;
use super::Doc;
use crate::api;

// ---------------------------------------------------------------------------
// What the course takes from a pack
// ---------------------------------------------------------------------------

/// Apply `pack` to `course`: every slide is restyled for it, its theme
/// (with `colorway` merged in, or the first colourway) replaces the
/// course's, and its fonts join the course's font registry. The course keeps
/// its own player layout and logo when the pack has none. One undo step.
pub fn apply_pack_op(course: &Course, pack: &ThemePack, colorway: Option<&str>) -> Op {
    let mut fonts = course.fonts.clone();
    fonts.extend(font_registry(&pack.fonts));
    let mut theme = pack.themed(colorway);
    if theme.player.is_none() {
        theme.player = course.theme.player.clone();
    }
    if theme.logo.is_none() {
        theme.logo = course.theme.logo.clone();
    }
    let mut ops: Vec<Op> = course
        .slides()
        .filter_map(|s| {
            let restyled = restyle_slide(s, &course.theme, &theme);
            (restyled != *s).then_some(Op::ReplaceSlide { slide: restyled })
        })
        .collect();
    ops.push(Op::SetTheme { theme });
    ops.push(Op::SetFonts { fonts });
    Op::Batch { ops }
}

/// Switch the course to another colourway of the pack it uses: the pack's
/// colours with that colourway's palette merged over them. Everything else
/// about the theme stays. One edit, so one undo step; `None` for a colourway
/// the pack doesn't have.
pub fn colorway_op(course: &Course, pack: &ThemePack, colorway: &str) -> Option<Op> {
    pack.colorway(colorway)?;
    let mut theme = course.theme.clone();
    let themed = pack.themed(Some(colorway));
    theme.colors = themed.colors;
    theme.pack = themed.pack;
    Some(Op::SetTheme { theme })
}

pub fn apply_pack(doc: Doc, pack: &ThemePack, colorway: Option<&str>) {
    let op = apply_pack_op(&doc.course.peek(), pack, colorway);
    doc.edit(op, None);
    doc.seal();
}

pub fn set_colorway(doc: Doc, pack: &ThemePack, colorway: &str) {
    // Bound first: in `if let`, the read of the course would last the whole
    // block and the edit's write would find it still borrowed.
    let op = colorway_op(&doc.course.peek(), pack, colorway);
    if let Some(op) = op {
        doc.edit(op, None);
        doc.seal();
    }
}

// ---------------------------------------------------------------------------
// The library, loaded once per editor
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq)]
pub enum PackState {
    Idle,
    Loading,
    Ready(Arc<Vec<ThemePackResponse>>),
    Failed(String),
}

/// The organisation's theme packs, fetched the first time something needs them.
#[derive(Clone, Copy)]
pub struct Packs(Signal<PackState>);

impl Packs {
    pub fn new() -> Self {
        Packs(Signal::new(PackState::Idle))
    }

    pub fn state(self) -> PackState {
        self.0.read().clone()
    }

    /// Start loading unless it already has.
    pub fn ensure(self, tenant: Signal<Id>) {
        if matches!(*self.0.peek(), PackState::Idle) {
            self.load(tenant);
        }
    }

    pub fn load(mut self, tenant: Signal<Id>) {
        self.0.set(PackState::Loading);
        spawn(async move {
            let id = tenant.peek().clone();
            let next = match api::list_theme_packs(&id).await {
                Ok(mut list) => {
                    // Built-in packs first, then by name.
                    list.sort_by(|a, b| b.builtin.cmp(&a.builtin).then_with(|| a.pack.name.cmp(&b.pack.name)));
                    PackState::Ready(Arc::new(list))
                }
                Err(e) => PackState::Failed(e.describe()),
            };
            self.0.set(next);
        });
    }

    /// The pack with this id, once loaded.
    pub fn find(self, id: &str) -> Option<ThemePackResponse> {
        match &*self.0.read() {
            PackState::Ready(list) => list.iter().find(|p| p.pack.id == id).cloned(),
            _ => None,
        }
    }
}

/// Up to four literal colours of a colourway, for its swatch.
fn swatch_colors(way: &Colorway) -> Vec<String> {
    way.palette.values().map(|c| c.to_string()).filter(|c| !c.starts_with("var(")).take(4).collect()
}

#[component]
fn Swatch(way: Colorway) -> Element {
    rsx! {
        span { class: "swatch", "aria-hidden": "true",
            for (i, c) in swatch_colors(&way).into_iter().enumerate() {
                span { key: "{i}", class: "swatch-dot", style: "background:{c};" }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Thumbnails
// ---------------------------------------------------------------------------

/// A template slide drawn by the real `Stage`, as the slide pane draws
/// slides, in the given theme and fonts. Make the element's `key` change
/// with the theme, or it keeps showing the old one.
#[component]
pub(crate) fn TemplateThumb(slide: Slide, theme: Theme, fonts: FontRegistry, stage: StageSize, width: f64) -> Element {
    let doc = use_context::<Doc>();
    let tenant = doc.tenant.read().clone();
    let id = slide.id().clone();
    let course = use_signal(|| Arc::new(preview_course(&slide, &theme, &fonts, stage)));
    let view = use_signal(View::default);
    use_context_provider(|| Env {
        course,
        assets: BaseUrl(api::media_base(&tenant)),
        locale: "en".into(),
        view,
        emit: Callback::new(|_| {}),
        editing: true,
    });
    let scale = width / stage.width as f64;
    let height = stage.height as f64 * scale;
    rsx! {
        div { class: "template-thumb", "aria-hidden": "true", style: "width:{width}px;height:{height}px;",
            div { class: "thumb-stage", style: "transform:scale({scale});width:{stage.width}px;height:{stage.height}px;",
                Stage { slide_id: id }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// New slide: the pack's templates
// ---------------------------------------------------------------------------

/// Width of a template thumbnail in the New slide menu.
const MENU_THUMB: f64 = 148.0;

/// The templates of the pack the course uses, grouped by category, inside
/// the New slide menu. Nothing if the course uses no pack.
#[component]
pub fn TemplateMenu() -> Element {
    let doc = use_context::<Doc>();
    let packs = use_context::<Packs>();
    let course = doc.course.read().clone();
    let Some(used) = course.theme.pack.clone() else { return rsx! {} };
    let found = packs.find(&used.id);
    let Some(found) = found else {
        let text = match packs.state() {
            PackState::Idle | PackState::Loading => "Loading templates…".to_owned(),
            PackState::Failed(e) => format!("Couldn't load templates: {e}"),
            PackState::Ready(_) => format!("The theme \"{}\" isn't in the library, so its templates aren't available.", used.id),
        };
        return rsx! {
            hr {}
            div { class: "popover-title", "{text}" }
        };
    };
    let pack = found.pack;
    rsx! {
        hr {}
        for category in TemplateCategory::ALL {
            TemplateGroup { key: "{category.label()}", category, templates: pack.templates.iter().filter(|t| t.category == category).cloned().collect::<Vec<_>>(), pack_name: pack.name.clone() }
        }
    }
}

#[component]
fn TemplateGroup(category: TemplateCategory, templates: Vec<PackTemplate>, pack_name: String) -> Element {
    let doc = use_context::<Doc>();
    if templates.is_empty() {
        return rsx! {};
    }
    let course = doc.course.read().clone();
    rsx! {
        div { class: "popover-title", "{pack_name} · {category.label()}" }
        div { class: "template-grid",
            for t in templates {
                button {
                    key: "{t.id}",
                    r#type: "button",
                    role: "menuitem",
                    class: "template-item",
                    title: "{t.description}",
                    "aria-label": "{t.name}, {category.label()} template",
                    onclick: {
                        let slide = t.slide.clone();
                        move |_| actions::insert_template(doc, &slide)
                    },
                    TemplateThumb {
                        key: "{t.id}-{course.theme.pack.as_ref().and_then(|p| p.colorway.clone()).unwrap_or_default()}",
                        slide: t.slide.clone(),
                        theme: course.theme.clone(),
                        fonts: course.fonts.clone(),
                        stage: course.stage_size,
                        width: MENU_THUMB,
                    }
                    span { class: "template-name", "{t.name}" }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Design: the library
// ---------------------------------------------------------------------------

/// Width of a pack's preview on its card.
const CARD_THUMB: f64 = 200.0;

/// The pack cards, for the Design panel.
#[component]
pub fn ThemeLibrary() -> Element {
    let doc = use_context::<Doc>();
    let packs = use_context::<Packs>();
    let tenant = doc.tenant;
    use_effect(move || packs.ensure(tenant));
    match packs.state() {
        PackState::Idle | PackState::Loading => rsx! { div { class: "ribbon-hint", role: "status", "Loading themes…" } },
        PackState::Failed(e) => rsx! {
            div { class: "ribbon-hint", role: "alert",
                "Couldn't load themes: {e} "
                button { r#type: "button", class: "studio-button small ghost", onclick: move |_| packs.load(tenant), "Try again" }
            }
        },
        PackState::Ready(list) if list.is_empty() => rsx! {
            div { class: "ribbon-hint", "No themes yet. Use Import theme in the course library to add a .podiumtheme file." }
        },
        PackState::Ready(list) => rsx! {
            ul { class: "pack-list", "aria-label": "Themes",
                for p in list.iter() {
                    PackCard { key: "{p.pack.id}", pack: p.clone() }
                }
            }
        },
    }
}

#[component]
fn PackCard(pack: ThemePackResponse) -> Element {
    let doc = use_context::<Doc>();
    let packs = use_context::<Packs>();
    let mut confirm_delete = use_signal(|| false);
    let mut delete_error = use_signal(|| None::<String>);
    let course = doc.course.read().clone();
    let used = course.theme.pack.clone().filter(|p| p.id == pack.pack.id);
    let first = pack.pack.colorways.first().map(|c| c.id.clone());
    let mut chosen = use_signal(move || first);
    // On the pack in use, the colourway buttons show and change the course's.
    let shown = match &used {
        Some(u) => u.colorway.clone(),
        None => chosen(),
    };
    let p = pack.pack.clone();
    let theme = p.themed(shown.as_deref());
    let fonts = font_registry(&p.fonts);
    let cover = p.templates.iter().find(|t| t.category == TemplateCategory::Cover).or(p.templates.first());
    let apply_label = match &used {
        Some(u) if u.version != p.version => format!("Update to v{}", p.version),
        Some(_) => "Apply again".to_owned(),
        None => "Apply to this course".to_owned(),
    };
    let apply_pack_to = p.clone();
    let version_label = if pack.builtin { format!("v{} · built in", p.version) } else { format!("v{}", p.version) };
    rsx! {
        li { class: if used.is_some() { "pack-card in-use" } else { "pack-card" },
            if let Some(t) = cover {
                TemplateThumb {
                    key: "{p.id}-{shown.clone().unwrap_or_default()}",
                    slide: t.slide.clone(),
                    theme: theme.clone(),
                    fonts,
                    stage: course.stage_size,
                    width: CARD_THUMB,
                }
            } else {
                div { class: "template-thumb empty", style: "width:{CARD_THUMB}px;height:{CARD_THUMB * 0.5625}px;background:{theme.colors.background};", "aria-hidden": "true" }
            }
            div { class: "pack-card-head",
                strong { "{p.name}" }
                span { class: "studio-muted", "{version_label}" }
                if used.is_some() { span { class: "pack-badge", "In use" } }
            }
            if !p.description.is_empty() {
                p { class: "pack-description", "{p.description}" }
            }
            if !p.colorways.is_empty() {
                div { class: "way-row", role: "group", "aria-label": "Colourways of {p.name}",
                    for way in p.colorways.iter().cloned() {
                        button {
                            key: "{way.id}",
                            r#type: "button",
                            class: if shown.as_deref() == Some(way.id.as_str()) { "way-btn active" } else { "way-btn" },
                            "aria-pressed": if shown.as_deref() == Some(way.id.as_str()) { "true" } else { "false" },
                            title: "{way.name}",
                            "aria-label": "Colourway {way.name}",
                            onclick: {
                                let (p, id) = (p.clone(), way.id.clone());
                                let in_use = used.is_some();
                                move |_| if in_use { set_colorway(doc, &p, &id) } else { chosen.set(Some(id.clone())) }
                            },
                            Swatch { way: way.clone() }
                        }
                    }
                }
            }
            button {
                r#type: "button",
                class: "studio-button small",
                onclick: move |_| apply_pack(doc, &apply_pack_to, shown.as_deref()),
                "{apply_label}"
            }
            // Courses keep their copy of the theme, so deleting a pack doesn't change them.
            if confirm_delete() {
                div { class: "pack-delete", role: "group", "aria-label": "Delete {p.name}?",
                    button {
                        r#type: "button",
                        class: "studio-button small danger",
                        onclick: {
                            let id = p.id.clone();
                            move |_| {
                                let id = id.clone();
                                async move {
                                    let tenant = doc.tenant.peek().clone();
                                    match api::delete_theme_pack(&tenant, &id).await {
                                        Ok(()) => packs.load(doc.tenant),
                                        Err(e) => delete_error.set(Some(e.describe())),
                                    }
                                    confirm_delete.set(false);
                                }
                            }
                        },
                        "Yes, delete"
                    }
                    button { r#type: "button", class: "studio-button small ghost", onclick: move |_| confirm_delete.set(false), "Keep" }
                }
            } else {
                button {
                    r#type: "button",
                    class: "studio-button small ghost",
                    "aria-label": "Delete the theme {p.name}",
                    onclick: move |_| {
                        delete_error.set(None);
                        confirm_delete.set(true);
                    },
                    "Delete"
                }
            }
            if let Some(e) = delete_error() {
                p { class: "studio-notice", role: "alert", "Couldn't delete: {e}" }
            }
        }
    }
}

/// The colourways of the pack the course uses, as buttons.
#[component]
pub fn ColorwayPicker() -> Element {
    let doc = use_context::<Doc>();
    let packs = use_context::<Packs>();
    let course = doc.course.read().clone();
    let Some(used) = course.theme.pack.clone() else {
        return rsx! { div { class: "ribbon-hint", "Apply a theme to choose its colourway." } };
    };
    let Some(found) = packs.find(&used.id) else {
        return rsx! { div { class: "ribbon-hint", "The theme \"{used.id}\" isn't in the library, so its colourways can't be listed." } };
    };
    let p = found.pack;
    if p.colorways.is_empty() {
        return rsx! { div { class: "ribbon-hint", "{p.name} has a single colourway." } };
    }
    rsx! {
        div { class: "way-list", role: "group", "aria-label": "Colourway",
            for way in p.colorways.iter().cloned() {
                button {
                    key: "{way.id}",
                    r#type: "button",
                    class: if used.colorway.as_deref() == Some(way.id.as_str()) { "way-btn wide active" } else { "way-btn wide" },
                    "aria-pressed": if used.colorway.as_deref() == Some(way.id.as_str()) { "true" } else { "false" },
                    onclick: {
                        let (p, id) = (p.clone(), way.id.clone());
                        move |_| set_colorway(doc, &p, &id)
                    },
                    Swatch { way: way.clone() }
                    span { "{way.name}" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pack() -> ThemePack {
        serde_json::from_value(json!({
            "podiumThemePack": 1, "id": "field-manual", "name": "Field Manual", "version": "1.0.0",
            "theme": { "id": "fm", "name": "Field Manual",
                       "colors": { "accent": "#111111", "primary": "#222222", "palette": { "tint": "#333333" } },
                       "fonts": { "heading": "Archivo", "body": "Archivo" } },
            "colorways": [
                { "id": "housing", "name": "Housing", "palette": { "accent": "#f4a259", "tint": "#fff1e6" } },
                { "id": "work", "name": "Work", "palette": { "tint": "#e0f4f1", "ink": "#101820" } }
            ],
            "fonts": [{ "id": "00000009-0000-4000-8000-000000000000", "family": "Archivo", "source": "uploaded",
                        "url": "media/00000001-0000-4000-8000-000000000001.woff2" }],
            "templates": []
        }))
        .unwrap()
    }

    fn course() -> Course {
        crate::library::blank_course("Mine", "en")
    }

    #[test]
    fn applying_a_pack_copies_theme_and_fonts_and_records_the_pack_in_one_step() {
        let mut c = course();
        let before = c.clone();
        let undo = podium_edit::apply(&mut c, apply_pack_op(&before, &pack(), Some("housing"))).unwrap();
        assert_eq!(c.theme.colors.accent.as_str(), "#f4a259", "the colourway's accent");
        assert_eq!(c.theme.colors.primary.as_str(), "#222222");
        assert_eq!(c.theme.colors.palette["tint"].as_str(), "#fff1e6");
        assert_eq!(c.theme.fonts.heading, "Archivo");
        let r = c.theme.pack.clone().unwrap();
        assert_eq!((r.id.as_str(), r.version.as_str(), r.colorway.as_deref()), ("field-manual", "1.0.0", Some("housing")));
        assert_eq!(c.fonts.len(), 1);
        assert!(podium_core::Validate::check(&c).is_ok());
        // One undo restores both the theme and the fonts.
        podium_edit::apply(&mut c, undo).unwrap();
        assert_eq!(c, before);
    }

    #[test]
    fn applying_restyles_fixed_colours_and_keeps_the_player_layout_in_the_same_undo_step() {
        let mut c = course();
        c.theme.player = Some(serde_json::from_value(json!({ "preset": "minimal" })).unwrap());
        let slide = c.scenes[0].slides[0].id().clone();
        let block: podium_core::schema::Block = serde_json::from_value(json!({
            "id": "0000000b-0000-4000-8000-000000000000", "type": "shape", "shape": "rectangle",
            "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 }, "fill": c.theme.colors.primary.as_str()
        }))
        .unwrap();
        c.scenes[0].slides[0].base.blocks.push(block);
        let before = c.clone();
        let undo = podium_edit::apply(&mut c, apply_pack_op(&before, &pack(), None)).unwrap();
        let fill = c.find_slide(&slide).unwrap().base.blocks.last().unwrap().base.fill.clone().unwrap();
        assert_eq!(fill.as_str(), "var(--pd-primary)", "the theme's own colour, so it follows the new theme");
        assert_eq!(c.theme.player, before.theme.player, "a pack without a layout keeps the course's");
        assert!(podium_core::Validate::check(&c).is_ok());
        podium_edit::apply(&mut c, undo).unwrap();
        assert_eq!(c, before);
    }

    #[test]
    fn applying_keeps_the_courses_other_fonts() {
        let mut c = course();
        c.fonts = serde_json::from_value(json!({ "mine": { "id": "0000000a-0000-4000-8000-000000000000", "family": "Lora", "source": "system" } })).unwrap();
        let op = apply_pack_op(&c.clone(), &pack(), None);
        podium_edit::apply(&mut c, op).unwrap();
        assert_eq!(c.fonts.len(), 2);
        assert_eq!(c.theme.pack.unwrap().colorway.as_deref(), Some("housing"), "no colourway named: the first");
    }

    #[test]
    fn switching_colourway_is_one_undoable_edit_that_keeps_the_rest_of_the_theme() {
        let mut c = course();
        let op = apply_pack_op(&c.clone(), &pack(), Some("housing"));
        podium_edit::apply(&mut c, op).unwrap();
        c.theme.text_styles.clear();
        let applied = c.clone();
        let op = colorway_op(&c, &pack(), "work").expect("the pack has it");
        let undo = podium_edit::apply(&mut c, op).unwrap();
        // The pack's own colours with the new palette: the old accent is gone.
        assert_eq!(c.theme.colors.accent.as_str(), "#111111");
        assert_eq!(c.theme.colors.palette["tint"].as_str(), "#e0f4f1");
        assert_eq!(c.theme.colors.palette["ink"].as_str(), "#101820");
        assert_eq!(c.theme.pack.as_ref().unwrap().colorway.as_deref(), Some("work"));
        assert_eq!(c.fonts, applied.fonts);
        assert_eq!(c.theme.fonts, applied.theme.fonts);
        podium_edit::apply(&mut c, undo).unwrap();
        assert_eq!(c, applied);
        assert!(colorway_op(&c, &pack(), "nope").is_none());
    }

    #[test]
    fn a_template_is_inserted_with_new_ids_everywhere() {
        // The sample pack's quiz and cover templates, from the theme crate's test data.
        let json = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/theme-packs/testdata/sample/theme.json")).unwrap();
        let pack = ThemePack::from_json(&json).unwrap();
        for t in &pack.templates {
            let mut c = course();
            let scene = c.scenes[0].id.clone();
            let copy = podium_edit::slide_with_fresh_ids(&podium_theme_packs::in_locale(&t.slide, "en"));
            let old: std::collections::HashSet<String> =
                t.slide.all_blocks().into_iter().map(|b| b.id().to_string()).chain([t.slide.id().to_string()]).collect();
            podium_edit::apply(&mut c, Op::InsertSlide { scene, index: 1, slide: copy.clone() }).unwrap();
            let new: Vec<String> = copy.all_blocks().into_iter().map(|b| b.id().to_string()).chain([copy.id().to_string()]).collect();
            assert!(new.iter().all(|id| !old.contains(id)), "{}: ids were copied", t.id);
            assert!(podium_core::Validate::check(&c).is_ok(), "{}: the course is still valid", t.id);
            // Inserting twice is fine: each copy has its own ids.
            let again = podium_edit::slide_with_fresh_ids(&t.slide);
            let scene = c.scenes[0].id.clone();
            podium_edit::apply(&mut c, Op::InsertSlide { scene, index: 1, slide: again }).unwrap();
        }
    }
}
