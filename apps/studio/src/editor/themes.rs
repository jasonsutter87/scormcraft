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
//! (`scormcraft_theme_packs::restyle_slide`): fixed colours and fonts become the
//! theme's, and text and buttons take the pack's text and button styles, so
//! a course built before themes changes too. A pack with layouts also lays
//! every slide out again in its layout (`scormcraft_designs::layout`), keeping
//! every word. A colourway switch changes only colours; slides already refer
//! to them by name.

use std::sync::Arc;

use dioxus::prelude::*;
use scormcraft_api::ThemePackResponse;
use scormcraft_core::schema::{Component, Course, FontRegistry, Slide, StageSize, Theme};
use scormcraft_core::Id;
use scormcraft_edit::Op;
use scormcraft_render::components::{Env, Stage, View};
use scormcraft_render::css::BaseUrl;
use scormcraft_theme_packs::{font_registry, preview_course, Colorway, PackTemplate, TemplateCategory, ThemePack};

use super::actions;
use super::Doc;
use crate::api;
use crate::i18n::tr;
use crate::trf;

// ---------------------------------------------------------------------------
// What the course takes from a pack
// ---------------------------------------------------------------------------

/// Apply `pack` to `course` (`scormcraft_designs::layout::apply_pack`): its
/// theme replaces the course's, its fonts join the course's, and every slide
/// is restyled, and laid out again if the pack has layouts. One undo step.
pub fn apply_pack_op(course: &Course, pack: &ThemePack, colorway: Option<&str>) -> Op {
    let applied = scormcraft_designs::layout::apply_pack(course, pack, colorway);
    let mut ops: Vec<Op> = applied.slides.into_iter().map(|slide| Op::ReplaceSlide { slide }).collect();
    ops.push(Op::SetTheme { theme: applied.theme });
    ops.push(Op::SetFonts { fonts: applied.fonts });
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
        spawn(self.refresh(tenant));
    }

    /// Fetch the list again, showing the old one until it arrives. The caller
    /// awaits it: a task of a dialog that closes ends with the dialog.
    pub async fn refresh(mut self, tenant: Signal<Id>) {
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
pub(crate) fn TemplateThumb(slide: Slide, theme: Theme, fonts: FontRegistry, components: Vec<Component>, stage: StageSize, width: f64) -> Element {
    let doc = use_context::<Doc>();
    let tenant = doc.tenant.read().clone();
    let id = slide.id().clone();
    let course = use_signal(|| Arc::new(preview_course(&slide, &theme, &fonts, components.clone(), stage)));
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
            PackState::Idle | PackState::Loading => tr("Loading templates…").to_owned(),
            PackState::Failed(e) => trf!("Couldn't load templates: {error}", error = e),
            PackState::Ready(_) => trf!("The theme \"{id}\" isn't in the library, so its templates aren't available.", id = used.id),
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
            TemplateGroup { key: "{category.label()}", category, templates: pack.templates.iter().filter(|t| t.category == category).map(|t| (t.clone(), pack.components_of(&t.slide))).collect::<Vec<_>>(), pack_name: pack.name.clone() }
        }
    }
}

