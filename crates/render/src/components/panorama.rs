//! A 360° picture or video to look around in.
//!
//! The picture itself is there too, flat, under the view: it carries the text
//! alternative, and it is what shows where the view can't be painted. A
//! video keeps its own controls, below the view.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

use dioxus::prelude::*;
use scormcraft_core::schema::{Block, Panorama, PanoramaPin};
use scormcraft_core::Id;

use super::{reflowing, BlockEvent, Env};
use crate::panorama::{caption, cross_origin, hold_pointer, paint, Look};

/// What a video's own controls take of its height, in px.
pub const CONTROLS: u32 = 56;
/// How far a press of an arrow turns, as a part of what is in view.
const TURN: f64 = 0.2;
const CLOSER: f64 = 0.8;
/// How far the pointer goes before it is a drag and not a click, in px.
const SLIP: f64 = 4.0;

/// The names of the view's buttons, provided by the player in the learner's
/// language.
#[derive(Clone, PartialEq)]
pub struct PanoramaWords {
    pub group: String,
    pub left: String,
    pub right: String,
    pub up: String,
    pub down: String,
    pub closer: String,
    pub wider: String,
    pub start: String,
}

impl Default for PanoramaWords {
    fn default() -> Self {
        Self {
            group: "360° view".into(),
            left: "Look left".into(),
            right: "Look right".into(),
            up: "Look up".into(),
            down: "Look down".into(),
            closer: "Closer".into(),
            wider: "Wider".into(),
            start: "Back to the start".into(),
        }
    }
}

/// Where the blocks pinned to the stage's 360° pictures are now.
#[derive(Clone, Copy)]
pub(super) struct Pins {
    /// How far each is from its place on the slide, or `None` while it is out of view.
    pub at: Signal<BTreeMap<Id, Option<(f64, f64)>>>,
    /// A block out of view that got the focus: look at it.
    pub wanted: Signal<Option<Id>>,
}

/// How a block pinned to a picture is drawn now, as CSS.
pub(super) fn pinned_css(at: Option<(f64, f64)>) -> String {
    match at {
        Some((x, y)) => format!("translate:{x:.1}px {y:.1}px;"),
        // Still in the focus order: getting the focus turns the view to it.
        None => "opacity:0;pointer-events:none;".into(),
    }
}

/// What is looked at.
#[derive(Clone, PartialEq)]
pub enum Source {
    Picture { url: String },
    Video { url: String, autoplay: bool, tracks: Vec<(String, String)> },
}

/// A block's 360° view, which moves the blocks pinned in it.
#[component]
pub(super) fn BlockPanorama(block: Block, panorama: Panorama, source: Source, alt: String, filter: String) -> Element {
    let env = use_context::<Env>();
    let start = Look::from(&panorama);
    let mut look = use_signal(|| start);
    // The canvas shows where the learner starts, whatever that was before.
    use_effect(use_reactive!(|start| look.set(start)));
    let pins = try_consume_context::<Pins>().filter(|_| !env.editing && !reflowing());
    let here = block.id().clone();
    let base = (block.base.position.x, block.base.position.y, block.base.size.width, block.base.size.height);
    let video = matches!(source, Source::Video { .. });
    let list = panorama.pins.clone();
    // The middle of each pinned block where the slide has it.
    let (emit, courses) = (env.emit, env.course);
    let middles = use_memo(use_reactive!(|list| {
        let course = courses.read();
        let slide = course.slides().find(|s| s.all_blocks().iter().any(|b| b.id() == &here));
        let of = |pin: &PanoramaPin| {
            let b = slide?.all_blocks().into_iter().find(|b| b.id() == &pin.block_id)?;
            Some((pin.clone(), (b.base.position.x + b.base.size.width / 2.0, b.base.position.y + b.base.size.height / 2.0)))
        };
        list.iter().filter_map(of).collect::<Vec<_>>()
    }));
    use_effect(use_reactive!(|base| {
        let Some(mut pins) = pins else { return };
        let size = (base.2, base.3 - if video { f64::from(CONTROLS) } else { 0.0 });
        let l = look();
        let mut at = pins.at.write();
        for (pin, middle) in middles.read().iter() {
            let to = l.place(pin.yaw, pin.pitch, size);
            at.insert(pin.block_id.clone(), to.map(|(x, y)| (base.0 + x - middle.0, base.1 + y - middle.1)));
        }
    }));
    use_effect(move || {
        let Some(pins) = pins else { return };
        let Some(id) = pins.wanted.read().clone() else { return };
        if let Some((pin, _)) = middles.peek().iter().find(|(p, _)| p.block_id == id) {
            let to = look.peek().toward(pin);
            look.set(to);
        }
    });
    use_drop(move || {
        if let Some(mut pins) = pins {
            let gone: Vec<Id> = middles.peek().iter().map(|(p, _)| p.block_id.clone()).collect();
            pins.at.write().retain(|id, _| !gone.contains(id));
        }
    });
    let id = block.id().clone();
    rsx! {
        PanoramaView { source, alt, start, look, still: env.editing, filter, on_ended: move |_| emit.call(BlockEvent::MediaEnded(id.clone())) }
    }
}

