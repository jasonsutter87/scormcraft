//! The panels: Menu, Resources, Glossary, Transcript and Notes. In a side
//! region they are tabs; opened from a button elsewhere they are a dialog.

use crate::i18n::tr;
use dioxus::prelude::*;
use scormcraft_core::schema::{NavigationMode, RegionName, ResourceType, Widget};
use scormcraft_core::Id;
use scormcraft_player::Input;
use scormcraft_render::css::{Assets, BaseUrl};

use crate::app::Ctl;
use crate::chrome::{activation_stays_here, format_clock, WidgetView};
use crate::dialog::Dialog;
use crate::focus;
use crate::icons::{self, Icon};
use crate::shell::{Panel, Shell};

/// Whether a panel has anything to show on this slide. Menu and Transcript
/// follow the course and the slide; the rest need content.
pub fn is_available(ctl: &Ctl, panel: Panel) -> bool {
    let engine = ctl.engine.read();
    let course = engine.course();
    match panel {
        Panel::Menu => course.navigation.show_menu,
        Panel::Resources => course.player.as_ref().is_some_and(|p| !p.resources.is_empty()),
        Panel::Glossary => course.player.as_ref().is_some_and(|p| !p.glossary.is_empty()),
        Panel::Transcript => !engine.captions(&ctl.locale_key()).is_empty(),
        Panel::Notes => engine.current_slide().base.notes.as_deref().is_some_and(|n| !n.trim().is_empty()),
    }
}

/// The panels among `widgets` that have something to show, in order.
pub fn available(ctl: &Ctl, widgets: &[Widget]) -> Vec<Panel> {
    let mut out: Vec<Panel> = Vec::new();
    for p in widgets.iter().filter_map(Panel::of) {
        if !out.contains(&p) && is_available(ctl, p) {
            out.push(p);
        }
    }
    out
}

/// What a side region shows: its panels as tabs under any other widgets.
/// On a phone it has a header with a close button.
#[component]
pub fn SideContent(region: RegionName, phone: bool) -> Element {
    let ctl = use_context::<Ctl>();
    let shell = use_context::<Shell>();
    let layout = shell.layout();
    let widgets = layout.region(region).widgets.clone();
    let panels = available(&ctl, &widgets);
    let Some(current) = shell.tab(region, &panels) else { return rsx! {} };
    let title = ctl.text(&ctl.engine.read().course().metadata.title);
    let others: Vec<Widget> = widgets.into_iter().filter(|w| Panel::of(w).is_none()).collect();
    rsx! {
        if phone {
            div { class: "scormcraft-side-head",
                strong { "{title}" }
                button { r#type: "button", class: "scormcraft-icon", "aria-label": tr("Close panel"), onclick: move |_| shell.set_open(region, false),
                    Icon { path: icons::CLOSE }
                }
            }
        }
        if !others.is_empty() {
            div { class: "scormcraft-side-widgets",
                for (i , w) in others.into_iter().enumerate() {
                    WidgetView { key: "{i}", widget: w, region }
                }
            }
        }
        if panels.len() > 1 {
            div { class: "scormcraft-tabs", style: "grid-template-columns:repeat({panels.len()}, minmax(0, 1fr));",
                for p in panels.iter().copied() {
                    button {
                        key: "{p.slug()}",
                        r#type: "button",
                        class: "scormcraft-tab",
                        "aria-pressed": "{p == current}",
                        onclick: move |_| shell.set_tab(region, p),
                        Icon { path: p.icon(), size: 18 }
                        "{p.label()}"
                    }
                }
            }
        }
        div { class: "scormcraft-side-body",
            PanelBody { panel: current }
        }
    }
}

