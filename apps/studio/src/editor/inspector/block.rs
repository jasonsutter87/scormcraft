//! The selected block's properties: arrangement, fill and border, then a
//! section for its kind.

use dioxus::prelude::*;
use scormcraft_core::schema::{
    BlendMode, Block, BlockKind, BlockLocalizedString, ClipPath, ClipPreset, ClipPresetParams, CopyOverride, ButtonAction, ButtonActionType,
    Direction, DuotoneFilter, FontWeight, ImageFilter, ShapeKind, TextAlign, TextStyle,
};
use scormcraft_core::schema::{BackdropFilter, CornerRadii, Fill, GradientStop, ImageFit, RadialShape, Shadow};
use scormcraft_core::{Color, HexColor, Id, MediaSrc};
use scormcraft_edit::{find_block, locate, Op};

use super::super::styles::StyleTools;
use super::super::Doc;
use crate::i18n::{mark, tr};
use crate::trf;
use super::asset_picker::AssetPicker;
use super::fields::{set_text, Check, ColorField, NumberField, TextField};

/// Replace the block with `f` applied to its current version. `field` names
/// the property edited, by its course-JSON name; consecutive edits to the
/// same block and field merge into one undo step.
pub(super) fn patch(doc: Doc, block: &Block, field: &str, f: impl FnOnce(&mut Block)) {
    // Copy the block out and let go of the course before editing: a live
    // reference would make the edit copy the whole document.
    let Some(current) = find_block(&doc.course.peek(), block.id()).cloned() else { return };
    let mut b = current.clone();
    f(&mut b);
    if b != current {
        doc.edit(Op::ReplaceBlock { block: b }, Some(&format!("{}:{field}", block.id())));
    }
}

/// An `on_change` handler that patches `block` with `set`.
pub(super) fn setter<T: 'static>(doc: Doc, block: &Block, field: &'static str, set: impl Fn(&mut Block, T) + 'static) -> impl FnMut(T) + 'static {
    let block = block.clone();
    move |v: T| patch(doc, &block, field, |x| set(x, v))
}

/// A select's options: the value, its `<option>` value and its label.
pub(super) type Options<T> = [(T, &'static str, &'static str)];

/// The value whose option is `v`, or the first one.
pub(super) fn chosen<T: Copy>(options: &Options<T>, v: &str) -> T {
    options.iter().find(|o| o.1 == v).unwrap_or(&options[0]).0
}

/// A block type's name as a person reads it ("scroll panel"), from its wire
/// name ("scroll-panel").
pub(crate) fn type_label(name: &str) -> String {
    match name {
        "text" => tr("text"),
        "image" => tr("image"),
        "video" => tr("video"),
        "audio" => tr("audio"),
        "shape" => tr("shape"),
        "button" => tr("button"),
        "hotspot" => tr("hotspot"),
        "embed" => tr("embed"),
        "slider" => tr("slider"),
        "dial" => tr("dial"),
        "marker" => tr("marker"),
        "scroll-panel" => tr("scroll panel"),
        "character" => tr("character"),
        "svg" => tr("svg"),
        "chart" => tr("chart"),
        "group" => tr("group"),
        "component-instance" => tr("component instance"),
        "container" => tr("container"),
        "template-instance" => tr("template instance"),
        other => other,
    }
    .to_owned()
}

#[component]
pub(super) fn BlockPanel(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let locale = doc.locale();
    let simple = crate::editor::interface::simple();
    rsx! {
        h2 { class: "studio-panel-title", {type_label(block.kind.type_name())} }
        ArrangeSection { block: block.clone() }
        if !simple {
            super::flow::LayoutSection { block: block.clone() }
            super::flow::SizingSection { block: block.clone() }
        }
        FillSection { block: block.clone() }
        BackgroundFillSection { block: block.clone() }
        MaskSection { block: block.clone() }
        ShadowSection { block: block.clone() }
        BackdropSection { block: block.clone() }
        KindPanel { block: block.clone(), locale }
        super::super::accessibility::BlockA11ySection { block: block.clone() }
        if !simple {
            super::states::StatesSection { block: block.clone() }
        }
    }
}

#[component]
fn ArrangeSection(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let done = move |_| doc.seal();
    let b = &block.base;
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Arrange")} }
            div { class: "studio-grid",
                NumberField { label: "X", value: b.position.x, on_done: done,
                    on_change: setter(doc, &block, "position.x", |x, v: f64| x.base.position.x = v) }
                NumberField { label: "Y", value: b.position.y, on_done: done,
                    on_change: setter(doc, &block, "position.y", |x, v: f64| x.base.position.y = v) }
                NumberField { label: tr("Width"), value: b.size.width, on_done: done,
                    on_change: setter(doc, &block, "size.width", |x, v: f64| x.base.size.width = v.max(1.0)) }
                NumberField { label: tr("Height"), value: b.size.height, on_done: done,
                    on_change: setter(doc, &block, "size.height", |x, v: f64| x.base.size.height = v.max(1.0)) }
                NumberField { label: tr("Rotation"), value: b.rotation, on_done: done,
                    on_change: setter(doc, &block, "rotation", |x, v: f64| x.base.rotation = v.rem_euclid(360.0)) }
                NumberField { label: tr("Opacity %"), value: b.opacity * 100.0, on_done: done,
                    on_change: setter(doc, &block, "opacity", |x, v: f64| x.base.opacity = (v / 100.0).clamp(0.0, 1.0)) }
            }
            div { class: "studio-row",
                Check { label: tr("Visible"), value: b.visible, on_change: setter(doc, &block, "visible", |x, v: bool| x.base.visible = v) }
                Check { label: tr("Locked"), value: b.locked, on_change: setter(doc, &block, "locked", |x, v: bool| x.base.locked = v) }
            }
            LayerOrder { block: block.clone() }
            TextField {
                label: tr("Name"),
                value: b.name.clone().unwrap_or_default(),
                on_change: setter(doc, &block, "name", |x, v: String| x.base.name = (!v.trim().is_empty()).then(|| v.trim().to_owned())),
                on_done: done,
            }
        }
    }
}

/// Border width and radius bounds, as `scormcraft-core` validates them.
const MAX_BORDER_WIDTH: f64 = 100.0;
const MAX_BORDER_RADIUS: f64 = 1000.0;

/// Give each corner a radius of its own, starting from the one they share, or
/// go back to sharing it.
fn split_corners(x: &mut Block, on: bool) {
    if on {
        let b = x.base.border.get_or_insert_with(Default::default);
        let r = b.radius;
        b.radii = Some(CornerRadii { tl: r, tr: r, br: r, bl: r });
    } else if let Some(b) = x.base.border.as_mut() {
        b.radii = None;
    }
}

/// Edit the separate corners, when the block has them.
fn edit_corners(x: &mut Block, f: impl FnOnce(&mut CornerRadii)) {
    if let Some(r) = x.base.border.as_mut().and_then(|b| b.radii.as_mut()) {
        f(r);
        for v in [&mut r.tl, &mut r.tr, &mut r.br, &mut r.bl] {
            *v = v.clamp(0.0, MAX_BORDER_RADIUS);
        }
    }
}

#[component]
fn FillSection(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let done = move |_| doc.seal();
    let border = block.base.border.clone();
    let radii = border.as_ref().and_then(|x| x.radii);
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Fill and border")} }
            ColorField {
                label: tr("Fill"),
                value: block.base.fill.clone(),
                on_change: setter(doc, &block, "fill", |x, c: Option<Color>| x.base.fill = c),
                on_done: done,
            }
            div { class: "studio-grid",
                NumberField { label: tr("Border"), value: border.as_ref().map(|x| x.width).unwrap_or(0.0), on_done: done,
                    on_change: setter(doc, &block, "border.width", |x, v: f64| x.base.border.get_or_insert_with(Default::default).width = v.clamp(0.0, MAX_BORDER_WIDTH)) }
                if radii.is_none() {
                    NumberField { label: tr("Radius"), value: border.as_ref().map(|x| x.radius).unwrap_or(0.0), on_done: done,
                        on_change: setter(doc, &block, "border.radius", |x, v: f64| x.base.border.get_or_insert_with(Default::default).radius = v.clamp(0.0, MAX_BORDER_RADIUS)) }
                }
            }
            Check {
                label: tr("Round each corner separately"),
                value: radii.is_some(),
                on_change: setter(doc, &block, "border.radii", split_corners),
            }
            if let Some(r) = radii {
                div { class: "studio-grid",
                    NumberField { label: tr("Top left"), value: r.tl, on_done: done,
                        on_change: setter(doc, &block, "border.radii.tl", |x, v: f64| edit_corners(x, |r| r.tl = v)) }
                    NumberField { label: tr("Top right"), value: r.tr, on_done: done,
                        on_change: setter(doc, &block, "border.radii.tr", |x, v: f64| edit_corners(x, |r| r.tr = v)) }
                    NumberField { label: tr("Bottom left"), value: r.bl, on_done: done,
                        on_change: setter(doc, &block, "border.radii.bl", |x, v: f64| edit_corners(x, |r| r.bl = v)) }
                    NumberField { label: tr("Bottom right"), value: r.br, on_done: done,
                        on_change: setter(doc, &block, "border.radii.br", |x, v: f64| edit_corners(x, |r| r.br = v)) }
                }
            }
            ColorField {
                label: tr("Border colour"),
                value: border.as_ref().map(|x| x.color.clone()),
                // Clearing the text keeps the current colour: a border always has one.
                on_change: setter(doc, &block, "border.color", |x, c: Option<Color>| if let Some(c) = c { x.base.border.get_or_insert_with(Default::default).color = c }),
                on_done: done,
            }
        }
    }
}

