//! Dioxus components that draw a slide. They hold no course logic: the
//! engine decides what is visible and in which state, and these paint it
//! and report learner actions back through [`Env::emit`].

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use dioxus::prelude::*;
use podium_core::schema::{
    BackgroundLayer, Block, BlockKind, Course, HotspotShape, ImageBlockFit, Localized, ScalarValue, ShapeKind,
    Slide, SlideLayer, SlotFill, VideoProvider,
};
use podium_core::{Id, MediaSrc};

use crate::css::{self, Assets, BaseUrl};
use crate::html;
use crate::motion;

/// Something the learner did to a block.
#[derive(Debug, Clone, PartialEq)]
pub enum BlockEvent {
    Click(Id),
    Hover(Id),
    MediaEnded(Id),
    Input { variable: Id, value: ScalarValue },
}

/// What the engine says about the current moment, for painting.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub slide_ms: f64,
    pub layer_ms: BTreeMap<Id, f64>,
    pub states: BTreeMap<Id, String>,
    pub classes: BTreeMap<Id, BTreeSet<String>>,
    pub layers: Vec<Id>,
}

/// Rendering context, provided once by the host app.
#[derive(Clone)]
pub struct Env {
    /// The course being shown. The player sets it once; the studio updates
    /// it on every edit, which repaints the canvas.
    pub course: Signal<Arc<Course>>,
    pub assets: BaseUrl,
    pub locale: String,
    pub view: Signal<View>,
    pub emit: Callback<BlockEvent>,
    /// Studio canvas mode: every block shows regardless of timeline windows
    /// and animations, and media never autoplays.
    pub editing: bool,
}

impl Env {
    pub fn course(&self) -> Arc<Course> {
        self.course.read().clone()
    }

    fn text<const N: usize>(&self, s: &Localized<N>) -> String {
        let course = self.course();
        let fallback = course.metadata.language.as_str();
        s.resolve(&self.locale, fallback).unwrap_or_default().to_owned()
    }

    fn url(&self, src: &MediaSrc) -> String {
        self.assets.url(src)
    }
}

/// The slide canvas at authored size: background, blocks, then visible
/// layers on top. The host scales it to fit.
#[component]
pub fn Stage(slide_id: Id) -> Element {
    let env = use_context::<Env>();
    let Some(slide) = env.course().slides().find(|s| s.id() == &slide_id).cloned() else {
        return rsx! { div { "Slide not found" } };
    };
    let size = env.course().stage_size;
    let view = env.view.read();
    let t = view.slide_ms;
    let layers: Vec<SlideLayer> =
        view.layers.iter().filter_map(|id| slide.base.layers.iter().find(|l| &l.id == id).cloned()).collect();
    drop(view);
    let hide_base = layers.iter().any(|l| l.hide_base_objects);
    let block_base = layers.iter().any(|l| l.prevent_base_interaction || l.is_dialog);

    rsx! {
        div {
            class: "podium-stage",
            style: "position:relative;overflow:hidden;width:{size.width}px;height:{size.height}px;background:{env.course().theme.colors.background};",
            Background { slide: slide.clone() }
            if !hide_base {
                div {
                    style: if block_base { "position:absolute;inset:0;pointer-events:none;" } else { "position:absolute;inset:0;" },
                    for block in slide.base.blocks.iter() {
                        BlockView { key: "{block.id()}", block: block.clone(), t_ms: t, timeline: slide.base.timeline.clone() }
                    }
                }
            }
            for layer in layers {
                LayerView { key: "{layer.id}", layer: layer.clone() }
            }
        }
    }
}

