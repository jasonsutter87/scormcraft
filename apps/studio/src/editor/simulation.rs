//! Software simulations (Insert > Quiz, or More > Software simulation…): a
//! picture of a program for each step, with where to click. The pictures are
//! recorded here in the Mac app, or chosen as files. Before anything is saved
//! in the course the author puts the steps right, writes what to do, and
//! covers what is private.

use std::rc::Rc;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use dioxus::prelude::*;
use scormcraft_core::schema::{SkinRect, Slide, StageSize};
use scormcraft_core::{Id, LocaleKey, MediaSrc};
use scormcraft_edit::Op;
use scormcraft_simulation::{self as simulation, Area, Mode, Step, Words, MAX_STEPS};

use super::actions::after_current;
use super::canvas::frame::Handle;
use super::dialog::{keep_key, Dialog};
use super::skin_editor::{dragged, BIG_STEP, STEP};
use super::ui::Ui;
use super::Doc;
use crate::api;
use crate::i18n::tr;
use crate::trf;

/// A picture's bytes, the click on it, and what to do.
type Taken = (Vec<u8>, Option<Area>, String);

/// Most places covered on one picture.
const MAX_COVERS: usize = 20;
const THUMB: u32 = 180;

/// A step that isn't in the course yet.
#[derive(Clone, PartialEq)]
struct Draft {
    key: u32,
    bytes: Rc<Vec<u8>>,
    url: Rc<str>,
    thumb: Rc<str>,
    size: (u32, u32),
    /// In the picture's px, as `covers` are.
    click: Option<SkinRect>,
    text: String,
    covers: Vec<SkinRect>,
}

fn data_url(bytes: &[u8]) -> Rc<str> {
    format!("data:{};base64,{}", mime(bytes), STANDARD.encode(bytes)).into()
}

fn mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0xff, 0xd8]) { "image/jpeg" } else { "image/png" }
}

fn to_px(a: Area, (w, h): (u32, u32)) -> SkinRect {
    let (w, h) = (f64::from(w), f64::from(h));
    SkinRect { x: (a.x * w).round(), y: (a.y * h).round(), width: (a.width * w).round().max(1.0), height: (a.height * h).round().max(1.0) }
}

fn to_area(r: SkinRect, (w, h): (u32, u32)) -> Area {
    let (w, h) = (f64::from(w), f64::from(h));
    Area { x: r.x / w, y: r.y / h, width: r.width / w, height: r.height / h }
}

impl Draft {
    /// `None` when the bytes aren't a PNG or JPEG picture.
    fn new(key: u32, bytes: Vec<u8>, click: Option<Area>, text: String) -> Option<Self> {
        let size = simulation::size_of(&bytes)?;
        let thumb = data_url(&simulation::thumbnail(&bytes, THUMB).ok()?);
        Some(Self { key, url: data_url(&bytes), thumb, bytes: Rc::new(bytes), size, click: click.map(|a| to_px(a, size)), text, covers: vec![] })
    }

    /// Another picture for the same step. The click keeps its place on it.
    fn retake(&mut self, bytes: Vec<u8>) -> bool {
        let Some(new) = Self::new(self.key, bytes, self.click.map(|r| to_area(r, self.size)), self.text.clone()) else { return false };
        *self = new;
        true
    }

    fn middle(&self) -> SkinRect {
        to_px(Area { x: 0.4, y: 0.45, width: 0.2, height: 0.1 }, self.size)
    }
}

/// Something on the picture that can be moved.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Click,
    Cover(usize),
}

impl Part {
    fn rect_mut(self, d: &mut Draft) -> Option<&mut SkinRect> {
        match self {
            Part::Click => d.click.as_mut(),
            Part::Cover(i) => d.covers.get_mut(i),
        }
    }

    fn rect(self, d: &Draft) -> Option<SkinRect> {
        match self {
            Part::Click => d.click,
            Part::Cover(i) => d.covers.get(i).copied(),
        }
    }

    fn label(self) -> String {
        match self {
            Part::Click => tr("Click here").to_owned(),
            Part::Cover(i) => trf!("Covered {n}", n = i + 1),
        }
    }
}