/// The background-paint kinds the picker offers (solid colour stays in the
/// Fill field above; this is the richer surface paint that supersedes it).
const BG_KINDS: &[(&str, &str)] = &[
    ("none", mark("None")),
    ("linear", mark("Linear gradient")),
    ("radial", mark("Radial gradient")),
    ("conic", mark("Conic gradient")),
    ("image", mark("Picture")),
];

const RADIAL_SHAPES: &Options<RadialShape> = &[
    (RadialShape::Ellipse, "ellipse", mark("Ellipse")),
    (RadialShape::Circle, "circle", mark("Circle")),
];

const IMAGE_FITS: &Options<ImageFit> = &[
    (ImageFit::Cover, "cover", mark("Cover")),
    (ImageFit::Contain, "contain", mark("Contain")),
    (ImageFit::Fill, "fill", mark("Stretch")),
    (ImageFit::Tile, "tile", mark("Tile")),
];

/// A fresh two-stop gradient, light to dark.
fn two_stops() -> Vec<GradientStop> {
    vec![
        GradientStop { color: Color::hex("#ffffff"), offset: 0.0 },
        GradientStop { color: Color::hex("#2b2b45"), offset: 1.0 },
    ]
}

/// The picker tag for a block's background paint. A solid background reads as
/// "none" here, since a plain colour belongs in the Fill field.
fn bg_tag(block: &Block) -> &'static str {
    match &block.base.background {
        Some(Fill::LinearGradient { .. }) => "linear",
        Some(Fill::RadialGradient { .. }) => "radial",
        Some(Fill::ConicGradient { .. }) => "conic",
        Some(Fill::Image { .. }) => "image",
        None | Some(Fill::Solid { .. }) => "none",
    }
}

/// Edit the gradient stops of whichever gradient is the background.
fn edit_stops(x: &mut Block, f: impl FnOnce(&mut Vec<GradientStop>)) {
    if let Some(Fill::LinearGradient { stops, .. } | Fill::RadialGradient { stops, .. } | Fill::ConicGradient { stops, .. }) = &mut x.base.background {
        f(stops);
    }
}

/// A richer background paint for any block: a gradient (linear, radial, conic)
/// or a picture, which the player already renders (`css::box_paint`).
#[component]
fn BackgroundFillSection(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let done = move |_| doc.seal();
    let bg = block.base.background.clone();
    let tag = bg_tag(&block);
    let stops = match &bg {
        Some(Fill::LinearGradient { stops, .. } | Fill::RadialGradient { stops, .. } | Fill::ConicGradient { stops, .. }) => Some(stops.clone()),
        _ => None,
    };
    let start = stops.as_ref().and_then(|s| s.first()).map(|s| s.color.clone());
    let end = stops.as_ref().and_then(|s| s.last()).map(|s| s.color.clone());
    let angle = if let Some(Fill::LinearGradient { angle, .. }) = &bg { *angle } else { 180.0 };
    let from = if let Some(Fill::ConicGradient { from, .. }) = &bg { *from } else { 0.0 };
    let shape = if let Some(Fill::RadialGradient { shape, .. }) = &bg { *shape } else { RadialShape::Ellipse };
    let (img_src, img_fit) = if let Some(Fill::Image { src, fit, .. }) = &bg { (src.clone(), *fit) } else { (String::new(), ImageFit::Cover) };
    let is = |t: &str| tag == t;
    let gradient = is("linear") || is("radial") || is("conic");
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Background fill")} }
            label { class: "studio-field",
                span { {tr("Type")} }
                select {
                    onchange: setter(doc, &block, "background", |x, e: FormEvent| {
                        x.base.background = match e.value().as_str() {
                            "linear" => Some(Fill::LinearGradient { angle: 180.0, stops: two_stops() }),
                            "radial" => Some(Fill::RadialGradient { shape: RadialShape::Ellipse, stops: two_stops() }),
                            "conic" => Some(Fill::ConicGradient { from: 0.0, stops: two_stops() }),
                            "image" => Some(Fill::Image { src: String::new(), fit: ImageFit::Cover, position: "center".into() }),
                            _ => None,
                        };
                    }),
                    for (v, l) in BG_KINDS {
                        option { key: "{v}", value: *v, selected: tag == *v, {tr(l)} }
                    }
                }
            }
            if gradient {
                ColorField { label: tr("Start colour"), value: start, on_done: done,
                    on_change: setter(doc, &block, "background.start", |x, c: Option<Color>| if let Some(c) = c { edit_stops(x, |s| if let Some(st) = s.first_mut() { st.color = c }) }) }
                ColorField { label: tr("End colour"), value: end, on_done: done,
                    on_change: setter(doc, &block, "background.end", |x, c: Option<Color>| if let Some(c) = c { edit_stops(x, |s| if let Some(st) = s.last_mut() { st.color = c }) }) }
            }
            if is("linear") {
                NumberField { label: tr("Angle (°)"), value: angle, step: Some(5.0), on_done: done,
                    on_change: setter(doc, &block, "background.angle", |x, v: f64| if let Some(Fill::LinearGradient { angle, .. }) = &mut x.base.background { *angle = v.rem_euclid(360.0) }) }
            }
            if is("radial") {
                label { class: "studio-field",
                    span { {tr("Shape")} }
                    select {
                        onchange: setter(doc, &block, "background.shape", |x, e: FormEvent| {
                            let sh = chosen(RADIAL_SHAPES, &e.value());
                            if let Some(Fill::RadialGradient { shape, .. }) = &mut x.base.background { *shape = sh }
                        }),
                        for (s, v, l) in RADIAL_SHAPES {
                            option { key: "{v}", value: *v, selected: *s == shape, {tr(l)} }
                        }
                    }
                }
            }
            if is("conic") {
                NumberField { label: tr("From (°)"), value: from, step: Some(5.0), on_done: done,
                    on_change: setter(doc, &block, "background.from", |x, v: f64| if let Some(Fill::ConicGradient { from, .. }) = &mut x.base.background { *from = v.rem_euclid(360.0) }) }
            }
            if is("image") {
                AssetPicker { value: img_src, accept: "image/*",
                    on_pick: setter(doc, &block, "background.src", |x, p: MediaSrc| if let Some(Fill::Image { src, .. }) = &mut x.base.background { *src = p.to_string() }) }
                label { class: "studio-field",
                    span { {tr("Fit")} }
                    select {
                        onchange: setter(doc, &block, "background.fit", |x, e: FormEvent| {
                            let f = chosen(IMAGE_FITS, &e.value());
                            if let Some(Fill::Image { fit, .. }) = &mut x.base.background { *fit = f }
                        }),
                        for (f, v, l) in IMAGE_FITS {
                            option { key: "{v}", value: *v, selected: *f == img_fit, {tr(l)} }
                        }
                    }
                }
            }
        }
    }
}

/// The masks the picker offers, each tag with its label.
const MASKS: &[(&str, &str)] = &[
    ("none", mark("None")),
    ("circle", mark("Circle")),
    ("ellipse", mark("Ellipse")),
    ("rounded-rect", mark("Rounded rectangle")),
    ("stadium", mark("Stadium")),
    ("pill", mark("Pill")),
    ("arch", mark("Arch")),
    ("halfmoon", mark("Half-moon")),
];

/// Which side an arch or half-moon bulges toward.
const DIRECTIONS: &Options<Direction> = &[
    (Direction::Up, "up", mark("Up")),
    (Direction::Down, "down", mark("Down")),
    (Direction::Left, "left", mark("Left")),
    (Direction::Right, "right", mark("Right")),
];

/// The preset a mask tag names, or `None` for "none" (and unknown tags).
fn mask_preset(tag: &str) -> Option<ClipPreset> {
    Some(match tag {
        "circle" => ClipPreset::Circle,
        "ellipse" => ClipPreset::Ellipse,
        "rounded-rect" => ClipPreset::RoundedRect,
        "stadium" => ClipPreset::Stadium,
        "pill" => ClipPreset::Pill,
        "arch" => ClipPreset::Arch,
        "halfmoon" => ClipPreset::Halfmoon,
        _ => return None,
    })
}

