//! How much of a drawing a filter works on, and how far it reaches: what
//! makes one use of it cheap or dear. Whatever can't be told counts as the
//! whole drawing.

use roxmltree::Node;
use std::cell::Cell;
use std::rc::Rc;

/// Most elements and bytes of outlines read to find sizes, in one drawing.
const MAX_READ: usize = 4_000_000;

/// What the analysis of a drawing may spend at most, with no elements and no
/// bytes: the most that [`MAX_READ`] lets it read, as it always could.
const WORK_BASE: u64 = MAX_READ as u64;
/// What it may spend more for each element, and for each byte of the file.
const WORK_PER_NODE: u64 = 64;
const WORK_PER_BYTE: u64 = 8;

/// The one budget for the work of weighing a drawing: every pass that does
/// more than a look at each element or byte once (a walk of a subtree for each
/// reference, a selector matched to its elements, a sheet read again) spends
/// from it as it goes, one unit for each element, byte, or match. The ceiling
/// grows with the size of the file, so no input makes the analysis do more
/// than a fixed multiple of its length; past it the drawing is refused, not
/// worked out. This is what keeps the checker itself from being the thing a
/// crafted upload burns CPU on, whichever pass it aims at.
pub(super) struct Work {
    left: Cell<u64>,
    broke: Cell<bool>,
}

impl Work {
    /// The budget for a drawing of `nodes` elements in `bytes` of markup, or
    /// `tighten` if that is less.
    pub(super) fn new(nodes: usize, bytes: usize, tighten: u64) -> Rc<Self> {
        let ceiling = WORK_BASE.saturating_add((nodes as u64).saturating_mul(WORK_PER_NODE)).saturating_add((bytes as u64).saturating_mul(WORK_PER_BYTE)).min(tighten);
        Rc::new(Self { left: Cell::new(ceiling), broke: Cell::new(false) })
    }

    /// Pays for `n` units; `None` once there are none left, for good.
    pub(super) fn spend(&self, n: usize) -> Option<()> {
        match self.left.get().checked_sub(n as u64) {
            Some(left) => {
                self.left.set(left);
                Some(())
            }
            None => {
                self.left.set(0);
                self.broke.set(true);
                None
            }
        }
    }

    /// `None` once the budget has run out, whoever it was that spent it.
    pub(super) fn check(&self) -> Option<()> {
        (!self.broke.get()).then_some(())
    }
}

/// What [`Areas::drawn`] finds.
pub(super) struct Drawn {
    /// The share of the drawing the shape covers.
    pub covers: f64,
    /// How long its outline is, in widths and heights of the drawing.
    pub line: f64,
    /// The same in its own units; the largest number when it can't be told.
    pub length: f64,
}

pub(super) struct Areas {
    /// The drawing's width and height in its own units.
    size: Option<(f64, f64)>,
    /// How much larger each element is drawn than it is written, at most.
    scales: Vec<Option<f64>>,
    left: Cell<usize>,
    work: Rc<Work>,
    /// The widest line of the drawing, as written.
    line: f64,
    /// How many numbers outlines given by styles have: any path may have them.
    styled: f64,
    /// Which elements styles and animations give another size, whether that
    /// may be any, and whether a shape is among them.
    sized: Vec<bool>,
    any_size: bool,
    resized: bool,
    /// Something is made larger by a style or an animation.
    grown: bool,
    /// How much larger parts shown again may be, at most, with `raw` how much
    /// larger each is drawn where it is written.
    boost: Option<f64>,
    raw: Vec<Option<f64>>,
    /// The longest side a style or an animation gives a shape.
    given: Option<f64>,
    views: Option<(f64, f64)>,
    /// The largest letters of the drawing, as written.
    font: f64,
}

/// Pixels across and down a window, together.
const WINDOW: f64 = 2_080.0;
/// No line is wider than this many of them.
const WIDE: f64 = 1_500.0;
/// A round or square cap paints a disc as wide as the line at each subpath;
/// the browser draws every one, so the cost grows with the subpaths and the
/// square of the width. This many such disc-pixels take as long as one
/// element, as timed in Chrome.
const CAPS: f64 = 225_000.0;

/// A number as browsers read one; they ignore what has any other form.
pub(super) fn number(v: &str) -> Option<f64> {
    let v = v.trim_matches(|c: char| c.is_ascii_whitespace());
    let dot = v.split_once('.').is_none_or(|(_, after)| after.starts_with(|c: char| c.is_ascii_digit()));
    let known = v.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'-' | b'+' | b'e' | b'E'));
    v.parse().ok().filter(|n: &f64| dot && known && n.is_finite())
}

/// The shortest and longest side of what `%` may be a share of: the drawing
/// or one inside it. `None` when that can't be told.
pub(super) fn views(nodes: &[Node]) -> Option<(f64, f64)> {
    let (mut least, mut most) = (f64::INFINITY, 0.0f64);
    for (i, n) in nodes.iter().enumerate() {
        let sides = match n.attribute("viewBox") {
            Some(v) => numbers(v).filter(|n| n.len() == 4).map(|n| (n[2], n[3]))?,
            None if i == 0 || n.tag_name().name() == "svg" => (units(n.attribute("width")?)?, units(n.attribute("height")?)?),
            None => continue,
        };
        if sides.0 <= 0.0 || sides.1 <= 0.0 {
            return None;
        }
        least = least.min(sides.0.min(sides.1));
        most = most.max(sides.0.max(sides.1));
    }
    Some((least, most))
}

