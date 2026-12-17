//! How much of a drawing a filter works on, and how far it reaches: what
//! makes one use of it cheap or dear. Whatever can't be told counts as the
//! whole drawing.

use roxmltree::Node;

/// Most elements and bytes of outlines read to find sizes, in one drawing.
const MAX_READ: usize = 4_000_000;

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
    left: std::cell::Cell<usize>,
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
/// can't be read.
fn widest_line(nodes: &[Node], sheets: &[String]) -> f64 {
    let width = |v: &str| {
        let v = v.split([';', '}', '!']).next().unwrap_or_default().trim().trim_end_matches("px");
        v.parse::<f64>().ok().filter(|w| w.is_finite()).map_or(f64::INFINITY, f64::abs)
    };
    let in_css = |css: &str| if css.contains('\\') { f64::INFINITY } else { css.to_ascii_lowercase().split("stroke-width").skip(1).map(|v| width(v.trim_start().strip_prefix(':').unwrap_or(v))).fold(1.0, f64::max) };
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
    /// The widest line an animation gives.
    line: f64,
}

impl Looks {
    pub(super) fn new(n: usize) -> Self {
        Self { sized: vec![false; n], any_size: false, grows: vec![Some(1.0); n], all: Some(1.0), line: 1.0 }
    }

    pub(super) fn grow(&mut self, i: usize, by: Option<f64>) {
        // Rules replace each other, so this is more than they do together.
        self.grows[i] = self.grows[i].zip(by).map(|(a, b)| a * b.max(1.0)).filter(|g| *g < LARGEST);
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
                    Some((i, _)) => self.grow(i, by),
                    None if by == Some(1.0) => {}
                    None => self.all = None,
                }
            }
            (_, "stroke-width") if goes_on => self.line = f64::INFINITY,
            (_, "stroke-width") => self.line = values().flat_map(|v| v.split(';')).map(|v| units(v).map_or(f64::INFINITY, f64::abs)).fold(self.line, f64::max),
            // These change no sizes, or are read elsewhere.
            (_, "opacity" | "fill" | "stroke" | "fill-opacity" | "stroke-opacity" | "stroke-dashoffset" | "stroke-dasharray" | "visibility" | "display" | "stop-color" | "stop-opacity" | "offset" | "d" | "points") => {}
            _ => match target {
                Some((i, t)) if is_shape(t.tag_name().name()) || t.tag_name().name() == "text" => self.sized[i] = true,
                _ => {
                    self.all = None;
                    self.any_size = true;
                }
            },
        }
    }
}

/// Every number in a list; `None` when one has a unit or can't be read.
fn numbers(v: &str) -> Option<Vec<f64>> {
    v.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()).map(|p| p.parse::<f64>().ok().filter(|n| n.is_finite())).collect()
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
    pub(super) fn of(nodes: &[Node], parents: &[Option<usize>], sheets: &[String], again: &[usize], looks: Looks) -> Self {
        let root = nodes[0];
        let length = |a: &str| root.attribute(a).and_then(|v| v.trim().trim_end_matches("px").parse::<f64>().ok());
        let size = match root.attribute("viewBox") {
            Some(v) => numbers(v).filter(|n| n.len() == 4).map(|n| (n[2], n[3])),
            None => length("width").zip(length("height")),
        }
        .filter(|(w, h)| *w > 0.0 && *h > 0.0 && w.is_finite() && h.is_finite());
        let own = |i: usize| nodes[i].attribute("transform").map_or(Some(1.0), growth).zip(looks.grows[i]).map(|(a, b)| a * b);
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
        let is_part = |name: &str| matches!(name, "svg" | "symbol" | "marker" | "pattern" | "mask" | "clipPath" | "foreignObject");
        let mut inside = vec![false; nodes.len()];
        let mut used: Option<f64> = Some(0.0);
        for (i, n) in nodes.iter().enumerate().skip(1) {
            inside[i] = parents[i].is_some_and(|p| inside[p] || p > 0 && is_part(nodes[p].tag_name().name()));
            if n.tag_name().name() == "use" {
                used = used.filter(|_| !inside[i]).zip(side(i)).map(|(a, b)| a.max(b));
            }
        }
        let mut scales: Vec<Option<f64>> = Vec::with_capacity(nodes.len());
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
            let scale = around.zip(own(i)).zip(fits).map(|((a, b), c)| a * b * c);
            scales.push(scale);
        }
        // A part drawn again at another size.
        known &= again.iter().all(|&i| scales[i] == Some(1.0));
        if !known {
            scales.fill(None);
        }
        // An outline in a style may take its numbers from another one.
        let styles = || sheets.iter().map(String::as_str).chain(nodes.iter().filter_map(|n| n.attribute("style")));
        let styled = if styles().any(|s| s.to_ascii_lowercase().contains("path(")) { styles().map(numbers_in).sum::<usize>() as f64 } else { 0.0 };
        Self { size, scales, left: std::cell::Cell::new(MAX_READ), line: widest_line(nodes, sheets).max(looks.line), styled, resized: looks.sized.iter().zip(nodes).any(|(s, n)| *s && is_shape(n.tag_name().name())) || looks.any_size, sized: looks.sized, any_size: looks.any_size, grown: looks.grows.iter().any(|g| *g != Some(1.0)) }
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
        let length = match (shape, self.size) {
            (Some(b), _) if moved.is_none() => b.length,
            // Letters are in no larger a drawing than this one.
            (_, Some((w, h))) if node.tag_name().name() == "text" => 40.0 * (w + h) / self.scales[i].unwrap_or(1.0),
            _ => f64::MAX,
        };
        Drawn { covers, line, length }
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
        Some(())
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
        for n in node.descendants().take(if shape { 1 } else { usize::MAX }).filter(Node::is_element) {
            self.read(1)?;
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
    v.trim().trim_end_matches("px").parse::<f64>().ok().filter(|n| n.is_finite())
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
    }
}