/// The tag for a block's current mask: "none", a preset, or "custom" for an
/// imported path the picker can't name.
fn mask_tag(block: &Block) -> &'static str {
    match &block.base.clip {
        None => "none",
        Some(ClipPath::Path { .. }) => "custom",
        Some(ClipPath::Preset { shape, .. }) => match shape {
            ClipPreset::Circle => "circle",
            ClipPreset::Ellipse => "ellipse",
            ClipPreset::RoundedRect => "rounded-rect",
            ClipPreset::Stadium => "stadium",
            ClipPreset::Pill => "pill",
            ClipPreset::Arch => "arch",
            ClipPreset::Halfmoon => "halfmoon",
        },
    }
}

/// Edit the current preset's parameters, dropping them entirely once every one
/// is back at its default so a plain preset leaves no params in the file.
fn edit_mask_params(x: &mut Block, f: impl FnOnce(&mut ClipPresetParams)) {
    if let Some(ClipPath::Preset { params, .. }) = &mut x.base.clip {
        let mut p = params.take().unwrap_or_default();
        f(&mut p);
        *params = (p != ClipPresetParams::default()).then_some(p);
    }
}

/// A clip-path mask for any block: a preset shape and the parameters it reads.
#[component]
fn MaskSection(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let done = move |_| doc.seal();
    let tag = mask_tag(&block);
    let params = match &block.base.clip {
        Some(ClipPath::Preset { params, .. }) => params.clone().unwrap_or_default(),
        _ => ClipPresetParams::default(),
    };
    let dir = params.direction.unwrap_or(Direction::Up);
    let is = |t: &str| tag == t;
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Mask")} }
            label { class: "studio-field",
                span { {tr("Shape")} }
                select {
                    onchange: setter(doc, &block, "clip", |x, e: FormEvent| {
                        x.base.clip = mask_preset(&e.value()).map(|shape| ClipPath::Preset { shape, params: None });
                    }),
                    if tag == "custom" {
                        option { value: "custom", selected: true, disabled: true, {tr("Custom (imported)")} }
                    }
                    for (v, l) in MASKS {
                        option { key: "{v}", value: *v, selected: tag == *v, {tr(l)} }
                    }
                }
            }
            if tag != "none" && tag != "custom" {
                NumberField { label: tr("Inset"), value: params.inset.unwrap_or(0.0), step: Some(0.05), on_done: done,
                    on_change: setter(doc, &block, "clip.inset", |x, v: f64| edit_mask_params(x, |p| p.inset = (v > 0.0).then_some(v.clamp(0.0, 1.0)))) }
            }
            if is("rounded-rect") {
                NumberField { label: tr("Corner radius (px)"), value: params.tl.unwrap_or(16.0), step: Some(1.0), on_done: done,
                    on_change: setter(doc, &block, "clip.radius", |x, v: f64| edit_mask_params(x, |p| {
                        let r = (v != 16.0).then_some(v.clamp(0.0, 10_000.0));
                        p.tl = r;
                        p.tr = r;
                        p.br = r;
                        p.bl = r;
                    })) }
            }
            if is("arch") || is("halfmoon") {
                label { class: "studio-field",
                    span { {tr("Direction")} }
                    select {
                        onchange: setter(doc, &block, "clip.direction", |x, e: FormEvent| {
                            let d = chosen(DIRECTIONS, &e.value());
                            edit_mask_params(x, |p| p.direction = (d != Direction::Up).then_some(d));
                        }),
                        for (d, v, l) in DIRECTIONS {
                            option { key: "{v}", value: *v, selected: *d == dir, {tr(l)} }
                        }
                    }
                }
                NumberField { label: tr("Bulge height"), value: params.height.unwrap_or(0.5), step: Some(0.05), on_done: done,
                    on_change: setter(doc, &block, "clip.height", |x, v: f64| edit_mask_params(x, |p| p.height = (v != 0.5).then_some(v.clamp(0.0, 1.0)))) }
            }
        }
    }
}

/// The block's backdrop filter, or an empty one if it has none.
fn backdrop_of(block: &Block) -> BackdropFilter {
    block.base.backdrop_filter.clone().unwrap_or_default()
}

/// Edit the backdrop filter, dropping it once every adjustment is back at its
/// neutral so a cleared backdrop leaves no trace in the course file.
fn edit_backdrop(x: &mut Block, f: impl FnOnce(&mut BackdropFilter)) {
    let mut cur = x.base.backdrop_filter.take().unwrap_or_default();
    f(&mut cur);
    x.base.backdrop_filter = (cur != BackdropFilter::default()).then_some(cur);
}

/// One numeric backdrop adjustment. `bounds` is `(neutral, low, high, step)`.
fn backdrop_adjust(doc: Doc, block: &Block, key: &'static str, label: &str, value: Option<f64>, bounds: (f64, f64, f64, f64), set: impl Fn(&mut BackdropFilter, Option<f64>) + 'static) -> Element {
    let (neutral, lo, hi, step) = bounds;
    rsx! {
        NumberField {
            label,
            value: value.unwrap_or(neutral),
            step: Some(step),
            on_change: setter(doc, block, key, move |x, v: f64| {
                let v = v.clamp(lo, hi);
                edit_backdrop(x, |f| set(f, (v != neutral).then_some(v)));
            }),
            on_done: move |_| doc.seal(),
        }
    }
}

/// The most shadows besides the first, as `scormcraft-core` validates them.
const MAX_MORE_SHADOWS: usize = 5;

/// Every shadow of the block, the first one first.
fn shadows_of(x: &Block) -> Vec<Shadow> {
    x.base.shadow.iter().chain(&x.base.shadows).cloned().collect()
}

/// Edit the block's shadow number `i`, counting as [`shadows_of`] does, when
/// it has that many.
fn edit_shadow(x: &mut Block, i: usize, f: impl FnOnce(&mut Shadow)) {
    if let Some(s) = x.base.shadow.iter_mut().chain(&mut x.base.shadows).nth(i) {
        f(s);
    }
}

/// Turn shadows on, with one to start from, or take them all away.
fn set_shadows(x: &mut Block, on: bool) {
    x.base.shadow = on.then(Shadow::default);
    x.base.shadows.clear();
}

/// Add a shadow after the ones the block has.
fn add_shadow(x: &mut Block) {
    if x.base.shadow.is_none() && x.base.shadows.is_empty() {
        x.base.shadow = Some(Shadow::default());
    } else if x.base.shadows.len() < MAX_MORE_SHADOWS {
        x.base.shadows.push(Shadow::default());
    }
}

/// Take away shadow number `i`; the next one moves up.
fn remove_shadow(x: &mut Block, i: usize) {
    let mut all = shadows_of(x);
    if i < all.len() {
        all.remove(i);
        let mut rest = all.into_iter();
        x.base.shadow = rest.next();
        x.base.shadows = rest.collect();
    }
}

/// Drop and inner shadows for any block, painted one over the other.
#[component]
fn ShadowSection(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let shadows = shadows_of(&block);
    let count = shadows.len();
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Shadow")} }
            Check {
                label: tr("Add a shadow"),
                value: count > 0,
                on_change: setter(doc, &block, "shadow", set_shadows),
            }
            for (i, s) in shadows.into_iter().enumerate() {
                ShadowFields { key: "{i}", block: block.clone(), index: i, shadow: s, several: count > 1 }
            }
            if count > 0 {
                button {
                    r#type: "button",
                    class: "studio-button small ghost",
                    disabled: block.base.shadows.len() >= MAX_MORE_SHADOWS,
                    onclick: { let b = block.clone(); move |_: MouseEvent| { patch(doc, &b, "shadow.add", add_shadow); doc.seal(); } },
                    {tr("Add another shadow")}
                }
            }
        }
    }
}

/// One shadow's settings; one of `several` can be removed on its own.
#[component]
fn ShadowFields(block: Block, index: usize, shadow: Shadow, several: bool) -> Element {
    let doc = use_context::<Doc>();
    let done = move |_| doc.seal();
    let (i, s) = (index, shadow);
    rsx! {
        if several {
            div { class: "studio-field",
                strong { {trf!("Shadow {n}", n = i + 1)} }
                button {
                    r#type: "button",
                    "aria-label": trf!("Remove shadow {n}", n = i + 1),
                    onclick: { let b = block.clone(); move |_: MouseEvent| { patch(doc, &b, "shadow.remove", |x| remove_shadow(x, i)); doc.seal(); } },
                    "✕"
                }
            }
        }
        div { class: "studio-grid",
            NumberField { label: tr("Offset X"), value: s.offset_x, step: Some(1.0), on_done: done,
                on_change: setter(doc, &block, "shadow.offsetX", move |x, v: f64| edit_shadow(x, i, |s| s.offset_x = v.clamp(-200.0, 200.0))) }
            NumberField { label: tr("Offset Y"), value: s.offset_y, step: Some(1.0), on_done: done,
                on_change: setter(doc, &block, "shadow.offsetY", move |x, v: f64| edit_shadow(x, i, |s| s.offset_y = v.clamp(-200.0, 200.0))) }
            NumberField { label: tr("Blur"), value: s.blur, step: Some(1.0), on_done: done,
                on_change: setter(doc, &block, "shadow.blur", move |x, v: f64| edit_shadow(x, i, |s| s.blur = v.clamp(0.0, 200.0))) }
            NumberField { label: tr("Spread"), value: s.spread, step: Some(1.0), on_done: done,
                on_change: setter(doc, &block, "shadow.spread", move |x, v: f64| edit_shadow(x, i, |s| s.spread = v.clamp(-200.0, 200.0))) }
        }
        ColorField {
            label: tr("Shadow colour"),
            value: Some(s.color.clone()),
            on_change: setter(doc, &block, "shadow.color", move |x, c: Option<Color>| if let Some(c) = c { edit_shadow(x, i, |s| s.color = c) }),
            on_done: done,
        }
        Check {
            label: tr("Inner shadow"),
            value: s.inset,
            on_change: setter(doc, &block, "shadow.inset", move |x, v: bool| edit_shadow(x, i, |s| s.inset = v)),
        }
    }
}

