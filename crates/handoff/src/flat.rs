//! A course as slides of plain objects, each where it is on the stage.
//!
//! A course nests: containers that lay out their children, groups, copies of
//! components, masters. A drawing program's slide is a list. This walks the
//! course the way the player draws it and leaves one entry for each thing seen,
//! with its place, look and time worked out, and remembers which blocks it
//! was inside so a trigger on a group still finds its parts.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use scormcraft_core::schema::expand::Expansion;
use scormcraft_core::schema::{
    AdvanceBehavior, Anchor, AnimationType, Background, BackgroundFit, BackgroundLayer, Block, BlockKind, Border, BorderStyle, ButtonActionType, ClipPath,
    ClipPreset, Course, Fill, HotspotActionType, HotspotShape, ImageBlockFit, ImageFit, LayerRevisit, LinkTarget, MarkerIcon, QuestionKind, ShapeKind, Sides,
    Slide, SlideKind, SlideLayer, SlideRevisit, StackMode, TextAlign, TextStyle, Theme, Timeline, TimelineMode, TransitionType, Trigger, TriggerAction,
    TriggerEvent, Variable, VerticalAlign, VideoProvider,
};
use scormcraft_core::schema::Localized;
use scormcraft_core::{Color, Id};

use crate::HandoffError;
use crate::color::{self, Rgba, BLACK, WHITE};
use crate::flow::{self, Place};
use crate::notes::Notes;
use crate::picture::{File, Files, Treatment};
use crate::text::{self, Para};

pub struct Deck {
    pub title: String,
    pub author: String,
    pub language: String,
    pub rtl: bool,
    pub width: f64,
    pub height: f64,
    pub scenes: Vec<Scene>,
    pub variables: Vec<Variable>,
    /// Theme colours by name.
    pub colors: BTreeMap<&'static str, Rgba>,
    pub heading: String,
    pub body: String,
}

impl Deck {
    pub fn slides(&self) -> impl Iterator<Item = &FlatSlide> {
        self.scenes.iter().flat_map(|s| &s.slides)
    }
}

pub struct Scene {
    pub id: Id,
    pub name: String,
    pub slides: Vec<FlatSlide>,
}

pub struct FlatSlide {
    pub id: Id,
    pub name: String,
    pub notes: String,
    pub background: Rgba,
    pub objects: Vec<Object>,
    pub layers: Vec<FlatLayer>,
    pub transition: Option<(TransitionType, f64)>,
    pub auto_advance: bool,
    pub revisit: SlideRevisit,
    pub in_menu: bool,
    pub show_next: bool,
    pub show_prev: bool,
    /// How long its timeline is, in milliseconds.
    pub length: f64,
    pub triggers: Vec<Trigger>,
}

pub struct FlatLayer {
    pub id: Id,
    pub name: String,
    pub modal: bool,
    pub hides_others: bool,
    pub hides_at_end: bool,
    pub pauses_base: bool,
    pub resumes: bool,
    pub length: f64,
    pub objects: Vec<Object>,
}

#[derive(Debug, Clone)]
pub struct Object {
    /// The block it is from, and the blocks that one is in.
    pub ids: Vec<Id>,
    pub name: String,
    pub alt: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Degrees clockwise, 0 up to 360.
    pub rotation: f64,
    /// Mirrored left to right.
    pub flip: bool,
    pub kind: Kind,
    /// When it is on the timeline, in milliseconds; no end is until the slide's.
    pub start: f64,
    pub end: Option<f64>,
    pub enter: Option<Effect>,
    pub exit: Option<Effect>,
    /// What it is in each state, the normal one included, drawn inside its own box; empty with one look only.
    pub states: Vec<(String, Vec<Object>)>,
    /// The state it starts in, when that isn't `normal`.
    pub initial: Option<String>,
}

