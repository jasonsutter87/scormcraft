//! An accessibility check of a course against the WCAG level it targets
//! (`course.a11y.wcagLevel`, AA when unset).
//!
//! What it looks for, and the success criterion each finding cites:
//! - **Text alternatives (1.1.1, A):** a picture or SVG with no alt text
//!   that isn't marked decorative.
//! - **Names (4.1.2, A):** a hotspot, slider or dial with no label, and a
//!   button with no text.
//! - **Captions (1.2.2, A):** a video without captions, and slide narration
//!   without subtitles.
//! - **Contrast (1.4.3, AA, and 1.4.6, AAA):** text against what is behind
//!   it. Behind it is its own background, else the last thing drawn under
//!   its middle (a filled shape, the container it is in, and for a layer
//!   the slide below), else the slide's background, else the theme's. Large text (24 px, or 18.66 px
//!   bold) needs 3:1 at AA and 4.5:1 at AAA; other text 4.5:1 and 7:1.
//!   Colours that can't be worked out (gradients, pictures, translucency)
//!   are skipped, not guessed.
//! - **Text size:** text smaller than the course's minimum font size
//!   (`course.a11y.minimumFontSize`), when the course sets one.
//!
//! The check never changes the course; the studio shows the findings with a
//! link to each slide. [`mod@recolor`] groups the contrast ones by colour and
//! changes the colour where the author asks it to.

use scormcraft_core::schema::{DisplayKind, ScreenFilter,
    A11yConfig, BackgroundLayer, SlideMaster, Block, BlockKind, ContainerLayout, Course, Fill, FontWeight, Slide, StackMode, Theme, WcagLevel,
};
use scormcraft_core::Id;

mod recolor;
pub use recolor::{color_problems, hex, recolor, whiten_dark_text, ColorProblem, ProblemText};

/// The kind of problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    AltText,
    Name,
    Captions,
    Contrast,
    TextSize,
    TargetSize,
    CharacterKeys,
    PartContrast,
}