/// A side region beside the slide (a wide screen).
#[component]
pub fn SidePanel(region: RegionName) -> Element {
    let ctl = use_context::<Ctl>();
    let shell = use_context::<Shell>();
    if !shell.is_open(region) {
        return rsx! {};
    }
    let layout = shell.layout();
    let r = layout.region(region);
    let panels = available(&ctl, &r.widgets);
    if panels.is_empty() {
        return rsx! {};
    }
    let collapsible = r.collapsible;
    let side = format!("{region:?}").to_lowercase();
    let label = panels.iter().map(|p| p.label()).collect::<Vec<_>>().join(", ");
    rsx! {
        aside {
            id: "scormcraft-side-{side}",
            class: "scormcraft-side scormcraft-side-{side}",
            "aria-label": "{label}",
            style: "--scormcraft-side-w:{r.width}px;",
            onkeydown: move |e| {
                activation_stays_here(e.clone());
                // Escape puts the panel away and focus back on its button.
                if collapsible && e.key() == Key::Escape {
                    e.stop_propagation();
                    shell.set_open(region, false);
                    focus::focus_id_later(&Shell::toggle_id(region));
                }
            },
            SideContent { region, phone: false }
        }
    }
}

/// A panel opened from a button, over the page.
#[component]
pub fn Popup(panel: Panel) -> Element {
    let mut shell = use_context::<Shell>();
    rsx! {
        div { class: "scormcraft-scrim", onclick: move |_| shell.popup.set(None) }
        Dialog { label: panel.label(), class: "scormcraft-popup", on_close: move |_| shell.popup.set(None),
            div { class: "scormcraft-side-head",
                strong { "{panel.label()}" }
                button { r#type: "button", class: "scormcraft-icon", "aria-label": trf!("Close {panel}", panel = panel.label()), onclick: move |_| shell.popup.set(None),
                    Icon { path: icons::CLOSE }
                }
            }
            div { class: "scormcraft-side-body",
                PanelBody { panel }
            }
        }
    }
}

#[component]
pub fn PanelBody(panel: Panel) -> Element {
    match panel {
        Panel::Menu => rsx! { MenuBody {} },
        Panel::Resources => rsx! { ResourcesBody {} },
        Panel::Glossary => rsx! { GlossaryBody {} },
        Panel::Transcript => rsx! { TranscriptBody {} },
        Panel::Notes => rsx! { NotesBody {} },
    }
}

/// Where a slide stands in the outline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Done,
    Current,
    Todo,
    Locked,
}

/// A slide's status: visited slides are done, and one the learner can't
/// jump to yet is locked (free navigation locks nothing).
fn status(visited: bool, current: bool, reachable: bool, mode: NavigationMode) -> Status {
    if current {
        Status::Current
    } else if visited {
        Status::Done
    } else if reachable || mode == NavigationMode::Free {
        Status::Todo
    } else {
        Status::Locked
    }
}

