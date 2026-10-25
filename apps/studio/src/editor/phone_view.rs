//! The phone view: the canvas shows the slide as a phone held upright lays
//! it out (decision 0004), with the player's own reflow rules. Clicking a
//! block selects it for the Format pane; moving and resizing happen in the
//! desktop view, which is where a flow slide's layout is set.

use dioxus::prelude::*;
use podium_core::Id;
use podium_render::components::{Env, Reflow, Stage, View};
use podium_render::css::BaseUrl;
use web_sys::wasm_bindgen::JsCast;

use super::ui::Ui;
use super::Doc;

/// How wide a reflowed page is laid out, in stage pixels; the player's own.
const PHONE_WIDTH: f64 = 480.0;
/// The phone's screen on the canvas at most, in screen pixels: a common
/// phone's shape, upright. Smaller when the canvas is.
const SCREEN: (f64, f64) = (360.0, 740.0);
/// Room the phone's body takes around its screen, and a little to spare.
const CHROME: f64 = 28.0 + 8.0;
/// The smallest screen height drawn, so a cramped window still shows one.
const MIN_SCREEN: f64 = 320.0;
/// The screen's element, for finding the block under a click.
const SCREEN_ID: &str = "phone-screen";

#[component]
pub fn PhoneCanvas() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let tenant = doc.tenant.read().clone();
    use_context_provider(|| Env {
        course: doc.course,
        assets: BaseUrl(crate::api::media_base(&tenant)),
        locale: doc.course.peek().metadata.language.to_string(),
        view: Signal::new(View::default()),
        emit: Callback::new(|_| {}),
        editing: true,
    });
    // Outline the selected blocks; the slide is drawn by the renderer, so
    // they are marked on the page once it is drawn.
    // The canvas's height, to fit the phone in.
    let mut room = use_signal(|| SCREEN.1 + CHROME);
    use_effect(move || {
        let selection = doc.selection.read().clone();
        let _ = doc.course.read();
        mark_selected(&selection);
    });

    let Some(slide) = doc.current_slide() else {
        return rsx! { main { class: "phone-canvas", "No slide selected." } };
    };
    let stage = doc.course.read().stage_size;
    let reflows = podium_render::flow::reflows(&slide);
    let h = (room() - CHROME).clamp(MIN_SCREEN, SCREEN.1);
    let w = h * SCREEN.0 / SCREEN.1;
    let pick = move |e: MouseEvent| {
        let p = e.client_coordinates();
        let id = block_at(p.x, p.y);
        doc.select(id.into_iter().collect());
    };

    rsx! {
        main {
            class: "phone-canvas",
            "aria-label": "Slide on a phone",
            onresize: move |e| {
                if let Ok(size) = e.get_content_box_size() {
                    room.set(size.height);
                }
            },
            div { class: "phone-device",
                if reflows {
                    div { id: SCREEN_ID, class: "phone-screen", style: "width:{w}px;height:{h}px;", onclick: pick,
                        PhonePage { key: "{slide.id()}", slide_id: slide.id().clone(), scale: w / PHONE_WIDTH, min_height: h * PHONE_WIDTH / w }
                    }
                } else {
                    // Not reflowed: the stage keeps its shape, as in the player.
                    div { id: SCREEN_ID, class: "phone-screen letterbox", style: "width:{w}px;height:{h}px;", onclick: pick,
                        div { style: "width:{w}px;height:{w * stage.height as f64 / stage.width as f64}px;overflow:hidden;",
                            div { style: "transform:scale({w / stage.width as f64});transform-origin:0 0;width:{stage.width}px;height:{stage.height}px;",
                                Stage { slide_id: slide.id().clone() }
                            }
                        }
                    }
                }
            }
            div { class: "phone-notes",
                h2 { "Phone, held upright" }
                if reflows {
                    p { "This slide is built from rows and columns, so on a phone it becomes one column you scroll, like a web page." }
                    p { "Click a block to select it and change it in the Format pane. To move or resize blocks, switch back to Desktop." }
                } else {
                    p { "This slide keeps its shape on a phone, so learners see it small, with space above and below." }
                    p { "To have it fill the screen and scroll, build it from rows and columns: Insert a row or column at the top-left corner and put the content in it." }
                }
                button { r#type: "button", class: "studio-button ghost small", onclick: move |_| ui.phone_view.set(false), "Back to Desktop" }
            }
        }
    }
}

/// A reflowed page, `PHONE_WIDTH` wide and at least `min_height` tall,
/// scaled by `scale` to the screen. Keyed by slide, so its [`Reflow`] is
/// provided afresh for each.
#[component]
fn PhonePage(slide_id: Id, scale: f64, min_height: f64) -> Element {
    use_context_provider(|| Reflow { width: PHONE_WIDTH, min_height });
    // The page's height before scaling, which grows with the slide.
    let mut page = use_signal(|| min_height);
    rsx! {
        div { style: "width:{PHONE_WIDTH * scale}px;height:{page() * scale}px;",
            div {
                style: "position:relative;transform:scale({scale});transform-origin:0 0;width:{PHONE_WIDTH}px;",
                onresize: move |e| {
                    if let Ok(size) = e.get_border_box_size() {
                        page.set(size.height.max(min_height));
                    }
                },
                Stage { slide_id }
            }
        }
    }
}

/// The innermost block on the phone's screen under a point, in client px.
/// The editing stage is inert, so the browser's own hit test passes through
/// it; this checks each block's box instead.
fn block_at(x: f64, y: f64) -> Option<Id> {
    let doc = web_sys::window()?.document()?;
    let list = doc.query_selector_all(&format!("#{SCREEN_ID} [data-id]")).ok()?;
    let mut best: Option<(f64, String)> = None;
    for i in 0..list.length() {
        let Some(el) = list.item(i).and_then(|n| JsCast::dyn_into::<web_sys::Element>(n).ok()) else { continue };
        let r = el.get_bounding_client_rect();
        let area = r.width() * r.height();
        if x >= r.left() && x <= r.right() && y >= r.top() && y <= r.bottom() && best.as_ref().is_none_or(|(a, _)| area <= *a) {
            if let Some(id) = el.get_attribute("data-id") {
                best = Some((area, id));
            }
        }
    }
    Id::try_from(best?.1).ok()
}

/// Mark the selected blocks on the phone's screen, and only those.
fn mark_selected(selection: &[Id]) {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    let Ok(list) = doc.query_selector_all(&format!("#{SCREEN_ID} [data-id]")) else { return };
    for i in 0..list.length() {
        let Some(el) = list.item(i).and_then(|n| JsCast::dyn_into::<web_sys::Element>(n).ok()) else { continue };
        let on = el.get_attribute("data-id").is_some_and(|id| selection.iter().any(|s| s.as_str() == id));
        let _ = el.class_list().toggle_with_force("phone-picked", on);
    }
}