/// The largest letters an attribute or a style gives; endless when that can't
/// be told.
fn largest_font(nodes: &[Node], sheets: &[String]) -> f64 {
    let size = |v: &str, bare: bool| {
        let v = v.split([';', '}', '!']).next().unwrap_or_default();
        if v.contains('(') || v.contains("larger") {
            return f64::INFINITY;
        }
        v.split(|c: char| c.is_whitespace() || matches!(c, '/' | ',')).filter(|p| p.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | '+'))).map(|p| {
            let (p, by) = match (p.strip_suffix("px"), p.strip_suffix("pt")) {
                (Some(p), _) => (p, 1.0),
                (_, Some(p)) => (p, 1.4),
                // A share of those around makes nothing larger.
                _ if ["rem", "em", "%"].iter().find_map(|u| p.strip_suffix(u)).and_then(number).is_some_and(|n| n <= if p.ends_with('%') { 100.0 } else { 1.0 }) => return 0.0,
                // The weight of the letters, or the height of a line.
                _ if !bare && number(p).is_some() => return 0.0,
                _ => (p, 1.0),
            };
            number(p).map_or(f64::INFINITY, |n| n * by)
        }).fold(0.0, f64::max)
    };
    let in_css = |css: &str| {
        let css = css.to_ascii_lowercase();
        if css.contains('\\') || css.contains("size-adjust") || css.contains("/*") && css.contains("font") {
            return f64::INFINITY;
        }
        css.split("font").skip(1).filter_map(|v| {
            let bare = v.starts_with("-size");
            let v = v.strip_prefix("-size").unwrap_or(v).trim_start();
            v.strip_prefix(':').map(|v| size(v, bare))
        }).fold(0.0, f64::max)
    };
    let of = |n: &Node| n.attribute("font-size").map_or(0.0, |v| size(v, true)).max(n.attribute("style").map_or(0.0, in_css));
    // The largest that has a name.
    nodes.iter().map(of).chain(sheets.iter().map(|s| in_css(s))).fold(48.0, f64::max)
}

/// How many numbers a text has, at least.
pub(super) fn numbers_in(v: &str) -> usize {
    let (mut n, mut inside, mut dot) = (0, false, false);
    for c in v.bytes() {
        let starts = match c {
            b'0'..=b'9' => !inside,
            b'.' => !inside || dot,
            b'e' | b'E' if inside => continue,
            _ => {
                inside = false;
                continue;
            }
        };
        if starts {
            n += 1;
            dot = false;
        }
        inside = true;
        dot |= c == b'.';
    }
    n
}

/// The widest `stroke-width` in an attribute or a style; endless when one
/// can't be read. `font` is the size of the largest letters.
fn widest_line(nodes: &[Node], sheets: &[String], font: f64, views: Option<(f64, f64)>) -> f64 {
    let width = |v: &str| {
        let v = v.split([';', '}', '!']).next().unwrap_or_default().trim();
        match (v.strip_suffix("em"), v.strip_suffix('%')) {
            (Some(v), _) => number(v.strip_suffix('r').unwrap_or(v)).map(|v| v * font),
            (_, Some(v)) => number(v).zip(views).map(|(v, (_, most))| v / 100.0 * most),
            _ => units(v),
        }
        .map_or(f64::INFINITY, f64::abs)
    };
    let in_css = |css: &str| {
        if css.contains('\\') {
            return f64::INFINITY;
        }
        let css = css.to_ascii_lowercase();
        let lines = css.split("stroke-width").skip(1).map(|v| width(v.trim_start().strip_prefix(':').unwrap_or(v)));
        // The outline of letters, with its colour.
        let letters = css.split("text-stroke").skip(1).filter_map(|v| v.trim_start().strip_prefix(':')).flat_map(|v| {
            let v = v.split([';', '}', '!']).next().unwrap_or_default();
            let odd = ["var(", "calc(", "min(", "max(", "clamp("].iter().any(|f| v.contains(f));
            let given = v.split_whitespace().filter(|p| p.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | '+'))).map(width);
            given.chain(odd.then_some(f64::INFINITY)).collect::<Vec<_>>()
        });
        lines.chain(letters).fold(1.0, f64::max)
    };
    let of = |n: &Node| n.attribute("stroke-width").map_or(1.0, width).max(n.attribute("style").map_or(1.0, in_css));
    nodes.iter().map(of).chain(sheets.iter().map(|s| in_css(s))).fold(1.0, f64::max)
}

/// Properties that give a shape another size or outline.
pub(super) const SIZES: [&str; 11] = ["width", "height", "x", "y", "r", "rx", "ry", "cx", "cy", "d", "all"];

fn is_shape(name: &str) -> bool {
    matches!(name, "path" | "rect" | "circle" | "ellipse" | "line" | "polygon" | "polyline" | "image")
}

/// Growing more than this is taken as unknown.
const LARGEST: f64 = 1e6;

/// What styles and animations do to the size of each element.
pub(super) struct Looks {
    /// It has another size than its attributes say.
    pub sized: Vec<bool>,
    /// Any element may have.
    pub any_size: bool,
    /// How much larger it may be; `None` when that can't be told.
    grows: Vec<Option<f64>>,
    /// The same for every element.
    pub all: Option<f64>,
    /// Something may take the place of what its `transform` says.
    pub turned: Vec<bool>,
    pub all_turned: bool,
    /// It has a line around it, or everything may have.
    pub stroked: Vec<bool>,
    pub all_stroked: bool,
    /// The longest side given to a shape, in units and in shares of 1.
    given: Option<(f64, f64)>,
    /// The widest line an animation gives.
    line: f64,
    /// An animation changes the size of letters.
    letters: bool,
}

