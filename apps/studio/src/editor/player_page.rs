//! The File backstage's Player page: choose how the learner's player is laid
//! out and looks, and see it as it will play. Every change is written to
//! `theme.player`, the same data an author or an AI can set by hand.

use std::sync::Arc;

use dioxus::prelude::*;
use scormcraft_core::schema::{
    CaptionPosition, CaptionStyle, ChromeScheme, Density, PhonePanels, PlayerConfig, PlayerLayout, PlayerPreset, RegionName, Widget, MAX_WIDGETS,
};
use scormcraft_core::{Color, Validate};
use scormcraft_edit::Op;

use super::player_content::{GlossaryCard, ResourcesCard};
use super::player_questions::QuestionsCard;
use super::ribbon::home::FONTS;
use super::Doc;
use crate::i18n::{mark, tr};
use crate::trf;

/// The five regions, with what to call them.
const REGIONS: [(RegionName, &str); 5] = [
    (RegionName::Top, mark("Top bar")),
    (RegionName::Bottom, mark("Bottom bar")),
    (RegionName::Left, mark("Left panel")),
    (RegionName::Right, mark("Right panel")),
    (RegionName::Overlay, mark("Over the slide")),
];

const PRESETS: [(PlayerPreset, &str, &str); 3] = [
    (PlayerPreset::Panels, mark("Panels"), mark("A top bar, a side panel with the menu, glossary and transcript, and a control bar.")),
    (PlayerPreset::Classic, mark("Classic"), mark("One bar along the top and a menu that slides in.")),
    (PlayerPreset::Minimal, mark("Minimal"), mark("The slide and a slim bar along the bottom.")),
];

/// What a widget is called to a person.
pub fn widget_label(w: &Widget) -> &'static str {
    match w {
        Widget::Title { .. } => tr("Course title"),
        Widget::Logo => tr("Logo"),
        Widget::Badge => tr("Complete badge"),
        Widget::Progress { .. } => tr("Progress"),
        Widget::SlideCounter => tr("Slide counter"),
        Widget::PanelToggle { .. } => tr("Panel button"),
        Widget::Menu => tr("Menu (outline)"),
        Widget::Resources => tr("Resources"),
        Widget::Glossary => tr("Glossary"),
        Widget::Transcript => tr("Transcript"),
        Widget::Notes => tr("Notes"),
        Widget::Back { .. } => tr("Back"),
        Widget::Next { .. } => tr("Next"),
        Widget::Submit { .. } => tr("Submit"),
        Widget::Exit { .. } => tr("Exit"),
        Widget::PlayPause => tr("Play and pause"),
        Widget::Replay => tr("Replay"),
        Widget::Volume => tr("Volume"),
        Widget::Speed => tr("Speed"),
        Widget::Cc => tr("Subtitles (CC)"),
        Widget::Seekbar => tr("Seek bar"),
        Widget::NarrationPrompt => tr("Play narration prompt"),
        Widget::Spacer => tr("Space"),
    }
}

/// Move the item at `i` one place up (`-1`) or down (`1`). False if it
/// is already at that end.
pub fn move_item<T>(list: &mut [T], i: usize, delta: i32) -> bool {
    let j = i as i64 + delta as i64;
    if j < 0 || j as usize >= list.len() || i >= list.len() {
        return false;
    }
    list.swap(i, j as usize);
    true
}

/// The widgets from the catalogue that can still be added to a layout: a
/// panel can be placed once, so the ones already placed are left out.
pub fn addable(layout: &PlayerLayout) -> Vec<Widget> {
    let resolved = layout.resolve();
    let placed: Vec<&str> =
        resolved.regions().iter().flat_map(|(_, r)| r.widgets.iter()).filter(|w| w.is_panel()).map(Widget::name).collect();
    Widget::catalog().into_iter().filter(|w| !(w.is_panel() && placed.contains(&w.name()))).collect()
}

/// Apply `change` to the theme's player layout, if the result is valid.
/// The message says why not.
fn update(doc: Doc, mut message: Signal<Option<String>>, change: impl FnOnce(&mut PlayerLayout)) {
    let mut theme = doc.course.peek().theme.clone();
    let mut layout = theme.player.clone().unwrap_or_default();
    change(&mut layout);
    if let Err(e) = layout.check() {
        message.set(Some(e.0.first().map(|i| i.message.clone()).unwrap_or_default()));
        return;
    }
    message.set(None);
    theme.player = Some(layout);
    doc.edit(Op::SetTheme { theme }, Some("theme.player"));
}