#[component]
fn Background(slide: Slide) -> Element {
    let env = use_context::<Env>();
    let theme_stack = env.course().theme.background_stack.clone();
    let own = slide.base.background_stack.clone();
    // A slide stack replaces the theme's unless it says to layer over it.
    let mut layers: Vec<BackgroundLayer> = Vec::new();
    match &own {
        Some(s) if s.mode == podium_core::schema::StackMode::Over => {
            layers.extend(theme_stack.iter().flat_map(|t| t.layers.clone()));
            layers.extend(s.layers.clone());
        }
        Some(s) => layers.extend(s.layers.clone()),
        None => {
            if let Some(bg) = &slide.base.background {
                if let Some(c) = &bg.color {
                    layers.push(BackgroundLayer::Color { value: c.clone(), common: Default::default() });
                }
                if let Some(img) = &bg.image {
                    layers.push(BackgroundLayer::Image {
                        src: img.clone(),
                        fit: match bg.fit {
                            podium_core::schema::BackgroundFit::Cover => podium_core::schema::ImageFit::Cover,
                            podium_core::schema::BackgroundFit::Contain => podium_core::schema::ImageFit::Contain,
                            podium_core::schema::BackgroundFit::Fill => podium_core::schema::ImageFit::Fill,
                        },
                        position: "center".into(),
                        scale: 1.0,
                        common: Default::default(),
                    });
                }
            } else {
                layers.extend(theme_stack.iter().flat_map(|t| t.layers.clone()));
            }
        }
    }
    rsx! {
        for (i, layer) in layers.iter().enumerate() {
            if let Some(style) = background_layer_css(layer, &env.assets) {
                div { key: "{i}", style: "position:absolute;inset:0;pointer-events:none;{style}" }
            }
        }
    }
}

fn background_layer_css(layer: &BackgroundLayer, assets: &BaseUrl) -> Option<String> {
    let (paint, common) = match layer {
        BackgroundLayer::Color { value, common } => (value.to_string(), common),
        BackgroundLayer::Gradient { fill, common } => (css::fill(fill, assets)?, common),
        BackgroundLayer::Image { src, fit, position, scale, common } => {
            let fill = podium_core::schema::Fill::Image { src: src.clone(), fit: *fit, position: position.clone() };
            let paint = css::fill(&fill, assets)?;
            let zoom = if (*scale - 1.0).abs() > f64::EPSILON { format!("transform:scale({scale});") } else { String::new() };
            return common.visible.then(|| {
                format!("background:{paint};opacity:{};mix-blend-mode:{};{zoom}", common.opacity, css::blend(common.blend_mode))
            });
        }
        // Pattern and decoration presets need the preset library (not yet ported).
        BackgroundLayer::Pattern { .. } | BackgroundLayer::Decoration { .. } => return None,
    };
    common
        .visible
        .then(|| format!("background:{paint};opacity:{};mix-blend-mode:{};", common.opacity, css::blend(common.blend_mode)))
}

#[component]
fn LayerView(layer: SlideLayer) -> Element {
    let env = use_context::<Env>();
    let size = env.course().stage_size;
    let t = env.view.read().layer_ms.get(&layer.id).copied().unwrap_or(0.0);
    let w = layer.width_pct.unwrap_or(100.0);
    let h = layer.height_pct.unwrap_or(100.0);
    let (left, top) = match layer.anchor {
        Some(podium_core::schema::Anchor::TopRight) => (100.0 - w, 0.0),
        Some(podium_core::schema::Anchor::BottomLeft) => (0.0, 100.0 - h),
        Some(podium_core::schema::Anchor::BottomRight) => (100.0 - w, 100.0 - h),
        Some(podium_core::schema::Anchor::Center) => ((100.0 - w) / 2.0, (100.0 - h) / 2.0),
        _ => (0.0, 0.0),
    };
    rsx! {
        if layer.is_dialog {
            div { style: "position:absolute;inset:0;background:rgba(0,0,0,0.5);" }
        }
        div {
            class: "podium-layer",
            role: if layer.is_dialog { "dialog" } else { "group" },
            style: "position:absolute;left:{left}%;top:{top}%;width:{w}%;height:{h}%;overflow:hidden;",
            // Layer blocks use slide coordinates; offset them back.
            div {
                style: "position:absolute;left:{-left / 100.0 * size.width as f64}px;top:{-top / 100.0 * size.height as f64}px;width:{size.width}px;height:{size.height}px;",
                for block in layer.blocks.iter() {
                    BlockView { key: "{block.id()}", block: block.clone(), t_ms: t, timeline: layer.timeline.clone() }
                }
            }
        }
    }
}