impl Looks {
    pub(super) fn new(n: usize) -> Self {
        Self { sized: vec![false; n], any_size: false, grows: vec![Some(1.0); n], all: Some(1.0), turned: vec![false; n], all_turned: false, stroked: vec![false; n], all_stroked: false, given: Some((0.0, 0.0)), line: 1.0, letters: false }
    }

    pub(super) fn grow(&mut self, i: usize, by: Option<f64>) {
        // Rules replace each other, so this is more than they do together.
        self.grows[i] = self.grows[i].zip(by).map(|(a, b)| a * b.max(1.0)).filter(|g| *g < LARGEST);
    }

    /// Some shape has this for its `property`.
    pub(super) fn give(&mut self, property: &str, value: &str) {
        self.given = self.given.and_then(|(length, share)| match (property, value.trim().strip_suffix('%')) {
            ("x" | "y" | "cx" | "cy", _) => Some((length, share)),
            ("d" | "all", _) => None,
            _ if matches!(value.trim(), "auto" | "0") => Some((length, share)),
            (_, Some(v)) => Some((length, share.max(number(v)?.abs() / 100.0))),
            _ => Some((length.max(units(value)?.abs()), share)),
        });
    }

    /// What the animation `n` does to the element it is in.
    pub(super) fn animated(&mut self, n: &Node, of: Option<(usize, Node)>) {
        let values = || ["values", "to", "from", "by"].iter().filter_map(|a| n.attribute(*a));
        let what = n.attribute("attributeName").unwrap_or_default().trim();
        let elsewhere = n.attributes().any(|a| a.name() == "href");
        let target = of.filter(|_| !elsewhere);
        let goes_on = super::drawing::goes_on(n);
        match (n.tag_name().name(), what) {
            ("animateMotion", _) => {}
            ("animateTransform", _) => {
                let by = match n.attribute("type").unwrap_or("translate") {
                    "translate" | "rotate" => Some(1.0),
                    _ if goes_on => None,
                    // `by` adds to what is there.
                    "scale" => values().flat_map(|v| v.split(';')).try_fold(1.0, |most, v| Some(numbers(v)?.into_iter().fold(0.0, |m: f64, n| m.max(n.abs())) + most)),
                    _ => None,
                };
                match target {
                    Some((i, _)) => self.turned[i] = true,
                    None => self.all_turned = true,
                }
                match target {
                    Some((i, _)) => self.grow(i, by),
                    None if by == Some(1.0) => {}
                    None => self.all = None,
                }
            }
            (_, "stroke-width") if goes_on => self.line = f64::INFINITY,
            (_, "stroke-width") => self.line = values().flat_map(|v| v.split(';')).map(|v| units(v).map_or(f64::INFINITY, f64::abs)).fold(self.line, f64::max),
            (_, "stroke") => self.all_stroked = true,
            // These change no sizes, or are read elsewhere.
            (_, "opacity" | "fill" | "fill-opacity" | "stroke-opacity" | "stroke-dashoffset" | "stroke-dasharray" | "visibility" | "display" | "stop-color" | "stop-opacity" | "offset" | "d" | "points") => {}
            _ => {
                self.letters |= what.starts_with("font");
                if goes_on || n.has_attribute("by") || !SIZES.contains(&what) {
                    self.given = None;
                } else {
                    values().flat_map(|v| v.split(';')).for_each(|v| self.give(what, v));
                }
                match target {
                Some((i, t)) if is_shape(t.tag_name().name()) || t.tag_name().name() == "text" => self.sized[i] = true,
                _ => {
                    self.all = None;
                    self.any_size = true;
                }
                }
            }
        }
    }
}

/// Every number in a list; `None` when one has a unit or can't be read.
fn numbers(v: &str) -> Option<Vec<f64>> {
    if v.contains(',') && v.split(',').any(|p| p.trim().is_empty()) {
        return None;
    }
    v.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()).map(number).collect()
}

/// [`growth`] of a `transform` attribute. Browsers ignore one that isn't
/// written as it should be, so that makes nothing smaller.
fn own_growth(transform: &str) -> Option<f64> {
    let exact = || {
        let mut rest = transform.trim();
        let mut first = true;
        while let Some((name, after)) = rest.split_once('(') {
            let name = if first { name } else { name.trim_start().strip_prefix(',').unwrap_or(name) };
            let (args, after) = after.split_once(')')?;
            let n = numbers(args)?.len();
            if !matches!((name.trim(), n), ("translate" | "scale", 1 | 2) | ("rotate", 1 | 3) | ("matrix", 6)) {
                return None;
            }
            (rest, first) = (after, false);
        }
        rest.trim().is_empty().then_some(())
    };
    growth(transform).map(|g| if g < 1.0 && exact().is_none() { 1.0 } else { g })
}

