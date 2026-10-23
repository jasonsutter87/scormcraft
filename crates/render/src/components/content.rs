//! What goes inside a block's box, one function per block kind.
//!
//! [`BlockContent`] only dispatches. The per-kind functions are plain
//! functions, not components: they call no hooks, so they add no component
//! boundary and can be read as templates. Kinds that need state of their own
//! (the marker's popover, the slider's value) render a small component.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use podium_core::schema::{
    Block, BlockKind, BlockLocalizedString, Component, ContainerLayout, HotspotShape, ImageBlockFit, ImageFilter,
    ScalarValue, ScrollDirection, ShapeKind, SlotFill, TextStyle, VideoProvider,
};
use podium_core::{CaptionSrc, Id, LocaleKey, MediaSrc, SafeKey};

use super::{BlockEvent, BlockView, Env};
use crate::css;
use crate::html;

#[component]
pub(super) fn BlockContent(block: Block, t_ms: f64) -> Element {
    let env = use_context::<Env>();
    let id = block.id().clone();
    match &block.kind {
        BlockKind::Text { content, style } => text(&env, content, style),
        BlockKind::Image { src, alt, fit, filter } => image(&env, src, alt, *fit, filter.as_ref()),
        BlockKind::Video { src, provider, autoplay, captions } => video(env, id, src, *provider, *autoplay, captions),
        BlockKind::Audio { src, autoplay, show_on_canvas, .. } => {
            audio(env, id, src, *autoplay, show_on_canvas.unwrap_or(false))
        }
        BlockKind::Shape { shape, .. } => shape_content(*shape),
        BlockKind::Button { label, style, .. } => button(&env, label, style.as_ref()),
        BlockKind::Hotspot { shape, feedback, .. } => hotspot(&env, *shape, feedback.as_ref()),
        BlockKind::Embed { html } => embed(html),
        BlockKind::Slider { min, max, step, default_value, variable_id, label, show_value, fill_color, .. } => rsx! {
            RangeControl {
                min: *min, max: *max, step: *step, initial: *default_value, variable: variable_id.clone(),
                label: plain_label(&env, label.as_ref()), show_value: *show_value, accent: fill_color.to_string(),
            }
        },
        BlockKind::Dial { min, max, step, default_value, variable_id, label, fill_color, .. } => rsx! {
            RangeControl {
                min: *min, max: *max, step: *step, initial: *default_value, variable: variable_id.clone(),
                label: plain_label(&env, label.as_ref()), show_value: true, accent: fill_color.to_string(),
            }
        },
        BlockKind::Marker { label, content, .. } => rsx! {
            MarkerView { title: html::plain(&env.text(label)), body: html::sanitize(&env.text(content)) }
        },
        BlockKind::ScrollPanel { inner_blocks, scroll_direction, show_scrollbar } => {
            scroll_panel(inner_blocks, *scroll_direction, *show_scrollbar, t_ms)
        }
        BlockKind::Svg { src, markup } => svg(&env, src, markup.as_deref()),
        BlockKind::Group { children } => rsx! { Children { blocks: children.clone(), t_ms } },
        BlockKind::Container { layout: ContainerLayout::Grid, cols, gutter, padding, children } => {
            grid(*cols, *gutter, *padding, children, t_ms)
        }
        BlockKind::Container { children, .. } => rsx! { Children { blocks: children.clone(), t_ms } },
        BlockKind::ComponentInstance { component_id } => {
            match env.course().components.iter().find(|c| &c.id == component_id) {
                Some(master) => component_instance(&block, master, t_ms),
                None => rsx! {},
            }
        }
        BlockKind::Character { .. } => rsx! {},
        BlockKind::TemplateInstance { slots, .. } => template_instance(slots, t_ms),
    }
}

fn plain_label(env: &Env, label: Option<&BlockLocalizedString>) -> String {
    label.map(|l| html::plain(&env.text(l))).unwrap_or_default()
}

