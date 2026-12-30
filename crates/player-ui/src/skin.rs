//! A course's skin: its artwork, with the slide playing inside it. See
//! `docs/player-skins.md` for the format, and `scormcraft_core::schema::skin`.

use dioxus::prelude::*;
use scormcraft_core::schema::{DisplayAlign, DisplayKind, RegionName, Skin, SkinAction, SkinDisplay, SkinRect, ScreenFilter, Widget, ZoneShape};
use scormcraft_core::MediaSrc;
use scormcraft_player::Input;
use scormcraft_render::css::{Assets, BaseUrl};

use crate::app::{play_audio, Ctl};
use crate::chrome::{activation_stays_here, play_or_pause, position, progress, LanguagePicker, WidgetView};
use crate::i18n::tr;
use crate::shell::{Exit, Panel, Shell};

/// How much one press changes the volume.
const VOLUME_STEP: f64 = 0.1;

/// The key as a skin names it, if it was pressed on its own.
pub(crate) fn key_name(e: &KeyboardEvent) -> Option<String> {
    let m = e.modifiers();
    if m.ctrl() || m.alt() || m.meta() {
        return None;
    }
    Some(match e.key() {
        Key::Character(c) if c == " " => "Space".into(),
        Key::Character(c) => c,
        k => k.to_string(),
    })
}

/// Do what a hot zone does.
pub(crate) fn press(ctl: Ctl, mut shell: Shell, skin: &Skin, action: SkinAction) {
    if disabled(&ctl, action) {
        return;
    }
    if let Some(click) = &skin.click {
        let volume = if *ctl.muted.peek() { 0.0 } else { *ctl.volume.peek() };
        if volume > 0.0 {
            play_audio(&ctl.base.peek(), click, volume);
        }
    }
    match action {
        SkinAction::Back => ctl.send(Input::Prev),
        SkinAction::Next => ctl.send(Input::Next),
        SkinAction::Submit => ctl.submit_all(),
        SkinAction::Menu => shell.popup.set(Some(Panel::Menu)),
        SkinAction::Replay => ctl.send(Input::Replay),
        SkinAction::PlayPause => play_or_pause(ctl),
        SkinAction::Mute => ctl.set_muted(!*ctl.muted.peek()),
        SkinAction::VolumeUp | SkinAction::VolumeDown => {
            let now = if *ctl.muted.peek() { 0.0 } else { *ctl.volume.peek() };
            let step = if action == SkinAction::VolumeUp { VOLUME_STEP } else { -VOLUME_STEP };
            ctl.set_volume((now + step).clamp(0.0, 1.0));
        }
        SkinAction::Captions => ctl.set_captions(!ctl.engine.peek().captions_on()),
        SkinAction::Exit => shell.exit.set(Exit::Asking),
    }
}

/// Whether there is nothing for it to do on this slide. Next and Back are
/// never off: a trigger may be waiting for them.
fn disabled(ctl: &Ctl, action: SkinAction) -> bool {
    match action {
        SkinAction::Submit => ctl.engine.read().slide_questions().is_empty(),
        SkinAction::Captions => !ctl.engine.read().has_captions(),
        _ => false,
    }
}

/// An action's name, and whether it is on, for one that can be.
fn state(ctl: &Ctl, action: SkinAction) -> (&'static str, Option<bool>) {
    match action {
        SkinAction::Back => (tr("Previous slide"), None),
        SkinAction::Next => (tr("Next slide"), None),
        SkinAction::Submit => (tr("Submit"), None),
        SkinAction::Menu => (Panel::Menu.label(), None),
        SkinAction::Replay => (tr("Replay slide"), None),
        SkinAction::PlayPause => (if ctl.engine.read().narration_running() { tr("Pause") } else { tr("Play") }, None),
        SkinAction::Mute => (tr("Mute"), Some(*ctl.muted.read())),
        SkinAction::VolumeUp => (tr("Louder"), None),
        SkinAction::VolumeDown => (tr("Quieter"), None),
        SkinAction::Captions => (tr("Subtitles"), Some(ctl.engine.read().captions_on())),
        SkinAction::Exit => (tr("Exit course"), None),
    }
}

