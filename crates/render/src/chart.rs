//! Charts as SVG markup, in stage pixels. The marks carry no text a learner
//! needs on their own: every value is also in a table that only a screen
//! reader meets ([`table`]).

use std::fmt::Write;

use scormcraft_core::schema::{BackgroundLayer, BackgroundStack, Block, ChartKind, Course, Fill};
use scormcraft_core::{Color, Id};

use crate::css::{contrast, luminance};

/// Colours for several series or slices side by side, on a light and a dark
/// background. The order is what keeps neighbours apart for colour-blind
/// readers (checked for protan, deutan and tritan sight): don't reorder it,
/// add to it or repeat it.
const LIGHT: [&str; 8] = ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647"];
const DARK: [&str; 8] = ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23", "#9887ef", "#eb6263"];
/// Pie slices past the last colour.
const REST: &str = "#8a8a8a";

pub struct Row {
    pub label: String,
    /// One per series; `None` where there is no value.
    pub values: Vec<Option<f64>>,
    /// A pie slice's own colour.
    pub color: Option<String>,
}

pub struct Series {
    pub label: String,
    pub color: Option<String>,
}

/// A chart with its words in one language and its colours worked out.
pub struct Chart {
    pub kind: ChartKind,
    pub title: String,
    pub rows: Vec<Row>,
    pub series: Vec<Series>,
    pub show_values: bool,
    pub prefix: String,
    pub suffix: String,
    pub font: f64,
    pub text: String,
    /// What it is drawn on.
    pub surface: String,
    /// The theme's colours to try for a single series, best first.
    pub theme: Vec<String>,
    /// The language numbers are written in.
    pub lang: String,
}

/// What a block is drawn on, as far as its colour is known: what it is
/// inside, the front-most thing under its middle, the slide, then the theme.
/// See-through fills are looked past, and a picture could be any colour.
pub fn surface(course: &Course, block: &Block) -> String {
    let seen = |c: &Color| {
        let c = crate::theme::resolve_colors(c.as_str(), course);
        let solid = matches!((c.starts_with('#'), c.len()), (true, 4 | 7)) || (c.starts_with("rgb(") && !c.contains('/'));
        (solid && luminance(&c).is_some()).then_some(c)
    };
    let paint = |b: &Block| {
        if b.base.opacity < 1.0 || !b.base.visible {
            return None;
        }
        match &b.base.background {
            Some(Fill::Solid { color }) => seen(color),
            Some(_) => None,
            None => b.base.fill.clone().or_else(|| b.kind.default_fill()).as_ref().and_then(seen),
        }
    };
    // The fill of the innermost block around `id` that has one.
    fn around(b: &Block, id: &Id, paint: &dyn Fn(&Block) -> Option<String>) -> Option<String> {
        let inner = b.kind.children().into_iter().find(|c| holds(c, id))?;
        around(inner, id, paint).or_else(|| paint(b))
    }
    fn holds(b: &Block, id: &Id) -> bool {
        b.id() == id || b.kind.children().into_iter().any(|c| holds(c, id))
    }
    let stack = |s: &BackgroundStack| {
        s.layers.iter().rev().find_map(|l| match l {
            BackgroundLayer::Color { value, common } if common.visible && common.opacity >= 1.0 => seen(value),
            _ => None,
        })
    };
    let theme = &course.theme;
    let id = block.id();
    let found = paint(block).or_else(|| {
        course.slides().find_map(|s| {
            let base: Vec<&Block> = s.base.blocks.iter().collect();
            let lists = std::iter::once((Vec::new(), base.clone())).chain(s.base.layers.iter().map(|l| (base.clone(), l.blocks.iter().collect())));
            let (top, mut under) = lists.into_iter().find_map(|(under, list): (Vec<&Block>, Vec<&Block>)| {
                let i = list.iter().position(|b| holds(b, id))?;
                Some((list[i], under.into_iter().chain(list[..i].iter().copied()).collect::<Vec<_>>()))
            })?;
            let master = s.base.slide_master_id.as_ref().and_then(|m| course.slide_masters.iter().find(|x| &x.id == m));
            if let Some(m) = master {
                under.splice(0..0, m.blocks.iter());
            }
            let (p, size) = (top.base.position, top.base.size);
            let (x, y) = (p.x + size.width / 2.0, p.y + size.height / 2.0);
            let covers = |b: &&&Block| {
                let (p, size) = (b.base.position, b.base.size);
                x >= p.x && x <= p.x + size.width && y >= p.y && y <= p.y + size.height
            };
            let plain = |b: &Option<scormcraft_core::schema::Background>| b.as_ref().and_then(|b| b.color.as_ref()).and_then(seen);
            around(top, id, &paint)
                .or_else(|| under.iter().rev().filter(covers).find_map(|b| paint(b)))
                .or_else(|| s.base.background_stack.as_ref().and_then(stack))
                .or_else(|| plain(&s.base.background))
                .or_else(|| master.and_then(|m| plain(&m.background)))
        })
    });
    found
        .or_else(|| theme.background_stack.as_ref().and_then(stack))
        .or_else(|| seen(&theme.colors.background))
        .unwrap_or_else(|| "#ffffff".into())
}

