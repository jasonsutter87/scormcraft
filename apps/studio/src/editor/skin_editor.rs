//! Placing a skin's parts on its artwork: the screen where the slide plays, the
//! hot zones that work the player, and the displays. Parts are dragged with
//! the mouse, or moved with the arrow keys and typed in as numbers. "Try it"
//! plays the course in the skin.

use std::sync::Arc;

use dioxus::prelude::*;
use scormcraft_core::schema::{
    is_character_key, DisplayAlign, DisplayKind, HotZone, ScreenFilter, Skin, SkinAction, SkinDisplay, SkinRect, ZoneImages, ZoneShape, KEY_NAMES, MAX_DISPLAYS, MAX_HOT_ZONES, MAX_ZONE_KEYS,
};
use scormcraft_core::{Color, LocaleKey, MediaSrc, Validate};
use scormcraft_edit::Op;

use super::canvas::frame::Handle;
use super::canvas::geom::{resize_rect, Rect};
use super::dialog::{keep_key, Choice, Dialog, Number, Section, Text};
use super::inspector::{AssetPicker, UploadButton};
use super::player_skin::{read_art, ART_TYPES};
use super::ribbon::home::FONTS;
use super::Doc;
use crate::api;
use crate::i18n::{mark, tr};
use crate::trf;

/// Smallest side a part can be dragged to, in the artwork's px.
const MIN_SIDE: f64 = 8.0;
/// How far an arrow key moves a part, and with Shift.
pub(super) const STEP: f64 = 1.0;
pub(super) const BIG_STEP: f64 = 10.0;

const ACTIONS: [(SkinAction, &str); 11] = [
    (SkinAction::Back, mark("Back")),
    (SkinAction::Next, mark("Next")),
    (SkinAction::Submit, mark("Submit")),
    (SkinAction::Menu, mark("Menu (outline)")),
    (SkinAction::Replay, mark("Replay")),
    (SkinAction::PlayPause, mark("Play and pause")),
    (SkinAction::Mute, mark("Mute")),
    (SkinAction::VolumeUp, mark("Louder")),
    (SkinAction::VolumeDown, mark("Quieter")),
    (SkinAction::Captions, mark("Subtitles (CC)")),
    (SkinAction::Exit, mark("Exit")),
];

const DISPLAYS: [(DisplayKind, &str, &str); 5] = [
    (DisplayKind::Title, "title", mark("Course title")),
    (DisplayKind::Slide, "slide", mark("Slide name")),
    (DisplayKind::Counter, "counter", mark("Slide counter")),
    (DisplayKind::Progress, "progress", mark("Progress bar")),
    (DisplayKind::Percent, "percent", mark("Percent done")),
];

/// Looks of old displays to start a filter from.
const SHADES: [(&str, &str, &[&str]); 4] = [
    ("green", mark("Handheld green"), &["#0f380f", "#1d4a1d", "#8bac0f", "#9bbc0f"]),
    ("grey", mark("Four greys"), &["#000000", "#555555", "#aaaaaa", "#ffffff"]),
    ("amber", mark("Amber monitor"), &["#1a0f00", "#6b3e00", "#c47a00", "#ffb000"]),
    ("ink", mark("Black and white"), &["#000000", "#ffffff"]),
];

fn action_label(a: SkinAction) -> &'static str {
    ACTIONS.iter().find(|(x, _)| *x == a).map(|(_, l)| tr(l)).unwrap_or_default()
}

fn display_label(d: DisplayKind) -> &'static str {
    DISPLAYS.iter().find(|(x, ..)| *x == d).map(|(.., l)| tr(l)).unwrap_or_default()
}

/// A part of the skin that has a place on the artwork.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Screen,
    Zone(usize),
    Display(usize),
}

impl Part {
    fn rect(self, s: &Skin) -> Option<SkinRect> {
        match self {
            Part::Screen => Some(s.screen),
            Part::Zone(i) => s.zones.get(i).map(|z| z.rect),
            Part::Display(i) => s.displays.get(i).map(|d| d.rect),
        }
    }

    fn rect_mut(self, s: &mut Skin) -> Option<&mut SkinRect> {
        match self {
            Part::Screen => Some(&mut s.screen),
            Part::Zone(i) => s.zones.get_mut(i).map(|z| &mut z.rect),
            Part::Display(i) => s.displays.get_mut(i).map(|d| &mut d.rect),
        }
    }

    fn label(self, s: &Skin) -> String {
        match self {
            Part::Screen => tr("Screen").to_owned(),
            Part::Zone(i) => s.zones.get(i).map(|z| action_label(z.action)).unwrap_or_default().to_owned(),
            Part::Display(i) => s.displays.get(i).map(|d| display_label(d.shows)).unwrap_or_default().to_owned(),
        }
    }