/// The slides of `steps` for each of `modes`, as one step to undo, and the first one's id.
fn insert_op(steps: &[Step], modes: &[Mode], stage: StageSize, locale: &LocaleKey, scene: &Id, index: usize) -> Result<(Op, Id), String> {
    let mut slides: Vec<Slide> = Vec::new();
    for mode in modes {
        let step = match mode {
            Mode::Demo => tr("Demo, step"),
            Mode::Try => tr("Try it, step"),
            Mode::Test => tr("Test, step"),
        };
        let words = Words { step: step.into(), here: tr("Click here").into(), elsewhere: tr("Somewhere else in the program").into(), hint: tr("Not there. Click the marked place.").into() };
        slides.extend(simulation::slides(steps, *mode, stage, locale, &words)?);
    }
    let first = slides.first().map(|s| s.id().clone()).ok_or("nothing to add")?;
    let ops = slides.into_iter().enumerate().map(|(i, slide)| Op::InsertSlide { scene: scene.clone(), index: index + i, slide }).collect();
    Ok((Op::Batch { ops }, first))
}

#[component]
pub fn SimulationDialog() -> Element {
    let mut doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let mut steps = use_signal(Vec::<Draft>::new);
    let mut at = use_signal(|| 0usize);
    let mut part = use_signal(|| Part::Click);
    let mut modes = use_signal(|| vec![Mode::Try]);
    let mut keys = use_signal(|| 0u32);
    let mut busy = use_signal(|| None::<String>);
    let mut problem = use_signal(|| None::<String>);
    let mut leaving = use_signal(|| false);

    let count = steps.read().len();
    let i = at().min(count.saturating_sub(1));

    let mut close = move || {
        // Pictures that took work aren't lost to a slip of the finger.
        if steps.peek().is_empty() || leaving() {
            ui.simulation.set(false);
        } else if busy.peek().is_none() {
            leaving.set(true);
        }
    };

    // Pictures with their clicks, put after the ones there are.
    let take = move |new: Vec<Taken>| {
        spawn(async move {
            let all = new.len();
            for (n, (bytes, click, text)) in new.into_iter().enumerate() {
                if steps.peek().len() >= MAX_STEPS {
                    problem.set(Some(trf!("A simulation has at most {most} steps.", most = MAX_STEPS)));
                    break;
                }
                busy.set(Some(trf!("Reading picture {n} of {all}…", n = n + 1, all = all)));
                // Lets the page show that.
                scormcraft_platform::sleep(1).await;
                let key = keys();
                keys.set(key + 1);
                match Draft::new(key, bytes, click, text) {
                    Some(d) => steps.write().push(d),
                    None => problem.set(Some(tr("A picture couldn't be read. Use PNG or JPEG.").into())),
                }
            }
            busy.set(None);
        });
    };
    let pick = move |e: FormEvent| async move {
        problem.set(None);
        let mut files = e.files();
        // Screenshots are named by the time they were taken.
        files.sort_by_key(|f| f.name());
        let mut new = Vec::new();
        for f in files {
            match f.read_bytes().await {
                Ok(b) => new.push((b.to_vec(), None, String::new())),
                Err(e) => problem.set(Some(e.to_string())),
            }
        }
        take(new);
    };

    let add = move |_| {
        spawn(async move {
            problem.set(None);
            let (tenant, drafts) = (doc.tenant.peek().clone(), steps.peek().clone());
            let all = drafts.len();
            let mut ready = Vec::new();
            for (n, d) in drafts.into_iter().enumerate() {
                busy.set(Some(trf!("Saving picture {n} of {all}…", n = n + 1, all = all)));
                scormcraft_platform::sleep(1).await;
                let covers: Vec<Area> = d.covers.iter().map(|r| to_area(*r, d.size)).collect();
                let bytes = if covers.is_empty() { Ok(d.bytes.to_vec()) } else { simulation::cover(&d.bytes, &covers) };
                let saved = match bytes {
                    Ok(b) => {
                        let kind = mime(&b);
                        let name = format!("step-{}.{}", n + 1, if kind == "image/jpeg" { "jpg" } else { "png" });
                        api::upload_asset(&tenant, &name, kind, b).await.map_err(|e| e.describe())
                    }
                    Err(e) => Err(e),
                };
                match saved.and_then(|a| MediaSrc::try_from(a.path.to_string()).map_err(|e| e.to_string())) {
                    Ok(picture) => ready.push(Step { picture, size: d.size, click: d.click.map(|r| to_area(r, d.size)), text: d.text }),
                    Err(e) => {
                        problem.set(Some(trf!("A picture couldn't be saved: {error}", error = e)));
                        busy.set(None);
                        return;
                    }
                }
            }
            busy.set(None);
            let (stage, locale) = {
                let c = doc.course.peek();
                (c.stage_size, c.metadata.language.clone())
            };
            let Some((scene, index)) = after_current(doc) else { return };
            match insert_op(&ready, &modes.peek(), stage, &locale, &scene, index) {
                Ok((op, first)) => {
                    // A course that can't take them keeps the dialog, and says why.
                    if doc.edit(op, None) {
                        doc.seal();
                        doc.slide.set(first);
                        doc.select(vec![]);
                        ui.simulation.set(false);
                    } else {
                        problem.set(doc.last_error.peek().clone());
                    }
                }
                Err(e) => problem.set(Some(e)),
            }
        });
    };
    let step = steps.read().get(i).cloned();
    let mut change = move |f: &dyn Fn(&mut Draft)| {
        if let Some(d) = steps.write().get_mut(i) {
            f(d);
        }
    };

    rsx! {
        Dialog { title: tr("Software simulation"), wide: true, on_close: move |_| close(),
            if leaving() {
                div { class: "variable-confirm", role: "alert",
                    span { {trf!("Close without adding these {count} step(s)? They aren't saved.", count = count)} }
                    button { r#type: "button", class: "studio-button small danger", onclick: move |_| ui.simulation.set(false), {tr("Close")} }
                    button { r#type: "button", class: "studio-button small ghost", onclick: move |_| leaving.set(false), {tr("Keep working")} }
                }
            }
            p { class: "studio-muted", {tr("Teach a program with pictures of it: one for each step, and where to click on it. Each step becomes a slide that you can edit like any other.")} }
            div { class: "simulation-from",
                record::RecordButton { on_shots: take, problem, disabled: busy().is_some() }
                label { class: "studio-button ghost studio-file",
                    {tr("Add pictures…")}
                    input { r#type: "file", accept: "image/png,image/jpeg", multiple: true, disabled: busy().is_some(), "aria-label": tr("Add pictures of the program"), onchange: pick }
                }
                span { class: "studio-muted", role: "status", {busy().unwrap_or_default()} }
            }
            if let Some(p) = problem() {
                p { class: "studio-error", role: "alert", "{p}" }
            }
            if let Some(d) = step {
                div { class: "simulation-steps", role: "group", "aria-label": tr("Steps"),
                    for (n , (key , thumb)) in steps.read().iter().map(|d| (d.key, d.thumb.clone())).enumerate() {
                        button {
                            key: "{key}",
                            r#type: "button",
                            "aria-pressed": "{n == i}",
                            "aria-label": trf!("Step {n}", n = n + 1),
                            onclick: move |_| { at.set(n); part.set(Part::Click); },
                            img { src: "{thumb}", alt: "" }
                            span { "{n + 1}" }
                        }
                    }
                }
                div { class: "skin-editor",
                    div { class: "skin-stage-col",
                        Picture { key: "{d.key}", draft: d.clone(), index: i, steps, part }
                        p { class: "studio-muted", {tr("Drag an area to move it, or its corners to resize it. The arrow keys move it by 1 px, with Shift by 10.")} }
                    }
                    div { class: "skin-side",
                        label { class: "studio-field",
                            span { {tr("What to do in this step")} }
                            textarea {
                                rows: "3",
                                value: "{d.text}",
                                placeholder: tr("Open the File menu."),
                                oninput: move |e| { let t: String = e.value().chars().take(600).collect(); change(&|d| d.text = t.clone()) },
                                onkeydown: keep_key,
                            }
                        }
                        label { class: "review-check",
                            input { r#type: "checkbox", checked: d.click.is_some(), onchange: move |e| { let on = e.checked(); part.set(Part::Click); change(&|d| d.click = on.then(|| d.middle())) } }
                            {tr("The learner clicks somewhere to go on")}
                        }
                        div { class: "player-skin-actions",
                            button { r#type: "button", class: "studio-button small ghost", disabled: d.covers.len() >= MAX_COVERS,
                                title: tr("Paints over names, addresses and the like. What was there is not in the course."),
                                onclick: { let n = d.covers.len(); move |_| { change(&|d| { let m = d.middle(); d.covers.push(m); }); part.set(Part::Cover(n)); } },
                                {tr("Cover something private")}
                            }
                            if let Part::Cover(c) = part() {
                                if c < d.covers.len() {
                                    button { r#type: "button", class: "studio-button small ghost",
                                        onclick: move |_| { change(&|d| { d.covers.remove(c); }); part.set(Part::Click); },
                                        {trf!("Uncover {n}", n = c + 1)}
                                    }
                                }
                            }
                        }
                        div { class: "player-skin-actions",
                            button { r#type: "button", class: "studio-button small ghost", disabled: i == 0, onclick: move |_| { steps.write().swap(i, i - 1); at.set(i - 1); }, {tr("Move earlier")} }
                            button { r#type: "button", class: "studio-button small ghost", disabled: i + 1 >= count, onclick: move |_| { steps.write().swap(i, i + 1); at.set(i + 1); }, {tr("Move later")} }
                            label { class: "studio-button small ghost studio-file",
                                {tr("Another picture…")}
                                input { r#type: "file", accept: "image/png,image/jpeg",
                                    onchange: move |e| async move {
                                        let Some(f) = e.files().into_iter().next() else { return };
                                        let ok = match f.read_bytes().await {
                                            Ok(b) => steps.write().get_mut(i).is_some_and(|d| d.retake(b.to_vec())),
                                            Err(_) => false,
                                        };
                                        problem.set((!ok).then(|| tr("A picture couldn't be read. Use PNG or JPEG.").into()));
                                    }
                                }
                            }
                            button { r#type: "button", class: "studio-button small ghost", onclick: move |_| { steps.write().remove(i); part.set(Part::Click); }, {tr("Remove this step")} }
                        }
                    }
                }
                fieldset { class: "question-file-how",
                    legend { {tr("Make of it")} }
                    for (mode , label) in [
                        (Mode::Demo, tr("A demo: the learner watches the pointer do it")),
                        (Mode::Try, tr("A try: the learner does it, and a wrong click shows where")),
                        (Mode::Test, tr("A test: the learner does it, one click for each step, and it counts for the score")),
                    ] {
                        label { key: "{mode.key()}", class: "review-check",
                            input { r#type: "checkbox", checked: modes.read().contains(&mode),
                                onchange: move |e| {
                                    let on = e.checked();
                                    modes.set(Mode::ALL.into_iter().filter(|m| if *m == mode { on } else { modes.peek().contains(m) }).collect());
                                }
                            }
                            {label}
                        }
                    }
                }
            }
            div { class: "dialog-actions",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| close(), {tr("Cancel")} }
                button { r#type: "button", class: "studio-button", disabled: count == 0 || modes.read().is_empty() || busy().is_some(), onclick: add,
                    {trf!("Add {count} slide(s)", count = count * modes.read().len())}
                }
            }
        }
    }
}

/// A drag that is going on.
#[derive(Clone, Copy, PartialEq)]
struct Drag {
    part: Part,
    handle: Option<Handle>,
    start: (f64, f64),
    from: SkinRect,
}

/// The step's picture, with the click and what is covered on it.
#[component]
fn Picture(draft: Draft, index: usize, steps: Signal<Vec<Draft>>, part: Signal<Part>) -> Element {
    let mut scale = use_signal(|| 0.0f64);
    let mut drag = use_signal(|| None::<Drag>);
    let mut steps = steps;
    let mut part = part;
    let size = (f64::from(draft.size.0), f64::from(draft.size.1));
    let k = scale();
    let placed = |r: SkinRect| format!("left:{}px;top:{}px;width:{}px;height:{}px;", r.x * k, r.y * k, r.width * k, r.height * k);
    let mut begin = move |e: PointerEvent, p: Part, handle: Option<Handle>, from: SkinRect| {
        e.stop_propagation();
        part.set(p);
        let at = e.client_coordinates();
        drag.set(Some(Drag { part: p, handle, start: (at.x, at.y), from }));
    };
    let mut put = move |p: Part, to: SkinRect| {
        if steps.peek().get(index).and_then(|d| p.rect(d)).is_some_and(|r| r != to) {
            if let Some(r) = steps.write().get_mut(index).and_then(|d| p.rect_mut(d)) {
                *r = to;
            }
        }
    };
    // What is covered is under the click, which must stay in reach.
    let parts = (0..draft.covers.len()).map(Part::Cover).chain(draft.click.is_some().then_some(Part::Click));
    rsx! {
        div {
            class: "skin-stage",
            style: "aspect-ratio:{size.0}/{size.1};max-width:min(100%, calc(50vh * {size.0 / size.1}));",
            onresize: move |e| if let Ok(s) = e.get_content_box_size() { scale.set(s.width / size.0); },
            onpointermove: move |e| {
                let Some(d) = drag() else { return };
                if e.held_buttons().is_empty() {
                    drag.set(None);
                    return;
                }
                let (at, k) = (e.client_coordinates(), scale());
                if k > 0.0 {
                    put(d.part, dragged(d.from, d.handle, ((at.x - d.start.0) / k, (at.y - d.start.1) / k), size));
                }
            },
            onpointerup: move |_| drag.set(None),
            onpointercancel: move |_| drag.set(None),
            img { src: "{draft.url}", alt: trf!("The picture of step {n}", n = index + 1), draggable: "false" }
            for p in parts {
                if let Some(r) = p.rect(&draft) {
                    div {
                        key: "{p:?}",
                        class: "skin-part",
                        role: "button",
                        tabindex: "0",
                        "data-kind": if p == Part::Click { "click" } else { "cover" },
                        "aria-pressed": "{p == part()}",
                        "aria-label": p.label(),
                        style: placed(r),
                        onpointerdown: move |e| begin(e, p, None, r),
                        onfocus: move |_| part.set(p),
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
                            put(p, dragged(r, None, by, size));
                        },
                        span { "aria-hidden": "true", {p.label()} }
                    }
                }
            }
            if let Some(r) = part().rect(&draft) {
                div { class: "skin-frame", style: placed(r), "aria-hidden": "true",
                    for h in Handle::ALL {
                        span { key: "{h:?}", class: "skin-handle", "data-at": "{h:?}", onpointerdown: move |e| begin(e, part(), Some(h), r) }
                    }
                }
            }
            if drag().is_some() {
                div { class: "skin-catch" }
            }
        }
    }
}

/// Recording the screen, in the app on a computer that can.
#[cfg(feature = "desktop")]
mod record {
    use dioxus::prelude::*;
    use scormcraft_capture::{Recording, Shot, Source, Target, MAX_CLICKS};
    use scormcraft_simulation::Area;

    use super::Taken;
    use crate::i18n::tr;
    use crate::trf;

    /// It stops by itself this long after the last click, so that an author who
    /// forgot about it isn't recorded.
    fn is_forgotten(since: std::time::Duration) -> bool {
        since > std::time::Duration::from_secs(5 * 60)
    }

    /// Work that waits for the system, off the window's thread.
    async fn away<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
        tokio::task::spawn_blocking(work).await.unwrap_or_else(|e| Err(e.to_string()))
    }

    fn step_of(s: Shot) -> Taken {
        let text = match s.click {
            Some(c) if c.right => tr("Right-click here."),
            Some(c) if c.double => tr("Double-click here."),
            Some(_) => tr("Click here."),
            None => "",
        };
        let click = s.click.map(|c| Area::around(c.x, c.y, (s.width, s.height)));
        (s.png, click, text.to_owned())
    }

    /// Get out of the way, record until the author comes back, and return too.
    async fn record(target: Target) -> Result<Vec<Shot>, String> {
        let window = dioxus::desktop::window();
        window.set_minimized(true);
        // So that neither this window nor the click that began it is in it.
        scormcraft_platform::sleep(900).await;
        let going = away(move || Recording::start(target)).await;
        let shots = match going {
            Ok(r) => {
                let mut last = (0, std::time::Instant::now());
                loop {
                    scormcraft_platform::sleep(100).await;
                    if r.clicks() != last.0 {
                        last = (r.clicks(), std::time::Instant::now());
                    }
                    if window.is_focused() || r.ended() || r.clicks() >= MAX_CLICKS || is_forgotten(last.1.elapsed()) {
                        break;
                    }
                }
                let back = window.is_focused();
                away(move || r.stop(back)).await
            }
            Err(e) => Err(e),
        };
        window.set_minimized(false);
        window.set_focus();
        shots
    }

    #[component]
    pub fn RecordButton(on_shots: EventHandler<Vec<Taken>>, problem: Signal<Option<String>>, disabled: bool) -> Element {
        let mut problem = problem;
        let mut sources = use_signal(|| None::<Vec<Source>>);
        let mut chosen = use_signal(|| 0usize);
        let mut on = use_signal(|| false);
        if !scormcraft_capture::supported() {
            return rsx! {};
        }
        let look = move |_| async move {
            problem.set(None);
            if !scormcraft_capture::allowed() && !scormcraft_capture::ask() {
                problem.set(Some(tr("SCORMCraft may not record the screen yet. Allow it in System Settings, under Privacy & Security › Screen Recording, and open SCORMCraft again.").into()));
                return;
            }
            match away(scormcraft_capture::sources).await {
                Ok(s) => { chosen.set(0); sources.set(Some(s)); }
                Err(e) => problem.set(Some(e)),
            }
        };
        let start = move |_| async move {
            let Some(target) = sources.peek().as_ref().and_then(|s| s.get(chosen())).map(|s| s.target) else { return };
            on.set(true);
            match record(target).await {
                Ok(shots) => { sources.set(None); on_shots.call(shots.into_iter().map(step_of).collect()); }
                Err(e) => problem.set(Some(trf!("The screen couldn't be recorded: {error}", error = e))),
            }
            on.set(false);
        };
        let Some(all) = sources() else {
            return rsx! { button { r#type: "button", class: "studio-button", disabled, onclick: look, {tr("Record the screen…")} } };
        };
        let mut screens = 0;
        rsx! {
            div { class: "simulation-record",
                label { class: "studio-field",
                    span { {tr("What to record")} }
                    select { onchange: move |e| if let Ok(n) = e.value().parse() { chosen.set(n) },
                        for (i , s) in all.into_iter().enumerate() {
                            option { key: "{i}", value: "{i}", selected: i == chosen(),
                                {match s.target {
                                    Target::Screen(_) => { screens += 1; trf!("Screen {n}, all of it", n = screens) }
                                    Target::Window(_) if s.title.is_empty() => s.program,
                                    Target::Window(_) => format!("{}: {}", s.program, s.title),
                                }}
                            }
                        }
                    }
                }
                button { r#type: "button", class: "studio-button", disabled: disabled || on(), onclick: start, {tr("Start recording")} }
                button { r#type: "button", class: "studio-button ghost", disabled: on(), onclick: move |_| sources.set(None), {tr("Cancel")} }
                p { class: "studio-muted", {tr("This window goes away. Do the task in the other program, one click at a time, and come back to SCORMCraft when you are done. A picture is taken at each click; what you type is not recorded, but it shows in the pictures.")} }
            }
        }
    }
}

/// A browser can't see clicks in other programs.
#[cfg(not(feature = "desktop"))]
mod record {
    use dioxus::prelude::*;

    use super::Taken;

    #[component]
    pub fn RecordButton(on_shots: EventHandler<Vec<Taken>>, problem: Signal<Option<String>>, disabled: bool) -> Element {
        let _ = (on_shots, problem, disabled);
        rsx! {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::triggers::fixture::course;
    use scormcraft_core::Validate;

    fn picture(side: u32) -> Vec<u8> {
        // Large enough to have something to cover, small enough to be quick.
        let svgless = simulation::cover(include_bytes!("../../macos/icon-1024.png"), &[]).unwrap();
        simulation::thumbnail(&svgless, side).unwrap()
    }

    #[test]
    fn a_new_picture_keeps_the_step_as_it_was() {
        let mut d = Draft::new(1, picture(200), Some(Area { x: 0.5, y: 0.25, width: 0.1, height: 0.1 }), "Open it".into()).unwrap();
        assert_eq!((d.size, d.click.unwrap().x), ((200, 200), 100.0));
        d.covers.push(d.middle());
        assert!(d.retake(picture(100)));
        // What was covered was on the old picture.
        assert_eq!((d.click.unwrap().x, d.text.as_str(), d.covers.len()), (50.0, "Open it", 0));
        assert!(!d.retake(b"nothing".to_vec()));
        assert_eq!((d.click.unwrap().x, d.text.as_str()), (50.0, "Open it"));
    }

    #[test]
    fn all_kinds_go_in_as_one_step_to_undo() {
        let before = course();
        let mut c = before.clone();
        let scene = c.scenes[0].id.clone();
        let step = Step { picture: MediaSrc::try_from("media/a.png".to_owned()).unwrap(), size: (800, 600), click: Some(Area { x: 0.1, y: 0.1, width: 0.1, height: 0.1 }), text: "Open it".into() };
        let (op, first) = insert_op(&[step.clone(), Step { click: None, ..step }], &Mode::ALL, c.stage_size, &c.metadata.language.clone(), &scene, 1).unwrap();
        let undo = scormcraft_edit::apply(&mut c, op).unwrap();
        c.check().unwrap();
        assert_eq!((c.scenes[0].slides.len(), c.scenes[0].slides[1].id()), (before.scenes[0].slides.len() + 6, &first));
        scormcraft_edit::apply(&mut c, undo).unwrap();
        assert_eq!(c, before);
    }
}
