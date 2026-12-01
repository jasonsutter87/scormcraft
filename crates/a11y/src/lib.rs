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
//!   it. Behind it is its own background, else the container it is in,
//!   else a filled shape under it on a freely placed slide, else the
//!   slide's background, else the theme's. Large text (24 px, or 18.66 px
//!   bold) needs 3:1 at AA and 4.5:1 at AAA; other text 4.5:1 and 7:1.
//!   Colours that can't be worked out (gradients, pictures, translucency)
//!   are skipped, not guessed.
//! - **Text size:** text smaller than the course's minimum font size
//!   (`course.a11y.minimumFontSize`), when the course sets one.
//!
//! It never changes the course; the studio shows the findings with a link
//! to each slide.

use scormcraft_core::schema::{ContainerLayout, 
    A11yConfig, Block, BlockKind, Course, Fill, FontWeight, Slide, Theme, WcagLevel,
};
use scormcraft_core::{Color, Id};

/// The kind of problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    AltText,
    Name,
    Captions,
    Contrast,
    TextSize,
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
}

/// Everything `course` should fix to meet its target level, slide by slide.
pub fn check(course: &Course) -> Vec<Finding> {
    let config = course.a11y.clone();
    let target = config.as_ref().map_or(WcagLevel::AA, |a| a.wcag_level);
    let mut out = Vec::new();
    for slide in course.slides() {
        check_slide(course, slide, config.as_ref(), target, &mut out);
    }
    out.retain(|f| f.level <= target);
    out
}

// ---------------------------------------------------------------------------
// Colours
// ---------------------------------------------------------------------------

type Rgb = [f64; 3];

/// A colour and its opacity (0 to 1).
fn parse_alpha(s: &str) -> Option<(Rgb, f64)> {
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
fn resolve(c: &Color, theme: &Theme) -> Option<Rgb> {
    resolve_alpha(c, theme).filter(|(_, a)| *a >= 1.0).map(|(c, _)| c)
}

/// A colour and its opacity, following theme references.
fn resolve_alpha(c: &Color, theme: &Theme) -> Option<(Rgb, f64)> {
    let vars = theme.colors.vars();
    let mut s = c.as_str().to_owned();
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

/// What a block paints behind its content, when it is one known colour: a
/// translucent fill is laid over `under`, what is behind the block.
/// `Err` when it paints something that can't be worked out.
fn paint(b: &Block, theme: &Theme, under: Option<Rgb>) -> Option<Result<Rgb, ()>> {
    let color = |c: &Color| match resolve_alpha(c, theme) {
        Some((c, a)) if a >= 1.0 => Ok(c),
        Some((c, a)) => under.map(|u| over(c, a, u)).ok_or(()),
        None => Err(()),
    };
    if let Some(bg) = &b.base.background {
        return Some(match bg {
            Fill::Solid { color: c } => color(c),
            _ => Err(()),
        });
    }
    let fills = matches!(b.kind, BlockKind::Shape { .. } | BlockKind::Container { .. } | BlockKind::Button { .. });
    match (&b.base.fill, fills) {
        (Some(c), true) => Some(color(c)),
        _ => None,
    }
}

fn contains(outer: &Block, inner: &Block) -> bool {
    let (o, i) = (&outer.base, &inner.base);
    let (cx, cy) = (i.position.x + i.size.width / 2.0, i.position.y + i.size.height / 2.0);
    cx >= o.position.x && cx <= o.position.x + o.size.width && cy >= o.position.y && cy <= o.position.y + o.size.height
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

struct Ctx<'a> {
    theme: &'a Theme,
    slide: &'a Slide,
    min_size: Option<f64>,
    target: WcagLevel,
    out: &'a mut Vec<Finding>,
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
        });
    }

    /// One block, with what is behind it (`None`: can't be worked out).
    fn block(&mut self, b: &Block, behind: Option<Rgb>) {
        // A block that paints its own background (a badge) is read on that.
        let behind = match paint(b, self.theme, behind) {
            Some(Ok(c)) if matches!(b.kind, BlockKind::Text { .. }) => Some(c),
            Some(Err(())) if matches!(b.kind, BlockKind::Text { .. }) => None,
            _ => behind,
        };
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
                if let (Some(fg), Some(bg)) = (resolve(&style.color, self.theme), behind) {
                    let bold = matches!(style.font_weight, FontWeight::W700 | FontWeight::W800 | FontWeight::W900);
                    let large = size >= 24.0 || (size >= 18.66 && bold);
                    let ratio = contrast(fg, bg);
                    let (aa, aaa) = if large { (3.0, 4.5) } else { (4.5, 7.0) };
                    if ratio < aa {
                        self.add(Rule::Contrast, WcagLevel::AA, Some(b), format!("Text {} has a contrast of {ratio:.1}:1; it needs {aa}:1.", words(b)));
                    } else if ratio < aaa && self.target == WcagLevel::AAA {
                        self.add(Rule::Contrast, WcagLevel::AAA, Some(b), format!("Text {} has a contrast of {ratio:.1}:1; AAA needs {aaa}:1.", words(b)));
                    }
                }
            }
            _ => {}
        }
        // Children: inside this block, over what it paints.
        let here = match paint(b, self.theme, behind) {
            Some(Ok(c)) => Some(c),
            Some(Err(())) => None,
            None => behind,
        };
        match &b.kind {
            // In a flow layout (row, column, grid) children are placed by the
            // layout, not at their stored positions, so they don't overlap.
            BlockKind::Container { children, layout, .. } => self.blocks(children, here, *layout == ContainerLayout::Free),
            BlockKind::Group { children } => self.blocks(children, here, true),
            BlockKind::ScrollPanel { inner_blocks, .. } => self.blocks(inner_blocks, here, true),
            _ => {}
        }
    }

    /// Siblings, back to front: each sits on what is behind the group, or,
    /// where they are placed freely (`free`), on a filled sibling drawn
    /// before it and under its middle.
    fn blocks(&mut self, blocks: &[Block], behind: Option<Rgb>, free: bool) {
        for (i, b) in blocks.iter().enumerate() {
            let mut under = behind;
            for prev in blocks[..i].iter().rev().filter(|_| free) {
                if contains(prev, b) {
                    if let Some(p) = paint(prev, self.theme, behind) {
                        under = p.ok();
                        break;
                    }
                }
            }
            self.block(b, under);
        }
    }
}

fn check_slide(course: &Course, slide: &Slide, config: Option<&A11yConfig>, target: WcagLevel, out: &mut Vec<Finding>) {
    let theme = &course.theme;
    let page = match slide.base.background.as_ref().and_then(|b| b.color.as_ref()) {
        Some(c) => resolve(c, theme),
        None if slide.base.background.as_ref().is_some_and(|b| b.image.is_some()) => None,
        None => resolve(&theme.colors.background, theme),
    };
    let mut ctx = Ctx { theme, slide, min_size: config.map(|c| c.minimum_font_size), target, out };
    if slide.base.audio.as_ref().is_some_and(|a| !a.src.is_empty() && a.captions.values().all(|c| c.is_empty())) {
        ctx.add(Rule::Captions, WcagLevel::A, None, "The slide's narration has no subtitles.".into());
    }
    ctx.blocks(&slide.base.blocks, page, true);
    for layer in &slide.base.layers {
        ctx.blocks(&layer.blocks, page, true);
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