/// A backdrop filter: the frosted-glass effect on whatever shows through the
/// block, which the player already renders (`css::backdrop`).
#[component]
fn BackdropSection(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let b = backdrop_of(&block);
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Backdrop")} }
            {backdrop_adjust(doc, &block, "backdrop.blur", tr("Blur (px)"), b.blur, (0.0, 0.0, 100.0, 1.0), |f, v| f.blur = v)}
            {backdrop_adjust(doc, &block, "backdrop.saturate", tr("Saturation"), b.saturate, (1.0, 0.0, 5.0, 0.05), |f, v| f.saturate = v)}
            {backdrop_adjust(doc, &block, "backdrop.contrast", tr("Contrast"), b.contrast, (1.0, 0.0, 5.0, 0.05), |f, v| f.contrast = v)}
            {backdrop_adjust(doc, &block, "backdrop.brightness", tr("Brightness"), b.brightness, (1.0, 0.0, 5.0, 0.05), |f, v| f.brightness = v)}
        }
    }
}

#[cfg(test)]
mod mask_tests {
    use super::{edit_mask_params, mask_preset, mask_tag};
    use scormcraft_core::schema::{Block, ClipPath, ClipPreset};

    fn block() -> Block {
        serde_json::from_value(serde_json::json!({
            "id": "00000003-0000-4000-8000-000000000000",
            "position": { "x": 0, "y": 0 },
            "size": { "width": 10, "height": 10 },
            "type": "shape",
            "shape": "rectangle",
        }))
        .unwrap()
    }

    #[test]
    fn a_preset_is_chosen_round_tripped_by_tag_and_cleared() {
        let mut b = block();
        assert_eq!(mask_tag(&b), "none");
        b.base.clip = mask_preset("arch").map(|shape| ClipPath::Preset { shape, params: None });
        assert_eq!(mask_tag(&b), "arch");
        assert!(matches!(&b.base.clip, Some(ClipPath::Preset { shape: ClipPreset::Arch, .. })));
        b.base.clip = None;
        assert_eq!(mask_tag(&b), "none");
    }

    #[test]
    fn a_param_edits_then_drops_to_none_but_keeps_the_shape() {
        let mut b = block();
        b.base.clip = Some(ClipPath::Preset { shape: ClipPreset::Circle, params: None });
        edit_mask_params(&mut b, |p| p.inset = Some(0.2));
        assert!(matches!(&b.base.clip, Some(ClipPath::Preset { params: Some(p), .. }) if p.inset == Some(0.2)));
        edit_mask_params(&mut b, |p| p.inset = None);
        assert!(matches!(&b.base.clip, Some(ClipPath::Preset { shape: ClipPreset::Circle, params: None })));
    }

    #[test]
    fn an_imported_path_reads_as_custom() {
        let mut b = block();
        b.base.clip = Some(ClipPath::Path { d: "M0 0L10 0L10 10Z".into() });
        assert_eq!(mask_tag(&b), "custom");
        assert!(mask_preset("custom").is_none());
    }
}

#[cfg(test)]
mod shadow_tests {
    use super::{add_shadow, edit_corners, edit_shadow, remove_shadow, set_shadows, shadows_of, split_corners, MAX_MORE_SHADOWS};
    use scormcraft_core::schema::{Block, Shadow};

    fn block() -> Block {
        serde_json::from_value(serde_json::json!({
            "id": "00000004-0000-4000-8000-000000000000",
            "position": { "x": 0, "y": 0 },
            "size": { "width": 10, "height": 10 },
            "type": "shape",
            "shape": "rectangle",
        }))
        .unwrap()
    }

    #[test]
    fn a_shadow_is_enabled_then_edited() {
        let mut b = block();
        assert!(b.base.shadow.is_none());
        b.base.shadow = Some(Shadow::default());
        edit_shadow(&mut b, 0, |s| {
            s.blur = 12.0;
            s.inset = true;
        });
        let s = b.base.shadow.as_ref().unwrap();
        assert_eq!((s.blur, s.inset), (12.0, true));
    }

    #[test]
    fn editing_without_a_shadow_is_a_no_op() {
        let mut b = block();
        edit_shadow(&mut b, 0, |s| s.blur = 99.0);
        assert!(b.base.shadow.is_none());
    }

    #[test]
    fn shadows_are_added_edited_and_removed_one_by_one() {
        let mut b = block();
        for _ in 0..MAX_MORE_SHADOWS + 3 {
            add_shadow(&mut b);
        }
        assert_eq!(shadows_of(&b).len(), MAX_MORE_SHADOWS + 1, "no more than the course format takes");
        edit_shadow(&mut b, 0, |s| s.blur = 1.0);
        edit_shadow(&mut b, 1, |s| s.blur = 2.0);
        remove_shadow(&mut b, 0);
        // The second one is the first now.
        assert_eq!(b.base.shadow.as_ref().unwrap().blur, 2.0);
        assert_eq!(b.base.shadows.len(), MAX_MORE_SHADOWS - 1);
        set_shadows(&mut b, false);
        assert!(shadows_of(&b).is_empty());
        remove_shadow(&mut b, 0);
    }

    #[test]
    fn corners_split_from_the_shared_radius_and_join_again() {
        let mut b = block();
        b.base.border.get_or_insert_with(Default::default).radius = 12.0;
        split_corners(&mut b, true);
        edit_corners(&mut b, |r| r.tr = 5000.0);
        let r = b.base.border.as_ref().unwrap().radii.unwrap();
        assert_eq!((r.tl, r.tr, r.br, r.bl), (12.0, 1000.0, 12.0, 12.0));
        split_corners(&mut b, false);
        assert_eq!((b.base.border.as_ref().unwrap().radii, b.base.border.as_ref().unwrap().radius), (None, 12.0));
    }
}

#[cfg(test)]
mod backdrop_tests {
    use super::{backdrop_of, edit_backdrop};
    use scormcraft_core::schema::{BackdropFilter, Block};

    fn block() -> Block {
        serde_json::from_value(serde_json::json!({
            "id": "00000005-0000-4000-8000-000000000000",
            "position": { "x": 0, "y": 0 },
            "size": { "width": 10, "height": 10 },
            "type": "shape",
            "shape": "rectangle",
        }))
        .unwrap()
    }

    #[test]
    fn a_backdrop_adjustment_sets_then_clears_to_none() {
        let mut b = block();
        assert_eq!(backdrop_of(&b), BackdropFilter::default());
        edit_backdrop(&mut b, |f| f.blur = Some(8.0));
        assert_eq!(backdrop_of(&b).blur, Some(8.0));
        assert!(b.base.backdrop_filter.is_some());
        edit_backdrop(&mut b, |f| f.blur = None);
        assert!(b.base.backdrop_filter.is_none(), "an empty backdrop should leave no trace");
    }
}

#[cfg(test)]
mod bg_fill_tests {
    use super::{bg_tag, edit_stops, two_stops};
    use scormcraft_core::schema::{Block, Fill, ImageFit, RadialShape};
    use scormcraft_core::Color;

    fn block() -> Block {
        serde_json::from_value(serde_json::json!({
            "id": "00000006-0000-4000-8000-000000000000",
            "position": { "x": 0, "y": 0 },
            "size": { "width": 10, "height": 10 },
            "type": "shape",
            "shape": "rectangle",
        }))
        .unwrap()
    }

    #[test]
    fn the_tag_reflects_the_background_kind() {
        let mut b = block();
        assert_eq!(bg_tag(&b), "none");
        b.base.background = Some(Fill::LinearGradient { angle: 180.0, stops: two_stops() });
        assert_eq!(bg_tag(&b), "linear");
        b.base.background = Some(Fill::Image { src: "media/a.png".into(), fit: ImageFit::Cover, position: "center".into() });
        assert_eq!(bg_tag(&b), "image");
        // A solid background reads as "none" (solid belongs in the Fill field).
        b.base.background = Some(Fill::Solid { color: Color::hex("#ff0000") });
        assert_eq!(bg_tag(&b), "none");
    }