impl Rule {
    /// The WCAG success criterion, as people cite it.
    pub fn criterion(self) -> &'static str {
        match self {
            Rule::AltText => "1.1.1 Non-text content",
            Rule::Name => "4.1.2 Name, role, value",
            Rule::Captions => "1.2.2 Captions",
            Rule::Contrast => "1.4.3 Contrast",
            Rule::TextSize => "Minimum text size",
            Rule::TargetSize => "2.5.8 Target size",
            Rule::CharacterKeys => "2.1.4 Character key shortcuts",
            Rule::PartContrast => "1.4.11 Non-text contrast",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub rule: Rule,
    /// The lowest level that requires it.
    pub level: WcagLevel,
    pub slide: Id,
    pub slide_name: String,
    /// The block, when it is about one.
    pub block: Option<Id>,
    pub message: String,
    /// The colours, for a contrast finding.
    pub colors: Option<LowContrast>,
}

/// Text that is hard to read on what is behind it.
#[derive(Debug, Clone, PartialEq)]
pub struct LowContrast {
    /// The text's colour as the course writes it (it may name a theme colour).
    pub written: String,
    pub text: Rgb,
    pub behind: Rgb,
    /// The ratio it has, and the one it needs.
    pub ratio: f64,
    pub needed: f64,
    /// Some of the words in that colour.
    pub sample: String,
}

/// Everything `course` should fix to meet its target level, slide by slide.
pub fn check(course: &Course) -> Vec<Finding> {
    let config = course.a11y.clone();
    let target = config.as_ref().map_or(WcagLevel::AA, |a| a.wcag_level);
    let mut out = Vec::new();
    for slide in course.slides() {
        check_slide(course, slide, config.as_ref(), target, &mut out);
    }
    out.extend(check_skin(course));
    out.retain(|f| f.level <= target);
    out
}

/// Smallest side of a hot zone, in px on the learner's screen.
const LEAST_TARGET: f64 = 24.0;

/// The player's skin, as it is at the smallest size it is shown. It is on
/// every slide, so what it should fix is told with the first.
pub fn check_skin(course: &Course) -> Vec<Finding> {
    let mut out = Vec::new();
    let (Some(skin), Some(first)) = (course.theme.player.as_ref().and_then(|p| p.skin.as_ref()), course.slides().next()) else { return out };
    let mut find = |rule, level, message, colors| {
        out.push(Finding { rule, level, slide: first.id().clone(), slide_name: "Player skin".into(), block: None, message, colors });
    };
    let least = skin.least_scale();
    for z in &skin.zones {
        let action = z.action.name();
        let side = z.rect.width.min(z.rect.height) * least;
        // A little under is a matter of rounding.
        if side < LEAST_TARGET - 0.01 {
            let needed = (LEAST_TARGET / least).ceil();
            find(Rule::TargetSize, WcagLevel::AA, format!("The \"{action}\" hot zone is only {side:.0} px on a small window. Make it at least {needed} px of the artwork each way."), None);
        }
        for k in z.keys.iter().filter(|k| scormcraft_core::schema::is_character_key(k)) {
            find(Rule::CharacterKeys, WcagLevel::A, format!("The key {k} for \"{action}\" can be pressed by accident, by dictation for one. Use a key like PageDown or F2."), None);
        }
    }
    for d in &skin.displays {
        let Some(behind) = d.background.as_ref().and_then(|b| resolve(b.as_str(), &course.theme)) else { continue };
        let Some(text) = resolve(d.color.as_str(), &course.theme) else { continue };
        let bar = d.shows == DisplayKind::Progress;
        let (ratio, needed) = (contrast(text, behind), if bar { 3.0 } else { 4.5 });
        if ratio < needed {
            let what = if bar { "The progress display's bar" } else { "A display's text" };
            let colors = LowContrast { written: d.color.to_string(), text, behind, ratio, needed, sample: String::new() };
            find(if bar { Rule::PartContrast } else { Rule::Contrast }, WcagLevel::AA, format!("{what} is hard to see on its background: {ratio:.1}:1, and it needs {needed}:1."), Some(colors));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Colours
// ---------------------------------------------------------------------------

/// Red, green and blue, 0 to 255.
pub type Rgb = [f64; 3];

/// A colour and its opacity (0 to 1).
pub fn parse_alpha(s: &str) -> Option<(Rgb, f64)> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let h = |i: usize, n: usize| u8::from_str_radix(&hex[i..i + n], 16).ok().map(f64::from);
        return match hex.len() {
            3 => Some(([h(0, 1)? * 17.0, h(1, 1)? * 17.0, h(2, 1)? * 17.0], 1.0)),
            6 => Some(([h(0, 2)?, h(2, 2)?, h(4, 2)?], 1.0)),
            8 => Some(([h(0, 2)?, h(2, 2)?, h(4, 2)?], h(6, 2)? / 255.0)),
            _ => None,
        };
    }
    if s == "transparent" {
        return Some(([0.0; 3], 0.0));
    }
    let inner = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb("))?.strip_suffix(')')?;
    let p: Vec<f64> = inner.split(',').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
    match p[..] {
        [r, g, b] => Some(([r, g, b], 1.0)),
        [r, g, b, a] => Some(([r, g, b], a.clamp(0.0, 1.0))),
        _ => None,
    }
}

/// `top`, `alpha` opaque, laid over `under`.
fn over(top: Rgb, alpha: f64, under: Rgb) -> Rgb {
    [0, 1, 2].map(|i| top[i] * alpha + under[i] * (1.0 - alpha))
}

/// A colour as a value, following theme references.
fn resolve(c: &str, theme: &Theme) -> Option<Rgb> {
    resolve_alpha(c, theme).filter(|(_, a)| *a >= 1.0).map(|(c, _)| c)
}

/// A colour and its opacity, following theme references.
fn resolve_alpha(c: &str, theme: &Theme) -> Option<(Rgb, f64)> {
    let vars = theme.colors.vars();
    let mut s = c.trim().to_owned();
    for _ in 0..4 {
        match s.strip_prefix("var(--pd-").and_then(|r| r.strip_suffix(')')) {
            Some(key) => s = vars.iter().find(|(k, _)| k == key)?.1.as_str().to_owned(),
            None => break,
        }
    }
    parse_alpha(&s)
}

fn luminance(c: Rgb) -> f64 {
    let lin = |v: f64| {
        let v = v / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// The WCAG contrast ratio of two colours.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    let (hi, lo) = if x > y { (x, y) } else { (y, x) };
    (hi + 0.05) / (lo + 0.05)
}

/// What a block paints behind its content: the player's own order, its
/// `background`, else its `fill`, else its kind's default. `under` is what is
/// behind the block; a translucent paint is laid over it. `Ok(None)` when it
/// paints nothing, `Err` when what it paints can't be worked out.
fn paint(b: &Block, theme: &Theme, under: Option<Rgb>) -> Result<Option<Rgb>, ()> {
    // It starts in a state that is drawn differently.
    let restyled = b.base.states.iter().filter(|s| s.name == b.base.initial_state).filter_map(|s| s.overrides.as_ref());
    if restyled.flatten().any(|(k, _)| matches!(k.as_str(), "fill" | "background")) {
        return Err(());
    }
    let color = match &b.base.background {
        Some(Fill::Solid { color }) => Some(color.clone()),
        Some(_) => return Err(()),
        None => b.base.fill.clone().or_else(|| b.kind.default_fill()),
    };
    if let Some(c) = color {
        let (c, a) = resolve_alpha(c.as_str(), theme).ok_or(())?;
        let a = a * b.base.opacity.clamp(0.0, 1.0);
        if a >= 1.0 {
            return Ok(Some(c));
        }
        if a > 0.0 {
            return under.map(|u| Some(over(c, a, u))).ok_or(());
        }
    }
    // Pictures and the like: whatever they show.
    match b.kind {
        BlockKind::Image { .. } | BlockKind::Svg { .. } | BlockKind::Video { .. } | BlockKind::Embed { .. } | BlockKind::ComponentInstance { .. } => Err(()),
        _ => Ok(None),
    }
}

/// Something already drawn on the slide, where it is on the stage.
struct Painted {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    /// `None`: it paints something that can't be worked out.
    color: Option<Rgb>,
    /// It isn't there until a trigger shows it.
    hidden: bool,
}

/// Where a block is, for telling what is behind it.
#[derive(Clone, Copy)]
enum Place {
    /// Placed freely: its parent's corner on the stage.
    At(f64, f64),
    /// Placed by a row, column or grid, so only what it is in is known.
    InFlow(Option<Rgb>),
}

// ---------------------------------------------------------------------------
// The checks
// ---------------------------------------------------------------------------

fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in html.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn quote(s: &str) -> String {
    let s: String = s.chars().take(40).collect();
    format!("“{s}”")
}

/// What the block's text says, for a message.
fn words(b: &Block) -> String {
    match &b.kind {
        BlockKind::Text { content, .. } => content.0.values().next().map(|h| quote(&plain(h))).unwrap_or_default(),
        _ => b.base.name.clone().map(|n| quote(&n)).unwrap_or_else(|| b.kind.type_name().to_owned()),
    }
}

fn described(b: &Block) -> bool {
    let a = b.base.a11y.as_ref();
    a.is_some_and(|a| a.decorative)
        || a.and_then(|a| a.alt_text.as_ref()).is_some_and(|t| t.0.values().any(|v| !v.trim().is_empty()))
        || a.and_then(|a| a.aria_label.as_ref()).is_some_and(|l| !l.trim().is_empty())
}

/// Fewest dots a letter's size must span to be told apart on a skin's screen.
const DOTS_HIGH: f64 = 12.0;

struct Ctx<'a> {
    theme: &'a Theme,
    slide: &'a Slide,
    min_size: Option<f64>,
    /// What the player's skin does to the slide, and the size of a dot of it
    /// in the slide's px.
    filter: Option<&'a ScreenFilter>,
    dot: Option<f64>,
    target: WcagLevel,
    out: &'a mut Vec<Finding>,
    /// The slide's own colour (`None`: can't be worked out).
    page: Option<Rgb>,
    /// What has been drawn so far, back to front.
    painted: Vec<Painted>,
}

impl Ctx<'_> {
    fn add(&mut self, rule: Rule, level: WcagLevel, block: Option<&Block>, message: String) {
        self.out.push(Finding {
            rule,
            level,
            slide: self.slide.id().clone(),
            slide_name: self.slide.base.name.clone(),
            block: block.map(|b| b.id().clone()),
            message,
            colors: None,
        });
    }

    /// What is behind a block: the last thing drawn under its middle.
    fn behind(&self, b: &Block, at: (f64, f64), hidden: bool) -> Option<Rgb> {
        let (cx, cy) = (at.0 + b.base.size.width / 2.0, at.1 + b.base.size.height / 2.0);
        self.painted
            .iter()
            .rev()
            .find(|p| (hidden || !p.hidden) && cx >= p.x && cx <= p.x + p.width && cy >= p.y && cy <= p.y + p.height)
            .map_or(self.page, |p| p.color)
    }

    fn block(&mut self, b: &Block, place: Place, hidden: bool) {
        let hidden = hidden || b.base.initial_state == "hidden";
        let (behind, at) = match place {
            Place::At(x, y) => {
                let at = (x + b.base.position.x, y + b.base.position.y);
                (self.behind(b, at, hidden), Some(at))
            }
            Place::InFlow(c) => (c, None),
        };
        // What its own text, and anything inside it, is read on.
        let own = paint(b, self.theme, behind);
        let behind = own.map_or(None, |c| c.or(behind));
        if let (Some((x, y)), Ok(Some(_)) | Err(())) = (at, own) {
            if b.base.visible {
                self.painted.push(Painted { x, y, width: b.base.size.width, height: b.base.size.height, color: own.ok().flatten(), hidden });
            }
        }
        let a = b.base.a11y.as_ref();
        let decorative = a.is_some_and(|a| a.decorative);
        match &b.kind {
            BlockKind::Image { alt, .. } if !decorative && !described(b) && alt.0.values().all(|v| v.trim().is_empty()) => {
                self.add(Rule::AltText, WcagLevel::A, Some(b), "A picture has no alt text. Describe it, or mark it decorative.".into())
            }
            BlockKind::Svg { .. } if !decorative && !described(b) => {
                self.add(Rule::AltText, WcagLevel::A, Some(b), "An SVG has no alt text. Describe it, or mark it decorative.".into())
            }
            BlockKind::Hotspot { .. } | BlockKind::Slider { .. } | BlockKind::Dial { .. } if !described(b) => {
                let has_label = match &b.kind {
                    BlockKind::Slider { label, .. } | BlockKind::Dial { label, .. } => label.as_ref().is_some_and(|l| l.0.values().any(|v| !v.trim().is_empty())),
                    _ => false,
                };
                if !has_label {
                    let what = b.kind.type_name();
                    self.add(Rule::Name, WcagLevel::A, Some(b), format!("A {what} has no label, so a screen reader can't say what it is."));
                }
            }
            BlockKind::Chart { title, .. } if !decorative && !described(b) && title.as_ref().is_none_or(|t| t.0.values().all(|v| v.trim().is_empty())) => {
                self.add(Rule::Name, WcagLevel::A, Some(b), "A chart has no title, so a screen reader can't say what its numbers are.".into())
            }
            BlockKind::Button { label, .. } if label.0.values().all(|v| plain(v).is_empty()) && !described(b) => {
                self.add(Rule::Name, WcagLevel::A, Some(b), "A button has no text.".into())
            }
            BlockKind::Video { captions, .. } if !decorative && captions.as_ref().is_none_or(|c| c.is_empty()) => {
                self.add(Rule::Captions, WcagLevel::A, Some(b), "A video has no captions.".into())
            }
            BlockKind::Text { content, style } if !decorative && content.0.values().any(|h| !plain(h).is_empty()) => {
                let size = style.font_size;
                if let Some(min) = self.min_size.filter(|m| size < *m) {
                    self.add(Rule::TextSize, WcagLevel::A, Some(b), format!("Text {} is {size} px, under the course's minimum of {min} px.", words(b)));
                }
                if let Some(least) = self.dot.map(|d| d * DOTS_HIGH).filter(|m| size < *m) {
                    self.add(Rule::TextSize, WcagLevel::A, Some(b), format!("Text {} is {size} px, too small for the size of the dots on the player skin's screen. Make it {} px, or the dots smaller.", words(b), least.ceil()));
                }
                // Each colour its words are written in, once.
                let mut seen: Vec<&str> = Vec::new();
                let runs: Vec<(Option<String>, String)> = content.0.values().flat_map(|h| recolor::runs(h)).collect();
                for (written, sample) in runs.iter().map(|(c, t)| (c.as_deref().unwrap_or(style.color.as_str()), t)) {
                    if seen.contains(&written) {
                        continue;
                    }
                    seen.push(written);
                    let (Some(fg), Some(bg)) = (resolve(written, self.theme), behind) else { continue };
                    let bold = matches!(style.font_weight, FontWeight::W700 | FontWeight::W800 | FontWeight::W900);
                    let large = size >= 24.0 || (size >= 18.66 && bold);
                    let ratio = contrast(fg, bg);
                    let (aa, aaa) = if large { (3.0, 4.5) } else { (4.5, 7.0) };
                    let says = quote(sample);
                    let needed = if ratio < aa {
                        self.add(Rule::Contrast, WcagLevel::AA, Some(b), format!("Text {says} has a contrast of {ratio:.1}:1; it needs {aa}:1."));
                        aa
                    } else if ratio < aaa && self.target == WcagLevel::AAA {
                        self.add(Rule::Contrast, WcagLevel::AAA, Some(b), format!("Text {says} has a contrast of {ratio:.1}:1; AAA needs {aaa}:1."));
                        aaa
                    } else {
                        // Read well enough, but not as the skin's screen shows it.
                        if let Some(f) = self.filter.filter(|f| !f.shades.is_empty()) {
                            let shown = contrast(f.shown(fg), f.shown(bg));
                            if shown < aa {
                                self.add(Rule::Contrast, WcagLevel::AA, Some(b), format!("Text {says} has a contrast of {shown:.1}:1 with the player skin's screen filter; it needs {aa}:1. Change its colour or the filter's shades."));
                            }
                        }
                        continue;
                    };
                    let colors = LowContrast { written: written.to_owned(), text: fg, behind: bg, ratio, needed, sample: sample.chars().take(60).collect() };
                    self.out.last_mut().expect("just added").colors = Some(colors);
                }
            }
            _ => {}
        }
        match (&b.kind, at) {
            // In a flow layout (row, column, grid) children are placed by the
            // layout, not at their stored positions, so they don't overlap.
            (BlockKind::Container { children, layout: ContainerLayout::Free, .. } | BlockKind::Group { children }, Some((x, y))) => {
                self.blocks(children, Place::At(x, y), hidden)
            }
            (BlockKind::ScrollPanel { inner_blocks, .. }, Some((x, y))) => self.blocks(inner_blocks, Place::At(x, y), hidden),
            (BlockKind::Container { children, .. } | BlockKind::Group { children }, _) => self.blocks(children, Place::InFlow(behind), hidden),
            (BlockKind::ScrollPanel { inner_blocks, .. }, _) => self.blocks(inner_blocks, Place::InFlow(behind), hidden),
            _ => {}
        }
    }

    /// Siblings, back to front: by layer order, then as listed.
    fn blocks(&mut self, blocks: &[Block], place: Place, hidden: bool) {
        let mut order: Vec<&Block> = blocks.iter().collect();
        order.sort_by_key(|b| b.base.layer_order);
        for b in order {
            self.block(b, place, hidden);
        }
    }
}

/// The colour to give new words on `slide`, when `usual` can't be read on
/// its background: the theme's background or text colour, else white.
/// `None` when `usual` will do, or a picture or gradient is behind it.
pub fn text_color_on(course: &Course, slide: &Slide, usual: &scormcraft_core::Color) -> Option<scormcraft_core::Color> {
    const NEEDED: f64 = 4.5;
    let theme = &course.theme;
    let page = page_color(slide, master_of(course, slide), theme)?;
    let reads = |c: &str| resolve(c, theme).is_some_and(|c| contrast(c, page) >= NEEDED);
    if reads(usual.as_str()) {
        return None;
    }
    let found = ["var(--pd-background)", "var(--pd-text)", "#ffffff"].into_iter().find(|c| reads(c))?;
    scormcraft_core::Color::try_from(found.to_owned()).ok()
}

/// The slide's own colour, from the same layers the player paints: the
/// slide's stack (over the theme's, when it says so), else its background,
/// else its master's, else the theme's stack, all over the theme's background colour. `None`
/// when a picture or gradient is on it.
fn page_color(slide: &Slide, master: Option<&SlideMaster>, theme: &Theme) -> Option<Rgb> {
    let base = resolve(theme.colors.background.as_str(), theme);
    let from_theme = || theme.background_stack.iter().flat_map(|t| &t.layers);
    let layers: Vec<&BackgroundLayer> = match (&slide.base.background_stack, slide.base.background.as_ref().or(master.and_then(|m| m.background.as_ref()))) {
        (Some(s), _) if s.mode == StackMode::Over => from_theme().chain(&s.layers).collect(),
        (Some(s), _) => s.layers.iter().collect(),
        (None, Some(bg)) if bg.image.is_some() => return None,
        (None, Some(bg)) => return bg.color.as_ref().map_or(base, |c| over_page(c.as_str(), 1.0, base, theme)),
        (None, None) => from_theme().collect(),
    };
    layers.into_iter().fold(base, |under, layer| match layer {
        BackgroundLayer::Color { common, .. } if !common.visible => under,
        BackgroundLayer::Color { value, common } => over_page(value.as_str(), common.opacity, under, theme),
        _ => None,
    })
}

fn master_of<'a>(course: &'a Course, slide: &Slide) -> Option<&'a SlideMaster> {
    let id = slide.base.slide_master_id.as_ref()?;
    course.slide_masters.iter().find(|m| &m.id == id)
}

