//! Properties for the selected block, or for the slide and course when
//! nothing is selected. Each field edit is an op; edits to one field merge
//! into one undo step until the field loses focus.

use dioxus::prelude::*;
use podium_core::schema::{
    AnswerChoice, Background, Block, BlockKind, ButtonAction, ButtonActionType, Course, CourseMetadata,
    FontWeight, Localized, NavigationMode, QuestionKind, ShapeKind, Slide, SlideKind, TextAlign,
};
use podium_core::{Color, Id, MediaSrc};
use podium_edit::{find_block, locate, Op};

use super::Doc;
use crate::api;

// ---------------------------------------------------------------------------
// Field widgets
// ---------------------------------------------------------------------------

#[component]
fn NumberField(label: String, value: f64, on_change: EventHandler<f64>, on_done: EventHandler<()>, step: Option<f64>) -> Element {
    rsx! {
        label { class: "studio-field",
            span { "{label}" }
            input {
                r#type: "number",
                step: "{step.unwrap_or(1.0)}",
                value: "{(value * 100.0).round() / 100.0}",
                oninput: move |e| if let Ok(v) = e.value().parse::<f64>() { if v.is_finite() { on_change.call(v) } },
                onblur: move |_| on_done.call(()),
                onkeydown: move |e| e.stop_propagation(),
            }
        }
    }
}

#[component]
fn TextField(label: String, value: String, on_change: EventHandler<String>, on_done: EventHandler<()>, multiline: Option<bool>) -> Element {
    rsx! {
        label { class: "studio-field wide",
            span { "{label}" }
            if multiline.unwrap_or(false) {
                textarea {
                    rows: "5",
                    value: "{value}",
                    oninput: move |e| on_change.call(e.value()),
                    onblur: move |_| on_done.call(()),
                    onkeydown: move |e| e.stop_propagation(),
                }
            } else {
                input {
                    r#type: "text",
                    value: "{value}",
                    oninput: move |e| on_change.call(e.value()),
                    onblur: move |_| on_done.call(()),
                    onkeydown: move |e| e.stop_propagation(),
                }
            }
        }
    }
}

/// A colour as text (any allowed CSS colour) with a picker for hex values.
#[component]
fn ColorField(label: String, value: Option<Color>, on_change: EventHandler<Option<Color>>, on_done: EventHandler<()>) -> Element {
    let mut text = use_signal(|| value.as_ref().map(|c| c.to_string()).unwrap_or_default());
    let valid = text().is_empty() || Color::try_from(text().as_str()).is_ok();
    let hex = value.as_ref().map(|c| c.as_str()).filter(|s| s.len() == 7 && s.starts_with('#')).unwrap_or("#000000").to_owned();
    rsx! {
        label { class: "studio-field",
            span { "{label}" }
            div { class: "studio-color",
                input {
                    r#type: "color",
                    value: "{hex}",
                    "aria-label": "{label} picker",
                    oninput: move |e| {
                        text.set(e.value());
                        on_change.call(Color::try_from(e.value()).ok());
                    },
                    onchange: move |_| on_done.call(()),
                }
                input {
                    r#type: "text",
                    class: if valid { "" } else { "invalid" },
                    "aria-invalid": if valid { "false" } else { "true" },
                    placeholder: "none",
                    value: "{text}",
                    oninput: move |e| {
                        let v = e.value();
                        text.set(v.clone());
                        if v.trim().is_empty() {
                            on_change.call(None);
                        } else if let Ok(c) = Color::try_from(v.trim()) {
                            on_change.call(Some(c));
                        }
                    },
                    onblur: move |_| on_done.call(()),
                    onkeydown: move |e| e.stop_propagation(),
                }
            }
        }
    }
}