    #[test]
    fn stops_edit_the_first_and_last_colour() {
        let mut b = block();
        b.base.background = Some(Fill::RadialGradient { shape: RadialShape::Ellipse, stops: two_stops() });
        edit_stops(&mut b, |s| {
            s.first_mut().unwrap().color = Color::hex("#ff0000");
            s.last_mut().unwrap().color = Color::hex("#00ff00");
        });
        let Some(Fill::RadialGradient { stops, .. }) = &b.base.background else { panic!() };
        assert_eq!(stops.first().unwrap().color.as_str(), "#ff0000");
        assert_eq!(stops.last().unwrap().color.as_str(), "#00ff00");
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
    let (back, fwd) = (mv.clone(), mv);
    rsx! {
        div { class: "studio-row",
            button { r#type: "button", class: "studio-button small ghost", disabled: index == 0, onclick: move |_| back(index - 1), {tr("Send back")} }
            button { r#type: "button", class: "studio-button small ghost", disabled: index + 1 >= count, onclick: move |_| fwd(index + 1), {tr("Bring forward")} }
        }
    }
}

/// The section for the block's kind. Kinds without one yet say so.
#[component]
fn KindPanel(block: Block, locale: String) -> Element {
    let doc = use_context::<Doc>();
    match &block.kind {
        BlockKind::Text { content, style } => text_section(doc, &block, &locale, content, style),
        BlockKind::Image { src, alt, .. } => rsx! {
            {image_section(doc, &block, &locale, src, alt)}
            super::panorama::PanoramaSection { block: block.clone() }
        },
        BlockKind::Video { src, .. } | BlockKind::Audio { src, .. } => rsx! {
            {media_section(doc, &block, src)}
            if super::captions::can_have(&block) {
                super::captions::VideoSubtitles { key: "{block.id()} {src} {locale}", block: block.clone(), locale: locale.clone() }
            }
            if super::panorama::can_be(&block) {
                super::panorama::PanoramaSection { block: block.clone() }
            }
        },
        BlockKind::Shape { shape, .. } => shape_section(doc, &block, *shape),
        BlockKind::Button { label, action, .. } => button_section(doc, &block, &locale, label, action.as_ref()),
        BlockKind::Embed { html } => embed_section(doc, &block, html),
        BlockKind::Marker { label, content, .. } => marker_section(doc, &block, &locale, label, content),
        BlockKind::Slider { min, max, step, variable_id, .. } | BlockKind::Dial { min, max, step, variable_id, .. } => {
            range_section(doc, &block, *min, *max, *step, variable_id.clone())
        }
        BlockKind::Chart { .. } => rsx! { super::chart::ChartSection { key: "{block.id()}", block: block.clone(), locale } },
        BlockKind::ComponentInstance { component_id, changes } => rsx! { CopySection { block: block.clone(), component: component_id.clone(), changes: changes.clone(), locale } },
        _ => rsx! { p { class: "studio-muted", {tr("More settings for this block type are coming.")} } },
    }
}

/// Change what copy `x` has of its own for the component's block `of`. Left
/// with nothing different from the component, the copy follows it again.
fn set_override(x: &mut Block, of: &Block, f: impl FnOnce(&mut CopyOverride)) {
    let BlockKind::ComponentInstance { changes, .. } = &mut x.kind else { return };
    let mut o = changes.remove(of.id()).unwrap_or_default();
    f(&mut o);
    fn same<T: PartialEq>(v: &mut Option<T>, original: &T) {
        if v.as_ref() == Some(original) {
            *v = None;
        }
    }
    match &of.kind {
        BlockKind::Text { content, .. } => same(&mut o.content, content),
        BlockKind::Button { label, .. } => same(&mut o.label, label),
        BlockKind::Marker { label, content, .. } => {
            same(&mut o.label, label);
            same(&mut o.content, content);
        }
        BlockKind::Image { src, alt, .. } => {
            same(&mut o.src, src);
            same(&mut o.alt, alt);
        }
        _ => {}
    }
    same(&mut o.visible, &of.base.visible);
    if o != CopyOverride::default() {
        changes.insert(of.id().clone(), o);
    }
}

/// What this copy of a component shows in place of the component's own words,
/// pictures and fills. The rest keeps following the component.
#[component]
fn CopySection(block: Block, component: Id, changes: std::collections::BTreeMap<Id, CopyOverride>, locale: String) -> Element {
    let doc = use_context::<Doc>();
    let Some(c) = doc.course.read().components.iter().find(|c| c.id == component).cloned() else { return rsx! {} };
    let mut parts: Vec<Block> = Vec::new();
    for top in &c.blocks {
        top.walk(&mut |b| {
            if !matches!(b.kind, BlockKind::Group { .. } | BlockKind::Container { .. } | BlockKind::ScrollPanel { .. }) {
                parts.push(b.clone());
            }
        });
    }
    rsx! {
        section { class: "studio-section",
            h3 { {tr("This copy")} }
            p { class: "studio-muted", {tr("Changes here stay on this copy. Everything else follows the component.")} }
            for part in parts {
                CopyPart { key: "{part.id()}", block: block.clone(), own: changes.get(part.id()).cloned().unwrap_or_default(), part, locale: locale.clone() }
            }
        }
    }
}

#[component]
fn CopyPart(block: Block, part: Block, own: CopyOverride, locale: String) -> Element {
    let doc = use_context::<Doc>();
    let done = move |_| doc.seal();
    let name = part.base.name.clone().unwrap_or_else(|| type_label(part.kind.type_name()));
    // One field's setter: `field` keeps typing in it one undo step.
    let set = |field: &str, f: fn(&mut CopyOverride, &Block, &str, String)| {
        let (block, part, loc, field) = (block.clone(), part.clone(), locale.clone(), format!("{}.{field}", part.id()));
        move |v: String| patch(doc, &block, &field, |x| set_override(x, &part, |o| f(o, &part, &loc, v)))
    };
    let (words, label, alt, src) = match &part.kind {
        BlockKind::Text { content, .. } => (Some(content), None, None, None),
        BlockKind::Marker { label, content, .. } => (Some(content), Some(label), None, None),
        BlockKind::Button { label, .. } => (None, Some(label), None, None),
        BlockKind::Image { src, alt, .. } => (None, None, Some(alt), Some(src)),
        _ => (None, None, None, None),
    };
    let read = |own: &Option<BlockLocalizedString>, original: Option<&BlockLocalizedString>| original.map(|s| own.as_ref().unwrap_or(s).get(&locale).unwrap_or_default().to_owned());
    let (words, label, alt) = (read(&own.content, words), read(&own.label, label), read(&own.alt, alt));
    let src = src.map(|s| own.src.as_ref().unwrap_or(s).to_string());
    let has_fill = matches!(part.kind, BlockKind::Shape { .. } | BlockKind::Button { .. });
    let visible = own.visible.unwrap_or(part.base.visible);
    let changed = own != CopyOverride::default();
    rsx! {
        fieldset { class: "copy-part",
            legend { "{name}" }
            if let Some(value) = src {
                AssetPicker { value, accept: "image/*", on_pick: {
                    let (block, part) = (block.clone(), part.clone());
                    move |p: MediaSrc| { patch(doc, &block, "changes.src", |x| set_override(x, &part, |o| o.src = Some(p))); doc.seal(); }
                } }
            }
            if let Some(value) = alt {
                TextField { label: tr("Alt text"), value, on_done: done, on_change: set("alt", |o, part, loc, v| if let BlockKind::Image { alt, .. } = &part.kind { set_text(o.alt.get_or_insert_with(|| alt.clone()), loc, v) }) }
            }
            if let Some(value) = label {
                TextField { label: tr("Label"), value, on_done: done, on_change: set("label", |o, part, loc, v| if let BlockKind::Button { label, .. } | BlockKind::Marker { label, .. } = &part.kind { set_text(o.label.get_or_insert_with(|| label.clone()), loc, v) }) }
            }
            if let Some(value) = words {
                TextField { label: tr("Content (HTML)"), value, multiline: true, on_done: done, on_change: set("content", |o, part, loc, v| if let BlockKind::Text { content, .. } | BlockKind::Marker { content, .. } = &part.kind { set_text(o.content.get_or_insert_with(|| content.clone()), loc, v) }) }
            }
            if has_fill {
                ColorField { label: tr("Fill"), value: own.fill.clone().or_else(|| part.base.fill.clone()), on_done: done, on_change: {
                    let (block, part) = (block.clone(), part.clone());
                    move |c: Option<Color>| patch(doc, &block, "changes.fill", |x| set_override(x, &part, |o| o.fill = c))
                } }
            }
            div { class: "studio-row",
                Check { label: tr("Visible"), value: visible, on_change: {
                    let (block, part) = (block.clone(), part.clone());
                    move |v: bool| { patch(doc, &block, "changes.visible", |x| set_override(x, &part, |o| o.visible = Some(v))); doc.seal(); }
                } }
                if changed {
                    button { r#type: "button", class: "studio-button small ghost", onclick: {
                        let (block, part) = (block.clone(), part.clone());
                        move |_| { patch(doc, &block, "changes", |x| set_override(x, &part, |o| *o = CopyOverride::default())); doc.seal(); }
                    }, {tr("Same as the component")} }
                }
            }
        }
    }
}

fn text_style(x: &mut Block) -> Option<&mut TextStyle> {
    match &mut x.kind {
        BlockKind::Text { style, .. } => Some(style),
        _ => None,
    }
}

/// Font size bounds; `scormcraft-core` allows any positive size up to 1000.
const MIN_FONT_SIZE: f64 = 1.0;
const MAX_FONT_SIZE: f64 = 1000.0;

/// Regular first: it is what [`chosen`] falls back to.
const FONT_WEIGHTS: &Options<FontWeight> = &[
    (FontWeight::W400, "400", mark("Regular")),
    (FontWeight::W100, "100", mark("Thin")),
    (FontWeight::W200, "200", mark("Extra light")),
    (FontWeight::W300, "300", mark("Light weight")),
    (FontWeight::W500, "500", mark("Medium")),
    (FontWeight::W600, "600", mark("Semi-bold")),
    (FontWeight::W700, "700", mark("Bold")),
    (FontWeight::W800, "800", mark("Extra bold")),
    (FontWeight::W900, "900", mark("Black (heaviest)")),
];

const TEXT_ALIGNS: &Options<TextAlign> = &[
    (TextAlign::Left, "left", mark("Left")),
    (TextAlign::Center, "center", mark("Centre")),
    (TextAlign::Right, "right", mark("Right")),
    (TextAlign::Justify, "justify", mark("Justify")),
];

/// The theme's styles of one kind, as (id, name), and the one in use.
#[component]
fn ThemeStylePicker(label: String, styles: Vec<(Id, String)>, current: Option<Id>, on_pick: EventHandler<Option<Id>>) -> Element {
    if styles.is_empty() {
        return rsx! {};
    }
    // A style id the theme no longer has reads as no style.
    let current = current.filter(|c| styles.iter().any(|(id, _)| id == c));
    rsx! {
        label { class: "studio-field wide",
            span { "{label}" }
            select {
                onchange: move |e: FormEvent| on_pick.call(Id::try_from(e.value()).ok()),
                option { value: "", selected: current.is_none(), {tr("None")} }
                for (id, name) in styles {
                    option { key: "{id}", value: "{id}", selected: current.as_ref() == Some(&id), "{name}" }
                }
            }
        }
    }
}

fn text_section(doc: Doc, block: &Block, locale: &str, content: &BlockLocalizedString, style: &TextStyle) -> Element {
    let done = move |_| doc.seal();
    let loc = locale.to_owned();
    let presets = doc.course.read().theme.text_styles.clone();
    let names: Vec<(Id, String)> = presets.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
    let pick = setter(doc, block, "style.preset", move |x, id: Option<Id>| {
        let Some(s) = text_style(x) else { return };
        match id.and_then(|id| presets.iter().find(|p| p.id == id)) {
            Some(p) => scormcraft_theme_packs::pick_text_style(s, p),
            None => s.preset = None,
        }
    });
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Text")} }
            ThemeStylePicker { label: tr("Theme style"), styles: names, current: style.preset.clone(), on_pick: pick }
            StyleTools { key: "{block.id()}", block: block.clone() }
            TextField {
                label: tr("Content (HTML)"),
                value: content.get(locale).unwrap_or_default().to_owned(),
                multiline: true,
                on_change: setter(doc, block, "content", move |x, v: String| if let BlockKind::Text { content, .. } = &mut x.kind { set_text(content, &loc, v) }),
                on_done: done,
            }
            div { class: "studio-grid",
                NumberField {
                    label: tr("Size"),
                    value: style.font_size,
                    on_change: setter(doc, block, "style.fontSize", |x, v: f64| if let Some(s) = text_style(x) { s.font_size = v.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE) }),
                    on_done: done,
                }
                label { class: "studio-field",
                    span { {tr("Weight")} }
                    select {
                        onchange: setter(doc, block, "style.fontWeight", |x, e: FormEvent| {
                            let w = chosen(FONT_WEIGHTS, &e.value());
                            if let Some(s) = text_style(x) { s.font_weight = w }
                        }),
                        for (w, v, l) in FONT_WEIGHTS {
                            option { key: "{v}", value: *v, selected: *w == style.font_weight, {tr(l)} }
                        }
                    }
                }
                label { class: "studio-field",
                    span { {tr("Align")} }
                    select {
                        onchange: setter(doc, block, "style.textAlign", |x, e: FormEvent| {
                            let a = chosen(TEXT_ALIGNS, &e.value());
                            if let Some(s) = text_style(x) { s.text_align = a }
                        }),
                        for (a, v, l) in TEXT_ALIGNS {
                            option { key: "{v}", value: *v, selected: *a == style.text_align, {tr(l)} }
                        }
                    }
                }
            }
            ColorField {
                label: tr("Text colour"),
                value: Some(style.color.clone()),
                on_change: setter(doc, block, "style.color", |x, c: Option<Color>| if let (Some(c), Some(s)) = (c, text_style(x)) { s.color = c }),
                on_done: done,
            }
        }
    }
}

