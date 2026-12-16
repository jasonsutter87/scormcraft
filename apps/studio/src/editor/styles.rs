//! Saved styles: keep a text's or a button's look under a name, use it on
//! another in one click, and change every object that follows it at once.
//! They live with the theme's own styles and stay when the design changes.

use dioxus::prelude::*;
use scormcraft_core::schema::{Block, BlockKind, ButtonStylePreset, Course, TextStylePreset};
use scormcraft_core::Id;
use scormcraft_edit::{find_block, for_each_block_mut, Op};

use super::layers;
use super::Doc;
use crate::i18n::tr;
use crate::trf;

/// The style a text or button follows.
pub fn followed(b: &Block) -> Option<&Id> {
    match &b.kind {
        BlockKind::Text { style, .. } => style.preset.as_ref(),
        BlockKind::Button { style, .. } => style.as_ref()?.preset.as_ref(),
        _ => None,
    }
}

fn text_preset(b: &Block, id: Id, name: &str) -> Option<TextStylePreset> {
    let BlockKind::Text { style: s, .. } = &b.kind else { return None };
    Some(TextStylePreset {
        id,
        name: name.to_owned(),
        font_family: Some(s.font_family.clone()),
        font_size: Some(s.font_size.clamp(6.0, 400.0)),
        font_weight: Some(s.font_weight),
        line_height: Some(s.line_height.clamp(0.8, 3.0)),
        letter_spacing: Some(s.letter_spacing.clamp(-20.0, 100.0)),
        color: Some(s.color.clone()),
        vertical_align: Some(s.vertical_align),
    })
}

fn button_preset(b: &Block, id: Id, name: &str) -> Option<ButtonStylePreset> {
    let BlockKind::Button { style, .. } = &b.kind else { return None };
    let s = style.clone().unwrap_or_default();
    Some(ButtonStylePreset {
        id,
        name: name.to_owned(),
        fill: b.base.fill.clone(),
        color: Some(s.color),
        font_family: Some(s.font_family),
        font_size: Some(s.font_size.clamp(6.0, 400.0)),
        font_weight: Some(s.font_weight),
        corner_radius: b.base.border.as_ref().map(|r| r.radius.clamp(0.0, 500.0)),
    })
}

fn follow(b: &mut Block, style: &Id) {
    match &mut b.kind {
        BlockKind::Text { style: s, .. } => s.preset = Some(style.clone()),
        BlockKind::Button { style: s, .. } => s.get_or_insert_with(Default::default).preset = Some(style.clone()),
        _ => {}
    }
}

/// Save `block`'s look as a new style called `name`, which it then follows.
pub fn save(course: &Course, block: &Id, name: &str) -> Option<Op> {
    let name = name.trim();
    let mut b = find_block(course, block)?.clone();
    if name.is_empty() {
        return None;
    }
    let id = Id::new();
    let mut theme = course.theme.clone();
    theme.text_styles.extend(text_preset(&b, id.clone(), name));
    theme.button_styles.extend(button_preset(&b, id.clone(), name));
    theme.saved_styles.push(id.clone());
    follow(&mut b, &id);
    Some(Op::Batch { ops: vec![Op::SetTheme { theme }, Op::ReplaceBlock { block: b }] })
}

/// Give the style `block` follows its look now, and restyle everything else
/// in the course that follows it.
pub fn update(course: &Course, block: &Id) -> Option<Op> {
    let b = find_block(course, block)?;
    let id = followed(b)?.clone();
    let mut next = course.clone();
    if let Some(p) = next.theme.text_styles.iter_mut().find(|p| p.id == id) {
        *p = text_preset(b, id.clone(), &p.name)?;
        let p = p.clone();
        for_each_block_mut(&mut next, &mut |x| match &mut x.kind {
            BlockKind::Text { style, .. } if style.preset.as_ref() == Some(&id) => scormcraft_theme_packs::pick_text_style(style, &p),
            _ => {}
        });
    } else {
        let p = next.theme.button_styles.iter_mut().find(|p| p.id == id)?;
        *p = button_preset(b, id.clone(), &p.name)?;
        let p = p.clone();
        for_each_block_mut(&mut next, &mut |x| {
            if matches!(x.kind, BlockKind::Button { .. }) && followed(x) == Some(&id) {
                scormcraft_theme_packs::pick_button_style(x, &p);
            }
        });
    }
    Some(Op::ReplaceCourse { course: Box::new(next) })
}