    fn all(s: &Skin) -> Vec<Part> {
        std::iter::once(Part::Screen).chain((0..s.displays.len()).map(Part::Display)).chain((0..s.zones.len()).map(Part::Zone)).collect()
    }
}

/// `r` moved, or with `handle` resized, by `(dx, dy)`, in whole px and still on
/// artwork of `(w, h)`.
pub(super) fn dragged(r: SkinRect, handle: Option<Handle>, (dx, dy): (f64, f64), (w, h): (f64, f64)) -> SkinRect {
    let Some(handle) = handle else {
        return SkinRect { x: (r.x + dx).round().clamp(0.0, (w - r.width).max(0.0)), y: (r.y + dy).round().clamp(0.0, (h - r.height).max(0.0)), ..r };
    };
    let min = MIN_SIDE.min(r.width).min(r.height);
    let n = resize_rect(Rect::new(r.x, r.y, r.width, r.height), handle.edges(), dx, dy, min);
    let (x0, y0) = (n.x.round().clamp(0.0, w), n.y.round().clamp(0.0, h));
    let (x1, y1) = (n.right().round().clamp(0.0, w), n.bottom().round().clamp(0.0, h));
    SkinRect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 }
}

/// `skin` drawn `(w, h)` instead: every part keeps its place on the artwork.
fn resized(skin: &mut Skin, (w, h): (f64, f64)) {
    let (kx, ky) = (w / skin.width, h / skin.height);
    for part in Part::all(skin) {
        if let Some(r) = part.rect_mut(skin) {
            let (x0, y0) = ((r.x * kx).round().min(w - 1.0), (r.y * ky).round().min(h - 1.0));
            let (x1, y1) = (((r.x + r.width) * kx).round().clamp(x0 + 1.0, w), ((r.y + r.height) * ky).round().clamp(y0 + 1.0, h));
            *r = SkinRect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 };
        }
    }
    (skin.width, skin.height) = (w, h);
}

/// The key as a skin names it, if a hot zone can have it.
fn key_name(key: &Key) -> Option<String> {
    let name = match key {
        Key::Character(c) if c == " " => "Space".into(),
        k => k.to_string(),
    };
    (is_character_key(&name) || KEY_NAMES.contains(&name.as_str())).then_some(name)
}

/// The first action no hot zone has yet, for a new one.
fn next_action(s: &Skin) -> SkinAction {
    ACTIONS.iter().map(|(a, _)| *a).find(|a| !s.has(*a)).unwrap_or(SkinAction::Next)
}

/// Change the course's skin, if the result is valid; else say why not.
fn update(doc: Doc, mut message: Signal<Option<String>>, change: impl FnOnce(&mut Skin)) {
    let mut theme = doc.course.peek().theme.clone();
    let Some(skin) = theme.player.as_mut().and_then(|p| p.skin.as_deref_mut()) else { return };
    change(skin);
    if let Err(e) = skin.check() {
        message.set(Some(e.0.first().map(|i| i.message.clone()).unwrap_or_default()));
        return;
    }
    message.set(None);
    doc.edit(Op::SetTheme { theme }, Some("theme.player.skin"));
}

/// A drag that is going on.
#[derive(Clone, Copy, PartialEq)]
struct Drag {
    part: Part,
    handle: Option<Handle>,
    start: (f64, f64),
    from: SkinRect,
}

fn color_or(c: &Option<Color>, fallback: &str) -> String {
    c.as_ref().map(ToString::to_string).filter(|c| c.len() == 7 && c.starts_with('#')).unwrap_or_else(|| fallback.to_owned())
}