/// `color` if it can be read on `surface`, else white or near black.
pub fn readable(color: String, surface: &str) -> String {
    let (Some(c), Some(s)) = (luminance(&color), luminance(surface)) else { return color };
    if contrast(c, s) >= 4.5 {
        return color;
    }
    (if contrast(1.0, s) >= contrast(0.01, s) { "#ffffff" } else { "#1a1a1a" }).into()
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// How wide `s` is at font size `f`, near enough to lay labels out.
fn width(s: &str, f: f64) -> f64 {
    s.chars()
        .map(|c| match c {
            'i' | 'l' | 'j' | 'I' | '.' | ',' | ':' | '\'' | '|' | '!' | ' ' => 0.32,
            'm' | 'w' | 'M' | 'W' | '%' | '@' => 0.9,
            c if c.is_uppercase() => 0.68,
            c if c >= '\u{1100}' => 1.0,
            _ => 0.56,
        })
        .sum::<f64>()
        * f
}

/// `s` cut with an ellipsis to fit in `room`.
fn clip(s: &str, room: f64, f: f64) -> String {
    // A hair's breadth over is the rounding of a room made to fit it.
    if width(s, f) <= room + 0.01 {
        return s.to_owned();
    }
    let mut out = String::new();
    for c in s.chars() {
        out.push(c);
        if width(&out, f) + 0.6 * f > room {
            out.pop();
            break;
        }
    }
    format!("{}…", out.trim_end())
}

/// `s` on up to two lines that fit in `room`.
fn lines(s: &str, room: f64, f: f64) -> Vec<String> {
    if width(s, f) <= room {
        return vec![s.to_owned()];
    }
    let words: Vec<&str> = s.split_whitespace().collect();
    let mut so_far = 0.0;
    let ends = words.iter().enumerate().map(|(i, w)| {
        so_far += width(w, f) + if i > 0 { width(" ", f) } else { 0.0 };
        so_far
    });
    let fits = Some(ends.take_while(|w| *w <= room).count().min(words.len() - usize::from(!words.is_empty()))).filter(|n| *n > 0);
    match fits {
        Some(n) => vec![words[..n].join(" "), clip(&words[n..].join(" "), room, f)],
        None => vec![clip(s, room, f)],
    }
}

/// A number as `lang` writes it, with at most four digits that matter after
/// the point.
pub fn number(v: f64, lang: &str) -> String {
    let (group, point) = match lang.split('-').next().unwrap_or(lang) {
        "de" | "es" | "it" | "nl" | "pt" | "id" | "tr" | "vi" | "da" | "el" => ('.', ','),
        "fr" | "pl" | "cs" | "sv" | "nb" | "fi" | "ru" | "uk" => ('\u{a0}', ','),
        _ => (',', '.'),
    };
    let places = if v.abs() >= 1.0 || v == 0.0 { 2 } else { 4 };
    let text = format!("{:.places$}", v.abs());
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let part = part.trim_end_matches('0');
    let mut out = String::new();
    if v < 0.0 && (whole != "0" || !part.is_empty()) {
        out.push('\u{2212}');
    }
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) && (whole.len() > 4 || group == ',') {
            out.push(group);
        }
        out.push(c);
    }
    if !part.is_empty() {
        out.push(point);
        out.push_str(part);
    }
    out
}

/// Round steps that cover `lo..=hi`.
fn ticks(lo: f64, hi: f64) -> Vec<f64> {
    let span = if hi > lo { hi - lo } else { 1.0 };
    let raw = span / 4.0;
    let power = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().map(|m| m * power).find(|s| *s >= raw * 0.999).unwrap_or(raw);
    let (first, last) = ((lo / step).floor() as i64, ((lo + span) / step - 1e-9).ceil() as i64);
    (first..=last).map(|i| i as f64 * step).collect()
}

/// A bar from the zero line at `zero` to `end`, rounded at its data end only.
/// `at` and `thick` are across it.
fn bar(zero: f64, end: f64, at: f64, thick: f64, across: bool) -> String {
    let r = 4f64.min((end - zero).abs()).min(thick / 2.0);
    let back = if end > zero { -r } else { r };
    if across {
        format!("M{zero:.1} {at:.1}H{:.1}Q{end:.1} {at:.1} {end:.1} {:.1}V{:.1}Q{end:.1} {:.1} {:.1} {:.1}H{zero:.1}Z", end + back, at + r, at + thick - r, at + thick, end + back, at + thick)
    } else {
        format!("M{at:.1} {zero:.1}V{:.1}Q{at:.1} {end:.1} {:.1} {end:.1}H{:.1}Q{:.1} {end:.1} {:.1} {:.1}V{zero:.1}Z", end + back, at + r, at + thick - r, at + thick, at + thick, end + back)
    }
}