/// The most a `transform` makes a length grow.
pub(super) fn growth(transform: &str) -> Option<f64> {
    let mut by = 1.0;
    let mut rest = transform.trim();
    while !rest.is_empty() {
        let (name, after) = rest.split_once('(')?;
        let (args, after) = after.split_once(')')?;
        let name = name.trim().trim_start_matches(',').trim();
        // With any unit, these move and turn.
        if matches!(name, "translate" | "translateX" | "translateY" | "translatex" | "translatey" | "rotate" | "rotateZ" | "rotatez") && !args.contains('(') {
            rest = after.trim();
            continue;
        }
        if name == "translate3d" && args.rsplit(',').next().is_some_and(|z| matches!(z.trim(), "0" | "0px")) {
            rest = after.trim();
            continue;
        }
        let n = numbers(args)?;
        by *= match (name, n.as_slice()) {
            ("scale" | "scaleX" | "scaleY" | "scalex" | "scaley", [a]) => a.abs().max(if name == "scale" { 0.0 } else { 1.0 }),
            ("scale", [a, b]) => a.abs().max(b.abs()),
            ("matrix", [a, b, c, d, _, _]) => (a.abs() + c.abs()).max(b.abs() + d.abs()),
            _ => return None,
        };
        rest = after.trim();
    }
    Some(by)
}

impl Areas {
    /// `nodes` are the drawing's elements, parents first; `again` are those
    /// that show another part, in which something's size matters.
    pub(super) fn of(nodes: &[Node], parents: &[Option<usize>], sheets: &[String], again: &[usize], looks: Looks, work: Rc<Work>) -> Self {
        let root = nodes[0];
        let length = |a: &str| root.attribute(a).and_then(units);
        let size = match root.attribute("viewBox") {
            Some(v) => numbers(v).filter(|n| n.len() == 4).map(|n| (n[2], n[3])),
            None => length("width").zip(length("height")),
        }
        .filter(|(w, h)| *w > 0.0 && *h > 0.0 && w.is_finite() && h.is_finite());
        let is_part = |name: &str| matches!(name, "svg" | "symbol" | "marker" | "pattern" | "mask" | "clipPath" | "foreignObject");
        // A `transform` that may not be what is used makes nothing smaller.
        let kept = |i: usize| !looks.all_turned && !looks.turned[i] && !is_part(nodes[i].tag_name().name());
        let own = |i: usize| nodes[i].attribute("transform").map_or(Some(1.0), own_growth).map(|g| if kept(i) { g } else { g.max(1.0) }).zip(looks.grows[i]).map(|(a, b)| a * b);
        // What a symbol shows is at most as large as its `use`, which is as
        // large as the drawing unless it says otherwise.
        let within = |i: usize, name: &str| nodes[i].attribute(name).map_or_else(|| size.map(|(w, h)| w.max(h)), |v| match v.trim().strip_suffix('%') {
            Some(v) => units(v).zip(size).map(|(v, (w, h))| v / 100.0 * w.max(h)),
            None => units(v),
        }.filter(|v| *v >= 0.0));
        let side = |i: usize| if looks.any_size || looks.sized[i] { None } else { within(i, "width").zip(within(i, "height")).map(|(w, h)| w.max(h)) };
        let fit = |i: usize, side: Option<f64>| match nodes[i].attribute("viewBox") {
            Some(v) => numbers(v).filter(|n| n.len() == 4 && n[2] > 0.0 && n[3] > 0.0).zip(side).map(|(n, s)| s / n[2].min(n[3])),
            None => Some(1.0),
        };
        // The largest of them all; `None` with one inside such a part.
        let mut inside = vec![false; nodes.len()];
        let mut used: Option<f64> = Some(0.0);
        for (i, n) in nodes.iter().enumerate().skip(1) {
            inside[i] = parents[i].is_some_and(|p| inside[p] || p > 0 && is_part(nodes[p].tag_name().name()));
            if n.tag_name().name() == "use" {
                used = used.filter(|_| !inside[i]).zip(side(i)).map(|(a, b)| a.max(b));
            }
        }
        let (mut scales, mut raw): (Vec<Option<f64>>, Vec<Option<f64>>) = (Vec::with_capacity(nodes.len()), Vec::with_capacity(nodes.len()));
        // No part is inside itself, so none is made larger twice.
        let mut boost = Some(1.0f64);
        let mut known = looks.all == Some(1.0) && !root.attribute("preserveAspectRatio").is_some_and(|p| p.contains("slice") || p.contains("none"));
        for (i, n) in nodes.iter().enumerate() {
            let name = n.tag_name().name();
            let around = parents[i].map_or(Some(1.0), |p| scales[p]);
            // What these hold is drawn at a size given elsewhere.
            let fits = match name {
                _ if i == 0 || !is_part(name) => Some(1.0),
                "symbol" if !inside[i] => fit(i, used),
                "svg" if !inside[i] => fit(i, side(i)),
                _ => None,
            };
            let own = own(i);
            scales.push(around.zip(own).zip(fits).map(|((a, b), c)| a * b * c));
            // A page is as large as it is written, though not what it covers.
            let own = own.zip(if i > 0 && name == "foreignObject" { Some(1.0) } else { fits }).map(|(a, b)| a * b);
            boost = boost.zip(own).map(|(a, b)| a * b.max(1.0)).filter(|b| b.is_finite());
            raw.push(parents[i].map_or(Some(1.0), |p| raw[p]).zip(own).map(|(a, b)| a * b));
        }
        let sound = known;
        // A part drawn again at another size.
        known &= again.iter().all(|&i| scales[i] == Some(1.0));
        if !sound {
            raw.fill(None);
        }
        if !known {
            scales.fill(None);
        }
        let views = views(nodes);
        let given = looks.given.and_then(|(length, share)| if share > 0.0 { Some(length.max(share * views?.1)) } else { Some(length) });
        let font = if looks.letters { f64::INFINITY } else { largest_font(nodes, sheets) };
        // An outline in a style may take its numbers from another one.
        let styles = || sheets.iter().map(String::as_str).chain(nodes.iter().filter_map(|n| n.attribute("style")));
        let styled = if styles().any(|s| s.to_ascii_lowercase().contains("path(")) { styles().map(numbers_in).sum::<usize>() as f64 } else { 0.0 };
        Self { boost, raw, given, views, font, size, scales, left: Cell::new(MAX_READ), work, line: widest_line(nodes, sheets, font, views).max(looks.line), styled, resized: looks.sized.iter().zip(nodes).any(|(s, n)| *s && is_shape(n.tag_name().name())) || looks.any_size, sized: looks.sized, any_size: looks.any_size, grown: looks.grows.iter().any(|g| *g != Some(1.0)) }
    }