/// The blend modes the renderer draws a picture with (`css::blend`).
const BLEND_MODES: &Options<BlendMode> = &[
    (BlendMode::Normal, "normal", mark("normal")),
    (BlendMode::Multiply, "multiply", mark("multiply")),
    (BlendMode::Screen, "screen", mark("screen")),
    (BlendMode::Overlay, "overlay", mark("overlay")),
    (BlendMode::SoftLight, "soft-light", mark("soft light")),
    (BlendMode::HardLight, "hard-light", mark("hard light")),
    (BlendMode::Darken, "darken", mark("darken")),
    (BlendMode::Lighten, "lighten", mark("lighten")),
    (BlendMode::ColorDodge, "color-dodge", mark("colour dodge")),
];

/// A hex-colour literal known to be valid.
fn hexc(s: &str) -> HexColor {
    HexColor::try_from(s).expect("valid hex literal")
}

/// The picture's current filter, or an empty one if it has none (or is not an
/// image).
fn image_filter(block: &Block) -> ImageFilter {
    match &block.kind {
        BlockKind::Image { filter, .. } => filter.clone().unwrap_or_default(),
        _ => ImageFilter::default(),
    }
}

/// Edit the picture's filter in place, dropping it entirely once every
/// adjustment is back at its neutral value so a cleared filter leaves no trace
/// in the course file.
fn edit_filter(x: &mut Block, f: impl FnOnce(&mut ImageFilter)) {
    if let BlockKind::Image { filter, .. } = &mut x.kind {
        let mut cur = filter.take().unwrap_or_default();
        f(&mut cur);
        *filter = (cur != ImageFilter::default()).then_some(cur);
    }
}

/// One numeric picture-adjustment field. `bounds` is `(neutral, low, high,
/// step)`: a value at `neutral` clears the adjustment, others are clamped to
/// `low..=high`. `set` writes the (optional) value into the filter.
fn adjust(doc: Doc, block: &Block, key: &'static str, label: &str, value: Option<f64>, bounds: (f64, f64, f64, f64), set: impl Fn(&mut ImageFilter, Option<f64>) + 'static) -> Element {
    let (neutral, lo, hi, step) = bounds;
    rsx! {
        NumberField {
            label,
            value: value.unwrap_or(neutral),
            step: Some(step),
            on_change: setter(doc, block, key, move |x, v: f64| {
                let v = v.clamp(lo, hi);
                edit_filter(x, |f| set(f, (v != neutral).then_some(v)));
            }),
            on_done: move |_| doc.seal(),
        }
    }
}