/// A box still to be drawn in.
#[derive(Clone, Copy)]
struct Area {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Chart {
    fn value(&self, v: f64) -> String {
        let n = number(v, &self.lang);
        match n.strip_prefix('\u{2212}') {
            Some(n) => format!("\u{2212}{}{n}{}", self.prefix, self.suffix),
            None => format!("{}{n}{}", self.prefix, self.suffix),
        }
    }

    fn palette(&self, i: usize) -> &'static str {
        let dark = luminance(&self.surface).is_some_and(|l| l < 0.18);
        (if dark { DARK } else { LIGHT }).get(i).copied().unwrap_or(REST)
    }

    /// The colour of series `i`, or of slice `i` of a pie.
    fn color(&self, i: usize) -> String {
        let own = if self.kind == ChartKind::Pie { self.rows.get(i).and_then(|r| r.color.clone()) } else { self.series.get(i).and_then(|s| s.color.clone()) };
        if let Some(c) = own {
            return c;
        }
        if self.kind != ChartKind::Pie && self.series.len() == 1 {
            let behind = luminance(&self.surface).unwrap_or(1.0);
            let seen = |c: &&String| luminance(c).is_some_and(|l| contrast(l, behind) >= 3.0);
            if let Some(c) = self.theme.iter().find(seen) {
                return c.clone();
            }
        }
        self.palette(i).to_owned()
    }