#[component]
pub fn SkinEditor(on_close: EventHandler<()>) -> Element {
    let doc = use_context::<Doc>();
    let mut message = use_signal(|| None::<String>);
    let mut selected = use_signal(|| Part::Screen);
    let mut trying = use_signal(|| false);
    let skin = use_memo(move || doc.course.read().theme.player.as_ref().and_then(|p| p.skin.as_deref().cloned()));
    // Undo, or someone else in the course, can take the skin away.
    let Some(s) = skin() else {
        return rsx! {
            Dialog { title: tr("Edit the skin"), on_close: move |_| on_close.call(()),
                p { {tr("The course has no skin any more.")} }
            }
        };
    };
    let part = if selected().rect(&s).is_some() { selected() } else { Part::Screen };
    let parts = Part::all(&s);
    let mut add = move |what: Part| {
        update(doc, message, |s| {
            let rect = SkinRect { x: (s.width * 0.4).round(), y: (s.height * 0.45).round(), width: (s.width * 0.2).round().max(1.0), height: (s.height * 0.08).round().max(1.0) };
            match what {
                Part::Display(_) => s.displays.push(SkinDisplay { shows: DisplayKind::Counter, rect, color: Color::try_from("#ffffff".to_owned()).expect("a colour"), background: Color::try_from("#000000".to_owned()).ok(), font_size: None, align: DisplayAlign::Center }),
                _ => s.zones.push(HotZone { action: next_action(s), rect, shape: ZoneShape::Rect, label: None, images: ZoneImages::default(), keys: vec![] }),
            }
        });
        doc.seal();
        if let Some(s) = skin.peek().as_ref() {
            selected.set(match what {
                Part::Display(_) => Part::Display(s.displays.len().saturating_sub(1)),
                _ => Part::Zone(s.zones.len().saturating_sub(1)),
            });
        }
    };

    rsx! {
        Dialog { title: tr("Edit the skin"), wide: true, on_close: move |_| on_close.call(()),
            div { class: "skin-head",
                div { class: "player-segmented", role: "group", "aria-label": tr("What to do"),
                    button { r#type: "button", "aria-pressed": "{!trying()}", onclick: move |_| trying.set(false), {tr("Place the parts")} }
                    button { r#type: "button", "aria-pressed": "{trying()}", onclick: move |_| { message.set(None); trying.set(true) }, {tr("Try it")} }
                }
                if !trying() {
                    button { r#type: "button", class: "studio-button small ghost", disabled: s.zones.len() >= MAX_HOT_ZONES, onclick: move |_| add(Part::Zone(0)), {tr("Add a hot zone")} }
                    button { r#type: "button", class: "studio-button small ghost", disabled: s.displays.len() >= MAX_DISPLAYS, onclick: move |_| add(Part::Display(0)), {tr("Add a display")} }
                }
            }
            if let Some(m) = message() {
                p { class: "studio-error", role: "alert", "{m}" }
            }
            if trying() {
                TryIt { least: (s.width * s.least_scale(), s.height * s.least_scale()) }
            } else {
                div { class: "skin-editor",
                    div { class: "skin-stage-col",
                        Artwork { skin: s.clone(), part, selected, message }
                        p { class: "studio-muted", {tr("Drag a part to move it, or its corners to resize it. The arrow keys move it by 1 px, with Shift by 10.")} }
                    }
                    div { class: "skin-side",
                        label { class: "props-row",
                            span { {tr("Part")} }
                            select {
                                onchange: move |e| {
                                    let all = skin.peek().as_ref().map(Part::all).unwrap_or_default();
                                    if let Some(p) = e.value().parse::<usize>().ok().and_then(|i| all.get(i).copied()) { selected.set(p); }
                                },
                                for (i , p) in parts.into_iter().enumerate() {
                                    option { key: "{i}", value: "{i}", selected: p == part, {part_name(p, &s)} }
                                }
                            }
                        }
                        Place { skin: s.clone(), part, message }
                        match part {
                            Part::Screen => rsx! { ScreenFields { skin: s.clone(), message } },
                            Part::Zone(i) => rsx! { ZoneFields { key: "z{i}", skin: s.clone(), index: i, selected, message } },
                            Part::Display(i) => rsx! { DisplayFields { key: "d{i}", skin: s.clone(), index: i, selected, message } },
                        }
                        WholeSkin { skin: s.clone(), message }
                    }
                }
            }
        }
    }
}

/// "Hot zone: Next".
fn part_name(p: Part, s: &Skin) -> String {
    match p {
        Part::Screen => p.label(s),
        Part::Zone(_) => trf!("Hot zone: {name}", name = p.label(s)),
        Part::Display(_) => trf!("Display: {name}", name = p.label(s)),
    }
}

/// The artwork with its parts on it, as large as fits.
#[component]
fn Artwork(skin: Skin, part: Part, selected: Signal<Part>, message: Signal<Option<String>>) -> Element {
    let doc = use_context::<Doc>();
    let mut scale = use_signal(|| 0.0f64);
    let mut drag = use_signal(|| None::<Drag>);
    let size = (skin.width, skin.height);
    let k = scale();
    let base = api::media_base(&doc.tenant.read());
    let placed = |r: SkinRect| format!("left:{}px;top:{}px;width:{}px;height:{}px;", r.x * k, r.y * k, r.width * k, r.height * k);
    let mut begin = move |e: PointerEvent, part: Part, handle: Option<Handle>, from: SkinRect| {
        e.stop_propagation();
        doc.seal();
        selected.set(part);
        let at = e.client_coordinates();
        drag.set(Some(Drag { part, handle, start: (at.x, at.y), from }));
    };
    let mut end = move || {
        if drag.take().is_some() {
            doc.seal();
        }
    };
    let least = format!("{}/{}", skin.width, skin.height);
    rsx! {
        div {
            class: "skin-stage",
            style: "aspect-ratio:{least};max-width:min(100%, calc(62vh * {skin.width / skin.height}));",
            onresize: move |e| if let Ok(s) = e.get_content_box_size() { scale.set(s.width / size.0); },
            onpointermove: move |e| {
                let Some(d) = drag() else { return };
                if e.held_buttons().is_empty() {
                    return end();
                }
                let (at, k) = (e.client_coordinates(), scale());
                if k <= 0.0 { return; }
                let to = dragged(d.from, d.handle, ((at.x - d.start.0) / k, (at.y - d.start.1) / k), size);
                let is = doc.course.peek().theme.player.as_ref().and_then(|p| d.part.rect(p.skin.as_deref()?));
                if is != Some(to) {
                    update(doc, message, |s| if let Some(r) = d.part.rect_mut(s) { *r = to; });
                }
            },
            onpointerup: move |_| end(),
            onpointercancel: move |_| end(),
            img { src: "{base}/{skin.art}", alt: tr("The skin's artwork"), draggable: "false" }
            for (i , p) in Part::all(&skin).into_iter().enumerate() {
                if let Some(r) = p.rect(&skin) {
                    div {
                        key: "{i}",
                        class: "skin-part",
                        role: "button",
                        tabindex: "0",
                        "data-kind": match p { Part::Screen => "screen", Part::Zone(_) => "zone", Part::Display(_) => "display" },
                        "data-shape": matches!(p, Part::Zone(z) if skin.zones[z].shape == ZoneShape::Ellipse).then_some("ellipse"),
                        "aria-pressed": "{p == part}",
                        "aria-label": part_name(p, &skin),
                        style: placed(r),
                        onpointerdown: move |e| begin(e, p, None, r),
                        onfocus: move |_| selected.set(p),
                        onkeydown: move |e| {
                            let far = if e.modifiers().shift() { BIG_STEP } else { STEP };
                            let by = match e.key() {
                                Key::ArrowLeft => (-far, 0.0),
                                Key::ArrowRight => (far, 0.0),
                                Key::ArrowUp => (0.0, -far),
                                Key::ArrowDown => (0.0, far),
                                _ => return,
                            };
                            e.prevent_default();
                            update(doc, message, |s| if let Some(r) = p.rect_mut(s) { *r = dragged(*r, None, by, size); });
                        },
                        onblur: move |_| if drag.peek().is_none() { doc.seal() },
                        span { "aria-hidden": "true", {p.label(&skin)} }
                    }
                }
            }
            // On top of every part, so the one chosen can always be resized.
            if let Some(r) = part.rect(&skin) {
                div { class: "skin-frame", style: placed(r), "aria-hidden": "true",
                    for h in Handle::ALL {
                        span { key: "{h:?}", class: "skin-handle", "data-at": "{h:?}", onpointerdown: move |e| begin(e, part, Some(h), r) }
                    }
                }
            }
            // Catches the pointer off the artwork until it is let go.
            if drag().is_some() {
                div { class: "skin-catch" }
            }
        }
    }
}

/// Where the part is, in numbers.
#[component]
fn Place(skin: Skin, part: Part, message: Signal<Option<String>>) -> Element {
    let doc = use_context::<Doc>();
    let Some(r) = part.rect(&skin) else { return rsx! {} };
    rsx! {
        div { class: "skin-place",
            for (label , value , set) in [
                (tr("Left"), r.x, (|r: &mut SkinRect, v| r.x = v) as fn(&mut SkinRect, f64)),
                (tr("Top"), r.y, |r, v| r.y = v),
                (tr("Width"), r.width, |r, v| r.width = v),
                (tr("Height"), r.height, |r, v| r.height = v),
            ] {
                Number { key: "{label}", label, value,
                    on_change: move |v| update(doc, message, |s| if let Some(r) = part.rect_mut(s) { set(r, v) }),
                    on_done: move |_| doc.seal(),
                }
            }
        }
    }
}

#[component]
fn ZoneFields(skin: Skin, index: usize, selected: Signal<Part>, message: Signal<Option<String>>) -> Element {
    let doc = use_context::<Doc>();
    let language = doc.course.read().metadata.language.clone();
    let Some(z) = skin.zones.get(index).cloned() else { return rsx! {} };
    let change = move |f: &dyn Fn(&mut HotZone)| {
        update(doc, message, |s| if let Some(z) = s.zones.get_mut(index) { f(z) });
        doc.seal();
    };
    let label = z.label.as_ref().and_then(|l| l.0.get(&language)).cloned().unwrap_or_default();
    rsx! {
        Choice {
            label: tr("It does"),
            value: z.action.name(),
            options: ACTIONS.iter().map(|(a, l)| (a.name().to_owned(), tr(l).to_owned())).collect::<Vec<_>>(),
            on_change: move |v: String| if let Some((a, _)) = ACTIONS.iter().find(|(a, _)| a.name() == v) { change(&|z| z.action = *a) },
        }
        Choice {
            label: tr("Shape"),
            value: if z.shape == ZoneShape::Ellipse { "ellipse" } else { "rect" },
            options: vec![("rect".to_owned(), tr("Rectangle").to_owned()), ("ellipse".to_owned(), tr("Ellipse").to_owned())],
            on_change: move |v: String| change(&|z| z.shape = if v == "ellipse" { ZoneShape::Ellipse } else { ZoneShape::Rect }),
        }
        Text {
            label: tr("Name for screen readers"),
            value: label,
            on_change: {
                let language: LocaleKey = language.clone();
                move |v: String| update(doc, message, |s| if let Some(z) = s.zones.get_mut(index) {
                    let mut l = z.label.take().unwrap_or_default();
                    if v.trim().is_empty() { l.0.remove(&language); } else { l.0.insert(language.clone(), v); }
                    z.label = (!l.0.is_empty()).then_some(l);
                })
            },
            on_done: move |_| doc.seal(),
        }
        p { class: "props-note", {tr("Leave it empty to use the usual name, in the learner's language.")} }
        Section { title: tr("Keys that press it"),
            div { class: "skin-keys",
                for (n , k) in z.keys.iter().cloned().enumerate() {
                    span { key: "{k}", class: "skin-key",
                        kbd { "{k}" }
                        button { r#type: "button", "aria-label": trf!("Remove the key {key}", key = k), onclick: move |_| change(&|z| if n < z.keys.len() { z.keys.remove(n); }), "✕" }
                    }
                }
            }
            if z.keys.len() < MAX_ZONE_KEYS {
                label { class: "props-row",
                    span { {tr("Add a key")} }
                    input {
                        r#type: "text",
                        class: "key-capture",
                        readonly: true,
                        value: "",
                        placeholder: tr("Click here, then press a key"),
                        onkeydown: move |e| {
                            // Tab and Escape stay what they are.
                            let Some(k) = key_name(&e.key()) else { return keep_key(e) };
                            e.stop_propagation();
                            e.prevent_default();
                            change(&|z| if !z.keys.contains(&k) { z.keys.push(k.clone()) });
                        },
                    }
                }
            }
            if z.keys.iter().any(|k| is_character_key(k)) {
                p { class: "completion-warning", {tr("A letter or digit can be pressed by accident by someone who speaks to their computer. Keys such as Page Down or F2 are safer.")} }
            }
        }
        Section { title: tr("Pictures"),
            p { class: "props-note", {tr("Shown over the artwork, filling the hot zone. None is needed.")} }
            for (label , set) in [
                (tr("Usually"), (|i: &mut ZoneImages| &mut i.normal) as fn(&mut ZoneImages) -> &mut Option<MediaSrc>),
                (tr("Under the pointer"), |i| &mut i.hover),
                (tr("Pressed"), |i| &mut i.pressed),
                (tr("When it can't be used"), |i| &mut i.disabled),
            ] {
                Picture { key: "{label}", label, value: set(&mut z.images.clone()).clone(), on_change: move |p: Option<MediaSrc>| change(&|z| *set(&mut z.images) = p.clone()) }
            }
        }
        div { class: "props-actions",
            button {
                r#type: "button",
                class: "studio-button small ghost",
                onclick: move |_| {
                    update(doc, message, |s| { s.zones.remove(index); });
                    doc.seal();
                    if message.peek().is_none() { selected.set(Part::Screen); }
                },
                {tr("Delete this hot zone")}
            }
        }
    }
}

/// One of a hot zone's pictures: choose, upload or take away.
#[component]
fn Picture(label: String, value: Option<MediaSrc>, on_change: EventHandler<Option<MediaSrc>>) -> Element {
    rsx! {
        div { class: "skin-picture", role: "group", "aria-label": "{label}",
            span { class: "skin-picture-name", "{label}" }
            AssetPicker { value: value.as_ref().map(ToString::to_string).unwrap_or_default(), accept: "image/*", on_pick: move |p| on_change.call(Some(p)) }
            if value.is_some() {
                button { r#type: "button", class: "studio-button small ghost", onclick: move |_| on_change.call(None), {tr("Remove")} }
            }
        }
    }
}

#[component]
fn DisplayFields(skin: Skin, index: usize, selected: Signal<Part>, message: Signal<Option<String>>) -> Element {
    let doc = use_context::<Doc>();
    let Some(d) = skin.displays.get(index).cloned() else { return rsx! {} };
    let change = move |f: &dyn Fn(&mut SkinDisplay)| update(doc, message, |s| if let Some(d) = s.displays.get_mut(index) { f(d) });
    let shows = DISPLAYS.iter().find(|(k, ..)| *k == d.shows).map(|(_, n, _)| *n).unwrap_or_default();
    let align = match d.align { DisplayAlign::Left => "left", DisplayAlign::Center => "center", DisplayAlign::Right => "right" };
    let usual = (d.rect.height * 2.0 / 3.0).round();
    rsx! {
        Choice {
            label: tr("It shows"),
            value: shows,
            options: DISPLAYS.iter().map(|(_, n, l)| (n.to_string(), tr(l).to_owned())).collect::<Vec<_>>(),
            on_change: move |v: String| if let Some((k, ..)) = DISPLAYS.iter().find(|(_, n, _)| *n == v) { change(&|d| d.shows = *k); doc.seal(); },
        }
        if d.shows != DisplayKind::Progress {
            Choice {
                label: tr("Alignment"),
                value: align,
                options: vec![("left".to_owned(), tr("Left").to_owned()), ("center".to_owned(), tr("Centre").to_owned()), ("right".to_owned(), tr("Right").to_owned())],
                on_change: move |v: String| { change(&|d| d.align = match v.as_str() { "left" => DisplayAlign::Left, "right" => DisplayAlign::Right, _ => DisplayAlign::Center }); doc.seal(); },
            }
            Number { label: tr("Text size"), value: d.font_size.unwrap_or(usual), unit: "px", on_change: move |v| change(&|d| d.font_size = Some(v)), on_done: move |_| doc.seal() }
        }
        ColorRow { label: tr("Colour"), value: Some(d.color.clone()), on_change: move |c: Option<Color>| if let Some(c) = c { change(&|d| d.color = c.clone()); doc.seal(); } }
        ColorRow { label: tr("Behind it"), value: d.background.clone(), can_clear: true, on_change: move |c: Option<Color>| { change(&|d| d.background = c.clone()); doc.seal(); } }
        if d.background.is_none() {
            p { class: "props-note", {tr("The artwork shows behind it. Check that the text can be read there.")} }
        }
        div { class: "props-actions",
            button {
                r#type: "button",
                class: "studio-button small ghost",
                onclick: move |_| {
                    update(doc, message, |s| { s.displays.remove(index); });
                    doc.seal();
                    selected.set(Part::Screen);
                },
                {tr("Delete this display")}
            }
        }
    }
}

/// A colour, or with `can_clear` none.
#[component]
fn ColorRow(label: String, value: Option<Color>, #[props(default)] can_clear: bool, on_change: EventHandler<Option<Color>>) -> Element {
    rsx! {
        div { class: "props-row",
            span { "{label}" }
            span { class: "skin-color",
                input { r#type: "color", "aria-label": "{label}", value: color_or(&value, "#000000"), "data-none": value.is_none().then_some("true"),
                    onchange: move |e| if let Ok(c) = Color::try_from(e.value()) { on_change.call(Some(c)) },
                }
                if can_clear {
                    if value.is_some() {
                        button { r#type: "button", class: "studio-button small ghost", onclick: move |_| on_change.call(None), {tr("None")} }
                    } else {
                        em { {tr("None")} }
                    }
                }
            }
        }
    }
}

#[component]
fn ScreenFields(skin: Skin, message: Signal<Option<String>>) -> Element {
    let doc = use_context::<Doc>();
    let filter = skin.filter.clone().unwrap_or_default();
    let shades: Vec<String> = filter.shades.iter().map(ToString::to_string).collect();
    let look = SHADES.iter().find(|(.., s)| shades == *s).map(|(n, ..)| *n).unwrap_or(if shades.is_empty() { "" } else { "own" });
    let change = move |f: &dyn Fn(&mut ScreenFilter)| {
        update(doc, message, |s| {
            let mut filter = s.filter.take().unwrap_or_default();
            f(&mut filter);
            s.filter = (filter != ScreenFilter::default()).then_some(filter);
        });
    };
    let mut looks = vec![(String::new(), tr("All colours").to_owned())];
    looks.extend(SHADES.iter().map(|(n, l, _)| (n.to_string(), tr(l).to_owned())));
    if look == "own" {
        looks.push(("own".into(), tr("Shades of its own").into()));
    }
    let stage = doc.course.read().stage_size;
    let shape = stage.width as f64 / stage.height as f64;
    rsx! {
        div { class: "props-actions skin-shape",
            button { r#type: "button", class: "studio-button small ghost",
                onclick: move |_| { update(doc, message, |s| fit_screen(s, shape)); doc.seal(); },
                {tr("Match the slide's shape")}
            }
        }
        ColorRow { label: tr("Behind the slide"), value: skin.screen_color.clone(), can_clear: true, on_change: move |c: Option<Color>| { update(doc, message, |s| s.screen_color = c); doc.seal(); } }
        Section { title: tr("Like an old display"),
            Choice { label: tr("Shades"), value: look, options: looks, on_change: move |v: String| {
                let to = SHADES.iter().find(|(n, ..)| *n == v).map(|(.., s)| *s).unwrap_or_default();
                if v != "own" { change(&|f| f.shades = to.iter().filter_map(|c| Color::try_from(c.to_string()).ok()).collect()); doc.seal(); }
            } }
            label { class: "props-row",
                span { {match filter.pixels { Some(n) => trf!("Dots: {n} px", n = n), None => tr("Dots: none").to_owned() }} }
                input { r#type: "range", min: "0", max: "40", step: "1", "aria-label": tr("Size of a dot"), value: "{filter.pixels.unwrap_or(0.0)}",
                    oninput: move |e| if let Ok(v) = e.value().parse::<f64>() { change(&|f| f.pixels = (v >= 2.0).then_some(v)) },
                    onchange: move |_| doc.seal(),
                }
            }
            label { class: "props-row",
                span { {trf!("Lines: {n}%", n = (filter.scanlines.unwrap_or(0.0) * 100.0).round())} }
                input { r#type: "range", min: "0", max: "50", step: "5", "aria-label": tr("How dark the lines are"), value: "{filter.scanlines.unwrap_or(0.0) * 100.0}",
                    oninput: move |e| if let Ok(v) = e.value().parse::<f64>() { change(&|f| f.scanlines = (v > 0.0).then_some(v / 100.0)) },
                    onchange: move |_| doc.seal(),
                }
            }
            p { class: "props-note", {tr("Learners can turn this off. File › Accessibility checks that text can still be read.")} }
        }
    }
}

/// Give the screen the slide's shape: as large as fits where it is, on the
/// same middle.
fn fit_screen(s: &mut Skin, shape: f64) {
    let r = s.screen;
    let (w, h) = if r.width / r.height > shape { (r.height * shape, r.height) } else { (r.width, r.width / shape) };
    s.screen = SkinRect { x: (r.x + (r.width - w) / 2.0).floor(), y: (r.y + (r.height - h) / 2.0).floor(), width: w.round().max(1.0), height: h.round().max(1.0) };
}

/// What belongs to the skin as a whole.
#[component]
fn WholeSkin(skin: Skin, message: Signal<Option<String>>) -> Element {
    let doc = use_context::<Doc>();
    let mut message = message;
    let tenant = doc.tenant.read().clone();
    let fonts: Vec<String> = {
        let course = doc.course.read();
        let mut all: Vec<String> = course.fonts.values().map(|f| f.family.clone()).filter(|f| !f.contains(['\'', '"'])).collect();
        all.extend(FONTS.iter().map(|f| f.to_string()));
        all.dedup();
        all
    };
    let mut font_options = vec![(String::new(), tr("The player's font").to_owned())];
    font_options.extend(fonts.into_iter().map(|f| (format!("'{f}'"), f)));
    let font = skin.font.clone().unwrap_or_default();
    if font_options.iter().all(|(v, _)| *v != font) {
        font_options.push((font.clone(), font.clone()));
    }
    rsx! {
        Section { title: tr("The whole skin"),
            Text { label: tr("Name"), value: skin.name.clone(), on_change: move |v: String| update(doc, message, |s| s.name = v), on_done: move |_| doc.seal() }
            ColorRow { label: tr("Around the artwork"), value: skin.background.clone(), can_clear: true, on_change: move |c: Option<Color>| { update(doc, message, |s| s.background = c); doc.seal(); } }
            if !skin.displays.is_empty() {
                Choice { label: tr("Font of the displays"), value: font, options: font_options, on_change: move |v: String| { update(doc, message, |s| s.font = (!v.is_empty()).then_some(v)); doc.seal(); } }
            }
            div { class: "skin-picture", role: "group", "aria-label": tr("Artwork"),
                span { class: "skin-picture-name", {tr("Artwork")} }
                UploadButton { tenant: tenant.clone(), accept: ART_TYPES, on_uploaded: move |asset: scormcraft_api::AssetInfo| {
                    let tenant = tenant.clone();
                    spawn(async move {
                        match (read_art(&tenant, &asset).await, MediaSrc::try_from(asset.path.to_string())) {
                            (Ok(size), Ok(art)) => { update(doc, message, |s| { resized(s, size); s.art = art; }); doc.seal(); }
                            (Err(e), _) => message.set(Some(e)),
                            (_, Err(e)) => message.set(Some(e.to_string())),
                        }
                    });
                } }
            }
            div { class: "skin-picture", role: "group", "aria-label": tr("Click sound"),
                span { class: "skin-picture-name", {tr("Click sound")} }
                AssetPicker { value: skin.click.as_ref().map(ToString::to_string).unwrap_or_default(), accept: "audio/mpeg,audio/wav,audio/ogg", on_pick: move |p| { update(doc, message, |s| s.click = Some(p)); doc.seal(); } }
                if skin.click.is_some() {
                    button { r#type: "button", class: "studio-button small ghost", onclick: move |_| { update(doc, message, |s| s.click = None); doc.seal(); }, {tr("Remove")} }
                }
            }
        }
    }
}

/// The course, playing in the skin.
#[component]
fn TryIt(least: (f64, f64)) -> Element {
    let doc = use_context::<Doc>();
    let course = use_hook(|| {
        let mut shown = (**doc.course.peek()).clone();
        super::preview::open_every_slide(&mut shown);
        Arc::new(shown)
    });
    let mut room = use_signal(|| (f64::MAX, f64::MAX));
    let base = api::media_base(&doc.tenant.read());
    let start_at = use_hook(|| doc.slide.peek().clone());
    rsx! {
        if room().0 < least.0 || room().1 < least.1 {
            p { class: "completion-warning", role: "status", {tr("This window is too small for the skin, so the standard player shows, as it does on a small screen. A larger screen in the artwork lets the skin show in smaller windows.")} }
        }
        div { class: "skin-try", onresize: move |e| if let Ok(s) = e.get_content_box_size() { room.set((s.width, s.height)); },
            scormcraft_player_ui::Player { course, base, start_at: Some(start_at) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skin() -> Skin {
        serde_json::from_value(serde_json::json!({
            "name": "R", "art": "media/a.svg", "width": 1600.0, "height": 1000.0,
            "screen": { "x": 100.0, "y": 100.0, "width": 800.0, "height": 800.0 },
            "zones": [{ "action": "next", "rect": { "x": 1500.0, "y": 900.0, "width": 100.0, "height": 100.0 } }]
        })).unwrap()
    }

    #[test]
    fn a_part_stays_on_the_artwork_however_it_is_dragged() {
        let size = (1600.0, 1000.0);
        let r = SkinRect { x: 100.0, y: 100.0, width: 200.0, height: 50.0 };
        assert_eq!(dragged(r, None, (5.4, -3.6), size), SkinRect { x: 105.0, y: 96.0, ..r });
        for by in [(9999.0, 9999.0), (-9999.0, -9999.0), (9999.0, -9999.0)] {
            for handle in std::iter::once(None).chain(Handle::ALL.map(Some)) {
                let mut s = skin();
                s.zones[0].rect = dragged(r, handle, by, size);
                assert!(s.check().is_ok(), "{handle:?} {by:?} {:?}", s.zones[0].rect);
            }
        }
        assert_eq!(dragged(r, Some(Handle::Se), (10.0, 20.0), size), SkinRect { width: 210.0, height: 70.0, ..r });
        assert_eq!(dragged(r, Some(Handle::Nw), (10.0, 20.0), size), SkinRect { x: 110.0, y: 120.0, width: 190.0, height: 30.0 });
    }

    #[test]
    fn new_artwork_keeps_every_part_in_its_place() {
        let mut s = skin();
        resized(&mut s, (800.0, 500.0));
        assert_eq!(s.zones[0].rect, SkinRect { x: 750.0, y: 450.0, width: 50.0, height: 50.0 });
        resized(&mut s, (101.0, 6000.0));
        assert!(s.check().is_ok(), "{:?}", s.check());
    }

    #[test]
    fn the_screen_takes_the_slides_shape() {
        let mut s = skin();
        fit_screen(&mut s, 16.0 / 9.0);
        assert_eq!(s.screen, SkinRect { x: 100.0, y: 275.0, width: 800.0, height: 450.0 });
        assert!(s.check().is_ok());
    }

    #[test]
    fn keys_are_named_as_the_format_has_them() {
        assert_eq!(key_name(&Key::Character(" ".into())).as_deref(), Some("Space"));
        assert_eq!(key_name(&Key::PageDown).as_deref(), Some("PageDown"));
        assert_eq!(key_name(&Key::Character("n".into())).as_deref(), Some("n"));
        assert_eq!((key_name(&Key::Tab), key_name(&Key::Escape), key_name(&Key::Shift)), (None, None, None));
    }

    #[test]
    fn every_action_and_display_has_a_name_and_the_shades_are_a_filter() {
        assert_eq!(ACTIONS.len(), 11);
        assert_eq!(next_action(&skin()), SkinAction::Back);
        for (_, _, shades) in SHADES {
            let f = ScreenFilter { shades: shades.iter().map(|c| Color::try_from(c.to_string()).unwrap()).collect(), ..Default::default() };
            assert!(f.check().is_ok());
        }
    }
}