fn text(env: &Env, content: &BlockLocalizedString, style: &TextStyle) -> Element {
    let html = html::sanitize(&env.text(content));
    rsx! { div { style: "{css::text(style)}", dangerous_inner_html: "{html}" } }
}

fn image(env: &Env, src: &MediaSrc, alt: &BlockLocalizedString, fit: ImageBlockFit, filter: Option<&ImageFilter>) -> Element {
    let fit = match fit {
        ImageBlockFit::Cover => "cover",
        ImageBlockFit::Contain => "contain",
        ImageBlockFit::Fill => "fill",
        ImageBlockFit::None => "none",
    };
    let f = filter.map(css::filter).unwrap_or_default();
    let blend = filter.and_then(|f| f.blend_mode).map(css::blend).unwrap_or("normal");
    rsx! {
        img {
            src: "{env.url(src)}",
            alt: "{html::plain(&env.text(alt))}",
            draggable: "false",
            style: "width:100%;height:100%;object-fit:{fit};filter:{f};mix-blend-mode:{blend};display:block;",
        }
    }
}

/// A provider link plays in the provider's iframe; anything else is a
/// `<video>` with caption tracks that reports when it ends.
fn video(
    env: Env,
    id: Id,
    src: &MediaSrc,
    provider: VideoProvider,
    autoplay: bool,
    captions: &Option<BTreeMap<LocaleKey, CaptionSrc>>,
) -> Element {
    if let Some(url) = embed_url(provider, src.as_str()) {
        return rsx! {
            iframe {
                src: "{url}",
                style: "width:100%;height:100%;border:0;",
                allow: "fullscreen; picture-in-picture",
                "sandbox": "allow-scripts allow-same-origin allow-presentation",
                referrerpolicy: "strict-origin-when-cross-origin",
            }
        };
    }
    let base = env.assets.0.trim_end_matches('/').to_owned();
    rsx! {
        video {
            src: "{env.url(src)}",
            controls: true,
            autoplay: autoplay && !env.editing,
            playsinline: true,
            style: "width:100%;height:100%;background:#000;",
            onended: move |_| env.emit.call(BlockEvent::MediaEnded(id.clone())),
            for (lang, track) in captions.iter().flatten() {
                track { key: "{lang}", kind: "captions", srclang: "{lang}", src: "{base}/{track}" }
            }
        }
    }
}

/// Audio is hidden unless the author put its controls on the canvas.
fn audio(env: Env, id: Id, src: &MediaSrc, autoplay: bool, visible: bool) -> Element {
    rsx! {
        audio {
            src: "{env.url(src)}",
            controls: visible,
            autoplay: autoplay && !env.editing,
            style: if visible { "width:100%;" } else { "display:none;" },
            onended: move |_| env.emit.call(BlockEvent::MediaEnded(id.clone())),
        }
    }
}