    /// How far `length` reaches from element `i`, as a share of the drawing's
    /// shorter side.
    pub(super) fn reach(&self, i: usize, length: f64) -> f64 {
        if length <= 0.0 {
            return 0.0;
        }
        match (self.size, self.scales[i]) {
            (Some((w, h)), Some(s)) => (length * s / w.min(h)).clamp(0.0, 1.0),
            _ => 1.0,
        }
    }

    /// The width and height element `i` covers with its lines.
    pub(super) fn covered(&self, i: usize, node: Node) -> Option<(f64, f64)> {
        let scale = self.scales[i]?;
        let (w, h) = self.shape(i, node)?;
        // A corner reaches further than half the line.
        let line = 2.0 * self.line;
        Some(((w + line) * scale, (h + line) * scale)).filter(|(w, h)| w.is_finite() && h.is_finite())
    }

    /// Whether element `i` may be drawn larger than it is written.
    pub(super) fn larger(&self, i: usize) -> bool {
        self.scales[i].is_none_or(|s| s > 1.0)
    }

    /// What drawing a shape takes. `moved` is how many numbers the longest
    /// outline an animation gives it has; `free` when it may be shown larger
    /// elsewhere. Looked at once for each shape, so what is read for it needs
    /// no limit.
    pub(super) fn drawn(&self, i: usize, node: Node, moved: Option<f64>, free: bool) -> Drawn {
        let left = self.left.replace(usize::MAX);
        let shape = self.bounds(node).filter(|_| !self.any_size && !self.sized[i]);
        let covers = self.share(self.covered(i, node), 0.0);
        self.left.set(left);
        let outline = matches!(node.tag_name().name(), "path" | "polygon" | "polyline");
        // However large it is drawn, each piece of an outline crosses the
        // drawing about once for each of its numbers, at most.
        let written = ["d", "points"].iter().filter_map(|a| node.attribute(*a)).map(numbers_in).sum::<usize>();
        let most = if outline { written as f64 + moved.unwrap_or(0.0) + self.styled } else { 4.0 };
        let line = match (&shape, self.size, self.scales[i]) {
            (Some(b), Some((w, h)), Some(s)) if !free && moved.is_none() => b.length * s / (w + h) + if outline { self.styled } else { 0.0 },
            _ => most,
        };
        let length = match shape {
            _ if moved.is_some() => f64::MAX,
            Some(b) => b.length,
            None if outline => self.given.and_then(|_| self.bounds(node)).map_or(f64::MAX, |b| b.length),
            None => self.around(node).unwrap_or(f64::MAX),
        };
        Drawn { covers, line, length }
    }

    /// At least the length around a plain shape that has another size.
    fn around(&self, node: Node) -> Option<f64> {
        let side = |a: &&str| match node.attribute(*a) {
            None => Some(0.0),
            Some(v) => match v.trim().strip_suffix('%') {
                Some(v) => number(v).zip(self.views).map(|(v, (_, most))| v / 100.0 * most),
                None => units(v),
            },
        };
        let own = ["width", "height", "r", "rx", "ry", "x1", "y1", "x2", "y2"].iter().map(side).try_fold(0.0, |most: f64, v| Some(most.max(v?.abs())))?;
        Some(8.0 * (own + self.given?))
    }

    /// At least the length around so many letters.
    pub(super) fn letters(&self, n: f64) -> f64 {
        (n * 30.0 * self.font).min(f64::MAX)
    }

    /// What each of `n` dashes takes, in elements: more the wider the line
    /// is, and much more when it is thousands of times wider than a dash is
    /// long. As timed in Chrome for straight and round lines from 1 to 1,280
    /// pixels wide; drawn smaller, both only take less. `small` is how long
    /// the dashes are, or `None` when they are shares of the line.
    pub(super) fn dash(&self, i: usize, free: bool, on_screen: bool, small: Option<f64>, n: f64) -> f64 {
        let across = self.size.map(|(w, h)| w + h);
        let wide = self.wide(i, free, on_screen).unwrap_or(WIDE).min(WIDE);
        let line = if self.line.is_finite() { self.line } else { across.unwrap_or(WIDE).max(WIDE) };
        let thin = small.map_or(wide * n, |l| line / l);
        1.0 / 50.0 + wide / 900.0 + thin / 10_000.0
    }