impl Object {
    pub fn is(&self, id: &Id) -> bool {
        self.ids.contains(id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Effect {
    pub kind: AnimationType,
    pub ms: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outline {
    Rect,
    Oval,
    Triangle,
    RightTriangle,
    Star,
    Line,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Shape(Shape),
    Picture(Rc<File>),
    /// `plays` when it starts by itself, at its time.
    Sound { file: Rc<File>, plays: bool },
    Video(Rc<File>),
    /// A video on another site, by its address.
    WebVideo(String),
    /// Nothing to see, something to click.
    Hotspot { round: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub outline: Outline,
    pub paint: Option<Paint>,
    pub line: Option<Line>,
    /// How round the corners of a [`Outline::Rect`] are, in pixels.
    pub radius: f64,
    pub shadow: Option<Shadow>,
    pub text: Vec<Para>,
    pub anchor: VerticalAlign,
    pub inset: Sides,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    Solid(Rgba),
    /// Degrees as CSS counts them (0 is up, 90 to the right), and stops from 0 to 1.
    Gradient { angle: f64, stops: Vec<(f64, Rgba)> },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub color: Rgba,
    pub width: f64,
    pub style: BorderStyle,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub color: Rgba,
    pub x: f64,
    pub y: f64,
    pub blur: f64,
}

/// How long a slide with nothing timed on it is.
const DEFAULT_LENGTH: f64 = 5000.0;
/// The most objects a slide or a layer keeps.
const MAX_OBJECTS: usize = 2000;
/// Most bytes the objects of all slides may take up (see [`weigh`]): each
/// slide has its master's objects as its own, so a small course can make many.
const MAX_HELD: usize = if cfg!(test) { 8 * 1024 * 1024 } else { 128 * 1024 * 1024 };
const MAX_DEPTH: usize = 60;

/// Where a block's parent is on the stage: an affine map from the parent's
/// own coordinates, and what the parent passes down.
#[derive(Clone)]
struct Frame {
    m: [f64; 6],
    opacity: f64,
    ids: Vec<Id>,
    start: f64,
    end: Option<f64>,
    enter: Option<Effect>,
    exit: Option<Effect>,
    initial: Option<String>,
    depth: usize,
}

impl Frame {
    fn stage() -> Frame {
        Frame { m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], opacity: 1.0, ids: Vec::new(), start: 0.0, end: None, enter: None, exit: None, initial: None, depth: 0 }
    }

    fn at(&self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.m;
        (a * x + c * y + e, b * x + d * y + f)
    }

    fn then(&self, n: [f64; 6]) -> [f64; 6] {
        let [a, b, c, d, _, _] = self.m;
        let (e, f) = self.at(n[4], n[5]);
        [a * n[0] + c * n[1], b * n[0] + d * n[1], a * n[2] + c * n[3], b * n[2] + d * n[3], e, f]
    }

    fn scale(&self) -> (f64, f64) {
        let [a, b, c, d, _, _] = self.m;
        (a.hypot(b), c.hypot(d))
    }
}

type Step = Option<(f64, Effect)>;

pub struct Flattener<'a> {
    course: &'a Course,
    theme: &'a Theme,
    language: String,
    sizes: Expansion,
    files: Files<'a>,
    pub notes: Notes,
    /// The way in and the way out of an object, each with when it starts.
    effects: HashMap<Id, (Step, Step)>,
    /// Triggers made for buttons and hotspots that say themselves what they do.
    made: Vec<Trigger>,
    out: Vec<Object>,
}

pub fn flatten(course: &Course, load: &dyn Fn(&scormcraft_core::MediaSrc) -> Option<Vec<u8>>) -> Result<(Deck, Notes), HandoffError> {
    let mut f = Flattener {
        course,
        theme: &course.theme,
        language: course.metadata.language.as_str().to_owned(),
        sizes: Expansion::of(course),
        files: Files::new(load),
        notes: Notes::default(),
        effects: HashMap::new(),
        made: Vec::new(),
        out: Vec::new(),
    };
    let mut scenes = Vec::new();
    let mut held = 0;
    for s in &course.scenes {
        let mut slides = Vec::new();
        for x in &s.slides {
            let slide = f.slide(x);
            held += weigh(&slide.objects) + slide.layers.iter().map(|l| weigh(&l.objects)).sum::<usize>();
            if held > MAX_HELD {
                return Err(HandoffError::TooMuch);
            }
            slides.push(slide);
        }
        scenes.push(Scene { id: s.id.clone(), name: s.name.clone(), slides });
    }
    let runs = |a: &TriggerAction| matches!(a, TriggerAction::RunJavaScript { .. });
    if course.script.is_some() || course.slides().any(|s| s.base.script.is_some() || s.base.triggers.iter().any(|t| t.actions.iter().any(runs))) {
        f.notes.add("JavaScript was left out");
    }
    if course.metadata.supported_locales.iter().any(|l| l != &course.metadata.language) {
        f.notes.add("Only the course's main language was written");
    }
    if f.files.skipped {
        f.notes.add("Some pictures went in without their crop, rounding or fade, or were left out: they are very large, or shown in very many ways");
    }
    let c = &course.theme.colors;
    let colors = [
        ("primary", &c.primary),
        ("secondary", &c.secondary),
        ("accent", &c.accent),
        ("background", &c.background),
        ("surface", &c.surface),
        ("text", &c.text),
        ("textLight", &c.text_light),
        ("success", &c.success),
        ("error", &c.error),
        ("warning", &c.warning),
    ];
    let deck = Deck {
        title: f.say(&course.metadata.title),
        author: course.metadata.author.clone().unwrap_or_default(),
        rtl: scormcraft_core::language::is_rtl(&f.language),
        language: f.language.clone(),
        width: f64::from(course.stage_size.width),
        height: f64::from(course.stage_size.height),
        scenes,
        variables: course.variables.clone(),
        colors: colors.into_iter().map(|(n, c)| (n, color::resolve(c, &course.theme, BLACK))).collect(),
        heading: text::font("var(--pd-font-heading)", &course.theme),
        body: text::font("var(--pd-font-body)", &course.theme),
    };
    Ok((deck, f.notes))
}

/// About how many bytes `objects` take up here, their files aside.
fn weigh(objects: &[Object]) -> usize {
    let run = |r: &text::Run| std::mem::size_of::<text::Run>() + r.text.len() + r.font.len() + r.link.as_ref().map_or(0, String::len);
    let one = |o: &Object| {
        let text = match &o.kind {
            Kind::Shape(s) => s.text.iter().map(|p| std::mem::size_of::<text::Para>() + p.runs.iter().map(run).sum::<usize>()).sum(),
            _ => 0,
        };
        std::mem::size_of::<Object>() + o.name.len() + o.alt.len() + text + o.states.iter().map(|(_, s)| weigh(s)).sum::<usize>()
    };
    objects.iter().map(one).sum()
}

impl Flattener<'_> {
    fn say<const N: usize>(&self, s: &Localized<N>) -> String {
        s.resolve(&self.language, &self.language).unwrap_or_default().to_owned()
    }

    fn stage(&self) -> (f64, f64) {
        (f64::from(self.course.stage_size.width), f64::from(self.course.stage_size.height))
    }

    fn slide(&mut self, s: &Slide) -> FlatSlide {
        scormcraft_core::deadline::check_now();
        let b = &s.base;
        let master = b.slide_master_id.as_ref().and_then(|id| self.course.slide_masters.iter().find(|m| &m.id == id));
        self.made.clear();

        // The master's background shows only where the slide has none of its own.
        let own = b.background.as_ref().or_else(|| master.and_then(|m| m.background.as_ref()).filter(|_| b.background_stack.is_none()));
        self.set_effects(None);
        let background = self.background(own, b.background_stack.as_ref().map(|s| (&s.layers, s.mode)));
        if let Some(m) = master {
            self.blocks(&m.blocks, &Frame::stage(), None);
        }
        self.set_effects(b.timeline.as_ref());
        self.blocks(&b.blocks, &Frame::stage(), None);
        self.question(&s.kind);
        let mut spoken = 0.0f64;
        if let Some(a) = &b.audio {
            let src = a.src.iter().find(|(l, _)| l.as_str() == self.language).or_else(|| a.src.iter().next());
            if let Some((lang, src)) = src {
                match self.files.get(src.as_str(), (0.0, 0.0)) {
                    Some(f) => {
                        let ms = a.lengths.get(lang).copied().or(a.duration_ms).unwrap_or(0.0);
                        spoken = ms;
                        let mut o = self.object(&Frame::stage(), "Narration", (0.0, 0.0, 32.0, 32.0), Kind::Sound { file: f, plays: true });
                        o.end = (ms > 0.0).then_some(ms);
                        self.out.push(o);
                    }
                    None => self.notes.add("Sounds in a format the file can't hold were left out"),
                }
                if a.captions.values().any(|c| !c.is_empty()) {
                    self.notes.add("Captions were left out");
                }
            }
        }
        let objects = std::mem::take(&mut self.out);
        let length = length(&objects, b.duration.or(b.timeline.as_ref().map(|t| t.duration)).unwrap_or(0.0).max(spoken));

        let layers = b.layers.iter().map(|l| self.layer(l, background, &b.triggers)).collect();
        if b.blocks.iter().any(has_path) {
            self.notes.add("Motion paths were left out: the objects stay where they start");
        }
        if b.screen_recording.is_some() {
            self.notes.add("Screen recordings were left out");
        }
        if b.freeform_interaction.is_some() {
            self.notes.add("Slides whose objects are a question kept the objects, not the scoring");
        }
        let mut triggers = b.triggers.clone();
        let cues: Vec<_> = b.timeline.iter().chain(b.layers.iter().filter_map(|l| l.timeline.as_ref())).flat_map(|t| &t.cue_points).collect();
        for t in &mut triggers {
            if let TriggerEvent::TimelineReach { cue_point_id: Some(id), time, .. } = &mut t.event {
                *time = cues.iter().find(|c| &c.id == id).map(|c| c.time).or(*time);
            }
        }
        triggers.append(&mut self.made);
        let nav = b.navigation.clone().unwrap_or_default();
        FlatSlide {
            id: b.id.clone(),
            name: b.name.clone(),
            notes: b.notes.clone().unwrap_or_default(),
            background,
            objects,
            layers,
            transition: b.transition.as_ref().filter(|t| t.kind != TransitionType::None).map(|t| (t.kind, t.duration)),
            auto_advance: b.advance_behavior == AdvanceBehavior::Auto,
            revisit: b.revisit_behavior,
            in_menu: b.show_in_menu,
            show_next: nav.show_next != Some(false),
            show_prev: nav.show_prev != Some(false) && nav.allow_back != Some(false),
            length,
            triggers,
        }
    }

    fn layer(&mut self, l: &SlideLayer, behind: Rgba, triggers: &[Trigger]) -> FlatLayer {
        let (w, h) = self.stage();
        self.set_effects(l.timeline.as_ref());
        if l.hide_base_objects {
            let cover = Shape { paint: Some(Paint::Solid(Rgba { a: 1.0, ..behind })), ..Shape::plain(Outline::Rect) };
            let o = self.object(&Frame::stage(), "Cover", (0.0, 0.0, w, h), Kind::Shape(cover));
            self.out.push(o);
        }
        if l.is_dialog {
            let scrim = Shape { paint: Some(Paint::Solid(Rgba { rgb: [15, 20, 30], a: 0.5 })), ..Shape::plain(Outline::Rect) };
            let o = self.object(&Frame::stage(), "Dimmed slide", (0.0, 0.0, w, h), Kind::Shape(scrim));
            self.out.push(o);
        }
        self.blocks(&l.blocks, &Frame::stage(), None);
        let closes = triggers.iter().any(|t| {
            t.enabled && t.actions.iter().any(|a| matches!(a, TriggerAction::HideLayer { layer_id } | TriggerAction::ToggleLayer { layer_id } if layer_id == &l.id))
        });
        if l.is_dialog && !closes {
            // The player draws a dialog's close button; here it has to be one of the objects.
            let (lw, lh) = (l.width_pct.unwrap_or(100.0) / 100.0 * w, l.height_pct.unwrap_or(100.0) / 100.0 * h);
            let (x, y) = match l.anchor {
                Some(Anchor::TopRight) => (w - lw, 0.0),
                Some(Anchor::BottomLeft) => (0.0, h - lh),
                Some(Anchor::BottomRight) => (w - lw, h - lh),
                Some(Anchor::Center) => ((w - lw) / 2.0, (h - lh) / 2.0),
                _ => (0.0, 0.0),
            };
            let style = TextStyle { font_size: 20.0, color: Color::hex("#152033"), text_align: TextAlign::Center, ..TextStyle::default() };
            let shape = Shape {
                paint: Some(Paint::Solid(WHITE)),
                line: Some(Line { color: Rgba { rgb: [0xD5, 0xDB, 0xE4], a: 1.0 }, width: 1.0, style: BorderStyle::Solid }),
                radius: 6.0,
                text: text::plain("\u{2715}", &style, self.theme),
                anchor: VerticalAlign::Center,
                ..Shape::plain(Outline::Rect)
            };
            let id = Id::with_prefix("close");
            let mut o = self.object(&Frame::stage(), "Close", (x + lw - 56.0, y + 12.0, 44.0, 44.0), Kind::Shape(shape));
            o.ids.push(id.clone());
            self.out.push(o);
            self.click(id, TriggerAction::HideLayer { layer_id: l.id.clone() });
        }
        let objects = std::mem::take(&mut self.out);
        FlatLayer {
            id: l.id.clone(),
            name: l.name.clone(),
            modal: l.is_dialog || l.prevent_base_interaction,
            hides_others: l.hide_other_layers,
            hides_at_end: l.hide_on_timeline_end,
            pauses_base: l.pause_base_timeline,
            resumes: l.revisit_behavior == LayerRevisit::Resume,
            length: length(&objects, l.timeline.as_ref().map_or(0.0, |t| t.duration)),
            objects,
        }
    }

    fn click(&mut self, target_id: Id, action: TriggerAction) {
        self.made.push(Trigger {
            id: Id::with_prefix("trigger"),
            name: None,
            event: TriggerEvent::Click { target_id },
            conditions: Vec::new(),
            state_conditions: Vec::new(),
            actions: vec![action],
            once: false,
            enabled: true,
        });
    }

    /// The first entrance and the last exit of every object of `t`.
    fn set_effects(&mut self, t: Option<&Timeline>) {
        self.effects.clear();
        for e in t.iter().flat_map(|t| &t.entries) {
            let effect = Effect { kind: e.animation, ms: e.duration };
            let at = self.effects.entry(e.object_id.clone()).or_default();
            // The same step listed twice is one step.
            if [at.0, at.1].contains(&Some((e.start_time, effect))) {
                continue;
            }
            match way(e.animation) {
                Way::In if at.0.is_none() => at.0 = Some((e.start_time, effect)),
                Way::Out => {
                    if at.1.is_some() {
                        self.notes.add("Objects with more than one way in or out kept one of each");
                    }
                    at.1 = Some((e.start_time, effect));
                }
                Way::In => self.notes.add("Objects with more than one way in or out kept one of each"),
                Way::Stay => self.notes.add("Animations that move an object already in view (pulse, shake, spin, custom) were left out"),
            }
        }
    }

    /// `blocks` in the order they are drawn: by their place in the stack,
    /// then as listed. `places` has a place for each visible one in a flow.
    fn blocks(&mut self, blocks: &[Block], frame: &Frame, places: Option<&[Place]>) {
        let mut order: Vec<(&Block, Option<&Place>)> = flow::shown(blocks).enumerate().map(|(i, b)| (b, places.and_then(|p| p.get(i)))).collect();
        order.sort_by_key(|(b, _)| b.base.layer_order);
        for (b, p) in order {
            if self.out.len() >= MAX_OBJECTS {
                self.notes.add("Slides with too many objects kept the first 2000");
                return;
            }
            self.block(b, frame, p);
        }
    }

    fn block(&mut self, b: &Block, parent: &Frame, place: Option<&Place>) {
        if parent.depth > MAX_DEPTH {
            return;
        }
        let base = &b.base;
        let (x, y, w, h) = place.map_or((base.position.x, base.position.y, base.size.width, base.size.height), |p| (p.x, p.y, p.w, p.h));
        let frame = self.enter(b, parent, (x, y, w, h));
        let name = base.name.clone().unwrap_or_default();
        let alt = base.a11y.as_ref().and_then(|a| a.alt_text.as_ref()).map(|t| text::words(&self.say(t))).unwrap_or_default();
        if base.backdrop_filter.is_some() {
            self.notes.add("Frosted glass became plain see-through colour");
        }
        let first = self.out.len();
        // A shape a flow leaves no room for isn't there.
        if !(place.is_some() && matches!(b.kind, BlockKind::Shape { .. }) && w.min(h) < 0.5) {
            self.parts(b, &frame, (w, h), &name);
        }
        for o in &mut self.out[first..] {
            if o.alt.is_empty() && o.ids.first() == Some(b.id()) {
                o.alt.clone_from(&alt);
            }
        }
        if !base.states.is_empty() {
            if self.out.len() == first + 1 {
                let states = self.states(b, &frame, (w, h), &name);
                self.out[first].states = states;
            } else if base.states.iter().any(|s| s.overrides.is_some()) {
                self.notes.add("Looks for the states of groups and of objects made of several parts were left out");
            }
        }

        let inner = Frame { depth: frame.depth + 1, ..frame.clone() };
        let bw = flow::border_width(b);
        let inside = |f: &Frame| Frame { m: f.then([1.0, 0.0, 0.0, 1.0, bw, bw]), ..f.clone() };
        match &b.kind {
            BlockKind::Group { children } => self.blocks(children, &inside(&inner), None),
            BlockKind::Container { children, .. } if flow::is_flow(b) => {
                let made;
                let kids = match place {
                    Some(p) => &p.kids,
                    None => {
                        let words = |b: &Block| self.words(b);
                        made = flow::place(b, (w, h), &words).unwrap_or_default();
                        &made.kids
                    }
                };
                self.blocks(children, &inner, Some(kids));
            }
            BlockKind::Container { children, .. } => self.blocks(children, &inside(&inner), None),
            BlockKind::ScrollPanel { inner_blocks, .. } => {
                self.notes.add("Scrolling panels show everything in them at once");
                self.blocks(inner_blocks, &inside(&inner), None);
            }
            BlockKind::ComponentInstance { component_id, changes } => {
                let course = self.course;
                if let Some(c) = course.components.iter().find(|c| &c.id == component_id).filter(|_| self.sizes.problem(component_id).is_none()) {
                    let m = inner.then([w / c.width, 0.0, 0.0, h / c.height, 0.0, 0.0]);
                    self.blocks(&c.drawn(changes), &Frame { m, ..inner }, None);
                }
            }
            BlockKind::TemplateInstance { .. } => {
                let mut top = 0.0;
                for c in b.kind.children() {
                    let (cw, ch) = (w, c.base.size.height);
                    self.block(c, &inner, Some(&Place { x: 0.0, y: top, w: cw, h: ch, kids: Vec::new() }));
                    top += ch + 12.0;
                }
            }
            _ => {}
        }
    }

    /// The looks of `b` in its states, drawn by the same rules as itself. A
    /// state that looks no different is kept: a trigger may name it.
    fn states(&mut self, b: &Block, frame: &Frame, size: (f64, f64), name: &str) -> Vec<(String, Vec<Object>)> {
        let kept = std::mem::take(&mut self.out);
        let (sx, sy) = frame.scale();
        let own = Frame { m: [sx, 0.0, 0.0, sy, 0.0, 0.0], opacity: frame.opacity, depth: frame.depth + 1, ..Frame::stage() };
        let mut all = Vec::new();
        for s in std::iter::once("normal").chain(b.base.states.iter().map(|s| s.name.as_str()).filter(|s| *s != "normal")) {
            let state = b.base.states.iter().find(|x| x.name == s);
            let changed = state.and_then(|x| x.overrides.as_ref()).and_then(|o| self.in_state(b, o));
            // A state may put the object elsewhere, or make it another size.
            let mut at = own.clone();
            let mut wh = size;
            if let Some(c) = &changed {
                let (dx, dy) = (c.base.position.x - b.base.position.x, c.base.position.y - b.base.position.y);
                at.m = own.then([1.0, 0.0, 0.0, 1.0, dx, dy]);
                wh = (size.0 + c.base.size.width - b.base.size.width, size.1 + c.base.size.height - b.base.size.height);
            }
            self.parts(changed.as_ref().unwrap_or(b), &at, wh, name);
            if let Some(x) = state.and_then(scormcraft_core::schema::StateExtras::of) {
                self.blocks(&x.blocks, &own, None);
            }
            all.push((s.to_owned(), std::mem::take(&mut self.out)));
        }
        self.out = kept;
        all
    }

    /// The frame inside a block's own box, `at` in its parent.
    fn enter(&self, b: &Block, parent: &Frame, at: (f64, f64, f64, f64)) -> Frame {
        let base = &b.base;
        let (x, y, w, h) = at;
        let (sin, cos) = base.rotation.to_radians().sin_cos();
        let (fx, fy) = (if base.flip_h { -1.0 } else { 1.0 }, if base.flip_v { -1.0 } else { 1.0 });
        let (a, bb, c, d) = (cos * fx, sin * fx, -sin * fy, cos * fy);
        // Turned and flipped about its middle.
        let (cx, cy) = (w / 2.0, h / 2.0);
        let m = parent.then([a, bb, c, d, x + cx - a * cx - c * cy, y + cy - bb * cx - d * cy]);
        let mut ids = vec![b.id().clone()];
        ids.extend(parent.ids.iter().cloned());
        let mut f = Frame { m, opacity: parent.opacity * base.opacity, ids, ..parent.clone() };
        let ms = |s: Option<f64>| s.unwrap_or(0.0) * 1000.0;
        if base.timeline_mode != Some(TimelineMode::Always) {
            f.start = f.start.max(ms(base.start_sec));
            if let Some(d) = base.duration_sec.filter(|_| base.timeline_mode != Some(TimelineMode::UntilEnd)) {
                let end = ms(base.start_sec) + d * 1000.0;
                f.end = Some(f.end.map_or(end, |e| e.min(end)));
            }
        }
        if let Some((into, out)) = self.effects.get(b.id()) {
            if let Some((at, e)) = into {
                f.start = f.start.max(*at);
                f.enter = Some(*e);
            }
            if let Some((at, e)) = out {
                let end = at + e.ms;
                f.end = Some(f.end.map_or(end, |x| x.min(end)));
                f.exit = Some(*e);
            }
        }
        if base.initial_state != "normal" {
            f.initial = Some(base.initial_state.clone());
        }
        f
    }

    fn object(&self, f: &Frame, name: &str, (x, y, w, h): (f64, f64, f64, f64), kind: Kind) -> Object {
        let (cx, cy) = f.at(x + w / 2.0, y + h / 2.0);
        let (sx, sy) = f.scale();
        let (w, h) = (w * sx, h * sy);
        let [a, b, c, d, _, _] = f.m;
        let mirrored = a * d - b * c < 0.0;
        // A mirrored box is one flipped left to right, then turned.
        let turn = if mirrored { (-b).atan2(-a) } else { b.atan2(a) }.to_degrees();
        let turn = (turn * 100.0).round() / 100.0;
        let mut kind = kind;
        if let Kind::Shape(s) = &mut kind {
            s.scale((sx * sy).sqrt());
        }
        Object {
            ids: f.ids.clone(),
            name: name.to_owned(),
            alt: String::new(),
            x: cx - w / 2.0,
            y: cy - h / 2.0,
            w,
            h,
            rotation: turn.rem_euclid(360.0),
            flip: mirrored,
            kind,
            start: f.start,
            end: f.end.filter(|e| *e > f.start),
            enter: f.enter,
            exit: f.exit,
            states: Vec::new(),
            initial: f.initial.clone(),
        }
    }

    /// What `b` shows itself, its children aside.
    fn parts(&mut self, b: &Block, f: &Frame, (w, h): (f64, f64), name: &str) {
        let all = (0.0, 0.0, w, h);
        let base = &b.base;
        match &b.kind {
            BlockKind::Text { .. } | BlockKind::Button { .. } => {
                let Some((paras, inset)) = self.words(b) else { return };
                let anchor = match &b.kind {
                    BlockKind::Text { style, .. } => style.vertical_align,
                    BlockKind::Button { style: Some(s), .. } => s.vertical_align,
                    _ => VerticalAlign::Center,
                };
                let mut shape = self.surface(b, f, (w, h), name);
                (shape.text, shape.anchor, shape.inset) = (paras, anchor, inset);
                shape.fade_text(f.opacity);
                let label = if name.is_empty() { if matches!(b.kind, BlockKind::Text { .. }) { "Text" } else { "Button" } } else { name };
                let o = self.object(f, label, all, Kind::Shape(shape));
                self.out.push(o);
                if let BlockKind::Button { action: Some(a), .. } = &b.kind {
                    let to = a.target.as_deref();
                    let action = match a.kind {
                        ButtonActionType::NextSlide => Some(TriggerAction::NextSlide),
                        ButtonActionType::PrevSlide => Some(TriggerAction::PrevSlide),
                        ButtonActionType::Submit => Some(TriggerAction::SubmitResults),
                        ButtonActionType::GoToSlide => to.and_then(|t| Id::try_from(t).ok()).map(|slide_id| TriggerAction::GoToSlide { slide_id }),
                        ButtonActionType::OpenUrl => to.map(|t| TriggerAction::OpenUrl { url: t.to_owned(), target: LinkTarget::Blank }),
                    };
                    self.act(b, action);
                }
            }
            BlockKind::Shape { shape, icon_id, color } => {
                let current = color::resolve(&self.theme.colors.text, self.theme, BLACK);
                let icon = icon_id.as_deref().and_then(scormcraft_icons::inner_svg);
                let bare = icon.is_some() && base.fill.is_none() && base.background.is_none() && base.border.is_none();
                if !bare {
                    self.drawn(b, *shape, f, (w, h), name);
                }
                if let Some(inner) = icon {
                    let c = color.as_ref().map_or(current, |c| color::resolve(c, self.theme, current)).faded(f.opacity);
                    let svg = format!(
                        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"24\" height=\"24\" fill=\"none\" stroke=\"#{}\" stroke-opacity=\"{}\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{inner}</svg>",
                        c.hex(),
                        c.a
                    );
                    // The drawing keeps its shape, in the middle of its box.
                    let side = w.min(h);
                    let label = if name.is_empty() { "Icon" } else { name };
                    self.sketch(&svg, f, label, ((w - side) / 2.0, (h - side) / 2.0, side, side));
                }
            }
            BlockKind::Image { src, alt, fit, filter, crop, .. } => {
                self.behind(b, f, (w, h));
                if filter.is_some() {
                    self.notes.add("Colour effects on pictures were left out");
                }
                let (sx, sy) = f.scale();
                let Some(file) = self.files.get(src.as_str(), (w * sx, h * sy)) else {
                    self.notes.add("Pictures whose file is missing, or in a format the file can't hold, were left out");
                    return;
                };
                let (pw, ph) = file.size.unwrap_or((w, h));
                let mut at = all;
                let mut part = crop.as_ref().map_or((0.0, 0.0, 1.0, 1.0), |c| (c.x, c.y, c.width, c.height));
                if crop.is_none() && w > 0.0 && h > 0.0 {
                    let (box_ratio, ratio) = (w / h, pw / ph);
                    match fit {
                        ImageBlockFit::Fill => {}
                        ImageBlockFit::Contain => {
                            let k = (w / pw).min(h / ph);
                            at = ((w - pw * k) / 2.0, (h - ph * k) / 2.0, pw * k, ph * k);
                        }
                        ImageBlockFit::Cover if ratio > box_ratio => part = ((1.0 - box_ratio / ratio) / 2.0, 0.0, box_ratio / ratio, 1.0),
                        ImageBlockFit::Cover => part = (0.0, (1.0 - ratio / box_ratio) / 2.0, 1.0, ratio / box_ratio),
                        // At its own size, in the middle, cut at the box.
                        ImageBlockFit::None => {
                            let (iw, ih) = (pw.min(w), ph.min(h));
                            at = ((w - iw) / 2.0, (h - ih) / 2.0, iw, ih);
                            part = ((1.0 - iw / pw) / 2.0, (1.0 - ih / ph) / 2.0, iw / pw, ih / ph);
                        }
                    }
                }
                let (oval, radius) = self.corners(b, (w, h));
                let t = Treatment { part, side: (at.2 * sx, at.3 * sy), radius: radius * sx, oval, opacity: f.opacity };
                let Some(file) = self.files.treated(&file, src.as_str(), &t) else {
                    self.notes.add("Pictures whose file is missing, or in a format the file can't hold, were left out");
                    return;
                };
                let label = if name.is_empty() { "Picture" } else { name };
                let mut o = self.object(f, label, at, Kind::Picture(file));
                o.alt = text::words(&self.say(alt));
                self.out.push(o);
            }
            BlockKind::Svg { src, markup } => {
                self.behind(b, f, (w, h));
                let label = if name.is_empty() { "Drawing" } else { name };
                match markup {
                    Some(m) => self.sketch(m, f, label, all),
                    None => {
                        let (sx, sy) = f.scale();
                        match self.files.get(src, (w * sx, h * sy)) {
                            Some(file) => {
                                let o = self.object(f, label, all, Kind::Picture(file));
                                self.out.push(o);
                            }
                            None => self.notes.add("Pictures whose file is missing, or in a format the file can't hold, were left out"),
                        }
                    }
                }
            }
            BlockKind::Video { src, provider, captions, .. } => {
                let label = if name.is_empty() { "Video" } else { name };
                if captions.as_ref().is_some_and(|c| !c.is_empty()) {
                    self.notes.add("Captions were left out");
                }
                let kind = match provider {
                    VideoProvider::SelfHosted => self.files.get(src.as_str(), (w, h)).filter(|f| f.kind == crate::picture::Kind::Video).map(Kind::Video),
                    _ => Some(Kind::WebVideo(src.as_str().to_owned())),
                };
                match kind {
                    Some(k) => {
                        let o = self.object(f, label, all, k);
                        self.out.push(o);
                    }
                    None => self.notes.add("Videos whose file is missing, or in a format the file can't hold, were left out"),
                }
            }
            BlockKind::Audio { src, captions, autoplay, .. } => {
                if captions.as_ref().is_some_and(|c| !c.is_empty()) {
                    self.notes.add("Captions were left out");
                }
                match self.files.get(src.as_str(), (0.0, 0.0)).filter(|f| f.kind == crate::picture::Kind::Sound) {
                    Some(file) => {
                        let o = self.object(f, if name.is_empty() { "Sound" } else { name }, all, Kind::Sound { file, plays: *autoplay });
                        self.out.push(o);
                    }
                    None => self.notes.add("Sounds in a format the file can't hold were left out"),
                }
            }
            BlockKind::Hotspot { shape, action, .. } => {
                if *shape == HotspotShape::Polygon {
                    self.notes.add("Hotspots with a shape of their own became rectangles");
                }
                let o = self.object(f, if name.is_empty() { "Hotspot" } else { name }, all, Kind::Hotspot { round: *shape == HotspotShape::Circle });
                self.out.push(o);
                if let Some(a) = action {
                    let id = a.target.as_deref().and_then(|t| Id::try_from(t).ok());
                    let action = match a.kind {
                        HotspotActionType::GoToSlide => id.map(|slide_id| TriggerAction::GoToSlide { slide_id }),
                        HotspotActionType::ShowLayer => id.map(|layer_id| TriggerAction::ShowLayer { layer_id }),
                        HotspotActionType::ShowFeedback => {
                            self.notes.add("Messages a hotspot shows were left out");
                            None
                        }
                    };
                    self.act(b, action);
                }
            }
            BlockKind::Marker { icon, color, label, .. } => {
                self.notes.add("Markers became plain circles; the text they open was left out");
                let glyph = match icon {
                    MarkerIcon::Info => "i",
                    MarkerIcon::Question => "?",
                    MarkerIcon::Exclamation => "!",
                    MarkerIcon::Star => "\u{2605}",
                    _ => "\u{2022}",
                };
                let side = w.min(h);
                let style = TextStyle { font_size: (side * 0.55).max(8.0), color: Color::hex("#ffffff"), text_align: TextAlign::Center, ..TextStyle::default() };
                let fill = color.as_ref().map_or(self.theme.colors.primary.clone(), Clone::clone);
                let shape = Shape {
                    paint: Some(Paint::Solid(color::resolve(&fill, self.theme, BLACK).faded(f.opacity))),
                    text: text::plain(glyph, &style, self.theme),
                    anchor: VerticalAlign::Center,
                    ..Shape::plain(Outline::Oval)
                };
                let mut o = self.object(f, if name.is_empty() { "Marker" } else { name }, ((w - side) / 2.0, (h - side) / 2.0, side, side), Kind::Shape(shape));
                o.alt = text::words(&self.say(label));
                self.out.push(o);
            }
            BlockKind::Chart { title, rows, prefix, suffix, font_size, text_color, .. } => {
                self.notes.add("Charts became a list of their numbers");
                let mut lines: Vec<String> = title.iter().map(|t| self.say(t)).filter(|t| !t.trim().is_empty()).collect();
                for r in rows {
                    let values: Vec<String> = r.values.iter().flatten().map(|v| format!("{prefix}{v}{suffix}")).collect();
                    lines.push(format!("{}: {}", self.say(&r.label), values.join(", ")));
                }
                let style = TextStyle { font_size: *font_size, color: text_color.clone().unwrap_or_else(|| self.theme.colors.text.clone()), ..TextStyle::default() };
                let mut shape = self.surface(b, f, (w, h), name);
                shape.text = text::plain(&lines.join("\n"), &style, self.theme);
                shape.fade_text(f.opacity);
                let o = self.object(f, if name.is_empty() { "Chart" } else { name }, all, Kind::Shape(shape));
                self.out.push(o);
            }
            BlockKind::Embed { .. } => self.notes.add("Embedded web pages were left out"),
            BlockKind::Slider { .. } | BlockKind::Dial { .. } => self.notes.add("Sliders and dials were left out"),
            BlockKind::Character { .. } => self.notes.add("Characters were left out"),
            BlockKind::Group { .. } | BlockKind::Container { .. } | BlockKind::ComponentInstance { .. } | BlockKind::ScrollPanel { .. } | BlockKind::TemplateInstance { .. } => {
                self.behind(b, f, (w, h));
            }
        }
    }

    fn act(&mut self, b: &Block, action: Option<TriggerAction>) {
        // Drawing the block again for a state must not make a second one.
        let known = self.made.iter().any(|t| matches!(&t.event, TriggerEvent::Click { target_id } if target_id == b.id()));
        if let (Some(a), false) = (action, known) {
            self.click(b.id().clone(), a);
        }
    }

    /// The text a block holds, and the room round it. `None` for one that holds none.
    fn words(&self, b: &Block) -> Option<(Vec<Para>, Sides)> {
        match &b.kind {
            BlockKind::Text { content, style } => Some((text::rich(&self.say(content), style, self.theme), style.inset.unwrap_or_default())),
            BlockKind::Button { label, style, .. } if style.is_some() => {
                let s = style.as_ref()?;
                Some((text::plain(&text::words(&self.say(label)), s, self.theme), s.inset.unwrap_or_default()))
            }
            BlockKind::Button { label, .. } => {
                let s = TextStyle {
                    font_family: "Arial".into(),
                    font_size: 16.0,
                    font_weight: scormcraft_core::schema::FontWeight::W600,
                    color: Color::hex("#ffffff"),
                    text_align: TextAlign::Center,
                    ..TextStyle::default()
                };
                Some((text::plain(&text::words(&self.say(label)), &s, self.theme), Sides::default()))
            }
            _ => None,
        }
    }

    /// The box of a block that holds something else, when it has a look of its own.
    fn behind(&mut self, b: &Block, f: &Frame, (w, h): (f64, f64)) {
        let shape = self.surface(b, f, (w, h), "Background");
        if shape.shows() {
            let name = b.base.name.clone().unwrap_or_else(|| "Panel".into());
            let o = self.object(f, &name, (0.0, 0.0, w, h), Kind::Shape(shape));
            self.out.push(o);
        }
    }

    /// Whether a block's box is an oval, and how round its corners are.
    fn corners(&mut self, b: &Block, (w, h): (f64, f64)) -> (bool, f64) {
        let most = w.min(h) / 2.0;
        let r = b.base.border.as_ref().map_or(0.0, |b: &Border| b.radii.as_ref().map_or(b.radius, |r| (r.tl + r.tr + r.br + r.bl) / 4.0));
        match &b.base.clip {
            Some(ClipPath::Preset { shape: ClipPreset::Circle | ClipPreset::Ellipse, .. }) => (true, 0.0),
            Some(ClipPath::Preset { shape: ClipPreset::Pill | ClipPreset::Stadium, .. }) => (false, most),
            Some(ClipPath::Preset { shape: ClipPreset::RoundedRect, params }) => (false, params.as_ref().and_then(|p| p.tl).unwrap_or(16.0).min(most)),
            Some(_) => {
                self.notes.add("Boxes cut to a shape of their own became rectangles");
                (false, r.min(most))
            }
            // Corners as round as the box is a circle, or a pill.
            None if r >= most && (w - h).abs() < 1.0 && r > 0.0 => (true, 0.0),
            None => (false, r.min(most)),
        }
    }

    /// The paint, outline and shadow of a block's box. A picture painted on it goes behind it as an object.
    fn surface(&mut self, b: &Block, f: &Frame, (w, h): (f64, f64), name: &str) -> Shape {
        let base = &b.base;
        let (oval, radius) = self.corners(b, (w, h));
        let current = color::resolve(&self.theme.colors.text, self.theme, BLACK);
        let mut shape = Shape { radius, ..Shape::plain(if oval { Outline::Oval } else { Outline::Rect }) };
        let plain = base.fill.clone().or_else(|| b.kind.default_fill()).map(|c| color::resolve(&c, self.theme, current));
        shape.paint = match &base.background {
            Some(Fill::Image { src, fit, .. }) => {
                self.painted(src, *fit, f, (w, h), (oval, radius), name);
                plain.map(Paint::Solid).filter(|_| false)
            }
            Some(fill) => self.paint(fill),
            None => plain.map(Paint::Solid),
        };
        if let Some(p) = &mut shape.paint {
            p.fade(f.opacity);
        }
        shape.paint = shape.paint.take().filter(|p| !p.is_clear());
        shape.line = base.border.as_ref().filter(|b| b.width > 0.0 && b.style != BorderStyle::None).map(|b| Line {
            color: color::resolve(&b.color, self.theme, current).faded(f.opacity),
            width: b.width,
            style: b.style,
        });
        shape.shadow = base.shadow.iter().chain(&base.shadows).find(|s| !s.inset).map(|s| Shadow {
            color: color::resolve(&s.color, self.theme, current).faded(f.opacity),
            x: s.offset_x,
            y: s.offset_y,
            blur: s.blur,
        });
        shape
    }

    fn paint(&mut self, fill: &Fill) -> Option<Paint> {
        let (angle, stops) = match fill {
            Fill::Solid { color } => return Some(Paint::Solid(color::resolve(color, self.theme, BLACK))),
            Fill::LinearGradient { angle, stops } => (*angle, stops),
            Fill::RadialGradient { stops, .. } | Fill::ConicGradient { stops, .. } => {
                self.notes.add("Round gradients became straight ones");
                (180.0, stops)
            }
            Fill::Image { .. } => return None,
        };
        let stops = stops.iter().map(|s| (s.offset.clamp(0.0, 1.0), color::resolve(&s.color, self.theme, BLACK))).collect();
        Some(Paint::Gradient { angle, stops })
    }

    /// A picture that fills a box, as an object.
    fn painted(&mut self, src: &str, fit: ImageFit, f: &Frame, (w, h): (f64, f64), (oval, radius): (bool, f64), name: &str) {
        let (sx, sy) = f.scale();
        let missing = "Pictures whose file is missing, or in a format the file can't hold, were left out";
        let Some(file) = self.files.get(src, (w * sx, h * sy)) else { return self.notes.add(missing) };
        let (pw, ph) = file.size.unwrap_or((w, h));
        let (box_ratio, ratio) = (w / h.max(1e-6), pw / ph);
        let mut at = (0.0, 0.0, w, h);
        let mut part = (0.0, 0.0, 1.0, 1.0);
        match fit {
            ImageFit::Fill => {}
            ImageFit::Contain => {
                let k = (w / pw).min(h / ph);
                at = ((w - pw * k) / 2.0, (h - ph * k) / 2.0, pw * k, ph * k);
            }
            ImageFit::Cover | ImageFit::Tile => {
                if fit == ImageFit::Tile {
                    self.notes.add("Repeating pictures are shown once");
                }
                part = if ratio > box_ratio { ((1.0 - box_ratio / ratio) / 2.0, 0.0, box_ratio / ratio, 1.0) } else { (0.0, (1.0 - ratio / box_ratio) / 2.0, 1.0, ratio / box_ratio) };
            }
        }
        let t = Treatment { part, side: (at.2 * sx, at.3 * sy), radius: radius * sx, oval, opacity: f.opacity };
        match self.files.treated(&file, src, &t) {
            Some(p) => {
                let o = self.object(f, if name.is_empty() { "Background" } else { name }, at, Kind::Picture(p));
                self.out.push(o);
            }
            None => self.notes.add(missing),
        }
    }

    /// SVG markup as a picture at `at`.
    fn sketch(&mut self, svg: &str, f: &Frame, name: &str, at: (f64, f64, f64, f64)) {
        let (sx, sy) = f.scale();
        match self.files.drawing(svg, (at.2 * sx, at.3 * sy)) {
            Some(p) => {
                let o = self.object(f, name, at, Kind::Picture(p));
                self.out.push(o);
            }
            None => self.notes.add("Drawings that could not be read were left out"),
        }
    }

    /// A block that is a shape.
    fn drawn(&mut self, b: &Block, kind: ShapeKind, f: &Frame, (w, h): (f64, f64), name: &str) {
        let all = (0.0, 0.0, w, h);
        // A path from an imported drawing: the shape is the path, filled.
        if let Some(ClipPath::Path { d }) = &b.base.clip {
            let fill = b.base.fill.clone().or_else(|| b.kind.default_fill()).map_or(BLACK, |c| color::resolve(&c, self.theme, BLACK)).faded(f.opacity);
            let safe: String = d.chars().filter(|c| c.is_ascii_alphanumeric() || " .,-+".contains(*c)).collect();
            let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\"><path d=\"{safe}\" fill=\"#{}\" fill-opacity=\"{}\"/></svg>", fill.hex(), fill.a);
            return self.sketch(&svg, f, if name.is_empty() { "Shape" } else { name }, all);
        }
        let mut shape = self.surface(b, f, (w, h), name);
        let (label, outline) = match kind {
            ShapeKind::Rectangle => ("Rectangle", shape.outline),
            ShapeKind::Circle => ("Oval", Outline::Oval),
            ShapeKind::Triangle => ("Triangle", Outline::Triangle),
            ShapeKind::RightTriangle => ("Triangle", Outline::RightTriangle),
            ShapeKind::Star => ("Star", Outline::Star),
            ShapeKind::Line => ("Line", Outline::Line),
            ShapeKind::Arrow => {
                let (c, a) = match &shape.paint {
                    Some(Paint::Solid(c)) => (c.hex(), c.a),
                    Some(Paint::Gradient { stops, .. }) => stops.first().map_or((BLACK.hex(), 1.0), |s| (s.1.hex(), s.1.a)),
                    None => return,
                };
                let svg = format!(
                    "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\"><path transform=\"scale({} {})\" d=\"M0 35L65 35L65 10L100 50L65 90L65 65L0 65Z\" fill=\"#{c}\" fill-opacity=\"{a}\"/></svg>",
                    w / 100.0,
                    h / 100.0
                );
                return self.sketch(&svg, f, if name.is_empty() { "Arrow" } else { name }, all);
            }
        };
        shape.outline = outline;
        let mut at = all;
        if outline == Outline::Line {
            // The strip through the middle of its box, two pixels thick.
            let color = match &shape.paint {
                Some(Paint::Solid(c)) => *c,
                Some(Paint::Gradient { stops, .. }) => stops.first().map_or(BLACK, |s| s.1),
                None => return,
            };
            shape.line = Some(Line { color, width: 2.0, style: BorderStyle::Solid });
            shape.paint = None;
            at = (0.0, h / 2.0, w, 0.0);
        }
        if shape.shows() {
            let o = self.object(f, if name.is_empty() { label } else { name }, at, Kind::Shape(shape));
            self.out.push(o);
        }
    }

    /// `b` as a state's changes leave it: the ones that change how it looks.
    fn in_state(&self, b: &Block, changes: &BTreeMap<String, serde_json::Value>) -> Option<Block> {
        let mut b = b.clone();
        let mut any = false;
        for (k, v) in changes {
            let s = v.as_str();
            let c = s.and_then(|s| Color::try_from(s).ok());
            let lang = scormcraft_core::LocaleKey::try_from(self.language.as_str()).ok()?;
            match (k.as_str(), &mut b.kind) {
                ("fill", _) if c.is_some() => (b.base.fill, b.base.background) = (c, None),
                ("opacity", _) => b.base.opacity = v.as_f64()?.clamp(0.0, 1.0),
                ("borderColor", _) if c.is_some() => b.base.border.get_or_insert_with(|| Border { width: 1.0, ..Border::default() }).color = c?,
                ("borderWidth", _) => b.base.border.get_or_insert_with(Border::default).width = v.as_f64()?.clamp(0.0, 100.0),
                ("textColor", BlockKind::Text { style, .. }) if c.is_some() => style.color = c?,
                ("textColor", BlockKind::Button { style, .. }) if c.is_some() => style.get_or_insert_with(TextStyle::default).color = c?,
                ("text", BlockKind::Text { content, .. }) => {
                    content.0.insert(lang, s?.to_owned());
                }
                ("label", BlockKind::Button { label, .. }) => {
                    label.0.insert(lang, s?.to_owned());
                }
                ("background", _) => (b.base.background, b.base.fill) = (Some(serde_json::from_value(v.clone()).ok()?), None),
                ("x", _) => b.base.position.x = v.as_f64()?,
                ("y", _) => b.base.position.y = v.as_f64()?,
                ("width", _) => b.base.size.width = v.as_f64()?.max(1.0),
                ("height", _) => b.base.size.height = v.as_f64()?.max(1.0),
                ("src", BlockKind::Image { src, crop, .. }) => (*src, *crop) = (scormcraft_core::MediaSrc::try_from(s?).ok()?, None),
                _ => continue,
            }
            any = true;
        }
        any.then_some(b)
    }

    /// Paints the slide's background: its colour is returned, anything more is objects at the back.
    fn background(&mut self, own: Option<&Background>, stack: Option<(&Vec<BackgroundLayer>, StackMode)>) -> Rgba {
        let theme = self.theme;
        let base = color::resolve(&theme.colors.background, theme, WHITE);
        let themed: Vec<BackgroundLayer> = theme.background_stack.iter().flat_map(|s| s.layers.clone()).collect();
        let layers: Vec<BackgroundLayer> = match stack {
            Some((l, StackMode::Over)) => themed.into_iter().chain(l.iter().cloned()).collect(),
            Some((l, _)) => l.clone(),
            None => match own {
                None => themed,
                Some(bg) => {
                    let color = bg.color.clone().map(|value| BackgroundLayer::Color { value, common: Default::default() });
                    let fit = match bg.fit {
                        BackgroundFit::Cover => ImageFit::Cover,
                        BackgroundFit::Contain => ImageFit::Contain,
                        BackgroundFit::Fill => ImageFit::Fill,
                    };
                    let image = bg.image.clone().map(|src| BackgroundLayer::Image { src, fit, position: "center".into(), scale: 1.0, common: Default::default() });
                    color.into_iter().chain(image).collect()
                }
            },
        };
        let mut at = Rgba { a: 1.0, ..base };
        let (w, h) = self.stage();
        for l in &layers {
            let (BackgroundLayer::Color { common, .. }
            | BackgroundLayer::Gradient { common, .. }
            | BackgroundLayer::Image { common, .. }
            | BackgroundLayer::Pattern { common, .. }
            | BackgroundLayer::Decoration { common, .. }) = l;
            if !common.visible {
                continue;
            }
            let frame = Frame { opacity: common.opacity, ..Frame::stage() };
            let paint = match l {
                BackgroundLayer::Color { value, .. } => {
                    let c = color::resolve(value, theme, BLACK).faded(common.opacity);
                    if self.out.is_empty() {
                        at = color::over(c, at);
                        continue;
                    }
                    Some(Paint::Solid(c))
                }
                BackgroundLayer::Gradient { fill, .. } => self.paint(fill).map(|mut p| {
                    p.fade(common.opacity);
                    p
                }),
                BackgroundLayer::Image { src, fit, .. } => {
                    self.painted(src, *fit, &frame, (w, h), (false, 0.0), "Background");
                    None
                }
                BackgroundLayer::Pattern { .. } | BackgroundLayer::Decoration { .. } => {
                    self.notes.add("Background patterns were left out");
                    None
                }
            };
            if let Some(p) = paint {
                let o = self.object(&frame, "Background", (0.0, 0.0, w, h), Kind::Shape(Shape { paint: Some(p), ..Shape::plain(Outline::Rect) }));
                self.out.push(o);
            }
        }
        at
    }

    /// A question as words on the slide: what it asks and what there is to choose.
    fn question(&mut self, kind: &SlideKind) {
        let (w, h) = self.stage();
        let q = match kind {
            SlideKind::Content => return,
            SlideKind::Quiz { question } => question,
            SlideKind::QuizPool { .. } => return self.notes.add("Slides that draw a question from a pool have no question on them"),
            SlideKind::Results { .. } => return self.notes.add("Results slides kept their objects, not the score"),
        };
        self.notes.add("Questions became text to look at: they need to be built again as questions");
        let choices: Vec<String> = match &q.kind {
            QuestionKind::MultipleChoice { choices, .. } => choices.iter().map(|c| self.say(&c.text)).collect(),
            QuestionKind::TrueFalse { .. } => vec!["True".into(), "False".into()],
            QuestionKind::Matching { pairs } => pairs.iter().map(|p| format!("{} \u{2192} {}", self.say(&p.prompt), self.say(&p.matches))).collect(),
            QuestionKind::FillInBlank { .. } => vec!["____________".into()],
            QuestionKind::DragDrop { items, zones } => items.iter().map(|i| self.say(&i.label)).chain(zones.iter().map(|z| format!("[{}]", self.say(&z.label)))).collect(),
            QuestionKind::Sequence { steps } => steps.iter().map(|s| self.say(&s.text)).collect(),
        };
        let mark = if matches!(q.kind, QuestionKind::MultipleChoice { .. } | QuestionKind::TrueFalse { .. }) { "\u{25CB}  " } else { "" };
        let frame = Frame::stage();
        if let Some(place) = &q.base.placement {
            let style = place.style.clone().unwrap_or_else(|| TextStyle { font_size: (h / 45.0).max(8.0), color: self.theme.colors.text.clone(), ..TextStyle::default() });
            for (c, b) in choices.iter().zip(&place.choices) {
                let shape = Shape { text: text::plain(&format!("{mark}{}", text::words(c)), &style, self.theme), anchor: VerticalAlign::Center, ..Shape::plain(Outline::Rect) };
                let o = self.object(&frame, "Choice", (b.position.x, b.position.y, b.size.width, b.size.height), Kind::Shape(shape));
                self.out.push(o);
            }
            return;
        }
        // A panel at the bottom right, where the player has it, with text
        // small enough for all of it to fit.
        let panel = color::over(color::resolve(&self.theme.colors.surface, self.theme, WHITE), WHITE);
        let ink = if color::is_dark(panel) { "#ffffff" } else { "#111827" };
        let room = w * 0.33;
        let prompt = self.say(&q.base.prompt);
        let mut size = (h / 42.0).max(6.0);
        let rows = loop {
            let pad = size * 0.8;
            let style = TextStyle { font_size: size, color: Color::hex(ink), font_family: "var(--pd-font-body)".into(), ..TextStyle::default() };
            let ask = TextStyle { font_weight: scormcraft_core::schema::FontWeight::W700, ..style.clone() };
            // Some slack: the font may be a wider one than was measured.
            let inner = (room - pad * 2.0) * 0.9;
            let mut rows = Vec::new();
            let text = text::rich(&prompt, &ask, self.theme);
            let mut y = pad;
            let tall = text::measure(&text, inner).1;
            rows.push(("Question", text, y, tall));
            y += tall + pad;
            for c in &choices {
                let text = text::plain(&format!("{mark}{}", text::words(c)), &style, self.theme);
                let tall = text::measure(&text, inner - pad * 2.0).1 + pad;
                rows.push(("Choice", text, y, tall));
                y += tall + pad * 0.6;
            }
            if y < h * 0.95 || size < 7.0 {
                break (rows, y + pad * 0.4, pad);
            }
            size *= 0.92;
        };
        let (rows, tall, pad) = rows;
        let (left, top) = (w * 0.985 - room, (h * 0.975 - tall).max(0.0));
        let edge = Rgba { rgb: if ink == "#ffffff" { [0xff; 3] } else { [0x11, 0x18, 0x27] }, a: 0.35 };
        let back = Shape { paint: Some(Paint::Solid(panel)), line: Some(Line { color: edge, width: 1.0, style: BorderStyle::Solid }), radius: 6.0, ..Shape::plain(Outline::Rect) };
        let o = self.object(&frame, "Question panel", (left, top, room, tall), Kind::Shape(back));
        self.out.push(o);
        for (name, text, y, tall) in rows {
            let mut shape = Shape { text, ..Shape::plain(Outline::Rect) };
            if name == "Choice" {
                shape.line = Some(Line { color: edge, width: 1.0, style: BorderStyle::Solid });
                shape.radius = 5.0;
                shape.anchor = VerticalAlign::Center;
                shape.inset = Sides { left: pad, right: pad, ..Sides::default() };
            }
            let o = self.object(&frame, name, (left + pad, top + y, room - pad * 2.0, tall), Kind::Shape(shape));
            self.out.push(o);
        }
    }
}

impl Shape {
    pub fn plain(outline: Outline) -> Shape {
        Shape { outline, paint: None, line: None, radius: 0.0, shadow: None, text: Vec::new(), anchor: VerticalAlign::Top, inset: Sides::default() }
    }