fn shape_content(shape: ShapeKind) -> Element {
    let clip = shape_clip(shape);
    // The box carries the paint; reshape it.
    rsx! { div { style: "position:absolute;inset:0;background:inherit;{clip}" } }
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

/// Text style for a button with no style of its own: centred white label.
const DEFAULT_BUTTON_TEXT: &str =
    "color:#fff;font:600 16px system-ui,sans-serif;display:flex;align-items:center;justify-content:center;width:100%;height:100%;";

fn button(env: &Env, label: &BlockLocalizedString, style: Option<&TextStyle>) -> Element {
    let text_css = style.map(css::text).unwrap_or_else(|| DEFAULT_BUTTON_TEXT.into());
    rsx! {
        button {
            r#type: "button",
            style: "all:unset;box-sizing:border-box;cursor:pointer;width:100%;height:100%;{text_css}",
            "{html::plain(&env.text(label))}"
        }
    }
}

fn hotspot(env: &Env, shape: HotspotShape, feedback: Option<&BlockLocalizedString>) -> Element {
    let radius = if shape == HotspotShape::Circle { "border-radius:50%;" } else { "" };
    let label = plain_label(env, feedback);
    rsx! { button { r#type: "button", "aria-label": "{label}", style: "all:unset;position:absolute;inset:0;cursor:pointer;{radius}" } }
}

/// The policy every embed runs under, prepended to the author's HTML as a
/// `<meta>` (the first policy wins; later markup can only add to it). Embeds
/// are live author HTML, so scripts, styles and https media stay, but they
/// can't submit forms or open network connections: a phishing form has
/// nowhere to send what it collects. An embed that needs the network should
/// frame its provider's page (`frame-src https:`), which runs under the
/// provider's own policy. A page that hosts the player adds its own policy
/// on top (an `srcdoc` frame inherits it): the studio's allows no inline
/// script, so embed scripts run in published players but not in the studio.
pub const EMBED_CSP: &str = "default-src 'none'; script-src 'unsafe-inline' https:; style-src 'unsafe-inline' https:; \
img-src https: data: blob:; media-src https: data: blob:; font-src https: data:; frame-src https:; \
connect-src 'none'; form-action 'none'; base-uri 'none'";

fn embed(html: &str) -> Element {
    let doc = format!("<meta http-equiv=\"Content-Security-Policy\" content=\"{EMBED_CSP}\">{html}");
    rsx! {
        // No allow-same-origin: the embed runs in an opaque origin and can't
        // touch the player, its storage or its cookies. No allow-forms or
        // allow-top-navigation either.
        iframe { srcdoc: "{doc}", "sandbox": "allow-scripts allow-popups", style: "width:100%;height:100%;border:0;" }
    }
}

fn scroll_panel(inner_blocks: &[Block], direction: ScrollDirection, show_scrollbar: bool, t_ms: f64) -> Element {
    let overflow = match direction {
        ScrollDirection::Vertical => "overflow-x:hidden;overflow-y:auto;",
        ScrollDirection::Horizontal => "overflow-x:auto;overflow-y:hidden;",
        ScrollDirection::Both => "overflow:auto;",
    };
    let bar = if show_scrollbar { "" } else { "scrollbar-width:none;" };
    rsx! {
        div { style: "position:absolute;inset:0;{overflow}{bar}",
            div { style: "position:relative;",
                Children { blocks: inner_blocks.to_vec(), t_ms }
            }
        }
    }
}

fn svg(env: &Env, src: &str, markup: Option<&str>) -> Element {
    // Markup is shown as an image, which can't run script.
    let url = match markup {
        Some(m) => Some(format!("data:image/svg+xml;charset=utf-8,{}", percent_encode(m))),
        None => MediaSrc::try_from(src).ok().map(|s| env.url(&s)),
    };
    rsx! {
        if let Some(u) = url {
            img { src: "{u}", alt: "", style: "width:100%;height:100%;display:block;" }
        }
    }
}

/// Grid children flow in CSS grid cells instead of their own positions.
fn grid(cols: u32, gutter: f64, padding: f64, children: &[Block], t_ms: f64) -> Element {
    rsx! {
        div { style: "display:grid;grid-template-columns:repeat({cols}, 1fr);gap:{gutter}px;padding:{padding}px;width:100%;height:100%;box-sizing:border-box;",
            for child in children.iter() {
                div { key: "{child.id()}", style: "position:relative;grid-column:span {child.base.col_span.unwrap_or(cols)};min-height:{child.base.size.height}px;",
                    BlockContent { block: child.clone(), t_ms }
                }
            }
        }
    }
}

/// The master's blocks at the master's size, scaled to the instance's box.
fn component_instance(block: &Block, master: &Component, t_ms: f64) -> Element {
    let (sx, sy) = (block.base.size.width / master.width, block.base.size.height / master.height);
    rsx! {
        div { style: "position:absolute;left:0;top:0;width:{master.width}px;height:{master.height}px;transform:scale({sx}, {sy});transform-origin:0 0;",
            Children { blocks: master.blocks.clone(), t_ms }
        }
    }
}

fn template_instance(slots: &BTreeMap<SafeKey, SlotFill>, t_ms: f64) -> Element {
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