/// One block: its box (geometry, paint, animation frame) and its content.
#[component]
pub fn BlockView(block: Block, t_ms: f64, timeline: Option<podium_core::schema::Timeline>) -> Element {
    let env = use_context::<Env>();
    let view = env.view.read();
    let state = view.states.get(block.id()).cloned().unwrap_or_else(|| block.base.initial_state.clone());
    let classes = view.classes.get(block.id()).map(|c| c.iter().cloned().collect::<Vec<_>>().join(" ")).unwrap_or_default();
    drop(view);
    if !env.editing && !motion::block_visible(&block, &state, t_ms) {
        return rsx! {};
    }
    let frame = if env.editing { motion::Frame::default() } else { motion::frame(&block, timeline.as_ref(), t_ms) };
    let mut style = css::block_box(&block, &env.assets);
    if env.editing && !block.base.visible {
        // Hidden blocks stay visible, faintly, so authors can select them.
        style.push_str("opacity:0.35;");
    }
    if let Some(o) = frame.opacity {
        style.push_str(&format!("opacity:{:.3};", o * block.base.opacity));
    }
    let mut transform = css::base_transform(&block.base);
    transform.extend(frame.transform.iter().cloned());
    if !frame.transform.is_empty() {
        style.push_str(&format!("transform:{};", transform.join(" ")));
    }
    if let Some(f) = &frame.filter {
        style.push_str(&format!("filter:{f};"));
    }
    if let Some(c) = &frame.clip {
        style.push_str(&format!("clip-path:{c};"));
    }
    if state == "disabled" {
        style.push_str("pointer-events:none;filter:grayscale(0.6);opacity:0.6;");
    }
    let id = block.id().clone();
    let (click_id, hover_id) = (id.clone(), id.clone());
    let a11y = block.base.a11y.clone().unwrap_or_default();
    let label = a11y.alt_text.as_ref().map(|t| env.text(t)).or(a11y.aria_label.clone());

    rsx! {
        div {
            class: "podium-block podium-block-{block.kind.type_name()} state-{state} {classes}",
            "data-id": "{id}",
            style: "{style}",
            "aria-hidden": if a11y.decorative { "true" } else { "false" },
            "aria-label": label,
            role: a11y.role.clone(),
            onclick: move |e| {
                e.stop_propagation();
                env.emit.call(BlockEvent::Click(click_id.clone()));
            },
            onmouseenter: move |_| env.emit.call(BlockEvent::Hover(hover_id.clone())),
            BlockContent { block: block.clone(), t_ms }
        }
    }
}

fn shape_clip(shape: ShapeKind) -> &'static str {
    match shape {
        ShapeKind::Rectangle => "",
        ShapeKind::Circle => "border-radius:50%;",
        ShapeKind::Triangle => "clip-path:polygon(50% 0, 100% 100%, 0 100%);",
        ShapeKind::Line => "clip-path:inset(calc(50% - 1px) 0);",
        ShapeKind::Arrow => "clip-path:polygon(0 35%, 65% 35%, 65% 10%, 100% 50%, 65% 90%, 65% 65%, 0 65%);",
        ShapeKind::Star => {
            "clip-path:polygon(50% 0, 61% 35%, 98% 35%, 68% 57%, 79% 91%, 50% 70%, 21% 91%, 32% 57%, 2% 35%, 39% 35%);"
        }
    }
}

/// YouTube or Vimeo embed URL for a watch link, or `None`.
fn embed_url(provider: VideoProvider, src: &str) -> Option<String> {
    let id_ok = |id: &str| !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    match provider {
        VideoProvider::Youtube => {
            let id = src
                .split_once("v=")
                .map(|(_, r)| r.split('&').next().unwrap_or(""))
                .or_else(|| src.rsplit_once("youtu.be/").map(|(_, r)| r.split('?').next().unwrap_or("")))
                .or_else(|| src.rsplit_once("/embed/").map(|(_, r)| r.split('?').next().unwrap_or("")))?;
            id_ok(id).then(|| format!("https://www.youtube-nocookie.com/embed/{id}"))
        }
        VideoProvider::Vimeo => {
            let id = src.trim_end_matches('/').rsplit('/').next()?;
            (id_ok(id) && id.bytes().all(|b| b.is_ascii_digit())).then(|| format!("https://player.vimeo.com/video/{id}"))
        }
        VideoProvider::SelfHosted => None,
    }
}