    fn shows(&self) -> bool {
        self.paint.is_some() || self.line.is_some_and(|l| !l.color.is_clear()) || !self.text.is_empty()
    }

    fn fade_text(&mut self, opacity: f64) {
        for r in self.text.iter_mut().flat_map(|p| &mut p.runs) {
            r.color = r.color.faded(opacity);
        }
    }

    fn scale(&mut self, k: f64) {
        if (k - 1.0).abs() < 1e-6 {
            return;
        }
        self.radius *= k;
        if let Some(l) = &mut self.line {
            l.width *= k;
        }
        if let Some(s) = &mut self.shadow {
            (s.x, s.y, s.blur) = (s.x * k, s.y * k, s.blur * k);
        }
        let i = &mut self.inset;
        (i.top, i.right, i.bottom, i.left) = (i.top * k, i.right * k, i.bottom * k, i.left * k);
        for p in &mut self.text {
            p.before *= k;
            for r in &mut p.runs {
                (r.size, r.spacing) = (r.size * k, r.spacing * k);
            }
        }
    }
}

impl Paint {
    fn fade(&mut self, opacity: f64) {
        match self {
            Paint::Solid(c) => *c = c.faded(opacity),
            Paint::Gradient { stops, .. } => stops.iter_mut().for_each(|s| s.1 = s.1.faded(opacity)),
        }
    }

    fn is_clear(&self) -> bool {
        match self {
            Paint::Solid(c) => c.is_clear(),
            Paint::Gradient { stops, .. } => stops.iter().all(|s| s.1.is_clear()),
        }
    }
}

fn length(objects: &[Object], said: f64) -> f64 {
    let last = objects.iter().map(|o| o.end.unwrap_or(o.start + o.enter.map_or(0.0, |e| e.ms))).fold(0.0, f64::max);
    let most = said.max(last);
    if most > 0.0 { most } else { DEFAULT_LENGTH }
}

fn has_path(b: &Block) -> bool {
    !b.base.motion_paths.is_empty() || b.kind.children().into_iter().any(has_path)
}

pub enum Way {
    In,
    Out,
    Stay,
}

/// Whether an animation brings an object in, takes it out, or neither.
pub fn way(a: AnimationType) -> Way {
    use AnimationType as A;
    match a {
        A::FadeOut | A::ZoomOut | A::BounceOut | A::Shrink | A::SlideOutLeft | A::SlideOutRight | A::SlideOutUp | A::SlideOutDown | A::SpinOut => Way::Out,
        A::None | A::Pulse | A::Shake | A::Spin | A::Float => Way::Stay,
        _ => Way::In,
    }
}