    fn words(&self, out: &mut String, x: f64, y: f64, anchor: &str, s: &str) {
        let _ = write!(out, r#"<text x="{x:.1}" y="{y:.1}" text-anchor="{anchor}">{}</text>"#, escape(s));
    }

    fn line(&self, out: &mut String, (x1, y1): (f64, f64), (x2, y2): (f64, f64), faint: bool) {
        let opacity = if faint { 0.16 } else { 0.5 };
        let _ = write!(out, r#"<path d="M{x1:.1} {y1:.1}L{x2:.1} {y2:.1}" stroke="{}" stroke-opacity="{opacity}" fill="none"/>"#, escape(&self.text));
    }

    /// What pointing at a mark says.
    fn tip(&self, series: usize, row: usize, v: f64) -> String {
        let name = self.series.get(series).map(|s| s.label.as_str()).filter(|n| !n.is_empty() && self.series.len() > 1);
        let row = &self.rows[row].label;
        escape(&match name {
            Some(n) => format!("{row}, {n}: {}", self.value(v)),
            None => format!("{row}: {}", self.value(v)),
        })
    }

    /// The least and most an axis has to show.
    fn range(&self) -> (f64, f64) {
        let all = || self.rows.iter().flat_map(|r| r.values.iter().flatten().copied());
        let (lo, hi) = (all().fold(f64::INFINITY, f64::min), all().fold(f64::NEG_INFINITY, f64::max));
        if lo > hi {
            return (0.0, 1.0);
        }
        // Bars are read by their length, so they start at zero. Lines high up
        // would be flat if they did.
        let from = if self.kind == ChartKind::Line && lo > hi * 0.7 && lo < hi { lo } else { lo.min(0.0) };
        (from, hi.max(0.0))
    }

    /// The whole chart, `w` by `h`.
    pub fn svg(&self, w: f64, h: f64) -> String {
        let f = self.font;
        let mut out = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:.0} {h:.0}" width="100%" height="100%" aria-hidden="true" font-family="inherit" font-size="{f}" fill="{}" style="display:block">"#,
            escape(&self.text)
        );
        let mut area = Area { x: 2.0, y: 2.0, w: (w - 4.0).max(1.0), h: (h - 4.0).max(1.0) };
        if !self.title.is_empty() {
            let big = f * 1.2;
            let _ = write!(out, r#"<text x="{:.1}" y="{:.1}" font-size="{big:.1}" font-weight="700">{}</text>"#, area.x, area.y + big, escape(&clip(&self.title, area.w, big * 1.06)));
            area.y += big * 1.7;
            area.h -= big * 1.7;
        }
        if !self.rows.is_empty() && !self.series.is_empty() && area.h > f && area.w > f {
            match self.kind {
                ChartKind::Pie => self.pie(&mut out, area),
                kind => {
                    let area = self.legend(&mut out, area);
                    match kind {
                        ChartKind::Bar => self.bars(&mut out, area),
                        _ => self.upright(&mut out, area),
                    }
                }
            }
        }
        out.push_str("</svg>");
        out
    }

    /// Names the series above the plot, when there is more than one.
    fn legend(&self, out: &mut String, mut area: Area) -> Area {
        if self.series.len() < 2 {
            return area;
        }
        let f = self.font;
        let (mut x, mut y) = (area.x, area.y);
        for (i, s) in self.series.iter().enumerate() {
            let name = clip(&s.label, area.w - 2.0 * f, f);
            let wide = width(&name, f) + 2.2 * f;
            if x > area.x && x + wide > area.x + area.w {
                x = area.x;
                y += 1.5 * f;
            }
            self.swatch(out, x, y, &self.color(i));
            self.words(out, x + f, y + 0.95 * f, "start", &name);
            x += wide;
        }
        let used = y - area.y + 1.9 * f;
        area.y += used;
        area.h -= used;
        area
    }

    fn swatch(&self, out: &mut String, x: f64, y: f64, color: &str) {
        let s = self.font * 0.7;
        let _ = write!(out, r#"<rect x="{x:.1}" y="{:.1}" width="{s:.1}" height="{s:.1}" rx="2" fill="{}"/>"#, y + self.font * 0.28, escape(color));
    }

    /// Columns and lines: the rows along the bottom.
    fn upright(&self, out: &mut String, area: Area) {
        let f = self.font;
        let line = self.kind == ChartKind::Line;
        let (lo, hi) = self.range();
        let band = area.w / self.rows.len() as f64;
        // Values on the columns stand in for the axis, when they all fit.
        let one = self.series.len() == 1;
        let fit = self.rows.iter().filter_map(|r| r.values.first().copied().flatten()).all(|v| width(&self.value(v), f) + if line { 0.6 * f } else { 0.0 } <= band);
        let on_marks = self.show_values && one && fit;
        let marks = ticks(lo, hi);
        let (bottom, top) = (marks[0], marks[marks.len() - 1]);
        let axis = if on_marks && !line { 0.0 } else { marks.iter().map(|t| width(&self.value(*t), f)).fold(0.0, f64::max) + 0.6 * f };
        // A line among several has its last value beside its end.
        let ends: Vec<(usize, f64)> = (0..self.series.len()).filter_map(|s| Some((s, self.rows.last()?.values.get(s).copied().flatten()?))).collect();
        let plot_x = area.x + axis;
        let mut plot = Area { x: plot_x, y: area.y + 0.6 * f, w: area.w - axis, h: 0.0 };
        if on_marks {
            plot.y += f;
        }
        let y_at = |plot: &Area, v: f64| plot.y + plot.h * (top - v) / (top - bottom);
        let label_room = plot.w / self.rows.len() as f64;
        let labels: Vec<Vec<String>> = self.rows.iter().map(|r| lines(&r.label, label_room - 0.4 * f, f)).collect();
        let tall = labels.iter().map(Vec::len).max().unwrap_or(1) as f64;
        plot.h = (area.y + area.h - plot.y - (0.5 + 1.25 * tall) * f - if on_marks && lo < 0.0 { 1.2 * f } else { 0.0 }).max(1.0);
        let end_labels = line && self.show_values && !one && {
            let mut ys: Vec<f64> = ends.iter().map(|(_, v)| y_at(&plot, *v)).collect();
            ys.sort_by(f64::total_cmp);
            ys.len() <= 4 && ys.windows(2).all(|p| p[1] - p[0] >= 1.2 * f)
        };
        if end_labels {
            plot.w -= ends.iter().map(|(_, v)| width(&self.value(*v), f)).fold(0.0, f64::max).min(plot.w / 3.0);
        }
        if axis > 0.0 {
            for t in &marks {
                let y = y_at(&plot, *t);
                self.line(out, (plot.x, y), (plot.x + plot.w, y), *t != 0.0);
                self.words(out, plot.x - 0.5 * f, y + 0.35 * f, "end", &self.value(*t));
            }
        } else {
            let y = y_at(&plot, 0.0);
            self.line(out, (plot.x, y), (plot.x + plot.w, y), false);
        }
        let band = plot.w / self.rows.len() as f64;
        // Too many to name them all: every second, third… so that a name is
        // never cut down to a letter.
        let cut = labels.iter().flatten().any(|l| l.ends_with('…'));
        let longest = self.rows.iter().map(|r| width(&r.label, f)).fold(0.0, f64::max).min(6.0 * f);
        let every = if cut { ((longest + 0.5 * f) / band).ceil().max(1.0) as usize } else { 1 };
        for (i, l) in labels.iter().enumerate().filter(|(i, _)| i % every == 0) {
            let l = if every > 1 { vec![clip(&self.rows[i].label, band * every as f64 - 0.4 * f, f)] } else { l.clone() };
            for (n, part) in l.iter().enumerate() {
                // The first and last stay inside the chart.
                let half = width(part, f) / 2.0;
                let x = (plot.x + band * (i as f64 + 0.5)).min(area.x + area.w - half).max(area.x + half);
                self.words(out, x, plot.y + plot.h + (1.3 + 1.25 * n as f64) * f + if on_marks && lo < 0.0 { 1.2 * f } else { 0.0 }, "middle", part);
            }
        }
        if line {
            self.lines_in(out, plot, band, &|v| y_at(&plot, v), on_marks);
            if end_labels {
                let x = plot.x + plot.w - band / 2.0 + 0.7 * f;
                for (_, v) in &ends {
                    self.words(out, x, y_at(&plot, *v) + 0.35 * f, "start", &self.value(*v));
                }
            }
            return;
        }
        let n = self.series.len() as f64;
        let thick = ((band * 0.72 - 2.0 * (n - 1.0)) / n).min(3.0 * f).max(1.0);
        let group = thick * n + 2.0 * (n - 1.0);
        for (i, r) in self.rows.iter().enumerate() {
            let x0 = plot.x + band * (i as f64 + 0.5) - group / 2.0;
            for (s, v) in r.values.iter().enumerate().filter_map(|(s, v)| Some((s, (*v)?))) {
                let end = y_at(&plot, v);
                let d = bar(y_at(&plot, 0.0), end, x0 + s as f64 * (thick + 2.0), thick, false);
                let _ = write!(out, r#"<path d="{d}" fill="{}"><title>{}</title></path>"#, escape(&self.color(s)), self.tip(s, i, v));
                if on_marks {
                    self.words(out, x0 + thick / 2.0, if v < 0.0 { end + 1.1 * f } else { end - 0.4 * f }, "middle", &self.value(v));
                }
            }
        }
    }

    fn lines_in(&self, out: &mut String, plot: Area, band: f64, y_at: &dyn Fn(f64) -> f64, on_marks: bool) {
        let f = self.font;
        let x_at = |i: usize| plot.x + band * (i as f64 + 0.5);
        let points = |s: usize| self.rows.iter().enumerate().filter_map(move |(i, r)| Some((i, r.values.get(s).copied().flatten()?)));
        for s in 0..self.series.len() {
            let mut d = String::new();
            let mut last = None;
            for (i, v) in points(s) {
                // A gap in the values is a gap in the line.
                let pen = if i > 0 && last == Some(i - 1) { 'L' } else { 'M' };
                let _ = write!(d, "{pen}{:.1} {:.1}", x_at(i), y_at(v));
                last = Some(i);
            }
            let _ = write!(out, r#"<path d="{d}" fill="none" stroke="{}" stroke-width="3" stroke-linejoin="round" stroke-linecap="round"/>"#, escape(&self.color(s)));
        }
        for s in 0..self.series.len() {
            for (i, v) in points(s) {
                let (x, y) = (x_at(i), y_at(v));
                // The point is small; what takes the pointer is not.
                let _ = write!(
                    out,
                    r#"<g><title>{}</title><circle cx="{x:.1}" cy="{y:.1}" r="14" fill-opacity="0"/><circle cx="{x:.1}" cy="{y:.1}" r="5" fill="{}" stroke="{}" stroke-width="2"/></g>"#,
                    self.tip(s, i, v),
                    escape(&self.color(s)),
                    escape(&self.surface)
                );
                if on_marks {
                    // Below a dip, where the line isn't, if there is room.
                    let near = |j: Option<usize>| j.and_then(|j| self.rows.get(j)).and_then(|r| r.values[s]);
                    let dip = [near(i.checked_sub(1)), near(Some(i + 1))].into_iter().flatten().fold(f64::INFINITY, f64::min) > v;
                    let below = dip && y + 1.5 * f <= plot.y + plot.h;
                    self.words(out, x, if below { y + 1.4 * f } else { y - 0.75 * f }, "middle", &self.value(v));
                }
            }
        }
    }

    /// Bars: the rows down the side.
    fn bars(&self, out: &mut String, area: Area) {
        let f = self.font;
        let (lo, hi) = self.range();
        // Bars too thin for a line of text each go by the axis.
        let on_marks = self.show_values && self.series.len() == 1 && area.h / self.rows.len() as f64 >= 1.15 * f;
        let names = (self.rows.iter().map(|r| width(&r.label, f)).fold(0.0, f64::max) + 0.8 * f).min(area.w * 0.36);
        let marks = ticks(lo, hi);
        // With the values on the bars there is no axis to round up to.
        let (left, right) = if on_marks { (lo, if hi > lo { hi } else { lo + 1.0 }) } else { (marks[0], marks[marks.len() - 1]) };
        let widest = |neg: bool| self.rows.iter().flat_map(|r| r.values.iter().flatten()).filter(|v| (**v < 0.0) == neg).map(|v| width(&self.value(*v), f) + 0.6 * f).fold(0.0, f64::max);
        let (before, after) = if on_marks { (widest(true), widest(false)) } else { (0.5 * f, width(&self.value(right), f) / 2.0) };
        let plot = Area { x: area.x + names + before, y: area.y, w: (area.w - names - before - after).max(1.0), h: (area.h - if on_marks { 0.0 } else { 1.6 * f }).max(1.0) };
        let x_at = |v: f64| plot.x + plot.w * (v - left) / (right - left);
        if !on_marks {
            for t in &marks {
                self.line(out, (x_at(*t), plot.y), (x_at(*t), plot.y + plot.h), *t != 0.0);
                self.words(out, x_at(*t), plot.y + plot.h + 1.3 * f, "middle", &self.value(*t));
            }
        } else {
            self.line(out, (x_at(0.0), plot.y), (x_at(0.0), plot.y + plot.h), false);
        }
        let band = plot.h / self.rows.len() as f64;
        let every = (1.15 * f / band).ceil().max(1.0) as usize;
        let n = self.series.len() as f64;
        let thick = ((band * 0.72 - 2.0 * (n - 1.0)) / n).min(2.5 * f).max(1.0);
        let group = thick * n + 2.0 * (n - 1.0);
        for (i, r) in self.rows.iter().enumerate() {
            let mid = plot.y + band * (i as f64 + 0.5);
            if i % every == 0 {
                self.words(out, area.x + names - 0.8 * f, mid + 0.35 * f, "end", &clip(&r.label, names - 0.8 * f, f));
            }
            for (s, v) in r.values.iter().enumerate().filter_map(|(s, v)| Some((s, (*v)?))) {
                let end = x_at(v);
                let d = bar(x_at(0.0), end, mid - group / 2.0 + s as f64 * (thick + 2.0), thick, true);
                let _ = write!(out, r#"<path d="{d}" fill="{}"><title>{}</title></path>"#, escape(&self.color(s)), self.tip(s, i, v));
                if on_marks {
                    let (x, anchor) = if v < 0.0 { (end - 0.4 * f, "end") } else { (end + 0.4 * f, "start") };
                    self.words(out, x, mid + 0.35 * f, anchor, &self.value(v));
                }
            }
        }
    }

    /// The first series as parts of a whole, each named beside it.
    fn pie(&self, out: &mut String, area: Area) {
        let f = self.font;
        let parts: Vec<(usize, f64)> =
            self.rows.iter().enumerate().filter_map(|(i, r)| Some((i, r.values.first().copied().flatten().filter(|v| *v > 0.0)?))).collect();
        let total: f64 = parts.iter().map(|p| p.1).sum();
        if parts.is_empty() || !total.is_finite() {
            return;
        }
        let key = |i: usize, v: f64| {
            let share = format!("{}%", number((v / total * 100.0).round(), &self.lang));
            // Values that are shares already would say the same twice.
            let said = if self.show_values && !(self.suffix.trim() == "%" && (total - 100.0).abs() < 0.5) { format!("{} ({share})", self.value(v)) } else { share };
            (self.rows[i].label.clone(), said)
        };
        let beside = area.w >= area.h * 1.25;
        let gap = 1.5 * f;
        let size = if beside { area.h.min(area.w * 0.55) } else { (area.h - gap - parts.len() as f64 * 1.5 * f).max(area.h * 0.35).min(area.w) };
        let r = size / 2.0;
        let (cx, cy) = if beside { (area.x + r, area.y + area.h / 2.0) } else { (area.x + area.w / 2.0, area.y + r) };
        let mut from = 0.0;
        for (i, v) in &parts {
            let to = from + v / total;
            let tip = escape(&{
                let (name, said) = key(*i, *v);
                format!("{name}: {said}")
            });
            let color = escape(&self.color(*i));
            let shape = if parts.len() == 1 {
                format!(r#"<circle cx="{cx:.1}" cy="{cy:.1}" r="{r:.1}""#)
            } else {
                let at = |t: f64| {
                    let a = t * std::f64::consts::TAU;
                    (cx + r * a.sin(), cy - r * a.cos())
                };
                let ((x1, y1), (x2, y2)) = (at(from), at(to));
                let big = u8::from(to - from > 0.5);
                format!(r#"<path d="M{cx:.1} {cy:.1}L{x1:.1} {y1:.1}A{r:.1} {r:.1} 0 {big} 1 {x2:.1} {y2:.1}Z" stroke="{}" stroke-width="2" stroke-linejoin="round""#, escape(&self.surface))
            };
            let _ = write!(out, r#"{shape} fill="{color}"><title>{tip}</title>{}"#, if parts.len() == 1 { "</circle>" } else { "</path>" });
            from = to;
        }
        let (x, mut y, room) = if beside {
            let x = area.x + size + gap;
            (x, cy - parts.len() as f64 * 0.8 * f, area.x + area.w - x)
        } else {
            (area.x, area.y + size + gap, area.w)
        };
        for (i, v) in &parts {
            let (name, said) = key(*i, *v);
            let name = clip(&name, (room - 2.0 * f - width(&said, f * 1.06)).max(2.0 * f), f);
            self.swatch(out, x, y, &self.color(*i));
            let _ = write!(
                out,
                r#"<text x="{:.1}" y="{:.1}">{}<tspan dx="{:.1}" font-weight="700">{}</tspan></text>"#,
                x + f,
                y + 0.95 * f,
                escape(&name),
                0.5 * f,
                escape(&said)
            );
            y += 1.6 * f;
        }
    }

    /// The same as a table, for who can't see the marks.
    pub fn table(&self) -> String {
        // A pie draws one series, whatever else there is.
        let shown = if self.kind == ChartKind::Pie { 1.min(self.series.len()) } else { self.series.len() };
        let mut out = String::from("<table>");
        if !self.title.is_empty() {
            let _ = write!(out, "<caption>{}</caption>", escape(&self.title));
        }
        if self.series[..shown].iter().any(|s| !s.label.is_empty()) {
            out.push_str("<thead><tr><td></td>");
            for s in &self.series[..shown] {
                let _ = write!(out, r#"<th scope="col">{}</th>"#, escape(&s.label));
            }
            out.push_str("</tr></thead>");
        }
        out.push_str("<tbody>");
        for r in &self.rows {
            let _ = write!(out, r#"<tr><th scope="row">{}</th>"#, escape(&r.label));
            for v in r.values.iter().take(shown) {
                let _ = write!(out, "<td>{}</td>", v.map(|v| escape(&self.value(v))).unwrap_or_default());
            }
            out.push_str("</tr>");
        }
        out.push_str("</tbody></table>");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chart(kind: ChartKind, names: &[&str], rows: &[(&str, &[Option<f64>])]) -> Chart {
        Chart {
            kind,
            title: "Sales".into(),
            rows: rows.iter().map(|(l, v)| Row { label: (*l).into(), values: v.to_vec(), color: None }).collect(),
            series: names.iter().map(|n| Series { label: (*n).into(), color: None }).collect(),
            show_values: true,
            prefix: String::new(),
            suffix: String::new(),
            font: 16.0,
            text: "#111111".into(),
            surface: "#ffffff".into(),
            theme: vec!["#ffee00".into(), "#123456".into()],
            lang: "en".into(),
        }
    }

    #[test]
    fn numbers_are_written_as_the_language_does() {
        assert_eq!(number(1234567.5, "en"), "1,234,567.5");
        assert_eq!(number(1234567.5, "de"), "1.234.567,5");
        assert_eq!(number(1234.0, "es"), "1234");
        assert_eq!(number(12345.0, "pt-BR"), "12.345");
        assert_eq!(number(-0.125, "en"), "\u{2212}0.125");
        assert_eq!(number(-0.00001, "en"), "0");
    }

    #[test]
    fn ticks_are_round_and_cover_the_values() {
        assert_eq!(ticks(0.0, 97.0), [0.0, 25.0, 50.0, 75.0, 100.0]);
        assert_eq!(ticks(0.0, 8.0), [0.0, 2.0, 4.0, 6.0, 8.0]);
        let t = ticks(-30.0, 55.0);
        assert!(t[0] <= -30.0 && *t.last().unwrap() >= 55.0 && t.contains(&0.0));
        assert!(ticks(0.0, 0.0).len() > 1);
        assert!(ticks(0.0, 1e12).len() < 8);
    }

    #[test]
    fn every_kind_draws_each_value_once_and_nothing_that_isnt_a_number() {
        let v = [Some(4.0), Some(-2.5)];
        let many: Vec<(&str, &[Option<f64>])> = vec![("A & B", &v), ("<C>", &[None, Some(3.0)]), ("D", &[Some(0.0), None])];
        for kind in [ChartKind::Column, ChartKind::Bar, ChartKind::Line] {
            let s = chart(kind, &["x", "y"], &many).svg(600.0, 300.0);
            assert_eq!(s.matches("<title>").count(), 4, "{s}");
            assert!(s.contains("&lt;C&gt;") && !s.contains("<C>"));
            for (w, h) in [(600.0, 300.0), (20.0, 10.0), (1.0, 1.0)] {
                let s = chart(kind, &["x", "y"], &many).svg(w, h);
                assert!(!s.contains("NaN") && !s.contains("inf"), "{s}");
            }
        }
        let empty = [None];
        for kind in [ChartKind::Column, ChartKind::Bar, ChartKind::Line, ChartKind::Pie] {
            let s = chart(kind, &["x"], &[("A", &empty)]).svg(300.0, 200.0);
            assert!(!s.contains("NaN") && !s.contains("inf"), "{s}");
        }
    }

    #[test]
    fn a_pie_has_the_shares_of_what_is_above_zero() {
        let s = chart(ChartKind::Pie, &["x"], &[("A", &[Some(3.0)]), ("B", &[Some(1.0)]), ("C", &[Some(-1.0)])]).svg(600.0, 300.0);
        assert!(s.contains("3 (75%)") && s.contains("1 (25%)"), "{s}");
        assert_eq!(s.matches("<title>").count(), 2);
        let whole = chart(ChartKind::Pie, &["x"], &[("A", &[Some(3.0)])]).svg(600.0, 300.0);
        assert!(whole.contains("<circle") && whole.contains("100%"));
    }

    #[test]
    fn one_series_takes_the_first_theme_colour_that_shows_and_several_take_the_palette() {
        let one = chart(ChartKind::Column, &["x"], &[("A", &[Some(1.0)])]);
        assert_eq!(one.color(0), "#123456", "yellow on white doesn't show");
        let mut two = chart(ChartKind::Column, &["x", "y"], &[("A", &[Some(1.0), Some(2.0)])]);
        assert_eq!((two.color(0).as_str(), two.color(1).as_str()), (LIGHT[0], LIGHT[1]));
        two.surface = "#101820".into();
        assert_eq!(two.color(0), DARK[0]);
        two.series[1].color = Some("#abcdef".into());
        assert_eq!(two.color(1), "#abcdef");
    }

    #[test]
    fn a_chart_goes_by_what_it_is_on() {
        let id = |n: u32| format!("{n:08x}-0000-4000-8000-000000000000");
        let block = |n: u32, x: f64, more: serde_json::Value| {
            let mut b = serde_json::json!({ "id": id(n), "position": { "x": x, "y": 0 }, "size": { "width": 100, "height": 100 },
                "type": "chart", "series": [{ "label": {} }], "rows": [{ "label": {}, "values": [1] }] });
            b.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            b
        };
        let shape = |n: u32, x: f64, fill: &str| block(n, x, serde_json::json!({ "type": "shape", "shape": "rectangle", "fill": fill }));
        let on = |slide: serde_json::Value| {
            let mut s = serde_json::json!({ "id": id(3), "name": "A", "type": "content" });
            s.as_object_mut().unwrap().extend(slide.as_object().unwrap().clone());
            let c: Course = serde_json::from_value(serde_json::json!({ "id": id(1), "metadata": { "title": { "en": "T" } },
                "theme": { "id": "t", "name": "T", "colors": { "background": "#fafafa" } },
                "scenes": [{ "id": id(2), "name": "S", "slides": [s] }] }))
            .unwrap();
            let it = Id::try_from(id(9).as_str()).unwrap();
            let b = c.slides().next().unwrap().all_blocks().into_iter().find(|b| b.id() == &it).unwrap().clone();
            surface(&c, &b)
        };
        let chart = || block(9, 0.0, serde_json::json!({}));
        assert_eq!(on(serde_json::json!({ "blocks": [chart()] })), "#fafafa");
        assert_eq!(on(serde_json::json!({ "background": { "color": "#101820" }, "blocks": [chart()] })), "#101820");
        // Under it, beside it, over it, and see-through.
        let blocks = [shape(4, 0.0, "#222222"), shape(5, 300.0, "#333333"), shape(6, 0.0, "#ffffff22"), chart(), shape(7, 0.0, "#444444")];
        assert_eq!(on(serde_json::json!({ "blocks": blocks })), "#222222");
        let group = block(5, 0.0, serde_json::json!({ "type": "group", "fill": "#555555", "children": [chart()] }));
        assert_eq!(on(serde_json::json!({ "blocks": [shape(4, 0.0, "#222222"), group] })), "#555555");
        assert_eq!(on(serde_json::json!({ "blocks": [block(9, 0.0, serde_json::json!({ "fill": "#666666" }))] })), "#666666");
        let layer = serde_json::json!({ "id": id(8), "name": "L", "blocks": [chart()] });
        assert_eq!(on(serde_json::json!({ "blocks": [shape(4, 0.0, "#222222")], "layers": [layer] })), "#222222");

        assert_eq!(readable("#111111".into(), "#fafafa"), "#111111");
        assert_eq!(readable("#111111".into(), "#101820"), "#ffffff");
        assert_eq!(readable("#eeeeee".into(), "#ffffff"), "#1a1a1a");
    }

    #[test]
    fn the_table_has_every_value() {
        let t = chart(ChartKind::Line, &["2025", "2026"], &[("North", &[Some(1200.0), None])]).table();
        assert_eq!(
            t,
            r#"<table><caption>Sales</caption><thead><tr><td></td><th scope="col">2025</th><th scope="col">2026</th></tr></thead><tbody><tr><th scope="row">North</th><td>1,200</td><td></td></tr></tbody></table>"#
        );
    }

    #[test]
    fn labels_that_dont_fit_are_cut_or_wrapped() {
        assert_eq!(lines("Customer service", 90.0, 16.0), ["Customer", "service"]);
        assert!(clip("Incomprehensibilities", 60.0, 16.0).ends_with('…'));
        assert_eq!(clip("Short", 60.0, 16.0), "Short");
        let v = [Some(1.0), Some(2.0)];
        let s = chart(ChartKind::Bar, &["x", "y"], &[("Q1", &v), ("Q2", &v)]).svg(560.0, 320.0);
        assert!(s.contains(">Q1<") && !s.contains('…'), "{s}");
        // Thirty names: some of them whole, not all of them cut.
        let names: Vec<String> = (0..30).map(|i| format!("Week {i}")).collect();
        let rows: Vec<(&str, &[Option<f64>])> = names.iter().map(|n| (n.as_str(), &v[..1])).collect();
        for kind in [ChartKind::Column, ChartKind::Line, ChartKind::Bar] {
            let s = chart(kind, &["x"], &rows).svg(560.0, 320.0);
            assert!(s.contains(">Week 0<") && !s.contains('…'), "{s}");
        }
    }
}