#[component]
fn Check(label: String, value: bool, on_change: EventHandler<bool>) -> Element {
    rsx! {
        label { class: "studio-check",
            input { r#type: "checkbox", checked: value, onchange: move |e| on_change.call(e.checked()) }
            span { "{label}" }
        }
    }
}

fn set_text<const N: usize>(s: &mut Localized<N>, locale: &str, text: String) {
    if let Ok(k) = podium_core::LocaleKey::try_from(locale) {
        s.0.insert(k, text);
    }
}

// ---------------------------------------------------------------------------
// Inspector
// ---------------------------------------------------------------------------

#[component]
pub fn Inspector() -> Element {
    let doc = use_context::<Doc>();
    let selection = doc.selection.read().clone();
    let course = doc.course.read().clone();
    let content = match selection.as_slice() {
        [one] => match find_block(&course, one) {
            Some(b) => rsx! { BlockPanel { key: "{one}", block: b.clone() } },
            None => rsx! {},
        },
        [] => match doc.current_slide() {
            Some(s) => rsx! {
                SlidePanel { key: "{s.id()}", slide: s.clone() }
                CoursePanel {}
            },
            None => rsx! {},
        },
        many => rsx! { p { class: "studio-muted", "{many.len()} blocks selected. Drag to move them together, or press Delete." } },
    };
    rsx! { aside { class: "studio-inspector", "aria-label": "Properties", {content} } }
}

/// Replace a block, merging into the current undo step for `field`.
fn patch(doc: Doc, block: &Block, field: &str, f: impl FnOnce(&mut Block)) {
    let course = doc.course.peek().clone();
    let Some(current) = find_block(&course, block.id()) else { return };
    let mut b = current.clone();
    f(&mut b);
    if &b != current {
        doc.edit(Op::ReplaceBlock { block: b }, Some(&format!("{}:{field}", block.id())));
    }
}

#[component]
fn BlockPanel(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let locale = doc.course.read().metadata.language.to_string();
    let b = block.base.clone();
    let done = move |_| doc.seal();
    macro_rules! num {
        ($label:expr, $field:literal, $get:expr, $set:expr) => {
            rsx! {
                NumberField {
                    label: $label,
                    value: $get,
                    on_change: { let block = block.clone(); move |v: f64| patch(doc, &block, $field, |x| ($set)(x, v)) },
                    on_done: done,
                }
            }
        };
    }

    rsx! {
        h2 { class: "studio-panel-title", "{block.kind.type_name()}" }
        section { class: "studio-section",
            h3 { "Arrange" }
            div { class: "studio-grid",
                {num!("X".into(), "x", b.position.x, |x: &mut Block, v| x.base.position.x = v)}
                {num!("Y".into(), "y", b.position.y, |x: &mut Block, v| x.base.position.y = v)}
                {num!("Width".into(), "w", b.size.width, |x: &mut Block, v: f64| x.base.size.width = v.max(1.0))}
                {num!("Height".into(), "h", b.size.height, |x: &mut Block, v: f64| x.base.size.height = v.max(1.0))}
                {num!("Rotation".into(), "rot", b.rotation, |x: &mut Block, v: f64| x.base.rotation = v.rem_euclid(360.0))}
                {num!("Opacity %".into(), "op", b.opacity * 100.0, |x: &mut Block, v: f64| x.base.opacity = (v / 100.0).clamp(0.0, 1.0))}
            }
            div { class: "studio-row",
                Check { label: "Visible", value: b.visible, on_change: { let block = block.clone(); move |v| patch(doc, &block, "visible", |x| x.base.visible = v) } }
                Check { label: "Locked", value: b.locked, on_change: { let block = block.clone(); move |v| patch(doc, &block, "locked", |x| x.base.locked = v) } }
            }
            LayerOrder { block: block.clone() }
            TextField {
                label: "Name",
                value: b.name.clone().unwrap_or_default(),
                on_change: { let block = block.clone(); move |v: String| patch(doc, &block, "name", |x| x.base.name = (!v.trim().is_empty()).then(|| v.trim().to_owned())) },
                on_done: done,
            }
        }
        section { class: "studio-section",
            h3 { "Fill and border" }
            ColorField {
                label: "Fill",
                value: b.fill.clone(),
                on_change: { let block = block.clone(); move |c| patch(doc, &block, "fill", |x| x.base.fill = c) },
                on_done: done,
            }
            div { class: "studio-grid",
                {num!("Border".into(), "bw", b.border.as_ref().map(|x| x.width).unwrap_or(0.0), |x: &mut Block, v: f64| x.base.border.get_or_insert_with(Default::default).width = v.clamp(0.0, 100.0))}
                {num!("Radius".into(), "br", b.border.as_ref().map(|x| x.radius).unwrap_or(0.0), |x: &mut Block, v: f64| x.base.border.get_or_insert_with(Default::default).radius = v.clamp(0.0, 1000.0))}
            }
            ColorField {
                label: "Border colour",
                value: b.border.as_ref().map(|x| x.color.clone()),
                on_change: { let block = block.clone(); move |c: Option<Color>| if let Some(c) = c { patch(doc, &block, "bc", |x| x.base.border.get_or_insert_with(Default::default).color = c) } },
                on_done: done,
            }
        }
        KindPanel { block: block.clone(), locale }
    }
}

/// Stacking order within the block's parent.
#[component]
fn LayerOrder(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let course = doc.course.read().clone();
    let Some((parent, index)) = locate(&course, block.id()) else { return rsx! {} };
    let count = doc.current_slide().map(|s| s.base.blocks.len()).unwrap_or(0);
    let mv = move |to: usize| {
        doc.edit(Op::MoveBlock { id: block.id().clone(), parent: parent.clone(), index: to }, None);
    };
    let (mut back, mut fwd) = (mv.clone(), mv);
    rsx! {
        div { class: "studio-row",
            button { r#type: "button", class: "studio-button small ghost", disabled: index == 0, onclick: move |_| back(index - 1), "Send back" }
            button { r#type: "button", class: "studio-button small ghost", disabled: index + 1 >= count, onclick: move |_| fwd(index + 1), "Bring forward" }
        }
    }
}

#[component]
fn KindPanel(block: Block, locale: String) -> Element {
    let doc = use_context::<Doc>();
    let done = move |_| doc.seal();
    let loc = locale.clone();
    match &block.kind {
        BlockKind::Text { content, style } => {
            let html = content.get(&locale).unwrap_or_default().to_owned();
            rsx! {
                section { class: "studio-section",
                    h3 { "Text" }
                    TextField {
                        label: "Content (HTML)",
                        value: html,
                        multiline: true,
                        on_change: { let block = block.clone(); move |v: String| patch(doc, &block, "content", |x| if let BlockKind::Text { content, .. } = &mut x.kind { set_text(content, &loc, v) }) },
                        on_done: done,
                    }
                    div { class: "studio-grid",
                        NumberField {
                            label: "Size",
                            value: style.font_size,
                            on_change: { let block = block.clone(); move |v: f64| patch(doc, &block, "fs", |x| if let BlockKind::Text { style, .. } = &mut x.kind { style.font_size = v.clamp(1.0, 1000.0) }) },
                            on_done: done,
                        }
                        label { class: "studio-field",
                            span { "Weight" }
                            select {
                                onchange: { let block = block.clone(); move |e: FormEvent| { let w = if e.value() == "700" { FontWeight::W700 } else { FontWeight::W400 }; patch(doc, &block, "fw", |x| if let BlockKind::Text { style, .. } = &mut x.kind { style.font_weight = w }) } },
                                option { value: "400", selected: style.font_weight != FontWeight::W700, "Regular" }
                                option { value: "700", selected: style.font_weight == FontWeight::W700, "Bold" }
                            }
                        }
                        label { class: "studio-field",
                            span { "Align" }
                            select {
                                onchange: { let block = block.clone(); move |e: FormEvent| {
                                    let a = match e.value().as_str() { "center" => TextAlign::Center, "right" => TextAlign::Right, "justify" => TextAlign::Justify, _ => TextAlign::Left };
                                    patch(doc, &block, "ta", |x| if let BlockKind::Text { style, .. } = &mut x.kind { style.text_align = a })
                                } },
                                for (v, l) in [("left", "Left"), ("center", "Centre"), ("right", "Right"), ("justify", "Justify")] {
                                    option { key: "{v}", value: v, selected: format!("{:?}", style.text_align).to_lowercase() == v, "{l}" }
                                }
                            }
                        }
                    }
                    ColorField {
                        label: "Text colour",
                        value: Some(style.color.clone()),
                        on_change: { let block = block.clone(); move |c: Option<Color>| if let Some(c) = c { patch(doc, &block, "tc", |x| if let BlockKind::Text { style, .. } = &mut x.kind { style.color = c }) } },
                        on_done: done,
                    }
                }
            }
        }
        BlockKind::Image { src, alt, .. } => rsx! {
            section { class: "studio-section",
                h3 { "Image" }
                AssetPicker {
                    value: src.to_string(),
                    accept: "image/*",
                    on_pick: { let block = block.clone(); move |p: MediaSrc| patch(doc, &block, "src", |x| if let BlockKind::Image { src, .. } = &mut x.kind { *src = p }) },
                }
                TextField {
                    label: "Alt text",
                    value: alt.get(&locale).unwrap_or_default().to_owned(),
                    on_change: { let block = block.clone(); move |v: String| patch(doc, &block, "alt", |x| if let BlockKind::Image { alt, .. } = &mut x.kind { set_text(alt, &loc, v) }) },
                    on_done: done,
                }
            }
        },
        BlockKind::Video { src, .. } | BlockKind::Audio { src, .. } => rsx! {
            section { class: "studio-section",
                h3 { "Media" }
                AssetPicker {
                    value: src.to_string(),
                    accept: "video/*,audio/*",
                    on_pick: { let block = block.clone(); move |p: MediaSrc| patch(doc, &block, "src", |x| match &mut x.kind { BlockKind::Video { src, .. } | BlockKind::Audio { src, .. } => *src = p, _ => {} }) },
                }
            }
        },
        BlockKind::Shape { shape, .. } => rsx! {
            section { class: "studio-section",
                h3 { "Shape" }
                label { class: "studio-field",
                    span { "Kind" }
                    select {
                        onchange: { let block = block.clone(); move |e: FormEvent| {
                            let k = match e.value().as_str() { "circle" => ShapeKind::Circle, "triangle" => ShapeKind::Triangle, "line" => ShapeKind::Line, "arrow" => ShapeKind::Arrow, "star" => ShapeKind::Star, _ => ShapeKind::Rectangle };
                            patch(doc, &block, "shape", |x| if let BlockKind::Shape { shape, .. } = &mut x.kind { *shape = k })
                        } },
                        for v in ["rectangle", "circle", "triangle", "line", "arrow", "star"] {
                            option { key: "{v}", value: v, selected: format!("{shape:?}").to_lowercase() == v, "{v}" }
                        }
                    }
                }
            }
        },
        BlockKind::Button { label, action, .. } => {
            let slides: Vec<(Id, String)> = doc.course.read().slides().map(|s| (s.id().clone(), s.base.name.clone())).collect();
            let kind = action.as_ref().map(|a| a.kind);
            let target = action.as_ref().and_then(|a| a.target.clone()).unwrap_or_default();
            rsx! {
                section { class: "studio-section",
                    h3 { "Button" }
                    TextField {
                        label: "Label",
                        value: label.get(&locale).unwrap_or_default().to_owned(),
                        on_change: { let block = block.clone(); move |v: String| patch(doc, &block, "label", |x| if let BlockKind::Button { label, .. } = &mut x.kind { set_text(label, &loc, v) }) },
                        on_done: done,
                    }
                    label { class: "studio-field wide",
                        span { "When clicked" }
                        select {
                            onchange: { let block = block.clone(); move |e: FormEvent| {
                                let a = match e.value().as_str() {
                                    "next" => Some(ButtonActionType::NextSlide), "prev" => Some(ButtonActionType::PrevSlide),
                                    "slide" => Some(ButtonActionType::GoToSlide), "url" => Some(ButtonActionType::OpenUrl),
                                    "submit" => Some(ButtonActionType::Submit), _ => None,
                                };
                                patch(doc, &block, "action", |x| if let BlockKind::Button { action, .. } = &mut x.kind { *action = a.map(|kind| ButtonAction { kind, target: None }) })
                            } },
                            option { value: "", selected: kind.is_none(), "Nothing (use triggers)" }
                            option { value: "next", selected: kind == Some(ButtonActionType::NextSlide), "Next slide" }
                            option { value: "prev", selected: kind == Some(ButtonActionType::PrevSlide), "Previous slide" }
                            option { value: "slide", selected: kind == Some(ButtonActionType::GoToSlide), "Go to slide…" }
                            option { value: "url", selected: kind == Some(ButtonActionType::OpenUrl), "Open web page…" }
                            option { value: "submit", selected: kind == Some(ButtonActionType::Submit), "Submit" }
                        }
                    }
                    if kind == Some(ButtonActionType::GoToSlide) {
                        label { class: "studio-field wide",
                            span { "Slide" }
                            select {
                                onchange: { let block = block.clone(); move |e: FormEvent| { let t = e.value(); patch(doc, &block, "target", |x| if let BlockKind::Button { action: Some(a), .. } = &mut x.kind { a.target = Some(t) }) } },
                                option { value: "", "Choose…" }
                                for (id, name) in slides {
                                    option { key: "{id}", value: "{id}", selected: id.as_str() == target, "{name}" }
                                }
                            }
                        }
                    }
                    if kind == Some(ButtonActionType::OpenUrl) {
                        TextField {
                            label: "Web address (https://)",
                            value: target,
                            on_change: { let block = block.clone(); move |v: String| patch(doc, &block, "target", |x| if let BlockKind::Button { action: Some(a), .. } = &mut x.kind { a.target = Some(v) }) },
                            on_done: done,
                        }
                    }
                }
            }
        }
        _ => rsx! { p { class: "studio-muted", "More settings for this block type are coming." } },
    }
}

/// Choose an uploaded asset, or upload a new one.
#[component]
fn AssetPicker(value: String, accept: String, on_pick: EventHandler<MediaSrc>) -> Element {
    let doc = use_context::<Doc>();
    let tenant = doc.tenant.read().clone();
    let t = tenant.clone();
    let mut assets = use_resource(move || {
        let t = t.clone();
        async move { api::list_assets(&t).await.unwrap_or_default() }
    });
    let mut status = use_signal(|| None::<String>);
    let prefix = accept.split(['/', ',']).next().unwrap_or("").to_owned();
    let list: Vec<_> = assets
        .read()
        .clone()
        .unwrap_or_default()
        .into_iter()
        .filter(|a| accept.contains(a.mime_type.as_str().split('/').next().unwrap_or("")) || prefix.is_empty())
        .collect();

    rsx! {
        label { class: "studio-field wide",
            span { "File" }
            select {
                onchange: move |e: FormEvent| if let Ok(src) = MediaSrc::try_from(e.value()) { on_pick.call(src) },
                option { value: "", "Choose…" }
                for a in list {
                    option { key: "{a.id}", value: "{a.path}", selected: a.path.as_str() == value, "{a.name}" }
                }
            }
        }
        label { class: "studio-button small ghost studio-file",
            "Upload…"
            input {
                r#type: "file",
                accept: "{accept}",
                onchange: move |e: FormEvent| {
                    let tenant = tenant.clone();
                    async move {
                        let Some(file) = e.files().into_iter().next() else { return };
                        let mime = file.content_type().unwrap_or_else(|| "application/octet-stream".into());
                        status.set(Some(format!("Uploading {}…", file.name())));
                        let bytes = match file.read_bytes().await { Ok(b) => b.to_vec(), Err(err) => return status.set(Some(err.to_string())) };
                        match api::upload_asset(&tenant, &file.name(), &mime, bytes).await {
                            Ok(asset) => {
                                status.set(None);
                                assets.restart();
                                if let Ok(src) = MediaSrc::try_from(asset.path.to_string()) { on_pick.call(src) }
                            }
                            Err(err) => status.set(Some(err.describe())),
                        }
                    }
                },
            }
        }
        if let Some(s) = status() {
            p { class: "studio-muted", "{s}" }
        }
    }
}

// ---------------------------------------------------------------------------
// Slide and course
// ---------------------------------------------------------------------------

fn patch_slide(doc: Doc, slide: &Slide, field: &str, f: impl FnOnce(&mut Slide)) {
    let Some(current) = doc.course.peek().find_slide(slide.id()).cloned() else { return };
    let mut s = current.clone();
    f(&mut s);
    if s != current {
        doc.edit(Op::ReplaceSlide { slide: s }, Some(&format!("{}:{field}", slide.id())));
    }
}

#[component]
fn SlidePanel(slide: Slide) -> Element {
    let doc = use_context::<Doc>();
    let done = move |_| doc.seal();
    let locale = doc.course.read().metadata.language.to_string();
    rsx! {
        h2 { class: "studio-panel-title", "Slide" }
        section { class: "studio-section",
            TextField {
                label: "Name",
                value: slide.base.name.clone(),
                on_change: { let s = slide.clone(); move |v: String| if !v.trim().is_empty() { patch_slide(doc, &s, "name", |x| x.base.name = v.trim().to_owned()) } },
                on_done: done,
            }
            TextField {
                label: "Notes",
                value: slide.base.notes.clone().unwrap_or_default(),
                multiline: true,
                on_change: { let s = slide.clone(); move |v: String| patch_slide(doc, &s, "notes", |x| x.base.notes = (!v.is_empty()).then_some(v)) },
                on_done: done,
            }
            ColorField {
                label: "Background",
                value: slide.base.background.as_ref().and_then(|b| b.color.clone()),
                on_change: { let s = slide.clone(); move |c: Option<Color>| patch_slide(doc, &s, "bg", |x| x.base.background.get_or_insert_with(Background::default).color = c) },
                on_done: done,
            }
            Check {
                label: "Show in menu",
                value: slide.base.show_in_menu,
                on_change: { let s = slide.clone(); move |v| patch_slide(doc, &s, "menu", |x| x.base.show_in_menu = v) },
            }
        }
        if let SlideKind::Quiz { question } = &slide.kind {
            QuestionPanel { slide: slide.clone(), question_kind: question.kind.clone(), prompt: question.base.prompt.get(&locale).unwrap_or_default().to_owned(), points: question.base.points, locale }
        }
    }
}

#[component]
fn QuestionPanel(slide: Slide, question_kind: QuestionKind, prompt: String, points: f64, locale: String) -> Element {
    let doc = use_context::<Doc>();
    let done = move |_| doc.seal();
    let edit_q = move |s: &Slide, field: &str, f: &dyn Fn(&mut podium_core::schema::Question)| {
        patch_slide(doc, s, field, |x| if let SlideKind::Quiz { question } = &mut x.kind { f(question) })
    };
    let loc = locale.clone();
    rsx! {
        section { class: "studio-section",
            h3 { "Question" }
            TextField {
                label: "Prompt",
                value: prompt,
                multiline: true,
                on_change: { let s = slide.clone(); let loc = loc.clone(); move |v: String| edit_q(&s, "prompt", &|q| set_text(&mut q.base.prompt, &loc, v.clone())) },
                on_done: done,
            }
            NumberField {
                label: "Points",
                value: points,
                on_change: { let s = slide.clone(); move |v: f64| edit_q(&s, "points", &|q| q.base.points = v.clamp(0.0, 10_000.0)) },
                on_done: done,
            }
            match question_kind {
                QuestionKind::MultipleChoice { choices, allow_multiple } => rsx! {
                    Check {
                        label: "Allow more than one answer",
                        value: allow_multiple,
                        on_change: { let s = slide.clone(); move |v| edit_q(&s, "multi", &|q| if let QuestionKind::MultipleChoice { allow_multiple, .. } = &mut q.kind { *allow_multiple = v }) },
                    }
                    ol { class: "studio-choices",
                        for (i, c) in choices.iter().enumerate() {
                            li { key: "{c.id}",
                                input {
                                    r#type: "checkbox",
                                    "aria-label": "Correct",
                                    checked: c.correct,
                                    onchange: { let s = slide.clone(); move |e: FormEvent| { let v = e.checked(); edit_q(&s, "correct", &|q| if let QuestionKind::MultipleChoice { choices, .. } = &mut q.kind { choices[i].correct = v }) } },
                                }
                                input {
                                    r#type: "text",
                                    "aria-label": "Choice {i + 1}",
                                    value: "{c.text.get(&locale).unwrap_or_default()}",
                                    oninput: { let s = slide.clone(); let loc = loc.clone(); move |e: FormEvent| { let v = e.value(); edit_q(&s, &format!("choice{i}"), &|q| if let QuestionKind::MultipleChoice { choices, .. } = &mut q.kind { set_text(&mut choices[i].text, &loc, v.clone()) }) } },
                                    onblur: done,
                                    onkeydown: move |e| e.stop_propagation(),
                                }
                                button {
                                    r#type: "button",
                                    "aria-label": "Remove choice",
                                    disabled: choices.len() <= 2,
                                    onclick: { let s = slide.clone(); move |_| edit_q(&s, "remove", &|q| if let QuestionKind::MultipleChoice { choices, .. } = &mut q.kind { choices.remove(i); }) },
                                    "✕"
                                }
                            }
                        }
                    }
                    button {
                        r#type: "button",
                        class: "studio-button small ghost",
                        disabled: choices.len() >= 50,
                        onclick: { let s = slide.clone(); let loc = loc.clone(); move |_| edit_q(&s, "add", &|q| if let QuestionKind::MultipleChoice { choices, .. } = &mut q.kind {
                            choices.push(AnswerChoice { id: Id::new(), text: Localized::single(&loc, "New choice"), correct: false, feedback: None })
                        }) },
                        "+ Choice"
                    }
                },
                QuestionKind::TrueFalse { correct_answer } => rsx! {
                    Check {
                        label: "The answer is true",
                        value: correct_answer,
                        on_change: { let s = slide.clone(); move |v| edit_q(&s, "tf", &|q| if let QuestionKind::TrueFalse { correct_answer } = &mut q.kind { *correct_answer = v }) },
                    }
                },
                _ => rsx! { p { class: "studio-muted", "Editing this question type is coming soon." } },
            }
        }
    }
}

#[component]
fn CoursePanel() -> Element {
    let doc = use_context::<Doc>();
    let course: Course = (*doc.course.read()).as_ref().clone();
    let locale = course.metadata.language.to_string();
    let done = move |_| doc.seal();
    let meta = course.metadata.clone();
    rsx! {
        details { class: "studio-section",
            summary { "Course settings" }
            TextField {
                label: "Title",
                value: meta.title.get(&locale).unwrap_or_default().to_owned(),
                on_change: { let meta = meta.clone(); move |v: String| {
                    let mut m: CourseMetadata = meta.clone();
                    set_text(&mut m.title, &locale, v);
                    doc.edit(Op::SetMetadata { metadata: m }, Some("course:title"));
                } },
                on_done: done,
            }
            label { class: "studio-field wide",
                span { "Navigation" }
                select {
                    onchange: { let nav = course.navigation.clone(); move |e: FormEvent| {
                        let mut n = nav.clone();
                        n.mode = match e.value().as_str() { "free" => NavigationMode::Free, "locked" => NavigationMode::Locked, _ => NavigationMode::Linear };
                        doc.edit(Op::SetNavigation { navigation: n }, None);
                    } },
                    option { value: "linear", selected: course.navigation.mode == NavigationMode::Linear, "Linear: finish each slide to move on" }
                    option { value: "free", selected: course.navigation.mode == NavigationMode::Free, "Free: go anywhere" }
                    option { value: "locked", selected: course.navigation.mode == NavigationMode::Locked, "Locked: revisit only" }
                }
            }
            NumberField {
                label: "Passing score %",
                value: course.scoring.passing_score,
                on_change: { let sc = course.scoring.clone(); move |v: f64| {
                    let mut s = sc.clone();
                    s.passing_score = v.clamp(0.0, 100.0);
                    doc.edit(Op::SetScoring { scoring: s }, Some("course:passing"));
                } },
                on_done: done,
            }
        }
    }
}