/// The filter as SVG, for a skin drawn at `scale`: numbers only, so nothing
/// from the course is written as markup. `None` when it has nothing to draw
/// but lines.
fn filter_svg(f: &ScreenFilter, scale: f64) -> Option<String> {
    // A dot is an odd number of px, so that one px of it is the middle one.
    let dot = f.pixels.map(|p| (p * scale / 2.0).floor() * 2.0 + 1.0).filter(|d| *d >= 3.0);
    let shades = f.shades();
    if dot.is_none() && shades.is_empty() {
        return None;
    }
    let mut out = String::from(r#"<svg width="0" height="0" aria-hidden="true" focusable="false"><filter id="scormcraft-screen" x="0" y="0" width="1" height="1" color-interpolation-filters="sRGB">"#);
    if let Some(d) = dot {
        // One px of each square, grown to fill it.
        let half = (d - 1.0) / 2.0;
        out += &format!(
            r#"<feFlood x="{half}" y="{half}" width="1" height="1" result="one"/><feOffset in="one" x="0" y="0" width="{d}" height="{d}" result="cell"/><feTile in="cell" result="grid"/><feComposite in="SourceGraphic" in2="grid" operator="in"/><feMorphology operator="dilate" radius="{half}"/>"#
        );
    }
    if !shades.is_empty() {
        let [r, g, b] = ScreenFilter::LIGHT;
        // A thousandth, for white, which adds up to a little under 1.
        let row = format!("{r} {g} {b} 0 0.001 ");
        // Some browsers round down, so a little over.
        let table = |i: usize| shades.iter().map(|s| format!("{:.4}", ((s[i] + 0.2) / 255.0).min(1.0))).collect::<Vec<_>>().join(" ");
        out += &format!(
            r#"<feColorMatrix values="{row}{row}{row}0 0 0 1 0"/><feComponentTransfer><feFuncR type="discrete" tableValues="{}"/><feFuncG type="discrete" tableValues="{}"/><feFuncB type="discrete" tableValues="{}"/></feComponentTransfer>"#,
            table(0), table(1), table(2)
        );
    }
    Some(out + "</filter></svg>")
}

fn placed(r: &SkinRect, scale: f64) -> String {
    format!("left:{}px;top:{}px;width:{}px;height:{}px;", r.x * scale, r.y * scale, r.width * scale, r.height * scale)
}

/// The artwork as large as fits, with `children` (the slide) on its screen.
#[component]
pub fn SkinView(
    skin: ReadSignal<Skin>,
    languages: bool,
    /// The scale until its size is known, for a picture of it.
    #[props(default)] scale: f64,
    children: Element,
) -> Element {
    let ctl = use_context::<Ctl>();
    let shell = use_context::<Shell>();
    let mut scale = use_signal(|| scale);
    let s = skin.read();
    let k = scale();
    let url = |src: &MediaSrc| BaseUrl(ctl.base.read().clone()).url(src);
    let around = s.background.as_ref().map(|c| format!("background:{c};")).unwrap_or_default();
    let behind = s.screen_color.as_ref().map(|c| format!("background:{c};")).unwrap_or_default();
    let effect = *ctl.screen_effect.read();
    let filter = s.filter.as_ref().filter(|_| effect);
    let svg = filter.and_then(|f| filter_svg(f, k));
    let lines = filter.and_then(|f| f.scanlines).map(|dark| format!("--scormcraft-lines:rgba(0,0,0,{dark});")).unwrap_or_default();
    let font = s.font.as_ref().filter(|f| scormcraft_core::schema::is_font_stack(f)).map(|f| format!("font-family:{f};")).unwrap_or_default();
    rsx! {
        div {
            class: "scormcraft-skin",
            style: "{around}",
            onresize: move |e| {
                if let Ok(size) = e.get_content_box_size() {
                    scale.set(skin.peek().scale_in(size.width, size.height).max(0.0));
                }
            },
            div { class: "scormcraft-skin-art", style: "width:{s.width * k}px;height:{s.height * k}px;{font}",
                img { class: "scormcraft-skin-picture", src: url(&s.art), alt: "", draggable: "false" }
                if let Some(svg) = &svg {
                    div { class: "scormcraft-skin-filter", dangerous_inner_html: "{svg}" }
                }
                main {
                    class: "scormcraft-main scormcraft-skin-screen",
                    "data-filter": svg.is_some().then_some("true"),
                    "data-lines": (!lines.is_empty()).then_some("true"),
                    style: "{placed(&s.screen, k)}{behind}{lines}",
                    {children}
                }
                for (i , d) in s.displays.iter().enumerate() {
                    DisplayView { key: "d{i}", display: d.clone(), scale: k }
                }
                div { role: "group", "aria-label": tr("Player controls"), onkeydown: activation_stays_here,
                    for (i , z) in s.zones.iter().enumerate() {
                        {
                            let action = z.action;
                            let (name, on) = state(&ctl, action);
                            let name = z.label.as_ref().map(|l| ctl.text(l)).filter(|l| !l.is_empty()).unwrap_or_else(|| name.to_owned());
                            let pictures = [("normal", &z.images.normal), ("hover", &z.images.hover), ("pressed", &z.images.pressed), ("disabled", &z.images.disabled)];
                            let states: Vec<&str> = pictures.iter().filter(|(_, p)| p.is_some()).map(|(n, _)| *n).collect();
                            rsx! {
                                button {
                                    key: "z{i}",
                                    r#type: "button",
                                    class: "scormcraft-skin-zone",
                                    "data-shape": if z.shape == ZoneShape::Ellipse { "ellipse" },
                                    "data-has": states.join(" "),
                                    style: placed(&z.rect, k),
                                    "aria-label": name,
                                    "aria-pressed": on.map(|on| on.to_string()),
                                    "aria-haspopup": matches!(action, SkinAction::Menu | SkinAction::Exit).then_some("dialog"),
                                    disabled: disabled(&ctl, action),
                                    onclick: move |_| press(ctl, shell, &skin.peek(), action),
                                    for (n , p) in pictures {
                                        if let Some(p) = p {
                                            img { key: "{n}", class: n, src: url(p), alt: "", draggable: "false" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        // What the learner may need and the artwork can't foresee.
        div { class: "scormcraft-skin-extras", onkeydown: activation_stays_here,
            WidgetView { widget: Widget::NarrationPrompt, region: RegionName::Bottom }
            WidgetView { widget: Widget::Cc, region: RegionName::Bottom }
            if s.filter.is_some() {
                button {
                    r#type: "button",
                    class: "scormcraft-button secondary",
                    "aria-pressed": "{effect}",
                    onclick: move |_| ctl.set_screen_effect(!effect),
                    {tr("Screen effect")}
                }
            }
            if languages {
                LanguagePicker {}
            }
        }
    }
}

#[component]
fn DisplayView(display: SkinDisplay, scale: f64) -> Element {
    let ctl = use_context::<Ctl>();
    let d = &display;
    let align = match d.align {
        DisplayAlign::Left => "left",
        DisplayAlign::Center => "center",
        DisplayAlign::Right => "right",
    };
    let size = d.font_size.unwrap_or(d.rect.height * 2.0 / 3.0) * scale;
    let behind = d.background.as_ref().map(|c| format!("background:{c};")).unwrap_or_default();
    let style = format!("{}{behind}color:{};font-size:{size}px;line-height:{}px;text-align:{align};", placed(&d.rect, scale), d.color, d.rect.height * scale);
    let percent = progress(&ctl).2.round();
    let (at, total) = position(&ctl);
    match d.shows {
        DisplayKind::Title => {
            let text = ctl.text(&ctl.engine.read().course().metadata.title);
            rsx! { div { class: "scormcraft-skin-display", style, "{text}" } }
        }
        DisplayKind::Slide => {
            let text = ctl.engine.read().current_slide().base.name.clone();
            rsx! { div { class: "scormcraft-skin-display", style, "{text}" } }
        }
        DisplayKind::Counter => rsx! {
            div { class: "scormcraft-skin-display", role: "img", "aria-label": trf!("Slide {at} of {total}", at = at, total = total), style, "{at} / {total}" }
        },
        DisplayKind::Percent => rsx! {
            div { class: "scormcraft-skin-display", role: "img", "aria-label": trf!("{percent}% complete", percent = percent), style, "{percent}%" }
        },
        DisplayKind::Progress => rsx! {
            div { class: "scormcraft-skin-display", role: "progressbar", "aria-label": tr("Course progress"), "aria-valuenow": "{percent}", "aria-valuemin": "0", "aria-valuemax": "100", style,
                div { class: "scormcraft-skin-filled", style: "width:{percent}%;" }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_is_drawn_from_numbers() {
        let f = |v: serde_json::Value| serde_json::from_value::<ScreenFilter>(v).unwrap();
        let shades = filter_svg(&f(serde_json::json!({ "shades": ["#000000", "#ff8000"] })), 0.5).unwrap();
        assert!(shades.contains(r#"tableValues="0.0008 1.0000""#) && shades.contains(r#"tableValues="0.0008 0.5027""#) && !shades.contains("feTile"), "{shades}");
        let dots = |scale| filter_svg(&f(serde_json::json!({ "pixels": 8.0 })), scale);
        assert!(dots(0.5).unwrap().contains(r#"radius="2""#), "4 px is drawn as 5");
        assert_eq!(dots(0.2), None, "too small to see");
        assert_eq!(filter_svg(&f(serde_json::json!({ "scanlines": 0.3 })), 1.0), None);
        // A colour that isn't one can't get in, even in a course nobody checked.
        assert_eq!(filter_svg(&f(serde_json::json!({ "shades": ["var(--pd-ink)", "transparent"] })), 1.0), None);
    }
}