#[component]
fn BlockContent(block: Block, t_ms: f64) -> Element {
    let env = use_context::<Env>();
    let id = block.id().clone();
    match &block.kind {
        BlockKind::Text { content, style } => {
            let html = html::sanitize(&env.text(content));
            rsx! { div { style: "{css::text(style)}", dangerous_inner_html: "{html}" } }
        }
        BlockKind::Image { src, alt, fit, filter } => {
            let fit = match fit {
                ImageBlockFit::Cover => "cover",
                ImageBlockFit::Contain => "contain",
                ImageBlockFit::Fill => "fill",
                ImageBlockFit::None => "none",
            };
            let f = filter.as_ref().map(css::filter).unwrap_or_default();
            let blend = filter.as_ref().and_then(|f| f.blend_mode).map(css::blend).unwrap_or("normal");
            rsx! {
                img {
                    src: "{env.url(src)}",
                    alt: "{html::plain(&env.text(alt))}",
                    draggable: "false",
                    style: "width:100%;height:100%;object-fit:{fit};filter:{f};mix-blend-mode:{blend};display:block;",
                }
            }
        }
        BlockKind::Video { src, provider, autoplay, captions } => match embed_url(*provider, src.as_str()) {
            Some(url) => rsx! {
                iframe {
                    src: "{url}",
                    style: "width:100%;height:100%;border:0;",
                    allow: "fullscreen; picture-in-picture",
                    "sandbox": "allow-scripts allow-same-origin allow-presentation",
                    referrerpolicy: "strict-origin-when-cross-origin",
                }
            },
            None => rsx! {
                video {
                    src: "{env.url(src)}",
                    controls: true,
                    autoplay: *autoplay && !env.editing,
                    playsinline: true,
                    style: "width:100%;height:100%;background:#000;",
                    onended: move |_| env.emit.call(BlockEvent::MediaEnded(id.clone())),
                    for (lang, track) in captions.iter().flatten() {
                        track { key: "{lang}", kind: "captions", srclang: "{lang}", src: "{env.assets.0.trim_end_matches('/')}/{track}" }
                    }
                }
            },
        },
        BlockKind::Audio { src, autoplay, show_on_canvas, .. } => {
            let visible = show_on_canvas.unwrap_or(false);
            rsx! {
                audio {
                    src: "{env.url(src)}",
                    controls: visible,
                    autoplay: *autoplay && !env.editing,
                    style: if visible { "width:100%;" } else { "display:none;" },
                    onended: move |_| env.emit.call(BlockEvent::MediaEnded(id.clone())),
                }
            }
        }
        BlockKind::Shape { shape, .. } => {
            let clip = shape_clip(*shape);
            // The box carries the paint; reshape it.
            rsx! { div { style: "position:absolute;inset:0;background:inherit;{clip}" } }
        }
        BlockKind::Button { label, style, .. } => {
            let text_css = style.as_ref().map(css::text).unwrap_or_else(|| {
                "color:#fff;font:600 16px system-ui,sans-serif;display:flex;align-items:center;justify-content:center;width:100%;height:100%;".into()
            });
            rsx! {
                button {
                    r#type: "button",
                    style: "all:unset;box-sizing:border-box;cursor:pointer;width:100%;height:100%;{text_css}",
                    "{html::plain(&env.text(label))}"
                }
            }
        }
        BlockKind::Hotspot { shape, feedback, .. } => {
            let radius = if *shape == HotspotShape::Circle { "border-radius:50%;" } else { "" };
            let label = feedback.as_ref().map(|f| html::plain(&env.text(f))).unwrap_or_default();
            rsx! { button { r#type: "button", "aria-label": "{label}", style: "all:unset;position:absolute;inset:0;cursor:pointer;{radius}" } }
        }
        BlockKind::Embed { html } => rsx! {
            // No allow-same-origin: the embed can't touch the player or its cookies.
            iframe { srcdoc: "{html}", "sandbox": "allow-scripts allow-forms allow-popups", style: "width:100%;height:100%;border:0;" }
        },
        BlockKind::Slider { min, max, step, default_value, variable_id, label, show_value, fill_color, .. } => rsx! {
            RangeControl {
                min: *min, max: *max, step: *step, initial: *default_value, variable: variable_id.clone(),
                label: label.as_ref().map(|l| html::plain(&env.text(l))).unwrap_or_default(),
                show_value: *show_value, accent: fill_color.to_string(),
            }
        },
        BlockKind::Dial { min, max, step, default_value, variable_id, label, fill_color, .. } => rsx! {
            RangeControl {
                min: *min, max: *max, step: *step, initial: *default_value, variable: variable_id.clone(),
                label: label.as_ref().map(|l| html::plain(&env.text(l))).unwrap_or_default(),
                show_value: true, accent: fill_color.to_string(),
            }
        },
        BlockKind::Marker { label, content, .. } => rsx! {
            MarkerView { title: html::plain(&env.text(label)), body: html::sanitize(&env.text(content)) }
        },
        BlockKind::ScrollPanel { inner_blocks, scroll_direction, show_scrollbar } => {
            let overflow = match scroll_direction {
                podium_core::schema::ScrollDirection::Vertical => "overflow-x:hidden;overflow-y:auto;",
                podium_core::schema::ScrollDirection::Horizontal => "overflow-x:auto;overflow-y:hidden;",
                podium_core::schema::ScrollDirection::Both => "overflow:auto;",
            };
            let bar = if *show_scrollbar { "" } else { "scrollbar-width:none;" };
            rsx! {
                div { style: "position:absolute;inset:0;{overflow}{bar}",
                    div { style: "position:relative;",
                        Children { blocks: inner_blocks.clone(), t_ms }
                    }
                }
            }
        }
        BlockKind::Svg { src, markup } => {
            // Markup is shown as an image, which can't run script.
            let url = match markup {
                Some(m) => Some(format!("data:image/svg+xml;charset=utf-8,{}", percent_encode(m))),
                None => MediaSrc::try_from(src.as_str()).ok().map(|s| env.url(&s)),
            };
            rsx! {
                if let Some(u) = url {
                    img { src: "{u}", alt: "", style: "width:100%;height:100%;display:block;" }
                }
            }
        }
        BlockKind::Group { children } => rsx! { Children { blocks: children.clone(), t_ms } },
        BlockKind::Container { layout, cols, gutter, padding, children } => {
            if *layout == podium_core::schema::ContainerLayout::Grid {
                rsx! {
                    div { style: "display:grid;grid-template-columns:repeat({cols}, 1fr);gap:{gutter}px;padding:{padding}px;width:100%;height:100%;box-sizing:border-box;",
                        for child in children.iter() {
                            div { key: "{child.id()}", style: "position:relative;grid-column:span {child.base.col_span.unwrap_or(*cols)};min-height:{child.base.size.height}px;",
                                BlockContent { block: child.clone(), t_ms }
                            }
                        }
                    }
                }
            } else {
                rsx! { Children { blocks: children.clone(), t_ms } }
            }
        }
        BlockKind::ComponentInstance { component_id } => {
            let Some(master) = env.course().components.iter().find(|c| &c.id == component_id).cloned() else {
                return rsx! {};
            };
            let (sx, sy) = (block.base.size.width / master.width, block.base.size.height / master.height);
            rsx! {
                div { style: "position:absolute;left:0;top:0;width:{master.width}px;height:{master.height}px;transform:scale({sx}, {sy});transform-origin:0 0;",
                    Children { blocks: master.blocks.clone(), t_ms }
                }
            }
        }
        BlockKind::Character { .. } => rsx! {},
        BlockKind::TemplateInstance { slots, .. } => {
            // Template layouts arrive with the templates crate; until then,
            // stack the slot contents so nothing authored is lost.
            let blocks: Vec<Block> = slots
                .values()
                .flat_map(|s| match s {
                    SlotFill::One(b) => vec![(**b).clone()],
                    SlotFill::Many(bs) => bs.clone(),
                })
                .collect();
            rsx! {
                div { style: "display:flex;flex-direction:column;gap:12px;width:100%;height:100%;overflow:auto;",
                    for b in blocks {
                        div { key: "{b.id()}", style: "position:relative;min-height:{b.base.size.height}px;",
                            BlockContent { block: b.clone(), t_ms }
                        }
                    }
                }
            }
        }
    }
}

/// A marker dot that opens a popover. A component of its own so the open
/// state is a hook at a fixed position, not one inside `BlockContent`'s match.
#[component]
fn MarkerView(title: String, body: String) -> Element {
    let env = use_context::<Env>();
    let mut open = use_signal(|| false);
    rsx! {
        button {
            r#type: "button",
            "aria-expanded": "{open}",
            "aria-label": "{title}",
            style: "all:unset;cursor:pointer;width:100%;height:100%;border-radius:50%;background:{env.course().theme.colors.primary};",
            onclick: move |_| open.toggle(),
        }
        if open() {
            div {
                role: "tooltip",
                style: "position:absolute;top:100%;left:0;min-width:200px;padding:8px 12px;background:#fff;color:#222;border-radius:6px;box-shadow:0 4px 16px rgba(0,0,0,.2);z-index:10;font:14px system-ui,sans-serif;",
                strong { "{title}" }
                div { dangerous_inner_html: "{body}" }
            }
        }
    }
}

/// Slider and dial: a range input that writes its bound variable.
#[component]
fn RangeControl(min: f64, max: f64, step: f64, initial: f64, variable: Option<Id>, label: String, show_value: bool, accent: String) -> Element {
    let env = use_context::<Env>();
    let mut value = use_signal(|| initial);
    rsx! {
        label {
            style: "display:flex;flex-direction:column;gap:4px;width:100%;height:100%;justify-content:center;font:14px system-ui,sans-serif;",
            if !label.is_empty() { span { "{label}" } }
            input {
                r#type: "range",
                min: "{min}",
                max: "{max}",
                step: "{step}",
                value: "{value}",
                style: "width:100%;accent-color:{accent};",
                oninput: move |e| {
                    if let Ok(v) = e.value().parse::<f64>() {
                        value.set(v);
                        if let Some(var) = &variable {
                            env.emit.call(BlockEvent::Input { variable: var.clone(), value: ScalarValue::Number(v) });
                        }
                    }
                },
            }
            if show_value { span { "{value}" } }
        }
    }
}

#[component]
fn Children(blocks: Vec<Block>, t_ms: f64) -> Element {
    rsx! {
        for child in blocks.iter() {
            BlockView { key: "{child.id()}", block: child.clone(), t_ms, timeline: None }
        }
    }
}

fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b' ' | b'=' | b':' | b'/' | b',' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_embeds() {
        assert_eq!(
            embed_url(VideoProvider::Youtube, "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1").as_deref(),
            Some("https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ")
        );
        assert_eq!(
            embed_url(VideoProvider::Youtube, "https://youtu.be/dQw4w9WgXcQ").as_deref(),
            Some("https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ")
        );
        assert_eq!(embed_url(VideoProvider::Youtube, "https://youtu.be/x\"><script>"), None);
        assert_eq!(embed_url(VideoProvider::Vimeo, "https://vimeo.com/76979871").as_deref(), Some("https://player.vimeo.com/video/76979871"));
    }

    #[test]
    fn svg_markup_is_encoded() {
        let e = percent_encode("<svg onload=\"x\">#</svg>");
        assert!(!e.contains(['<', '>', '"', '#']), "{e}");
    }
}