fn color_field(layout: &PlayerLayout, pick: impl Fn(&scormcraft_core::schema::PlayerLook) -> &Option<Color>) -> String {
    pick(&layout.look).as_ref().map(|c| c.to_string()).unwrap_or_default()
}

#[component]
pub fn PlayerPage() -> Element {
    let doc = use_context::<Doc>();
    let message = use_signal(|| None::<String>);
    let mut phone_preview = use_signal(|| false);
    let editing_skin = use_signal(|| false);
    let course = doc.course.read().clone();
    let layout = course.theme.player.clone().unwrap_or_default();
    let resolved = layout.resolve();
    let primary = course.theme.colors.primary.to_string();

    rsx! {
        h1 { {tr("Player")} }
        p { class: "studio-muted player-intro", {tr("How the course looks and works for the learner. Changes show in the preview straight away.")} }
        if let Some(m) = message() {
            p { class: "backstage-result bad", role: "alert", "{m}" }
        }
        div { class: "player-page",
            div { class: "player-controls",
                super::player_skin::SkinCard { editing: editing_skin }
                div { class: "backstage-card",
                    h2 { {tr("Layout")} }
                    fieldset { class: "backstage-formats",
                        legend { {tr("Start from")} }
                        for (preset , label , hint) in PRESETS {
                            label { key: "{label}",
                                input {
                                    r#type: "radio",
                                    name: "player-preset",
                                    checked: layout.preset == preset,
                                    onchange: move |_| update(doc, message, |l| l.preset = preset),
                                }
                                span { strong { {tr(label)} } small { {tr(hint)} } }
                            }
                        }
                    }
                    button {
                        r#type: "button",
                        class: "studio-button small ghost",
                        title: tr("Remove every change and go back to the preset"),
                        onclick: move |_| update(doc, message, |l| *l = PlayerLayout { preset: l.preset, ..Default::default() }),
                        {tr("Reset to preset")}
                    }
                }
                div { class: "backstage-card",
                    h2 { {tr("Look")} }
                    div { class: "player-fields",
                        for (label , key) in [(mark("Brand colour"), "primary"), (mark("Background"), "background"), (mark("Panels and bars"), "surface"), (mark("Text"), "text")] {
                            label { key: "{key}", class: "player-field",
                                span { {tr(label)} }
                                input {
                                    r#type: "color",
                                    value: match key {
                                        "primary" => {
                                            let c = color_field(&layout, |l| &l.primary);
                                            if c.starts_with('#') && c.len() == 7 { c } else { primary.clone() }
                                        }
                                        "background" => hex_or(&color_field(&layout, |l| &l.background), "#eef1f5"),
                                        "surface" => hex_or(&color_field(&layout, |l| &l.surface), "#ffffff"),
                                        _ => hex_or(&color_field(&layout, |l| &l.text), "#152033"),
                                    },
                                    "aria-label": tr(label),
                                    onchange: move |e| {
                                        if let Ok(c) = Color::try_from(e.value()) {
                                            update(doc, message, |l| match key {
                                                "primary" => l.look.primary = Some(c),
                                                "background" => l.look.background = Some(c),
                                                "surface" => l.look.surface = Some(c),
                                                _ => l.look.text = Some(c),
                                            });
                                        }
                                    },
                                }
                            }
                        }
                        button {
                            r#type: "button",
                            class: "studio-button small ghost",
                            title: tr("Use the theme's colours again"),
                            onclick: move |_| update(doc, message, |l| {
                                l.look.primary = None;
                                l.look.background = None;
                                l.look.surface = None;
                                l.look.text = None;
                            }),
                            {tr("Reset colours")}
                        }
                    }
                    label { class: "player-field",
                        span { {trf!("Corner radius: {n} px", n = resolved.look.radius.unwrap_or(8.0))} }
                        input {
                            r#type: "range",
                            min: "0",
                            max: "40",
                            step: "1",
                            value: "{resolved.look.radius.unwrap_or(8.0)}",
                            "aria-label": tr("Corner radius"),
                            oninput: move |e| if let Ok(v) = e.value().parse::<f64>() {
                                update(doc, message, |l| l.look.radius = Some(v));
                            },
                        }
                    }
                    div { class: "player-fields",
                        label { class: "player-field",
                            span { {tr("Density")} }
                            select {
                                "aria-label": tr("Density"),
                                onchange: move |e| update(doc, message, |l| l.look.density = Some(if e.value() == "compact" { Density::Compact } else { Density::Comfortable })),
                                option { value: "comfortable", selected: resolved.look.density != Some(Density::Compact), {tr("Comfortable")} }
                                option { value: "compact", selected: resolved.look.density == Some(Density::Compact), {tr("Compact")} }
                            }
                        }
                        label { class: "player-field",
                            span { {tr("Light or dark")} }
                            select {
                                "aria-label": tr("Light or dark"),
                                onchange: move |e| update(doc, message, |l| l.look.scheme = Some(match e.value().as_str() {
                                    "light" => ChromeScheme::Light,
                                    "dark" => ChromeScheme::Dark,
                                    _ => ChromeScheme::Auto,
                                })),
                                option { value: "auto", selected: resolved.look.scheme.unwrap_or_default() == ChromeScheme::Auto, {tr("Follow the learner")} }
                                option { value: "light", selected: resolved.look.scheme == Some(ChromeScheme::Light), {tr("Light")} }
                                option { value: "dark", selected: resolved.look.scheme == Some(ChromeScheme::Dark), {tr("Dark")} }
                            }
                        }
                        label { class: "player-field",
                            span { {tr("Font")} }
                            select {
                                "aria-label": tr("Font"),
                                onchange: move |e| {
                                    let v = e.value();
                                    update(doc, message, |l| l.look.font = (!v.is_empty()).then(|| format!("'{v}'")));
                                },
                                option { value: "", {tr("System font")} }
                                for f in FONTS {
                                    option { key: "{f}", value: f, selected: resolved.look.font.as_deref() == Some(&format!("'{f}'")), "{f}" }
                                }
                            }
                        }
                    }
                }
                QuestionsCard { message }
                SubtitlesCard { message }
                OfflineCard { message }
                GlossaryCard { message }
                ResourcesCard { message }
                for (name , title) in REGIONS {
                    RegionEditor { key: "{title}", name, title, layout: layout.clone(), message }
                }
                div { class: "backstage-card",
                    h2 { {tr("On a phone")} }
                    div { class: "player-fields",
                        label { class: "player-field",
                            span { {trf!("Phone layout below {n} px", n = resolved.breakpoint)} }
                            input {
                                r#type: "range",
                                min: "320",
                                max: "1200",
                                step: "10",
                                value: "{resolved.breakpoint}",
                                "aria-label": tr("Phone breakpoint in pixels"),
                                oninput: move |e| if let Ok(v) = e.value().parse::<f64>() {
                                    update(doc, message, |l| l.phone.breakpoint = Some(v));
                                },
                            }
                        }
                        label { class: "player-field",
                            span { {tr("Side panels become")} }
                            select {
                                "aria-label": tr("Side panels on a phone"),
                                onchange: move |e| update(doc, message, |l| l.phone.panels = Some(if e.value() == "sheet" { PhonePanels::Sheet } else { PhonePanels::Drawer })),
                                option { value: "drawer", selected: resolved.phone_panels == PhonePanels::Drawer, {tr("A drawer from the left")} }
                                option { value: "sheet", selected: resolved.phone_panels == PhonePanels::Sheet, {tr("A sheet from the bottom")} }
                            }
                        }
                        label { class: "player-check",
                            input {
                                r#type: "checkbox",
                                checked: resolved.phone_bottom_bar,
                                onchange: move |e| update(doc, message, |l| l.phone.bottom_bar = Some(e.checked())),
                            }
                            {tr("Controls move to a bar along the bottom")}
                        }
                    }
                }
            }
            div { class: "player-preview-col",
                div { class: "player-preview-head",
                    strong { {tr("Preview")} }
                    div { class: "player-segmented", role: "group", "aria-label": tr("Preview size"),
                        button { r#type: "button", "aria-pressed": "{!phone_preview()}", onclick: move |_| phone_preview.set(false), {tr("Computer")} }
                        button { r#type: "button", "aria-pressed": "{phone_preview()}", onclick: move |_| phone_preview.set(true), {tr("Phone")} }
                    }
                }
                // It would play along with the skin's own, and start over at each step of a drag.
                if !editing_skin() {
                    Preview { phone: phone_preview() }
                }
            }
        }
    }
}

/// `value` if it is a `#rrggbb` colour (all a colour input can show), else `fallback`.
fn hex_or(value: &str, fallback: &str) -> String {
    if value.len() == 7 && value.starts_with('#') { value.to_owned() } else { fallback.to_owned() }
}

/// Apply `change` to the course's player settings, if the result is valid;
/// false when it isn't.
pub(super) fn update_config(doc: Doc, mut message: Signal<Option<String>>, change: impl FnOnce(&mut PlayerConfig)) -> bool {
    let mut config = doc.course.peek().player.clone().unwrap_or_default();
    change(&mut config);
    if let Err(e) = config.check() {
        message.set(Some(e.0.first().map(|i| i.message.clone()).unwrap_or_default()));
        return false;
    }
    message.set(None);
    doc.edit(Op::SetPlayer { player: Some(config) }, Some("player"));
    true
}

/// Whether the exported course goes on working without a connection.
#[component]
fn OfflineCard(message: Signal<Option<String>>) -> Element {
    let doc = use_context::<Doc>();
    let on = doc.course.read().player.as_ref().is_some_and(|p| p.works_offline);
    rsx! {
        div { class: "backstage-card",
            h2 { {tr("Without a connection")} }
            p { class: "studio-muted",
                {tr("The exported course is downloaded to the learner's device when they open it, and keeps going if their connection drops. It needs an https address, and a copy stays in their browser. Videos from YouTube or other sites still need a connection.")}
            }
            label { class: "player-check",
                input {
                    r#type: "checkbox",
                    checked: on,
                    onchange: move |e| { update_config(doc, message, |c| c.works_offline = e.checked()); },
                }
                {tr("Works offline")}
            }
        }
    }
}

/// How the subtitles of a slide's voiceover look, and whether they start on.
/// A learner can still make them larger or pick other colours.
#[component]
fn SubtitlesCard(message: Signal<Option<String>>) -> Element {
    let doc = use_context::<Doc>();
    let config = doc.course.read().player.clone().unwrap_or_default();
    let style = config.caption_style.clone();
    let opacity = (style.background_opacity * 100.0).round();
    let sample = format!(
        "padding:0.2em 0.6em;border-radius:0.25em;font-size:{}px;color:{};background:color-mix(in srgb, {} {opacity}%, transparent);",
        style.font_size_px.min(40), style.color, style.background_color
    );
    rsx! {
        div { class: "backstage-card",
            h2 { {tr("Subtitles")} }
            p { class: "studio-muted", {tr("How a voiceover's subtitles look. Learners can change the size and colours for themselves.")} }
            div { class: "player-caption-sample", "aria-hidden": "true",
                span { style: "{sample}", {tr("Subtitles will look like this")} }
            }
            label { class: "player-check",
                input {
                    r#type: "checkbox",
                    checked: config.show_captions,
                    onchange: move |e| { update_config(doc, message, |c| c.show_captions = e.checked()); },
                }
                {tr("Show subtitles from the start")}
            }
            div { class: "player-fields",
                label { class: "player-field",
                    span { {trf!("Subtitle size: {n} px", n = style.font_size_px)} }
                    input {
                        r#type: "range",
                        min: "10",
                        max: "72",
                        step: "1",
                        value: "{style.font_size_px}",
                        "aria-label": tr("Subtitle size"),
                        oninput: move |e| if let Ok(v) = e.value().parse::<u32>() {
                            update_config(doc, message, |c| c.caption_style.font_size_px = v);
                        },
                    }
                }
                label { class: "player-field",
                    span { {trf!("Background strength: {n}%", n = opacity)} }
                    input {
                        r#type: "range",
                        min: "0",
                        max: "100",
                        step: "5",
                        value: "{opacity}",
                        "aria-label": tr("Background strength"),
                        oninput: move |e| if let Ok(v) = e.value().parse::<f64>() {
                            update_config(doc, message, |c| c.caption_style.background_opacity = v / 100.0);
                        },
                    }
                }
                label { class: "player-field",
                    span { {tr("Subtitle text")} }
                    input {
                        r#type: "color",
                        value: hex_or(style.color.as_ref(), "#ffffff"),
                        "aria-label": tr("Subtitle text"),
                        onchange: move |e| if let Ok(v) = Color::try_from(e.value()) {
                            update_config(doc, message, |c| c.caption_style.color = v);
                        },
                    }
                }
                label { class: "player-field",
                    span { {tr("Subtitle background")} }
                    input {
                        r#type: "color",
                        value: hex_or(style.background_color.as_ref(), "#000000"),
                        "aria-label": tr("Subtitle background"),
                        onchange: move |e| if let Ok(v) = Color::try_from(e.value()) {
                            update_config(doc, message, |c| c.caption_style.background_color = v);
                        },
                    }
                }
                label { class: "player-field",
                    span { {tr("Place on the slide")} }
                    select {
                        "aria-label": tr("Place on the slide"),
                        onchange: move |e| {
                            let to = if e.value() == "top" { CaptionPosition::Top } else { CaptionPosition::Bottom };
                            update_config(doc, message, |c| c.caption_style.position = to);
                        },
                        option { value: "bottom", selected: style.position == CaptionPosition::Bottom, {tr("Bottom")} }
                        option { value: "top", selected: style.position == CaptionPosition::Top, {tr("Top")} }
                    }
                }
                button {
                    r#type: "button",
                    class: "studio-button small ghost",
                    disabled: style == CaptionStyle::default(),
                    onclick: move |_| { update_config(doc, message, |c| c.caption_style = CaptionStyle::default()); },
                    {tr("Reset subtitles")}
                }
            }
        }
    }
}

/// The real player, playing the course as edited. It restarts when the
/// course's player settings change, so each change is seen from the start.
#[component]
fn Preview(phone: bool) -> Element {
    let doc = use_context::<Doc>();
    let course = doc.course.read().clone();
    // A new theme, subtitle style or language restarts the preview.
    let key = format!(
        "{}-{}-{}",
        serde_json::to_string(&course.theme).unwrap_or_default(),
        serde_json::to_string(&course.player).unwrap_or_default(),
        course.metadata.language
    );
    let start_at = doc.slide.read().clone();
    let base = crate::api::media_base(&doc.tenant.read());
    let mut shown = (*course).clone();
    super::preview::open_every_slide(&mut shown);
    let class = if phone { "player-preview phone" } else { "player-preview" };
    rsx! {
        div { class: "{class}", "aria-label": tr("Player preview"),
            // In a list of one: a key only replaces a component inside a list.
            for key in [format!("{key}-{phone}")] {
                scormcraft_player_ui::Player { key: "{key}", course: Arc::new(shown.clone()), base: base.clone(), start_at: Some(start_at.clone()) }
            }
        }
    }
}

/// One region's widgets: reorder, remove, add, and its panel options.
#[component]
fn RegionEditor(name: RegionName, title: &'static str, layout: PlayerLayout, message: Signal<Option<String>>) -> Element {
    let doc = use_context::<Doc>();
    let resolved = layout.resolve();
    let region = resolved.region(name).clone();
    let side = matches!(name, RegionName::Left | RegionName::Right);
    let customised = layout.regions.get(name).is_some_and(|r| r.widgets.is_some());
    let options = addable(&layout);
    let count = region.widgets.len();
    let slug = format!("{name:?}").to_lowercase();

    rsx! {
        div { class: "backstage-card",
            h2 { {tr(title)} }
            if region.widgets.is_empty() {
                p { class: "studio-muted", {tr("Nothing here.")} }
            }
            ol { class: "player-widgets",
                for (i , w) in region.widgets.iter().cloned().enumerate() {
                    li { key: "{i}-{w.name()}",
                        span { class: "player-widget-name", "{widget_label(&w)}" }
                        span { class: "player-widget-actions",
                            button {
                                r#type: "button",
                                "aria-label": trf!("Move {name} earlier", name = widget_label(&w)),
                                disabled: i == 0,
                                onclick: move |_| update(doc, message, |l| edit_list(l, name, |list| { move_item(list, i, -1); })),
                                "↑"
                            }
                            button {
                                r#type: "button",
                                "aria-label": trf!("Move {name} later", name = widget_label(&w)),
                                disabled: i + 1 == count,
                                onclick: move |_| update(doc, message, |l| edit_list(l, name, |list| { move_item(list, i, 1); })),
                                "↓"
                            }
                            button {
                                r#type: "button",
                                "aria-label": trf!("Remove {name}", name = widget_label(&w)),
                                onclick: move |_| update(doc, message, |l| edit_list(l, name, |list| { list.remove(i); })),
                                "✕"
                            }
                        }
                    }
                }
            }
            div { class: "player-add",
                select {
                    id: "add-{slug}",
                    "aria-label": trf!("Add to {region}", region = tr(title)),
                    disabled: count >= MAX_WIDGETS,
                    onchange: move |e| {
                        let wanted = e.value();
                        if let Some(w) = Widget::catalog().into_iter().find(|w| w.name() == wanted) {
                            update(doc, message, |l| edit_list(l, name, |list| list.push(w)));
                        }
                    },
                    option { value: "", {tr("Add…")} }
                    for w in options {
                        option { key: "{w.name()}", value: "{w.name()}", "{widget_label(&w)}" }
                    }
                }
                if customised {
                    button {
                        r#type: "button",
                        class: "studio-button small ghost",
                        onclick: move |_| update(doc, message, |l| {
                            if let Some(r) = l.regions.get_mut(name).as_mut() {
                                r.widgets = None;
                            }
                        }),
                        {tr("Back to the preset's list")}
                    }
                }
            }
            if side {
                div { class: "player-fields",
                    label { class: "player-check",
                        input {
                            r#type: "checkbox",
                            checked: region.open,
                            onchange: move |e| update(doc, message, |l| region_mut(l, name).open = Some(e.checked())),
                        }
                        {tr("Open when the course starts")}
                    }
                    label { class: "player-check",
                        input {
                            r#type: "checkbox",
                            checked: region.collapsible,
                            onchange: move |e| update(doc, message, |l| region_mut(l, name).collapsible = Some(e.checked())),
                        }
                        {tr("Learner can close it")}
                    }
                    label { class: "player-field",
                        span { {trf!("Width: {n} px", n = region.width)} }
                        input {
                            r#type: "range",
                            min: "200",
                            max: "640",
                            step: "10",
                            value: "{region.width}",
                            "aria-label": trf!("{region} width", region = tr(title)),
                            oninput: move |e| if let Ok(v) = e.value().parse::<f64>() {
                                update(doc, message, |l| region_mut(l, name).width = Some(v));
                            },
                        }
                    }
                }
            }
        }
    }
}

fn region_mut(l: &mut PlayerLayout, name: RegionName) -> &mut scormcraft_core::schema::Region {
    l.regions.get_mut(name).get_or_insert_with(Default::default)
}

/// Edit a region's widget list, starting from the preset's list if the
/// layout has not changed it yet.
fn edit_list(l: &mut PlayerLayout, name: RegionName, f: impl FnOnce(&mut Vec<Widget>)) {
    let mut list = l.resolve().region(name).widgets.clone();
    f(&mut list);
    region_mut(l, name).widgets = Some(list);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_move_within_the_list_only() {
        let mut v = vec![1, 2, 3];
        assert!(move_item(&mut v, 0, 1));
        assert_eq!(v, [2, 1, 3]);
        assert!(!move_item(&mut v, 0, -1));
        assert!(!move_item(&mut v, 2, 1));
        assert!(move_item(&mut v, 2, -1));
        assert_eq!(v, [2, 3, 1]);
        assert!(!move_item(&mut v, 9, -1));
    }

    #[test]
    fn a_placed_panel_cannot_be_added_again() {
        let layout = PlayerLayout::default();
        let names: Vec<_> = addable(&layout).iter().map(Widget::name).collect();
        // The panels preset holds menu, resources, glossary and transcript.
        for placed in ["menu", "resources", "glossary", "transcript"] {
            assert!(!names.contains(&placed), "{placed}");
        }
        assert!(names.contains(&"notes") && names.contains(&"next") && names.contains(&"spacer"));
    }

    #[test]
    fn editing_a_list_starts_from_the_presets_and_stays_valid() {
        let mut l = PlayerLayout::default();
        edit_list(&mut l, RegionName::Top, |list| {
            list.remove(0);
            list.push(Widget::Badge);
        });
        let top = l.resolve().top.widgets;
        assert_eq!(top.first(), Some(&Widget::Logo));
        assert_eq!(top.last(), Some(&Widget::Badge));
        assert!(l.check().is_ok());
        // The other regions still follow the preset.
        assert_eq!(l.resolve().bottom, PlayerPreset::Panels.layout().bottom);
        // Putting a placed panel somewhere else is what validation refuses.
        edit_list(&mut l, RegionName::Right, |list| list.push(Widget::Menu));
        assert!(l.check().is_err());
    }

    #[test]
    fn every_widget_has_a_label() {
        for w in Widget::catalog() {
            assert!(!widget_label(&w).is_empty());
        }
    }
}