/// Remove a saved style. What followed it keeps its look.
pub fn delete(course: &Course, style: &Id) -> Op {
    let mut theme = course.theme.clone();
    theme.text_styles.retain(|p| &p.id != style);
    theme.button_styles.retain(|p| &p.id != style);
    theme.saved_styles.retain(|id| id != style);
    Op::SetTheme { theme }
}

/// Save, update and delete, under the style picker in the Format pane.
#[component]
pub fn StyleTools(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let mut naming = use_signal(|| None::<String>);
    let id = block.id().clone();
    let saved = followed(&block).filter(|s| doc.course.read().theme.saved_styles.contains(s)).cloned();
    let run = move |op: Option<Op>| {
        if let Some(op) = op {
            doc.edit(op, None);
            doc.seal();
        }
    };
    let store = {
        let id = id.clone();
        move || {
            let name = naming.peek().clone().unwrap_or_default();
            let op = save(&doc.course.peek(), &id, &name);
            if op.is_some() {
                run(op);
                naming.set(None);
            }
        }
    };
    rsx! {
        if let Some(name) = naming() {
            form { class: "style-tools", onsubmit: { let mut store = store.clone(); move |e: FormEvent| { e.prevent_default(); store() } },
                input {
                    r#type: "text",
                    value: "{name}",
                    maxlength: "200",
                    placeholder: tr("Style name"),
                    "aria-label": tr("Style name"),
                    onmounted: move |e| { spawn(async move { let _ = e.set_focus(true).await; }); },
                    oninput: move |e| naming.set(Some(e.value())),
                }
                button { r#type: "submit", class: "studio-button small", disabled: name.trim().is_empty(), {tr("Save")} }
                button { r#type: "button", class: "studio-button small ghost", onclick: move |_| naming.set(None), {tr("Cancel")} }
            }
        } else {
            div { class: "style-tools",
                button { r#type: "button", class: "studio-button small ghost", onclick: move |_| naming.set(Some(String::new())), {tr("Save as a style…")} }
                if let Some(style) = saved {
                    button {
                        r#type: "button",
                        class: "studio-button small ghost",
                        title: tr("Give the style this look, and everything that uses it"),
                        onclick: { let id = id.clone(); move |_| { let op = update(&doc.course.peek(), &id); run(op) } },
                        {tr("Update the style")}
                    }
                    button {
                        r#type: "button",
                        class: "studio-button small ghost",
                        title: tr("What uses it keeps its look"),
                        onclick: move |_| { let op = delete(&doc.course.peek(), &style); run(Some(op)) },
                        {tr("Delete the style")}
                    }
                }
            }
        }
    }
}

/// The look of `block` as CSS: size, surface and type, without its place on
/// the slide. Theme colours and fonts are written as their values.
pub fn css(course: &Course, block: &Block) -> String {
    use scormcraft_render::css;
    let mut inline = css::block_box(block, &css::BaseUrl(String::new()));
    match &block.kind {
        BlockKind::Text { style, .. } => inline.push_str(&css::font(style)),
        BlockKind::Button { style, .. } => inline.push_str(&css::font(&style.clone().unwrap_or_default())),
        _ => {}
    }
    let fonts = &course.theme.fonts;
    let mut inline = inline.replace(css::THEME_FONTS[0], &css::font_family(&fonts.heading)).replace(css::THEME_FONTS[1], &css::font_family(&fonts.body));
    // A theme colour may name another.
    for _ in 0..4 {
        for (name, value) in course.theme.colors.vars() {
            inline = inline.replace(&format!("var(--pd-{name})"), value.as_str());
        }
    }
    const PLACE: &[&str] = &["position", "left", "top", "z-index"];
    declarations(&inline)
        .into_iter()
        .filter_map(|d| d.split_once(':'))
        .filter(|(p, _)| !PLACE.contains(&p.trim()))
        .map(|(p, v)| format!("{}: {};\n", p.trim(), v.trim()))
        .collect()
}

/// An inline style's declarations. A `;` inside quotes or brackets (a
/// `data:` address) doesn't end one.
fn declarations(style: &str) -> Vec<&str> {
    let (mut out, mut from, mut depth, mut quote) = (Vec::new(), 0, 0i32, None);
    for (i, c) in style.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            (None, ';') if depth <= 0 => {
                out.push(&style[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&style[from..]);
    out.retain(|d| !d.trim().is_empty());
    out
}

/// The layers the selection can move to, as (layer, menu label): none when
/// everything selected is inside a group or container, which it stays in.
pub fn layer_targets(doc: Doc) -> Vec<(Option<Id>, String)> {
    let Some(slide) = doc.current_slide() else { return Vec::new() };
    let here = doc.active_layer();
    let selection = doc.selection.read();
    if !layers::edit_blocks(&slide, here.as_ref()).iter().any(|b| selection.contains(b.id())) {
        return Vec::new();
    }
    let base = here.is_some().then(|| (None, tr("Move to the base layer").to_owned()));
    let layers = slide.base.layers.iter().filter(|l| Some(&l.id) != here.as_ref()).map(|l| (Some(l.id.clone()), trf!("Move to layer “{name}”", name = l.name)));
    base.into_iter().chain(layers).collect()
}

/// Move the selected objects to another layer of the slide, and go there.
pub fn move_selection(doc: Doc, layer: Option<Id>) {
    let ids = doc.selection.peek().clone();
    let op = scormcraft_edit::move_to_layer(&doc.course.peek(), &doc.slide.peek(), layer.as_ref(), &ids);
    if let Some(op) = op {
        if doc.edit(op, None) {
            doc.seal();
            doc.edit_layer(layer);
            doc.select(ids);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::actions::{new_button, new_text};
    use scormcraft_core::schema::{Position, Size};
    use scormcraft_core::{Color, Validate};
    use scormcraft_edit::apply;

    fn course() -> (Course, [Id; 3]) {
        let mut c = crate::library::blank_course("T", "en");
        let at = |kind| Block::new(Position { x: 1.0, y: 2.0 }, Size { width: 100.0, height: 40.0 }, kind);
        let blocks = [at(new_text("en", "<p>A</p>", 20.0)), at(new_text("en", "<p>B</p>", 30.0)), at(new_button("en"))];
        let ids = [0, 1, 2].map(|i| blocks[i].id().clone());
        c.scenes[0].slides[0].base.blocks = blocks.into();
        (c, ids)
    }

    fn size(c: &Course, id: &Id) -> f64 {
        match &find_block(c, id).unwrap().kind {
            BlockKind::Text { style, .. } => style.font_size,
            _ => panic!("not text"),
        }
    }

    #[test]
    fn a_style_is_saved_followed_updated_and_deleted() {
        let (mut c, [a, b, button]) = course();
        let op = save(&c, &a, " Quote ").unwrap();
        apply(&mut c, op).unwrap();
        assert_eq!(c.theme.text_styles.last().unwrap().name, "Quote");
        let style = followed(find_block(&c, &a).unwrap()).unwrap().clone();
        assert_eq!(c.theme.saved_styles.as_slice(), std::slice::from_ref(&style));

        // B follows it too; changing A and updating changes B.
        for_each_block_mut(&mut c, &mut |x| if x.id() == &b { follow(x, &style) });
        for_each_block_mut(&mut c, &mut |x| if x.id() == &a { if let BlockKind::Text { style, .. } = &mut x.kind { style.font_size = 44.0 } });
        let op = update(&c, &a).unwrap();
        apply(&mut c, op).unwrap();
        assert_eq!(size(&c, &b), 44.0);

        let op = delete(&c, &style);
        apply(&mut c, op).unwrap();
        assert!(c.theme.saved_styles.is_empty() && c.theme.text_styles.iter().all(|p| p.id != style));
        assert_eq!(size(&c, &b), 44.0);

        let op = save(&c, &button, "Call to action").unwrap();
        apply(&mut c, op).unwrap();
        assert_eq!(c.theme.button_styles.last().unwrap().name, "Call to action");
        assert!(c.check().is_ok(), "{:?}", c.check().err());
        assert!(save(&c, &a, "  ").is_none());
    }

    #[test]
    fn css_has_the_look_and_not_the_place() {
        let (mut c, [a, ..]) = course();
        for_each_block_mut(&mut c, &mut |x| if x.id() == &a {
            x.base.fill = Some(Color::try_from("var(--pd-primary)".to_owned()).unwrap());
        });
        let out = css(&c, find_block(&c, &a).unwrap());
        assert!(out.contains("font-size: 20px;\n") && out.contains("width: 100px;\n"), "{out}");
        assert!(!out.contains("left:") && !out.contains("var(--pd"), "{out}");
        assert_eq!(declarations("a:url(\"data:x;y\");b:1"), ["a:url(\"data:x;y\")", "b:1"]);
    }
}