#[component]
fn MenuBody() -> Element {
    let ctl = use_context::<Ctl>();
    let mut shell = use_context::<Shell>();
    let engine = ctl.engine.read();
    let current = engine.current_slide().id().clone();
    let visited = engine.state().visited.clone();
    let mode = engine.course().navigation.mode;
    let scenes: Vec<_> = engine
        .course()
        .scenes
        .iter()
        .map(|s| {
            let slides = s
                .slides
                .iter()
                .filter(|sl| sl.base.show_in_menu)
                .map(|sl| {
                    let id = sl.id().clone();
                    let st = status(visited.contains(&id), id == current, engine.can_go_to(&id), mode);
                    (id, sl.base.name.clone(), st)
                })
                .collect::<Vec<_>>();
            (s.name.clone(), slides)
        })
        .collect();
    drop(engine);
    // A phone's drawer closes once the learner has chosen.
    let phone = *shell.phone.read();

    rsx! {
        nav { class: "scormcraft-outline", "aria-label": tr("Course outline"),
            for (scene , slides) in scenes {
                if !slides.is_empty() {
                    div { class: "scormcraft-outline-scene",
                        h2 { "{scene}" }
                        for (id , name , st) in slides {
                            button {
                                key: "{id}",
                                r#type: "button",
                                class: match st {
                                    Status::Current => "scormcraft-outline-item current",
                                    Status::Done => "scormcraft-outline-item done",
                                    Status::Todo => "scormcraft-outline-item",
                                    Status::Locked => "scormcraft-outline-item locked",
                                },
                                "aria-current": if st == Status::Current { "page" } else { "false" },
                                "aria-disabled": if st == Status::Locked { "true" } else { "false" },
                                // Opening the panel puts the learner on the slide they are on.
                                onmounted: {
                                    let is_current = st == Status::Current;
                                    move |e| {
                                        if is_current && *shell.focus_current.peek() {
                                            shell.focus_current.set(false);
                                            spawn(async move {
                                                let _ = e.set_focus(true).await;
                                            });
                                        }
                                    }
                                },
                                onclick: {
                                    let id = id.clone();
                                    move |_| {
                                        ctl.send(Input::GoToSlide { slide_id: id.clone() });
                                        if phone {
                                            shell.drawer.set(None);
                                        }
                                    }
                                },
                                span { class: "scormcraft-outline-icon", "aria-hidden": "true",
                                    match st {
                                        Status::Done => rsx! {
                                            svg { width: "20", height: "20", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.4", stroke_linecap: "round", stroke_linejoin: "round",
                                                circle { cx: "12", cy: "12", r: "9" }
                                                path { d: "M8 12.5l2.7 2.7L16 9.5" }
                                            }
                                        },
                                        Status::Current => rsx! {
                                            svg { width: "20", height: "20", view_box: "0 0 24 24",
                                                circle { cx: "12", cy: "12", r: "9", fill: "none", stroke: "currentColor", stroke_width: "2.4" }
                                                circle { cx: "12", cy: "12", r: "4", fill: "currentColor" }
                                            }
                                        },
                                        Status::Todo => rsx! {
                                            svg { width: "20", height: "20", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2",
                                                circle { cx: "12", cy: "12", r: "9" }
                                            }
                                        },
                                        Status::Locked => rsx! {
                                            svg { width: "18", height: "18", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2", stroke_linecap: "round",
                                                rect { x: "5", y: "11", width: "14", height: "9", rx: "2" }
                                                path { d: "M8 11V8a4 4 0 0 1 8 0v3" }
                                            }
                                        },
                                    }
                                }
                                span { class: "scormcraft-outline-name", "{name}" }
                                match st {
                                    Status::Current => rsx! { span { class: "scormcraft-outline-note", {tr("Now")} } },
                                    Status::Locked => rsx! { span { class: "scormcraft-outline-note", {tr("Locked")} } },
                                    _ => rsx! {},
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn ResourcesBody() -> Element {
    let ctl = use_context::<Ctl>();
    let engine = ctl.engine.read();
    let items: Vec<_> = engine.course().player.as_ref().map(|p| p.resources.clone()).unwrap_or_default();
    drop(engine);
    let base = BaseUrl(ctl.base.read().clone());
    rsx! {
        ul { class: "scormcraft-resources",
            for r in items {
                li { key: "{r.id}",
                    {
                        let href = r.url.as_ref().map(|u| base.url(u));
                        let kind = match r.kind {
                            ResourceType::Link => tr("Link"),
                            ResourceType::File => tr("File"),
                            ResourceType::Video => tr("Video"),
                        };
                        let icon = if r.kind == ResourceType::Link { icons::LINK } else { icons::DOWNLOAD };
                        rsx! {
                            a { class: "scormcraft-resource", href, target: "_blank", rel: "noopener noreferrer",
                                span { class: "scormcraft-resource-icon", "aria-hidden": "true", Icon { path: "M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8zM14 3v5h5", size: 18 } }
                                span { class: "scormcraft-resource-text",
                                    strong { "{r.title}" }
                                    small { "{kind}" }
                                }
                                Icon { path: icon, size: 18 }
                                span { class: "scormcraft-sr", " (opens in a new tab)" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn GlossaryBody() -> Element {
    let ctl = use_context::<Ctl>();
    let engine = ctl.engine.read();
    let items: Vec<_> = engine.course().player.as_ref().map(|p| p.glossary.clone()).unwrap_or_default();
    drop(engine);
    rsx! {
        dl { class: "scormcraft-glossary",
            for (i , g) in items.into_iter().enumerate() {
                div { key: "{i}",
                    dt { "{g.term}" }
                    dd { "{g.definition}" }
                }
            }
        }
    }
}

#[component]
fn NotesBody() -> Element {
    let ctl = use_context::<Ctl>();
    let notes = ctl.engine.read().current_slide().base.notes.clone().unwrap_or_default();
    rsx! {
        div { class: "scormcraft-notes", "{notes}" }
    }
}

/// The index of the line showing at `ms`: the last one that has started.
/// Before the first line starts, none.
pub fn current_line(starts: &[f64], ms: f64) -> Option<usize> {
    starts.iter().rposition(|s| *s <= ms)
}

/// The id of the line that is current, which the panel scrolls to.
const CURRENT_LINE: &str = "scormcraft-line-current";

#[component]
fn TranscriptBody() -> Element {
    let ctl = use_context::<Ctl>();
    let locale = ctl.locale_key();
    let engine = ctl.engine.read();
    let cues: Vec<(Id, f64, String)> = engine.captions(&locale).iter().map(|c| (c.id.clone(), c.start, c.text.clone())).collect();
    let now = engine.state().slide_ms;
    drop(engine);
    let starts: Vec<f64> = cues.iter().map(|c| c.1).collect();
    let current = current_line(&starts, now);
    // Keep the line being spoken in view.
    use_effect(use_reactive!(|current| {
        if current.is_some() {
            focus::scroll_into_view(CURRENT_LINE);
        }
    }));
    rsx! {
        div { class: "scormcraft-transcript",
            span { class: "scormcraft-heading-small", {tr("This slide")} }
            for (i , (id , start , text)) in cues.into_iter().enumerate() {
                button {
                    key: "{id}",
                    r#type: "button",
                    id: if current == Some(i) { CURRENT_LINE } else { "" },
                    class: if current == Some(i) { "scormcraft-line current" } else { "scormcraft-line" },
                    "aria-current": if current == Some(i) { "true" } else { "false" },
                    onclick: move |_| {
                        ctl.send(Input::Seek { ms: start });
                        if !ctl.engine.read().narration_running() {
                            ctl.send(Input::Resume);
                        }
                    },
                    span { class: "scormcraft-line-time", "{format_clock(start)}" }
                    span { class: "scormcraft-line-text", "{text}" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_current_line_is_the_last_one_started() {
        let starts = [0.0, 1000.0, 2500.0];
        assert_eq!(current_line(&starts, 0.0), Some(0));
        assert_eq!(current_line(&starts, 999.0), Some(0));
        assert_eq!(current_line(&starts, 1000.0), Some(1));
        assert_eq!(current_line(&starts, 9999.0), Some(2));
        assert_eq!(current_line(&[500.0], 100.0), None);
        assert_eq!(current_line(&[], 100.0), None);
    }

    #[test]
    fn outline_status_follows_visits_and_reach() {
        use NavigationMode::*;
        assert_eq!(status(true, true, true, Linear), Status::Current);
        assert_eq!(status(true, false, true, Linear), Status::Done);
        assert_eq!(status(false, false, true, Linear), Status::Todo);
        assert_eq!(status(false, false, false, Linear), Status::Locked);
        assert_eq!(status(false, false, false, Locked), Status::Locked);
        // Free navigation locks nothing, even a scene the engine would refuse.
        assert_eq!(status(false, false, false, Free), Status::Todo);
    }
}