    /// What the round or square caps of a path's `subpaths` take, in elements.
    /// Each subpath paints a disc as wide as the line wherever it ends, so a
    /// wide line over many subpaths is dear even when every subpath is tiny and
    /// has almost no length or area of its own. `width` is the path's own line
    /// in the drawing's units, `None` when that can't be read; a line wider
    /// than the window paints no more per subpath than the window does.
    pub(super) fn caps(&self, i: usize, free: bool, on_screen: bool, subpaths: f64, width: Option<f64>) -> f64 {
        // With no readable width of its own — because a rule or an animation,
        // not the element, sets the stroke — the drawing's widest line is taken.
        let wide = width.and_then(|w| self.line_px(i, free, on_screen, w)).or_else(|| self.wide(i, free, on_screen)).unwrap_or(WIDE).min(WINDOW);
        subpaths * wide * wide / CAPS
    }

    /// How much larger element `i` is drawn, here or where it is shown again.
    fn scale(&self, i: usize, free: bool) -> Option<f64> {
        if free { self.raw[i].zip(self.boost).map(|(a, b)| a * b) } else { self.raw[i] }
    }

    /// How wide the widest line of the drawing is at element `i`, in pixels.
    fn wide(&self, i: usize, free: bool, on_screen: bool) -> Option<f64> {
        self.line_px(i, free, on_screen, self.line)
    }

    /// How wide a line of `line` of the drawing's units is at element `i`, in
    /// pixels, where it is drawn largest.
    fn line_px(&self, i: usize, free: bool, on_screen: bool, line: f64) -> Option<f64> {
        let (w, h) = self.size?;
        let wide = line * self.scale(i, free)? / (w + h) * WINDOW;
        Some(if on_screen { wide.max(line) } else { wide })
    }

    /// What the outline of one letter takes, in elements. A wide one is drawn
    /// as a picture as large as it is, even where that is out of sight.
    pub(super) fn outlined(&self, i: usize, free: bool, on_screen: bool) -> f64 {
        let wide = self.wide(i, free, on_screen).unwrap_or(WIDE);
        if wide < 250.0 { 0.0 } else { (wide * wide / 250.0).min(1e12) }
    }

    /// How long a line measured on screen is there, at most, in pixels.
    pub(super) fn on_screen(&self, i: usize, free: bool, drawn: &Drawn, screen: f64) -> f64 {
        match (self.scale(i, free), self.size) {
            (Some(s), Some((w, h))) => (drawn.length / (w + h) * s * 2.0 * screen).min(f64::MAX),
            _ => f64::MAX,
        }
    }

    /// The width and height `filter` works on when element `i` uses it, in
    /// the drawing's units. A mask has its region too, with its own name for
    /// the `units`.
    pub(super) fn region(&self, i: usize, node: Node, filter: Node, units: &str) -> Option<(f64, f64)> {
        let scale = self.scales[i]?;
        // Given in shares of the shape, unless it says otherwise.
        let of_shape = filter.attribute(units) != Some("userSpaceOnUse");
        let side = |a: &str| match filter.attribute(a).map(str::trim) {
            None => of_shape.then_some(1.2),
            Some(v) => match v.strip_suffix('%') {
                Some(v) => v.parse::<f64>().ok().filter(|_| of_shape).map(|v| v / 100.0),
                None => v.parse::<f64>().ok(),
            },
        };
        let (w, h) = (side("width")?, side("height")?);
        let (sw, sh) = if of_shape { self.shape(i, node)? } else { (1.0, 1.0) };
        Some((w * sw * scale, h * sh * scale)).filter(|(w, h)| w.is_finite() && h.is_finite())
    }

    /// The share of the drawing that is, with `around` (a share of its
    /// shorter side, as [`Areas::reach`] gives) added on every side.
    pub(super) fn share(&self, region: Option<(f64, f64)>, around: f64) -> f64 {
        let Some(((rw, rh), (w, h))) = region.zip(self.size) else { return 1.0 };
        let around = 2.0 * around * w.min(h);
        ((rw + around) * (rh + around) / (w * h)).clamp(0.0, 1.0)
    }

    fn read(&self, n: usize) -> Option<()> {
        self.left.set(self.left.get().checked_sub(n)?);
        // A read that is allowed here still comes out of the whole budget.
        self.work.spend(n)
    }

    /// The width and height of what `node` draws, in its own units.
    fn shape(&self, i: usize, node: Node) -> Option<(f64, f64)> {
        if self.any_size || self.sized[i] || self.resized && !is_shape(node.tag_name().name()) {
            return None;
        }
        self.bounds(node).map(|b| b.size())
    }

