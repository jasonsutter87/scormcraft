//! Player chrome: title bar, progress, Back/Next, and the slide menu.

use dioxus::prelude::*;
use podium_player::Input;

use crate::app::Ctl;

/// The id of the button that opens the slide menu.
const MENU_BUTTON: &str = "podium-menu-button";

/// Put focus back on the menu button, after the menu closes. Without it the
/// focused menu item is removed and keys stop reaching the player.
pub fn focus_menu_button() {
    // Script text is forbidden by the page's security policy; use the DOM.
    let button = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(MENU_BUTTON));
    if let Some(b) = button.and_then(|el| web_sys::wasm_bindgen::JsCast::dyn_into::<web_sys::HtmlElement>(el).ok()) {
        let _ = b.focus();
    }
}

/// Enter and Space belong to the focused button: they activate it, and are
/// not also a key press for the course's triggers.
pub fn activation_stays_here(e: KeyboardEvent) {
    if matches!(e.key(), Key::Enter) || matches!(e.key(), Key::Character(ref c) if c == " ") {
        e.stop_propagation();
    }
}

#[component]
pub fn Chrome(on_menu: EventHandler<()>, menu_open: bool) -> Element {
    let ctl = use_context::<Ctl>();
    let engine = ctl.engine.read();
    let course = engine.course();
    let title = ctl.text(&course.metadata.title);
    let total = course.slides().count().max(1);
    let visited = engine.state().visited.len().min(total);
    let pct = visited as f64 / total as f64 * 100.0;
    let show_menu = course.navigation.show_menu;
    let show_progress = course.navigation.show_progress;
    let slide_name = engine.current_slide().base.name.clone();
    let completed = engine.state().completed;
    let has_captions = engine.has_captions();
    let captions_on = engine.captions_on();
    drop(engine);
    let offer_narration = *ctl.narration.prompt.read();

    rsx! {
        header { class: "podium-bar", onkeydown: activation_stays_here,
            if show_menu {
                button {
                    r#type: "button",
                    id: MENU_BUTTON,
                    class: "podium-icon",
                    "aria-label": "Slide menu",
                    "aria-expanded": "{menu_open}",
                    "aria-controls": "podium-menu",
                    onclick: move |_| on_menu.call(()),
                    "☰"
                }
            }
            div { class: "podium-title",
                strong { "{title}" }
                span { class: "podium-subtitle", "{slide_name}" }
            }
            if completed {
                span { class: "podium-badge", "Complete" }
            }
            if offer_narration {
                button { r#type: "button", class: "podium-button secondary", onclick: move |_| ctl.play_narration(), "Play narration" }
            }
            if has_captions {
                button {
                    r#type: "button",
                    class: "podium-button secondary podium-cc",
                    "aria-label": "Subtitles",
                    "aria-pressed": "{captions_on}",
                    onclick: move |_| ctl.send(Input::SetCaptions { on: !captions_on }),
                    "CC"
                }
            }
            nav { class: "podium-nav", "aria-label": "Slide navigation",
                button { r#type: "button", class: "podium-button secondary", onclick: move |_| ctl.send(Input::Prev), "Back" }
                button { r#type: "button", class: "podium-button", onclick: move |_| ctl.send(Input::Next), "Next" }
            }
        }
        if show_progress {
            div { class: "podium-progress", role: "progressbar", "aria-label": "Course progress", "aria-valuenow": "{pct.round()}", "aria-valuemin": "0", "aria-valuemax": "100",
                div { style: "width:{pct}%;" }
            }
        }
    }
}

#[component]
pub fn Menu(on_pick: EventHandler<()>) -> Element {
    let ctl = use_context::<Ctl>();
    let engine = ctl.engine.read();
    let current = engine.current_slide().id().clone();
    let visited = engine.state().visited.clone();
    let scenes: Vec<_> = engine
        .course()
        .scenes
        .iter()
        .map(|s| (s.name.clone(), s.slides.iter().filter(|sl| sl.base.show_in_menu).map(|sl| (sl.id().clone(), sl.base.name.clone())).collect::<Vec<_>>()))
        .collect();
    drop(engine);

    rsx! {
        aside { id: "podium-menu", class: "podium-menu", "aria-label": "Slides", onkeydown: activation_stays_here,
            for (scene, slides) in scenes {
                h2 { "{scene}" }
                ol {
                    for (id, name) in slides {
                        li { key: "{id}",
                            button {
                                r#type: "button",
                                // Opening the menu puts the learner on the slide they are on.
                                onmounted: {
                                    let is_current = id == current;
                                    move |e| if is_current { spawn(async move { let _ = e.set_focus(true).await; }); }
                                },
                                class: if id == current { "current" } else if visited.contains(&id) { "visited" } else { "" },
                                "aria-current": if id == current { "page" } else { "false" },
                                onclick: {
                                    let id = id.clone();
                                    move |_| {
                                        ctl.send(Input::GoToSlide { slide_id: id.clone() });
                                        on_pick.call(());
                                    }
                                },
                                "{name}"
                            }
                        }
                    }
                }
            }
        }
    }
}