#[component]
fn TemplateGroup(category: TemplateCategory, templates: Vec<(PackTemplate, Vec<Component>)>, pack_name: String) -> Element {
    let doc = use_context::<Doc>();
    if templates.is_empty() {
        return rsx! {};
    }
    let course = doc.course.read().clone();
    rsx! {
        div { class: "popover-title", {trf!("{pack} · {category}", pack = pack_name, category = tr(category.label()))} }
        div { class: "template-grid",
            for (t , components) in templates {
                button {
                    key: "{t.id}",
                    r#type: "button",
                    role: "menuitem",
                    class: "template-item",
                    title: "{t.description}",
                    "aria-label": trf!("{name}, {category} template", name = t.name, category = tr(category.label())),
                    onclick: {
                        let (slide, components) = (t.slide.clone(), components.clone());
                        move |_| actions::insert_template(doc, &slide, &components)
                    },
                    TemplateThumb {
                        key: "{t.id}-{course.theme.pack.as_ref().and_then(|p| p.colorway.clone()).unwrap_or_default()}",
                        slide: t.slide.clone(),
                        theme: course.theme.clone(),
                        fonts: course.fonts.clone(),
                        components: components.clone(),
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
        PackState::Idle | PackState::Loading => rsx! { div { class: "ribbon-hint", role: "status", {tr("Loading themes…")} } },
        PackState::Failed(e) => rsx! {
            div { class: "ribbon-hint", role: "alert",
                {trf!("Couldn't load themes: {error}", error = e)} " "
                button { r#type: "button", class: "studio-button small ghost", onclick: move |_| packs.load(tenant), {tr("Try again")} }
            }
        },
        PackState::Ready(list) if list.is_empty() => rsx! {
            div { class: "ribbon-hint", {tr("No themes yet. Use Import theme in the course library to add a .scormcrafttheme file.")} }
        },
        PackState::Ready(list) if super::ribbon::is_office() => rsx! { PackGallery { list: list.to_vec() } },
        PackState::Ready(list) => rsx! {
            ul { class: "pack-list", "aria-label": tr("Themes"),
                for p in list.iter() {
                    PackCard { key: "{p.pack.id}", pack: p.clone() }
                }
            }
        },
    }
}

/// The Classic ribbon's theme gallery: a tile per pack (its name and its
/// colourways' swatches), the one in use marked. A tile opens the full cards
/// in a panel, where a pack is applied, so nothing sits over the tiles.
#[component]
fn PackGallery(list: Vec<ThemePackResponse>) -> Element {
    let doc = use_context::<Doc>();
    let mut open = use_signal(|| false);
    let used = doc.course.read().theme.pack.clone().map(|p| p.id);
    let selected = used.as_ref().and_then(|id| list.iter().position(|p| &p.pack.id == id));
    let names: Vec<ThemePackResponse> = list.clone();
    rsx! {
        super::ribbon::gallery::Gallery {
            label: tr("Themes"),
            count: list.len(),
            columns: 3,
            rows: 1,
            selected,
            open,
            tile: Callback::new(move |i: usize| {
                let p = &names[i].pack;
                let in_use = used.as_deref() == Some(p.id.as_str());
                rsx! {
                    button {
                        key: "{p.id}",
                        r#type: "button",
                        class: if in_use { "gallery-tile theme on" } else { "gallery-tile theme" },
                        title: trf!("{name}: choose a colourway and apply it", name = p.name),
                        "aria-haspopup": "dialog",
                        onclick: move |_| open.set(true),
                        span { class: "gallery-tile-name", "{p.name}" }
                        span { class: "gallery-tile-swatches", "aria-hidden": "true",
                            if let Some(way) = p.colorways.first().cloned() {
                                Swatch { way }
                            }
                        }
                        if in_use { span { class: "gallery-tile-badge", {tr("In use")} } }
                    }
                }
            }),
            ul { class: "pack-list pack-panel", "aria-label": tr("Themes"),
                for p in list.iter() {
                    PackCard { key: "{p.pack.id}", pack: p.clone() }
                }
            }
        }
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
        Some(u) if u.version != p.version => trf!("Update to v{version}", version = p.version),
        Some(_) => tr("Apply again").to_owned(),
        None => tr("Apply to this course").to_owned(),
    };
    let apply_pack_to = p.clone();
    let version_label = if pack.builtin { trf!("v{version} · built in", version = p.version) } else { format!("v{}", p.version) };
    rsx! {
        li { class: if used.is_some() { "pack-card in-use" } else { "pack-card" },
            if let Some(t) = cover {
                TemplateThumb {
                    key: "{p.id}-{shown.clone().unwrap_or_default()}",
                    slide: t.slide.clone(),
                    theme: theme.clone(),
                    fonts,
                    components: p.components_of(&t.slide),
                    stage: course.stage_size,
                    width: CARD_THUMB,
                }
            } else {
                div { class: "template-thumb empty", style: "width:{CARD_THUMB}px;height:{CARD_THUMB * 0.5625}px;background:{theme.colors.background};", "aria-hidden": "true" }
            }
            div { class: "pack-card-head",
                strong { "{p.name}" }
                span { class: "studio-muted", "{version_label}" }
                if used.is_some() { span { class: "pack-badge", {tr("In use")} } }
            }
            if !p.description.is_empty() {
                p { class: "pack-description", "{p.description}" }
            }
            if !p.colorways.is_empty() {
                div { class: "way-row", role: "group", "aria-label": trf!("Colourways of {name}", name = p.name),
                    for way in p.colorways.iter().cloned() {
                        button {
                            key: "{way.id}",
                            r#type: "button",
                            class: if shown.as_deref() == Some(way.id.as_str()) { "way-btn active" } else { "way-btn" },
                            "aria-pressed": if shown.as_deref() == Some(way.id.as_str()) { "true" } else { "false" },
                            title: "{way.name}",
                            "aria-label": trf!("Colourway {name}", name = way.name),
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
                div { class: "pack-delete", role: "group", "aria-label": trf!("Delete {name}?", name = p.name),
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
                        {tr("Yes, delete")}
                    }
                    button { r#type: "button", class: "studio-button small ghost", onclick: move |_| confirm_delete.set(false), {tr("Keep")} }
                }
            } else {
                button {
                    r#type: "button",
                    class: "studio-button small ghost",
                    "aria-label": trf!("Delete the theme {name}", name = p.name),
                    onclick: move |_| {
                        delete_error.set(None);
                        confirm_delete.set(true);
                    },
                    {tr("Delete")}
                }
            }
            if let Some(e) = delete_error() {
                p { class: "studio-notice", role: "alert", {trf!("Couldn't delete: {error}", error = e)} }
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
        return rsx! { div { class: "ribbon-hint", {tr("Apply a theme to choose its colourway.")} } };
    };
    let Some(found) = packs.find(&used.id) else {
        return rsx! { div { class: "ribbon-hint", {trf!("The theme \"{id}\" isn't in the library, so its colourways can't be listed.", id = used.id)} } };
    };
    let p = found.pack;
    if p.colorways.is_empty() {
        return rsx! { div { class: "ribbon-hint", {trf!("{name} has a single colourway.", name = p.name)} } };
    }
    if super::ribbon::is_office() {
        return rsx! { ColorwayGallery { pack: p.clone(), colorway: used.colorway.clone() } };
    }
    rsx! { ColorwayList { pack: p.clone(), colorway: used.colorway.clone(), ways: p.colorways.clone() } }
}

/// The Classic ribbon's colourway gallery: a tile per colourway, two rows
/// of two on show, a click applies it.
#[component]
fn ColorwayGallery(pack: ThemePack, colorway: Option<String>) -> Element {
    let doc = use_context::<Doc>();
    let open = use_signal(|| false);
    let ways = pack.colorways.clone();
    let selected = ways.iter().position(|w| colorway.as_deref() == Some(w.id.as_str()));
    let shown = ways.clone();
    let p = pack.clone();
    rsx! {
        super::ribbon::gallery::Gallery {
            label: tr("Colourway"),
            count: ways.len(),
            columns: 2,
            rows: 2,
            selected,
            open,
            tile: Callback::new(move |i: usize| {
                let way = shown[i].clone();
                let on = selected == Some(i);
                let (p, id) = (p.clone(), way.id.clone());
                rsx! {
                    button {
                        key: "{way.id}",
                        r#type: "button",
                        class: if on { "gallery-tile way on" } else { "gallery-tile way" },
                        "aria-pressed": if on { "true" } else { "false" },
                        title: "{way.name}",
                        onclick: move |_| set_colorway(doc, &p, &id),
                        Swatch { way: way.clone() }
                        span { class: "gallery-tile-name", "{way.name}" }
                    }
                }
            }),
            ColorwayList { pack: pack.clone(), colorway: colorway.clone(), ways }
        }
    }
}

#[component]
fn ColorwayList(pack: ThemePack, colorway: Option<String>, ways: Vec<Colorway>) -> Element {
    let doc = use_context::<Doc>();
    rsx! {
        div { class: "way-list", role: "group", "aria-label": tr("Colourway"),
            for way in ways {
                button {
                    key: "{way.id}",
                    r#type: "button",
                    class: if colorway.as_deref() == Some(way.id.as_str()) { "way-btn wide active" } else { "way-btn wide" },
                    "aria-pressed": if colorway.as_deref() == Some(way.id.as_str()) { "true" } else { "false" },
                    onclick: {
                        let (p, id) = (pack.clone(), way.id.clone());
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
            "scormcraftThemePack": 1, "id": "field-manual", "name": "Field Manual", "version": "1.0.0",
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
        let undo = scormcraft_edit::apply(&mut c, apply_pack_op(&before, &pack(), Some("housing"))).unwrap();
        assert_eq!(c.theme.colors.accent.as_str(), "#f4a259", "the colourway's accent");
        assert_eq!(c.theme.colors.primary.as_str(), "#222222");
        assert_eq!(c.theme.colors.palette["tint"].as_str(), "#fff1e6");
        assert_eq!(c.theme.fonts.heading, "Archivo");
        let r = c.theme.pack.clone().unwrap();
        assert_eq!((r.id.as_str(), r.version.as_str(), r.colorway.as_deref()), ("field-manual", "1.0.0", Some("housing")));
        assert_eq!(c.fonts.len(), 1);
        assert!(scormcraft_core::Validate::check(&c).is_ok());
        // One undo restores both the theme and the fonts.
        scormcraft_edit::apply(&mut c, undo).unwrap();
        assert_eq!(c, before);
    }

    #[test]
    fn applying_restyles_fixed_colours_and_keeps_the_player_layout_in_the_same_undo_step() {
        let mut c = course();
        c.theme.player = Some(serde_json::from_value(json!({ "preset": "minimal" })).unwrap());
        let slide = c.scenes[0].slides[0].id().clone();
        let block: scormcraft_core::schema::Block = serde_json::from_value(json!({
            "id": "0000000b-0000-4000-8000-000000000000", "type": "shape", "shape": "rectangle",
            "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 }, "fill": c.theme.colors.primary.as_str()
        }))
        .unwrap();
        c.scenes[0].slides[0].base.blocks.push(block);
        let before = c.clone();
        let undo = scormcraft_edit::apply(&mut c, apply_pack_op(&before, &pack(), None)).unwrap();
        let fill = c.find_slide(&slide).unwrap().base.blocks.last().unwrap().base.fill.clone().unwrap();
        assert_eq!(fill.as_str(), "var(--pd-primary)", "the theme's own colour, so it follows the new theme");
        assert_eq!(c.theme.player, before.theme.player, "a pack without a layout keeps the course's");
        assert!(scormcraft_core::Validate::check(&c).is_ok());
        scormcraft_edit::apply(&mut c, undo).unwrap();
        assert_eq!(c, before);
    }

    #[test]
    fn applying_keeps_the_courses_other_fonts() {
        let mut c = course();
        c.fonts = serde_json::from_value(json!({ "mine": { "id": "0000000a-0000-4000-8000-000000000000", "family": "Lora", "source": "system" } })).unwrap();
        let op = apply_pack_op(&c.clone(), &pack(), None);
        scormcraft_edit::apply(&mut c, op).unwrap();
        assert_eq!(c.fonts.len(), 2);
        assert_eq!(c.theme.pack.unwrap().colorway.as_deref(), Some("housing"), "no colourway named: the first");
    }

    #[test]
    fn switching_colourway_is_one_undoable_edit_that_keeps_the_rest_of_the_theme() {
        let mut c = course();
        let op = apply_pack_op(&c.clone(), &pack(), Some("housing"));
        scormcraft_edit::apply(&mut c, op).unwrap();
        c.theme.text_styles.clear();
        let applied = c.clone();
        let op = colorway_op(&c, &pack(), "work").expect("the pack has it");
        let undo = scormcraft_edit::apply(&mut c, op).unwrap();
        // The pack's own colours with the new palette: the old accent is gone.
        assert_eq!(c.theme.colors.accent.as_str(), "#111111");
        assert_eq!(c.theme.colors.palette["tint"].as_str(), "#e0f4f1");
        assert_eq!(c.theme.colors.palette["ink"].as_str(), "#101820");
        assert_eq!(c.theme.pack.as_ref().unwrap().colorway.as_deref(), Some("work"));
        assert_eq!(c.fonts, applied.fonts);
        assert_eq!(c.theme.fonts, applied.theme.fonts);
        scormcraft_edit::apply(&mut c, undo).unwrap();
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
            let copy = scormcraft_edit::slide_with_fresh_ids(&scormcraft_theme_packs::in_locale(&t.slide, "en"));
            let old: std::collections::HashSet<String> =
                t.slide.all_blocks().into_iter().map(|b| b.id().to_string()).chain([t.slide.id().to_string()]).collect();
            scormcraft_edit::apply(&mut c, Op::InsertSlide { scene, index: 1, slide: copy.clone() }).unwrap();
            let new: Vec<String> = copy.all_blocks().into_iter().map(|b| b.id().to_string()).chain([copy.id().to_string()]).collect();
            assert!(new.iter().all(|id| !old.contains(id)), "{}: ids were copied", t.id);
            assert!(scormcraft_core::Validate::check(&c).is_ok(), "{}: the course is still valid", t.id);
            // Inserting twice is fine: each copy has its own ids.
            let again = scormcraft_edit::slide_with_fresh_ids(&t.slide);
            let scene = c.scenes[0].id.clone();
            scormcraft_edit::apply(&mut c, Op::InsertSlide { scene, index: 1, slide: again }).unwrap();
        }
    }
}