    fn bounds(&self, node: Node) -> Option<Bounds> {
        let mut all = Bounds::default();
        // Nothing inside a shape is drawn.
        let shape = is_shape(node.tag_name().name());
        for n in node.descendants().take(if shape { 1 } else { usize::MAX }) {
            // Every node is paid for, comments and text too, so a walk over a
            // subtree is bounded by the budget whatever it holds.
            self.read(1)?;
            if !n.is_element() {
                continue;
            }
            if n != node && (n.has_attribute("transform") || self.grown) {
                return None;
            }
            let units = |v: &str| match (v.trim().strip_suffix('%'), self.size) {
                // Of the width, the height or what is between.
                (Some(v), Some((w, h))) => units(v).map(|v| v / 100.0 * w.max(h)),
                (Some(_), None) => None,
                _ => units(v),
            };
            let num = |a: &str| n.attribute(a).map_or(Some(0.0), units);
            match n.tag_name().name() {
                "g" | "a" | "title" | "desc" | "metadata" => {}
                "rect" | "image" => {
                    let (x, y) = (num("x")?, num("y")?);
                    // A picture without a size has its own.
                    let (w, h) = (units(n.attribute("width")?)?, units(n.attribute("height")?)?);
                    all.add(x, y);
                    all.add(x + w, y + h);
                    all.length += 2.0 * (w.abs() + h.abs());
                }
                "circle" | "ellipse" => {
                    let (cx, cy) = (num("cx")?, num("cy")?);
                    let (rx, ry) = if n.has_tag_name("circle") || n.tag_name().name() == "circle" { (num("r")?, num("r")?) } else { (num("rx")?, num("ry")?) };
                    // One radius left out takes the other's.
                    let (rx, ry) = (if n.has_attribute("rx") || n.has_attribute("r") { rx } else { ry }, if n.has_attribute("ry") || n.has_attribute("r") { ry } else { rx });
                    all.add(cx - rx, cy - ry);
                    all.add(cx + rx, cy + ry);
                    all.length += std::f64::consts::TAU * rx.abs().max(ry.abs());
                }
                "line" => {
                    let (x1, y1, x2, y2) = (num("x1")?, num("y1")?, num("x2")?, num("y2")?);
                    all.add(x1, y1);
                    all.add(x2, y2);
                    all.length += (x2 - x1).hypot(y2 - y1);
                }
                "polygon" | "polyline" => {
                    let points = n.attribute("points")?;
                    self.read(points.len())?;
                    let points = numbers(points)?;
                    let points = points.as_chunks::<2>().0;
                    points.iter().for_each(|p| all.add(p[0], p[1]));
                    all.length += points.windows(2).map(|p| (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1])).sum::<f64>();
                    if let (Some(a), Some(b), "polygon") = (points.first(), points.last(), n.tag_name().name()) {
                        all.length += (a[0] - b[0]).hypot(a[1] - b[1]);
                    }
                }
                "path" => {
                    let d = n.attribute("d").unwrap_or_default();
                    self.read(d.len())?;
                    outline(d, &mut all)?;
                }
                _ => return None,
            }
        }
        Some(all)
    }
}

/// A length in the drawing's units.
fn units(v: &str) -> Option<f64> {
    let v = v.trim();
    number(v.strip_suffix("px").unwrap_or(v))
}

#[derive(Default)]
struct Bounds {
    /// Left, top, right, bottom.
    sides: Option<[f64; 4]>,
    /// Of the lines, at most.
    length: f64,
}

impl Bounds {
    fn add(&mut self, x: f64, y: f64) {
        let b = self.sides.get_or_insert([x, y, x, y]);
        *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    }

    fn size(&self) -> (f64, f64) {
        self.sides.map_or((0.0, 0.0), |b| (b[2] - b[0], b[3] - b[1]))
    }
}