fn image_section(doc: Doc, block: &Block, locale: &str, src: &MediaSrc, alt: &BlockLocalizedString) -> Element {
    let loc = locale.to_owned();
    let simple = crate::editor::interface::simple();
    let filter = image_filter(block);
    let blend = filter.blend_mode.unwrap_or_default();
    let done = move |_| doc.seal();
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Image")} }
            AssetPicker {
                value: src.to_string(),
                accept: "image/*",
                on_pick: setter(doc, block, "src", |x, p: MediaSrc| if let BlockKind::Image { src, .. } = &mut x.kind { *src = p }),
            }
            TextField {
                label: tr("Alt text"),
                value: alt.get(locale).unwrap_or_default().to_owned(),
                on_change: setter(doc, block, "alt", move |x, v: String| if let BlockKind::Image { alt, .. } = &mut x.kind { set_text(alt, &loc, v) }),
                on_done: done,
            }
        }
        if !simple {
            section { class: "studio-section",
                h3 { {tr("Effects")} }
                label { class: "studio-field",
                    span { {tr("Blend")} }
                    select {
                        onchange: setter(doc, block, "filter.blendMode", |x, e: FormEvent| {
                            let bm = chosen(BLEND_MODES, &e.value());
                            edit_filter(x, |f| f.blend_mode = (bm != BlendMode::Normal).then_some(bm));
                        }),
                        for (m, v, l) in BLEND_MODES {
                            option { key: "{v}", value: *v, selected: *m == blend, {tr(l)} }
                        }
                    }
                }
                {adjust(doc, block, "filter.grayscale", tr("Grayscale"), filter.grayscale, (0.0, 0.0, 1.0, 0.05), |f, v| f.grayscale = v)}
                {adjust(doc, block, "filter.brightness", tr("Brightness"), filter.brightness, (1.0, 0.0, 3.0, 0.05), |f, v| f.brightness = v)}
                {adjust(doc, block, "filter.contrast", tr("Contrast"), filter.contrast, (1.0, 0.0, 3.0, 0.05), |f, v| f.contrast = v)}
                {adjust(doc, block, "filter.saturate", tr("Saturation"), filter.saturate, (1.0, 0.0, 3.0, 0.05), |f, v| f.saturate = v)}
                {adjust(doc, block, "filter.blur", tr("Blur (px)"), filter.blur, (0.0, 0.0, 50.0, 1.0), |f, v| f.blur = v)}
                {adjust(doc, block, "filter.hueRotate", tr("Hue (°)"), filter.hue_rotate, (0.0, -360.0, 360.0, 5.0), |f, v| f.hue_rotate = v)}
                {adjust(doc, block, "filter.sepia", tr("Sepia"), filter.sepia, (0.0, 0.0, 1.0, 0.05), |f, v| f.sepia = v)}
                {adjust(doc, block, "filter.invert", tr("Invert"), filter.invert, (0.0, 0.0, 1.0, 0.05), |f, v| f.invert = v)}
                Check {
                    label: tr("Duotone"),
                    value: filter.duotone.is_some(),
                    on_change: setter(doc, block, "filter.duotone", |x, on: bool| edit_filter(x, |f| {
                        f.duotone = on.then(|| DuotoneFilter { shadow: hexc("#2b2b45"), highlight: hexc("#f6f3ee"), intensity: 1.0 });
                    })),
                }
                if let Some(duo) = filter.duotone.clone() {
                    ColorField {
                        label: tr("Shadow"),
                        value: Color::try_from(duo.shadow.as_str()).ok(),
                        on_change: setter(doc, block, "filter.duotone.shadow", |x, c: Option<Color>| edit_filter(x, |f| if let (Some(c), Some(d)) = (c, f.duotone.as_mut()) { if let Ok(h) = HexColor::try_from(c.as_str()) { d.shadow = h } })),
                        on_done: done,
                    }
                    ColorField {
                        label: tr("Highlight"),
                        value: Color::try_from(duo.highlight.as_str()).ok(),
                        on_change: setter(doc, block, "filter.duotone.highlight", |x, c: Option<Color>| edit_filter(x, |f| if let (Some(c), Some(d)) = (c, f.duotone.as_mut()) { if let Ok(h) = HexColor::try_from(c.as_str()) { d.highlight = h } })),
                        on_done: done,
                    }
                    NumberField {
                        label: tr("Duotone intensity"),
                        value: duo.intensity,
                        step: Some(0.05),
                        on_change: setter(doc, block, "filter.duotone.intensity", |x, v: f64| edit_filter(x, |f| if let Some(d) = f.duotone.as_mut() { d.intensity = v.clamp(0.0, 1.0) })),
                        on_done: done,
                    }
                }
            }
        }
    }
}

fn media_section(doc: Doc, block: &Block, src: &MediaSrc) -> Element {
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Media")} }
            AssetPicker {
                value: src.to_string(),
                accept: "video/*,audio/*",
                on_pick: setter(doc, block, "src", |x, p: MediaSrc| match &mut x.kind {
                    BlockKind::Video { src, .. } | BlockKind::Audio { src, .. } => *src = p,
                    _ => {}
                }),
            }
        }
    }
}

const SHAPES: &Options<ShapeKind> = &[
    (ShapeKind::Rectangle, "rectangle", mark("rectangle")),
    (ShapeKind::Circle, "circle", mark("circle")),
    (ShapeKind::Triangle, "triangle", mark("triangle")),
    (ShapeKind::RightTriangle, "right-triangle", mark("right triangle")),
    (ShapeKind::Line, "line", mark("line")),
    (ShapeKind::Arrow, "arrow", mark("arrow")),
    (ShapeKind::Star, "star", mark("star")),
];

fn shape_section(doc: Doc, block: &Block, shape: ShapeKind) -> Element {
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Shape")} }
            label { class: "studio-field",
                span { {tr("Kind")} }
                select {
                    onchange: setter(doc, block, "shape", |x, e: FormEvent| {
                        let k = chosen(SHAPES, &e.value());
                        if let BlockKind::Shape { shape, .. } = &mut x.kind { *shape = k }
                    }),
                    for (k, v, l) in SHAPES {
                        option { key: "{v}", value: *v, selected: *k == shape, {tr(l)} }
                    }
                }
            }
            IconPicker { block: block.clone() }
        }
    }
}

/// How many matching icons the grid shows at once: enough to browse, few
/// enough to keep the panel light with 2500 icons in the set.
const ICON_GRID_CAP: usize = 60;

/// The bundled icons whose name contains `needle` (already lowercased), in
/// sorted order and capped at `ICON_GRID_CAP`. An empty needle shows the start
/// of the whole set.
fn icon_matches(needle: &str) -> Vec<&'static str> {
    scormcraft_icons::names()
        .filter(|n| needle.is_empty() || n.contains(needle))
        .take(ICON_GRID_CAP)
        .collect()
}

/// A searchable grid of the bundled Lucide icons for a shape's `icon_id`,
/// painted over its fill, with a colour for the icon's stroke. Picking "None"
/// clears it, back to a plain shape.
#[component]
fn IconPicker(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let BlockKind::Shape { icon_id, color, .. } = &block.kind else {
        return rsx! {};
    };
    let current = icon_id.clone();
    let colour = color.clone();
    let mut query = use_signal(String::new);
    let needle = query().trim().to_lowercase();
    let matches = icon_matches(&needle);
    rsx! {
        label { class: "studio-field",
            span { {tr("Icon")} }
            input {
                r#type: "search",
                class: "studio-icon-search",
                placeholder: tr("Search icons…"),
                value: "{query}",
                oninput: move |e| query.set(e.value()),
            }
        }
        div { class: "studio-icon-grid",
            button {
                r#type: "button",
                class: if current.is_none() { "studio-icon-choice is-selected" } else { "studio-icon-choice" },
                title: tr("No icon"),
                onclick: {
                    let block = block.clone();
                    move |_| patch(doc, &block, "icon_id", |x| {
                        if let BlockKind::Shape { icon_id, .. } = &mut x.kind { *icon_id = None }
                    })
                },
                span { class: "studio-icon-none", "∅" }
            }
            for name in matches {
                button {
                    key: "{name}",
                    r#type: "button",
                    class: if current.as_deref() == Some(name) { "studio-icon-choice is-selected" } else { "studio-icon-choice" },
                    title: "{name}",
                    onclick: {
                        let block = block.clone();
                        move |_| patch(doc, &block, "icon_id", move |x| {
                            if let BlockKind::Shape { icon_id, .. } = &mut x.kind { *icon_id = Some(name.to_owned()) }
                        })
                    },
                    svg {
                        view_box: "0 0 24 24",
                        fill: "none",
                        stroke: "currentColor",
                        stroke_width: "2",
                        stroke_linecap: "round",
                        stroke_linejoin: "round",
                        dangerous_inner_html: scormcraft_icons::inner_svg(name).unwrap_or_default(),
                    }
                }
            }
        }
        ColorField {
            label: tr("Icon colour"),
            value: colour,
            on_change: setter(doc, &block, "shape.color", |x, c: Option<Color>| {
                if let BlockKind::Shape { color, .. } = &mut x.kind { *color = c }
            }),
            on_done: move |_| doc.seal(),
        }
    }
}

#[cfg(test)]
mod icon_picker_tests {
    use super::{icon_matches, ICON_GRID_CAP};

    #[test]
    fn search_filters_and_caps_the_grid() {
        // An empty query shows the start of the set, capped.
        assert_eq!(icon_matches("").len(), ICON_GRID_CAP);
        // A needle narrows the grid, and every hit contains it.
        let arrows = icon_matches("arrow");
        assert!(!arrows.is_empty());
        assert!(arrows.iter().all(|n| n.contains("arrow")));
        // A known icon is reachable by its exact name.
        assert!(icon_matches("heart").contains(&"heart"));
        // Nonsense matches nothing.
        assert!(icon_matches("definitely-not-an-icon").is_empty());
    }
}

const BUTTON_ACTIONS: &Options<Option<ButtonActionType>> = &[
    (None, "", mark("Nothing (use triggers)")),
    (Some(ButtonActionType::NextSlide), "next", mark("Next slide")),
    (Some(ButtonActionType::PrevSlide), "prev", mark("Previous slide")),
    (Some(ButtonActionType::GoToSlide), "slide", mark("Go to slide…")),
    (Some(ButtonActionType::OpenUrl), "url", mark("Open web page…")),
    (Some(ButtonActionType::Submit), "submit", mark("Submit")),
];

fn set_action_target(x: &mut Block, target: String) {
    if let BlockKind::Button { action: Some(a), .. } = &mut x.kind {
        a.target = Some(target)
    }
}