/// The view, its buttons and keys. `look` is where it looks, which it changes.
#[component]
pub fn PanoramaView(
    source: Source,
    alt: String,
    start: Look,
    look: Signal<Look>,
    /// Only a picture of the view: nothing to turn.
    #[props(default)]
    still: bool,
    #[props(default)]
    filter: String,
    #[props(default)]
    on_ended: EventHandler<()>,
) -> Element {
    // More than one page can show the same block: the canvas, the slide list.
    let uid = use_hook(|| {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        format!("scormcraft-360-{}", NEXT.fetch_add(1, Ordering::Relaxed))
    });
    let (canvas, from) = (format!("{uid}-view"), format!("{uid}-source"));
    let words = try_consume_context::<PanoramaWords>().unwrap_or_default();
    let mut look = look;
    // Counts what asks for painting again: the picture came in, the size changed.
    let mut fresh = use_signal(|| 0u32);
    let mut painted = use_signal(|| false);
    let mut said = use_signal(String::new);
    let mut drag = use_signal(|| None::<(f64, f64, Look)>);
    let mut dragged = use_signal(|| false);
    let mut height = use_signal(|| 400.0f64);
    // A server that won't be asked with CORS, such as an LMS with no CORS around a course
    // in a sandbox: asked again without it, the picture is shown flat.
    let mut no_cors = use_signal(|| false);
    let video = matches!(source, Source::Video { .. });

    use_effect({
        let (canvas, from) = (canvas.clone(), from.clone());
        move || {
            let l = look();
            if fresh() == 0 {
                return;
            }
            let (canvas, from) = (canvas.clone(), from.clone());
            spawn(async move {
                let ok = paint(&canvas, &from, l, true).await;
                if ok != *painted.peek() {
                    painted.set(ok);
                }
            });
        }
    });
    use_future({
        let (canvas, from) = (canvas.clone(), from.clone());
        move || {
            let (canvas, from) = (canvas.clone(), from.clone());
            async move {
                if !video || still {
                    return;
                }
                let mut n = 0u32;
                loop {
                    scormcraft_platform::sleep(33).await;
                    if *painted.peek() {
                        let l = *look.peek();
                        // Also a video that waits to be played, for its first second here: a
                        // browser can call it ready before its first frame can be read, and that
                        // paints black.
                        paint(&canvas, &from, l, n < 30).await;
                        n += 1;
                        if n.is_multiple_of(6) {
                            let now = caption(&from).await;
                            if now != *said.peek() {
                                said.set(now);
                            }
                        }
                    }
                }
            }
        }
    });

    let step = move || look.peek().zoom * TURN;
    let mut turn = move |right: f64, up: f64| {
        let to = look.peek().turned(right * step(), up * step());
        look.set(to);
    };
    let mut zoom = move |by: f64| {
        let to = look.peek().zoomed(by);
        look.set(to);
    };
    let below = if video { CONTROLS } else { 0 };
    let touch = if reflowing() { "pan-y" } else { "none" };
    let shown = if painted() { "visible" } else { "hidden" };
    let buttons = [("left", "←", &words.left), ("right", "→", &words.right), ("up", "↑", &words.up), ("down", "↓", &words.down), ("closer", "+", &words.closer), ("wider", "−", &words.wider), ("start", "⟲", &words.start)];
    let capture = canvas.clone();
    rsx! {
        div {
            class: "scormcraft-panorama",
            role: "group",
            "aria-label": "{words.group}",
            style: "position:relative;width:100%;height:100%;overflow:hidden;filter:{filter};",
            onkeydown: move |e: KeyboardEvent| {
                // The video has these keys for itself.
                if still || video {
                    if video { e.stop_propagation(); }
                    return;
                }
                match e.key() {
                    Key::ArrowLeft => turn(-1.0, 0.0),
                    Key::ArrowRight => turn(1.0, 0.0),
                    Key::ArrowUp => turn(0.0, 1.0),
                    Key::ArrowDown => turn(0.0, -1.0),
                    Key::Character(c) if c == "+" || c == "=" => zoom(CLOSER),
                    Key::Character(c) if c == "-" => zoom(1.0 / CLOSER),
                    Key::Home => look.set(start),
                    _ => return,
                }
                // Not the player's: the arrows change slides there.
                e.prevent_default();
                e.stop_propagation();
            },
            // A drag that ends on the picture isn't a click on it.
            onclick: move |e| if dragged() { dragged.set(false); e.stop_propagation(); },
            match source {
                Source::Picture { url } => {
                    let asks = cross_origin(&url).filter(|_| !no_cors());
                    rsx! {
                        // Keyed, so that asking again makes a new element.
                        for k in [no_cors()] {
                            img { key: "{k}", id: "{from}", crossorigin: asks, src: "{url}", alt: "{alt}", draggable: "false", onload: move |_| fresh += 1,
                                onerror: move |_| if asks.is_some() { no_cors.set(true) },
                                style: "position:absolute;inset:0;width:100%;height:100%;object-fit:cover;display:block;" }
                        }
                    }
                }
                Source::Video { url, autoplay, tracks } => {
                    let asks = cross_origin(&url).filter(|_| !no_cors());
                    rsx! {
                    for k in [no_cors()] {
                    video { key: "{k}", id: "{from}", crossorigin: asks, src: "{url}", controls: true, autoplay: autoplay && !still, playsinline: true,
                        "aria-label": "{alt}",
                        onloadeddata: move |_| fresh += 1, onseeked: move |_| fresh += 1, onended: move |_| on_ended.call(()),
                        onerror: move |_| if asks.is_some() { no_cors.set(true) },
                        style: "position:absolute;inset:0;width:100%;height:100%;background:#000;",
                        for (lang , track) in tracks.clone() {
                            track { key: "{lang}", kind: "captions", srclang: "{lang}", src: "{track}" }
                        }
                    }
                    }
                    }
                }
            }
            canvas {
                id: "{canvas}",
                "aria-hidden": "true",
                style: "position:absolute;left:0;top:0;width:100%;height:calc(100% - {below}px);visibility:{shown};touch-action:{touch};cursor:grab;",
                onresize: move |e| {
                    if let Ok(s) = e.get_border_box_size() { height.set(s.height.max(1.0)); }
                    if *painted.peek() { fresh += 1; }
                },
                onpointerdown: move |e: PointerEvent| {
                    if still { return; }
                    let p = e.client_coordinates();
                    dragged.set(false);
                    drag.set(Some((p.x, p.y, *look.peek())));
                    hold_pointer(&capture, e.data().pointer_id());
                },
                onpointermove: move |e: PointerEvent| {
                    let Some((x, y, l)) = *drag.peek() else { return };
                    let p = e.client_coordinates();
                    let (dx, dy) = (p.x - x, p.y - y);
                    if dx.hypot(dy) > SLIP && !*dragged.peek() { dragged.set(true); }
                    // What was taken hold of stays under the pointer, about.
                    let k = l.zoom / *height.peek();
                    look.set(l.turned(-dx * k, dy * k));
                },
                onpointerup: move |_| drag.set(None),
                onpointercancel: move |_| drag.set(None),
                onwheel: move |e: WheelEvent| {
                    if still { return; }
                    e.prevent_default();
                    e.stop_propagation();
                    zoom((e.delta().strip_units().y * 0.002).clamp(-0.3, 0.3).exp());
                },
            }
            if !said.read().is_empty() {
                p { style: "position:absolute;left:10%;right:10%;bottom:{below + 48}px;margin:0;text-align:center;pointer-events:none;white-space:pre-line;",
                    span { style: "background:rgba(0,0,0,.8);color:#fff;padding:4px 8px;font-size:18px;line-height:1.5;", "{said}" }
                }
            }
            if painted() && !still {
                div { style: "position:absolute;right:8px;bottom:{below + 8}px;display:flex;gap:2px;padding:4px;border-radius:8px;background:rgba(16,24,40,.85);",
                    for (what , sign , name) in buttons {
                        button {
                            key: "{what}",
                            r#type: "button",
                            "aria-label": "{name}",
                            title: "{name}",
                            style: "width:32px;height:32px;padding:0;border:0;border-radius:6px;background:transparent;color:#fff;font:600 18px/1 sans-serif;cursor:pointer;",
                            onclick: move |e| {
                                e.stop_propagation();
                                match what {
                                    "left" => turn(-1.0, 0.0),
                                    "right" => turn(1.0, 0.0),
                                    "up" => turn(0.0, 1.0),
                                    "down" => turn(0.0, -1.0),
                                    "closer" => zoom(CLOSER),
                                    "wider" => zoom(1.0 / CLOSER),
                                    _ => look.set(start),
                                }
                            },
                            "{sign}"
                        }
                    }
                }
            }
        }
    }
}