/// Adds the points a path goes through, and those that pull its curves: the
/// curves stay within them. `None` when it isn't written as expected.
fn outline(d: &str, all: &mut Bounds) -> Option<()> {
    let b = d.as_bytes();
    let mut i = 0;
    let (mut x, mut y, mut start): (f64, f64, (f64, f64)) = (0.0, 0.0, (0.0, 0.0));
    let mut command = 0u8;
    // The point that pulled the last curve, which S and T mirror.
    let mut pull: Option<(f64, f64)> = None;
    let skip = |i: &mut usize| {
        while b.get(*i).is_some_and(|c| c.is_ascii_whitespace() || *c == b',') {
            *i += 1;
        }
    };
    loop {
        skip(&mut i);
        let Some(&c) = b.get(i) else { return Some(()) };
        if c.is_ascii_alphabetic() {
            command = c;
            i += 1;
            if c.eq_ignore_ascii_case(&b'z') {
                all.length += (start.0 - x).hypot(start.1 - y);
                (x, y) = start;
                pull = None;
                command = 0;
                continue;
            }
        } else if command == 0 {
            return None;
        }
        let mut number = |flag: bool| -> Option<f64> {
            skip(&mut i);
            let from = i;
            if flag {
                i += 1;
                return matches!(b.get(from)?, b'0' | b'1').then_some(0.0);
            }
            let (mut dot, mut digits) = (false, false);
            while let Some(&c) = b.get(i) {
                match c {
                    b'+' | b'-' if i == from => {}
                    b'0'..=b'9' => digits = true,
                    b'.' if !dot => dot = true,
                    b'e' | b'E' if digits => {
                        i += 1;
                        if matches!(b.get(i), Some(b'+' | b'-')) {
                            i += 1;
                        }
                        while b.get(i).is_some_and(u8::is_ascii_digit) {
                            i += 1;
                        }
                        break;
                    }
                    _ => break,
                }
                i += 1;
            }
            d[from..i].parse::<f64>().ok().filter(|n| n.is_finite())
        };
        let relative = command.is_ascii_lowercase();
        let (ox, oy) = if relative { (x, y) } else { (0.0, 0.0) };
        let mut point = || Some((ox + number(false)?, oy + number(false)?));
        let mut next_pull = None;
        // Along the points that pull a curve is at least as far as the curve.
        let (mut along, mut via): (f64, (f64, f64)) = (0.0, (x, y));
        let mut past = |p: (f64, f64)| {
            along += (p.0 - via.0).hypot(p.1 - via.1);
            via = p;
        };
        let to = match command.to_ascii_lowercase() {
            b'm' | b'l' => point()?,
            b'h' => (ox + number(false)?, y),
            b'v' => (x, oy + number(false)?),
            b'c' => {
                let (p, q) = (point()?, point()?);
                all.add(p.0, p.1);
                all.add(q.0, q.1);
                past(p);
                past(q);
                next_pull = Some(q);
                point()?
            }
            kind @ (b's' | b'q' | b't') => {
                if kind != b'q' {
                    let (px, py) = pull.unwrap_or((x, y));
                    let mirrored = (2.0 * x - px, 2.0 * y - py);
                    all.add(mirrored.0, mirrored.1);
                    past(mirrored);
                    next_pull = Some(mirrored);
                }
                if kind != b't' {
                    let q = point()?;
                    all.add(q.0, q.1);
                    past(q);
                    next_pull = Some(q);
                }
                point()?
            }
            b'a' => {
                let (rx, ry) = (number(false)?.abs(), number(false)?.abs());
                number(false)?;
                number(true)?;
                number(true)?;
                let to = (ox + number(false)?, oy + number(false)?);
                // An arc is never farther from its ends than across its circle;
                // one too small to reach is made to.
                let far = (2.0 * rx.max(ry)).max((to.0 - x).hypot(to.1 - y));
                all.add(to.0.min(x) - far, to.1.min(y) - far);
                all.add(to.0.max(x) + far, to.1.max(y) + far);
                all.length += std::f64::consts::PI * far.max((to.0 - x).hypot(to.1 - y));
                to
            }
            _ => return None,
        };
        past(to);
        // Moving there draws nothing.
        if !matches!(command, b'M' | b'm') {
            all.length += along;
        }
        pull = next_pull;
        (x, y) = to;
        match command {
            b'M' | b'm' => {
                start = to;
                command = if command == b'M' { b'L' } else { b'l' };
            }
            _ => all.add(start.0, start.1),
        }
        all.add(x, y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size_of(d: &str) -> Option<(f64, f64)> {
        let mut b = Bounds::default();
        outline(d, &mut b).map(|()| b.size())
    }

    #[test]
    fn a_path_is_measured_as_it_is_drawn() {
        assert_eq!(size_of("M10 10H110V60H10Z"), Some((100.0, 50.0)));
        assert_eq!(size_of("m10,10 100,0 0,50 -100,0z m200 0l1 1"), Some((201.0, 50.0)));
        assert_eq!(size_of("M0 0C0-10 20-10 20 0S40 10 40 0"), Some((40.0, 20.0)));
        assert_eq!(size_of("M0 0q5 10 10 0t10 0"), Some((20.0, 20.0)));
        assert_eq!(size_of("M.5.5 1e1 5"), Some((9.5, 4.5)));
        // Flags may touch what follows them.
        assert!(size_of("M0 0a5 5 0 0110 0").is_some_and(|(w, h)| w >= 10.0 && h >= 5.0));
        for odd in ["10 10", "M0 0L5", "M0 0X5 5", "M0 0L1 NaN"] {
            assert_eq!(size_of(odd), None, "{odd}");
        }
    }

    #[test]
    fn a_path_is_as_long_as_its_lines() {
        let long = |d: &str| {
            let mut b = Bounds::default();
            outline(d, &mut b).map(|()| b.length.round())
        };
        assert_eq!(long("M10 10H110V60H10Z"), Some(300.0));
        assert_eq!(long("M0 0M50 50l30 40m9 9"), Some(50.0));
        assert_eq!(long("M0 0C0-10 20-10 20 0"), Some(40.0));
        assert!(long("M0 0A50 50 0 1 1 1 1").is_some_and(|l| l >= 314.0), "nearly the whole circle");
    }

    #[test]
    fn a_transform_grows_by_its_largest_factor() {
        assert_eq!(growth("translate(5 5) scale(2,-3)"), Some(3.0));
        assert_eq!(growth("matrix(0.99 0 0 0.99 1 2)"), Some(0.99));
        assert_eq!(growth("rotate(45)"), Some(1.0));
        assert_eq!(growth("skewX(89)"), None);
        assert_eq!(growth("scale(2em)"), None);
        // One a browser ignores makes nothing smaller.
        assert_eq!(own_growth("translate(5, 5) , scale(.5)rotate(9 1 1)"), Some(0.5));
        for odd in ["scale(.5) translate(5px)", "translateX(5) scale(.5)", ",scale(.5)", "scale(.5),,rotate(9)", "scale(.5) rotate(1 2)"] {
            assert_eq!(own_growth(odd), Some(1.0), "{odd}");
        }
        assert_eq!(own_growth("scale(5.)"), None);
    }

    #[test]
    fn only_what_browsers_read_is_a_number() {
        assert_eq!(number(" -.5e1\n"), Some(-5.0));
        assert_eq!(units("5px"), Some(5.0));
        for odd in ["5.", "inf", "nan", "1.e3", "5 px", "", "\u{a0}5"] {
            assert_eq!(number(odd), None, "{odd}");
        }
        assert_eq!(units("5pxpx"), None);
        assert_eq!(numbers("1,,2"), None);
    }
}