fn embed_section(doc: Doc, block: &Block, html: &str) -> Element {
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Embed")} }
            TextField {
                label: tr("Embed code (HTML)"),
                value: html.to_owned(),
                multiline: true,
                on_change: setter(doc, block, "html", |x, v: String| if let BlockKind::Embed { html } = &mut x.kind { *html = v }),
                on_done: move |_| doc.seal(),
            }
            p { class: "studio-muted", {tr("Scripts run only in the published course, in a sandbox, not in the studio.")} }
        }
    }
}

fn marker_section(doc: Doc, block: &Block, locale: &str, label: &BlockLocalizedString, content: &BlockLocalizedString) -> Element {
    let (l1, l2) = (locale.to_owned(), locale.to_owned());
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Info marker")} }
            TextField {
                label: tr("Title"),
                value: label.get(locale).unwrap_or_default().to_owned(),
                on_change: setter(doc, block, "label", move |x, v: String| if let BlockKind::Marker { label, .. } = &mut x.kind { set_text(label, &l1, v) }),
                on_done: move |_| doc.seal(),
            }
            TextField {
                label: tr("Pop-up text (HTML)"),
                value: content.get(locale).unwrap_or_default().to_owned(),
                multiline: true,
                on_change: setter(doc, block, "content", move |x, v: String| if let BlockKind::Marker { content, .. } = &mut x.kind { set_text(content, &l2, v) }),
                on_done: move |_| doc.seal(),
            }
        }
    }
}

/// A slider's or dial's range and the variable it sets.
fn range_section(doc: Doc, block: &Block, min: f64, max: f64, step: f64, variable: Option<Id>) -> Element {
    let numbers: Vec<(Id, String)> = doc
        .course
        .read()
        .variables
        .iter()
        .filter(|v| matches!(v.default_value, scormcraft_core::schema::ScalarValue::Number(_)))
        .map(|v| (v.id.clone(), v.name.clone()))
        .collect();
    fn range(x: &mut Block) -> Option<(&mut f64, &mut f64, &mut f64, &mut Option<Id>)> {
        match &mut x.kind {
            BlockKind::Slider { min, max, step, variable_id, .. } | BlockKind::Dial { min, max, step, variable_id, .. } => {
                Some((min, max, step, variable_id))
            }
            _ => None,
        }
    }
    let done = move |_| doc.seal();
    rsx! {
        section { class: "studio-section",
            h3 { if matches!(block.kind, BlockKind::Dial { .. }) { {tr("Dial")} } else { {tr("Slider")} } }
            div { class: "studio-grid",
                NumberField { label: tr("From"), value: min, on_change: setter(doc, block, "min", |x, v: f64| if let Some(r) = range(x) { *r.0 = v }), on_done: done }
                NumberField { label: tr("To"), value: max, on_change: setter(doc, block, "max", |x, v: f64| if let Some(r) = range(x) { *r.1 = v }), on_done: done }
                NumberField { label: tr("Step"), value: step, on_change: setter(doc, block, "step", |x, v: f64| if let Some(r) = range(x) { *r.2 = v.max(0.001) }), on_done: done }
            }
            label { class: "studio-field wide",
                span { {tr("Sets the variable")} }
                select {
                    onchange: setter(doc, block, "variableId", |x, e: FormEvent| if let Some(r) = range(x) { *r.3 = Id::try_from(e.value()).ok() }),
                    option { value: "", selected: variable.is_none(), {tr("None")} }
                    for (id, name) in numbers {
                        option { key: "{id}", value: "{id}", selected: variable.as_ref() == Some(&id), "{name}" }
                    }
                }
            }
            if !crate::editor::interface::simple() {
                p { class: "studio-muted", {tr("Make number variables with Variables… in the ⋯ menu, or the Triggers pane.")} }
            }
        }
    }
}

fn button_section(doc: Doc, block: &Block, locale: &str, label: &BlockLocalizedString, action: Option<&ButtonAction>) -> Element {
    let slides: Vec<(Id, String)> = doc.course.read().slides().map(|s| (s.id().clone(), s.base.name.clone())).collect();
    let presets = doc.course.read().theme.button_styles.clone();
    let names: Vec<(Id, String)> = presets.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
    let current = match &block.kind {
        BlockKind::Button { style, .. } => style.as_ref().and_then(|s| s.preset.clone()),
        _ => None,
    };
    let pick = setter(doc, block, "style.preset", move |x, id: Option<Id>| match id.and_then(|id| presets.iter().find(|p| p.id == id)) {
        Some(p) => scormcraft_theme_packs::pick_button_style(x, p),
        None => {
            if let BlockKind::Button { style: Some(s), .. } = &mut x.kind {
                s.preset = None;
            }
        }
    });
    let kind = action.map(|a| a.kind);
    let target = action.and_then(|a| a.target.clone()).unwrap_or_default();
    let loc = locale.to_owned();
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Button")} }
            ThemeStylePicker { label: tr("Theme style"), styles: names, current, on_pick: pick }
            StyleTools { key: "{block.id()}", block: block.clone() }
            TextField {
                label: tr("Label"),
                value: label.get(locale).unwrap_or_default().to_owned(),
                on_change: setter(doc, block, "label", move |x, v: String| if let BlockKind::Button { label, .. } = &mut x.kind { set_text(label, &loc, v) }),
                on_done: move |_| doc.seal(),
            }
            label { class: "studio-field wide",
                span { {tr("When clicked")} }
                select {
                    // A new action starts without a target.
                    onchange: setter(doc, block, "action", |x, e: FormEvent| {
                        let a = chosen(BUTTON_ACTIONS, &e.value());
                        if let BlockKind::Button { action, .. } = &mut x.kind { *action = a.map(|kind| ButtonAction { kind, target: None }) }
                    }),
                    for (k, v, l) in BUTTON_ACTIONS {
                        option { key: "{v}", value: *v, selected: *k == kind, {tr(l)} }
                    }
                }
            }
            if kind == Some(ButtonActionType::GoToSlide) {
                label { class: "studio-field wide",
                    span { {tr("Slide")} }
                    select {
                        onchange: setter(doc, block, "action.target", |x, e: FormEvent| set_action_target(x, e.value())),
                        option { value: "", {tr("Choose…")} }
                        for (id, name) in slides {
                            option { key: "{id}", value: "{id}", selected: id.as_str() == target, "{name}" }
                        }
                    }
                }
            }
            if kind == Some(ButtonActionType::OpenUrl) {
                TextField {
                    label: tr("Web address (https://)"),
                    value: target,
                    on_change: setter(doc, block, "action.target", set_action_target),
                    on_done: move |_| doc.seal(),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{edit_filter, image_filter};
    use scormcraft_core::schema::{BlendMode, Block, BlockKind, ImageFilter};

    fn image() -> Block {
        serde_json::from_value(serde_json::json!({
            "id": "00000001-0000-4000-8000-000000000000",
            "position": { "x": 0, "y": 0 },
            "size": { "width": 10, "height": 10 },
            "type": "image",
            "src": "media/a.png",
            "alt": {},
        }))
        .unwrap()
    }

    fn has_filter(b: &Block) -> bool {
        matches!(&b.kind, BlockKind::Image { filter: Some(_), .. })
    }

    #[test]
    fn an_adjustment_sets_the_filter_and_clears_it_when_back_to_neutral() {
        let mut b = image();
        assert!(image_filter(&b) == ImageFilter::default() && !has_filter(&b));

        edit_filter(&mut b, |f| f.grayscale = Some(0.5));
        assert_eq!(image_filter(&b).grayscale, Some(0.5));
        assert!(has_filter(&b));

        // Clearing the only adjustment leaves no filter behind in the file.
        edit_filter(&mut b, |f| f.grayscale = None);
        assert!(!has_filter(&b), "an empty filter should leave no trace");
    }

    #[test]
    fn adjustments_accumulate_and_a_blend_mode_survives_other_edits() {
        let mut b = image();
        edit_filter(&mut b, |f| f.brightness = Some(1.5));
        edit_filter(&mut b, |f| f.blend_mode = Some(BlendMode::Multiply));
        let f = image_filter(&b);
        assert_eq!((f.brightness, f.blend_mode), (Some(1.5), Some(BlendMode::Multiply)));

        // Removing one adjustment keeps the rest.
        edit_filter(&mut b, |f| f.brightness = None);
        assert!(has_filter(&b));
        assert_eq!(image_filter(&b).blend_mode, Some(BlendMode::Multiply));
    }

    #[test]
    fn a_filter_is_ignored_on_a_non_image_block() {
        let mut b: Block = serde_json::from_value(serde_json::json!({
            "id": "00000002-0000-4000-8000-000000000000",
            "position": { "x": 0, "y": 0 },
            "size": { "width": 10, "height": 10 },
            "type": "shape",
            "shape": "rectangle",
        }))
        .unwrap();
        edit_filter(&mut b, |f| f.grayscale = Some(1.0));
        assert_eq!(image_filter(&b), ImageFilter::default());
    }
}