fn over_page(color: &str, opacity: f64, under: Option<Rgb>, theme: &Theme) -> Option<Rgb> {
    let (c, a) = resolve_alpha(color, theme)?;
    let a = a * opacity.clamp(0.0, 1.0);
    if a >= 1.0 { Some(c) } else { under.map(|u| over(c, a, u)) }
}

fn check_slide(course: &Course, slide: &Slide, config: Option<&A11yConfig>, target: WcagLevel, out: &mut Vec<Finding>) {
    let theme = &course.theme;
    let master = master_of(course, slide);
    let page = page_color(slide, master, theme);
    let skin = theme.player.as_ref().and_then(|p| p.skin.as_ref());
    let filter = skin.and_then(|s| s.filter.as_ref());
    let dot = skin.zip(filter.and_then(|f| f.pixels)).map(|(s, dot)| {
        let stage = course.stage_size;
        dot / (s.screen.width / f64::from(stage.width)).min(s.screen.height / f64::from(stage.height))
    });
    let mut ctx = Ctx { theme, slide, min_size: config.map(|c| c.minimum_font_size), filter, dot, target, out, page, painted: Vec::new() };
    if slide.base.audio.as_ref().is_some_and(|a| !a.src.is_empty() && a.captions.values().all(|c| c.is_empty())) {
        ctx.add(Rule::Captions, WcagLevel::A, None, "The slide's narration has no subtitles.".into());
    }
    if let Some(m) = master {
        // Drawn behind the slide's own. What is wrong on a master isn't this
        // slide's to fix, so only what it paints counts.
        let found = ctx.out.len();
        ctx.blocks(&m.blocks, Place::At(0.0, 0.0), false);
        ctx.out.truncate(found);
    }
    ctx.blocks(&slide.base.blocks, Place::At(0.0, 0.0), false);
    let base = ctx.painted.len();
    for layer in &slide.base.layers {
        // A layer is drawn over the slide. One that dims it, covers part of
        // it or hides its objects isn't on what the slide shows.
        let covers_part = layer.is_dialog || layer.width_pct.is_some() || layer.height_pct.is_some();
        ctx.page = if covers_part { None } else { page };
        let under = std::mem::take(&mut ctx.painted);
        if !covers_part && !layer.hide_base_objects {
            ctx.painted = under;
            ctx.blocks(&layer.blocks, Place::At(0.0, 0.0), false);
            ctx.painted.truncate(base);
        } else {
            ctx.blocks(&layer.blocks, Place::At(0.0, 0.0), false);
            ctx.painted = under;
        }
    }
}

/// `course` as the player shows it: text under the course's minimum size
/// (`course.a11y.minimumFontSize`, when the course sets accessibility) is
/// raised to it, on slides, layers, masters and components.
pub fn enforce_minimum_text(course: &mut Course) {
    let Some(min) = course.a11y.as_ref().map(|a| a.minimum_font_size) else { return };
    fn raise(blocks: &mut [Block], min: f64) {
        for b in blocks {
            match &mut b.kind {
                BlockKind::Text { style, .. } if style.font_size < min => style.font_size = min,
                BlockKind::Group { children } | BlockKind::Container { children, .. } => raise(children, min),
                BlockKind::ScrollPanel { inner_blocks, .. } => raise(inner_blocks, min),
                _ => {}
            }
        }
    }
    for slide in course.scenes.iter_mut().flat_map(|s| s.slides.iter_mut()) {
        raise(&mut slide.base.blocks, min);
        for layer in &mut slide.base.layers {
            raise(&mut layer.blocks, min);
        }
    }
    for m in &mut course.slide_masters {
        raise(&mut m.blocks, min);
    }
    for c in &mut course.components {
        raise(&mut c.blocks, min);
    }
}

#[cfg(test)]
mod tests;
