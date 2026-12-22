//! Text that is hard to read, gathered by colour so an author can settle a
//! whole course in a few choices ("this grey on this blue, 14 texts"), and
//! the change that settles one: writing those words in another colour.

use std::collections::HashMap;

use scormcraft_core::schema::{Block, BlockKind, Course};
use scormcraft_core::{Color, Id};

use crate::{check, contrast, Rgb};

/// One text in a colour that is hard to read.
#[derive(Debug, Clone, PartialEq)]
pub struct ProblemText {
    pub slide: Id,
    /// Its place in the course, from 1.
    pub slide_number: usize,
    pub slide_name: String,
    pub block: Id,
    pub sample: String,
    /// The colour as the course writes it there (it may name a theme colour).
    pub written: String,
}

/// A text colour that is hard to read on one background (or on ones nobody
/// could tell apart), and everywhere the course uses the two together.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorProblem {
    pub text: Rgb,
    /// The backgrounds, the hardest to read on first.
    pub behind: Vec<Rgb>,
    /// The lowest ratio among the places.
    pub ratio: f64,
    /// The most any of the places needs (small text needs more than large).
    pub needed: f64,
    pub places: Vec<ProblemText>,
}

/// Two colours this close in every channel are one choice for the author:
/// imported themes often round the same colour differently.
const SAME: f64 = 4.0;

fn near(a: Rgb, b: Rgb) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= SAME)
}

/// The contrast problems of `course`, most used first.
pub fn color_problems(course: &Course) -> Vec<ColorProblem> {
    let numbers: HashMap<&Id, usize> = course.slides().enumerate().map(|(i, s)| (s.id(), i + 1)).collect();
    let mut out: Vec<ColorProblem> = Vec::new();
    for f in check(course) {
        let (Some(c), Some(block)) = (f.colors, f.block) else { continue };
        let place = ProblemText { slide_number: numbers.get(&f.slide).copied().unwrap_or(0), slide: f.slide, slide_name: f.slide_name, block, sample: c.sample, written: c.written };
        match out.iter_mut().find(|p| p.text == c.text && near(p.behind[0], c.behind)) {
            Some(p) => {
                if !p.behind.contains(&c.behind) {
                    p.behind.push(c.behind);
                }
                p.ratio = p.ratio.min(c.ratio);
                p.needed = p.needed.max(c.needed);
                p.places.push(place);
            }
            None => out.push(ColorProblem { text: c.text, behind: vec![c.behind], ratio: c.ratio, needed: c.needed, places: vec![place] }),
        }
    }
    for p in &mut out {
        let text = p.text;
        p.behind.sort_by(|a, b| contrast(text, *a).total_cmp(&contrast(text, *b)));
    }
    // Stable, so equals stay in course order.
    out.sort_by_key(|p| std::cmp::Reverse(p.places.len()));
    out
}

/// `c` as `#rrggbb`.
pub fn hex(c: Rgb) -> String {
    let [r, g, b] = c.map(|v| v.round().clamp(0.0, 255.0) as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

impl ColorProblem {
    /// The contrast `color` would have, on the hardest of the backgrounds.
    pub fn ratio_with(&self, color: Rgb) -> f64 {
        self.behind.iter().map(|b| contrast(color, *b)).fold(f64::INFINITY, f64::min)
    }

    /// The shade nearest to the text's colour that is readable: lightened or
    /// darkened, whichever changes it less. Large text may have as little as
    /// 3:1, which still looks faint, so this aims for small text's 4.5:1 and
    /// settles for what is needed only where that can't be had. `None` when
    /// no shade will do.
    pub fn readable_shade(&self) -> Option<String> {
        self.shade_reaching(self.needed.max(4.5)).or_else(|| self.shade_reaching(self.needed))
    }

    fn shade_reaching(&self, ratio: f64) -> Option<String> {
        (0..=100).find_map(|step| {
            let t = f64::from(step) / 100.0;
            [[255.0; 3], [0.0; 3]]
                .map(|to| [0, 1, 2].map(|i| (self.text[i] + (to[i] - self.text[i]) * t).round()))
                .into_iter()
                .filter(|c| self.ratio_with(*c) >= ratio)
                .max_by(|a, b| self.ratio_with(*a).total_cmp(&self.ratio_with(*b)))
                .map(hex)
        })
    }
}

/// Write the words of `problem` in `color`, wherever the problem is. Other
/// text in the same colour, readable where it is, keeps it. Returns how many
/// texts changed.
pub fn recolor(course: &mut Course, problem: &ColorProblem, color: &Color) -> usize {
    let mut wanted: Wanted = HashMap::new();
    for p in &problem.places {
        wanted.entry(&p.block).or_default().push(&p.written);
    }
    change(course, &wanted, color)
}

fn change(course: &mut Course, wanted: &Wanted, color: &Color) -> usize {
    let mut changed = 0;
    for slide in course.scenes.iter_mut().flat_map(|s| &mut s.slides) {
        walk(&mut slide.base.blocks, wanted, color, &mut changed);
        for layer in &mut slide.base.layers {
            walk(&mut layer.blocks, wanted, color, &mut changed);
        }
    }
    changed
}

/// The most colours changed in one text; a real one has a handful.
const MAX_COLORS: usize = 32;

/// Turn dark text that can't be read on the dark background behind it white,
/// and leave the background as it is. Text that is light already, and text
/// on a picture or a gradient, stays. Returns the numbers of the slides
/// changed, from 1, in course order.
pub fn whiten_dark_text(course: &mut Course) -> Vec<usize> {
    const WHITE: Rgb = [255.0; 3];
    const READS: f64 = 4.5;
    let mut wanted: HashMap<Id, (Id, Vec<String>)> = HashMap::new();
    for f in check(course) {
        let (Some(c), Some(block)) = (f.colors, f.block) else { continue };
        // Dark on dark: white reads on what is behind, and wouldn't on the text's own colour.
        if contrast(WHITE, c.behind) >= READS && contrast(WHITE, c.text) >= READS {
            let colors = &mut wanted.entry(block).or_insert_with(|| (f.slide, Vec::new())).1;
            if colors.len() < MAX_COLORS {
                colors.push(c.written);
            }
        }
    }
    if wanted.is_empty() {
        return Vec::new();
    }
    let slides: std::collections::HashSet<&Id> = wanted.values().map(|(s, _)| s).collect();
    let numbers = course.slides().enumerate().filter(|(_, s)| slides.contains(s.id())).map(|(i, _)| i + 1).collect();
    let by_block: Wanted = wanted.iter().map(|(b, (_, colors))| (b, colors.iter().map(String::as_str).collect())).collect();
    change(course, &by_block, &Color::hex("#ffffff"));
    numbers
}

/// The texts to change, and which of their colours.
type Wanted<'a> = HashMap<&'a Id, Vec<&'a str>>;

fn walk(blocks: &mut [Block], wanted: &Wanted, to: &Color, changed: &mut usize) {
    for b in blocks {
        let hit = wanted.get(b.id());
        match &mut b.kind {
            BlockKind::Text { content, style } if hit.is_some() => {
                let mut any = false;
                for from in hit.into_iter().flatten() {
                    for html in content.0.values_mut() {
                        if let Some(new) = with_inline_color(html, from, to.as_str()) {
                            *html = new;
                            any = true;
                        }
                    }
                    if style.color.as_str() == *from {
                        style.color = to.clone();
                        any = true;
                    }
                }
                *changed += usize::from(any);
            }
            BlockKind::Group { children } | BlockKind::Container { children, .. } => walk(children, wanted, to, changed),
            BlockKind::ScrollPanel { inner_blocks, .. } => walk(inner_blocks, wanted, to, changed),
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Colours inside a text's HTML
// ---------------------------------------------------------------------------

/// The value of a tag's `style` attribute, as a range of `tag`.
fn style_range(tag: &str) -> Option<std::ops::Range<usize>> {
    // ASCII lowercasing keeps every byte where it was.
    let lower = tag.to_ascii_lowercase();
    let at = lower.find(" style=")? + " style=".len();
    let quote = tag[at..].chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let start = at + 1;
    Some(start..start + tag[start..].find(quote)?)
}

/// The value of the `color` property in a style, as a range of `style`.
fn color_range(style: &str) -> Option<std::ops::Range<usize>> {
    let mut at = 0;
    let mut found = None;
    for decl in style.split(';') {
        if let Some((name, value)) = decl.split_once(':') {
            if name.trim().eq_ignore_ascii_case("color") {
                let lead = value.len() - value.trim_start().len();
                let start = at + name.len() + 1 + lead;
                // The last one wins, as in a browser.
                found = Some(start..start + value.trim().len());
            }
        }
        at += decl.len() + 1;
    }
    found
}

/// Where each tag of `html` is, `<` to `>`.
fn tags(html: &str) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        let start = at + html[at..].find('<')?;
        let end = start + html[start..].find('>')? + 1;
        at = end;
        Some(start..end)
    })
}

fn tag_name(tag: &str) -> String {
    tag.trim_start_matches(['<', '/']).chars().take_while(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase()
}

/// The words of `html` with the colour each is written in, or `None` for the
/// text's own. Runs with no words are left out.
pub(crate) fn runs(html: &str) -> Vec<(Option<String>, String)> {
    let mut out = Vec::new();
    let mut open: Vec<(String, Option<String>)> = Vec::new();
    let mut add = |text: &str, open: &[(String, Option<String>)]| {
        let words = text.replace("&nbsp;", " ").split_whitespace().collect::<Vec<_>>().join(" ");
        if !words.is_empty() {
            out.push((open.iter().rev().find_map(|(_, c)| c.clone()), words));
        }
    };
    let mut at = 0;
    for range in tags(html) {
        add(&html[at..range.start], &open);
        at = range.end;
        let tag = &html[range];
        let name = tag_name(tag);
        if tag.starts_with("</") {
            if let Some(i) = open.iter().rposition(|(n, _)| *n == name) {
                open.truncate(i);
            }
        } else if !tag.ends_with("/>") && !matches!(name.as_str(), "" | "br" | "hr" | "img" | "wbr") {
            let color = style_range(tag).map(|r| &tag[r]).and_then(|s| color_range(s).map(|c| s[c].to_owned()));
            open.push((name, color));
        }
    }
    add(&html[at..], &open);
    out
}

/// `html` with inline `from` colours changed to `to`; `None` if it has none.
fn with_inline_color(html: &str, from: &str, to: &str) -> Option<String> {
    let mut out = String::with_capacity(html.len());
    let mut at = 0;
    for range in tags(html) {
        let tag = &html[range.clone()];
        let Some(style) = style_range(tag) else { continue };
        let Some(color) = color_range(&tag[style.clone()]) else { continue };
        let start = range.start + style.start + color.start;
        let end = range.start + style.start + color.end;
        if &html[start..end] == from {
            out.push_str(&html[at..start]);
            out.push_str(to);
            at = end;
        }
    }
    (at > 0).then(|| out + &html[at..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id(n: u32) -> String {
        format!("{n:08x}-0000-4000-8000-000000000000")
    }

    fn text(n: u32, html: &str, color: &str, size: u32) -> serde_json::Value {
        json!({ "id": id(n), "type": "text", "position": { "x": 0, "y": if n == 0x14 { 10 } else { (n - 10) * 50 } }, "size": { "width": 400, "height": 40 },
            "content": { "en": html }, "style": { "color": color, "fontSize": size } })
    }

    /// Two dark slides, with text in the theme's colour, in a literal colour,
    /// and with one dark word among light ones.
    fn course() -> Course {
        let slide = |n: u32, blocks: serde_json::Value| json!({ "id": id(n), "name": format!("S{n}"), "type": "content", "background": { "color": "#102030" }, "blocks": blocks });
        serde_json::from_value(json!({
            "id": id(1), "metadata": { "title": { "en": "T" } },
            "scenes": [{ "id": id(2), "name": "Scene", "slides": [
                slide(3, json!([text(10, "<p>Dark one</p>", "#333333", 16), text(11, "<p>Light <span style=\"font-weight:bold;color:#222222\">dark word</span></p>", "#ffffff", 16)])),
                slide(4, json!([text(12, "<p>Dark two</p>", "#333333", 40),
                    { "id": id(13), "type": "container", "position": { "x": 0, "y": 300 }, "size": { "width": 400, "height": 100 }, "fill": "#ffffff",
                      "children": [text(0x14, "<p>Dark on white</p>", "#333333", 16)] }]))
            ] }]
        }))
        .unwrap()
    }

    #[test]
    fn dark_text_on_dark_turns_white_and_nothing_else_changes() {
        let mut c = course();
        // A mid grey is hard to read there too, but it isn't dark: it stays.
        c.scenes[0].slides[0].base.blocks.push(serde_json::from_value(text(15, "<p>Grey</p>", "#787878", 16)).unwrap());
        let before = serde_json::to_value(&c).unwrap();
        assert_eq!(whiten_dark_text(&mut c), [1, 2]);
        let after = serde_json::to_value(&c).unwrap();
        let slide = |v: &serde_json::Value, n: usize| v["scenes"][0]["slides"][n].clone();
        let (one, two) = (slide(&after, 0), slide(&after, 1));
        assert_eq!(one["background"], slide(&before, 0)["background"]);
        assert_eq!(one["blocks"][0]["style"]["color"], "#ffffff");
        assert_eq!(one["blocks"][1]["content"]["en"], "<p>Light <span style=\"font-weight:bold;color:#ffffff\">dark word</span></p>");
        assert_eq!(one["blocks"][2], slide(&before, 0)["blocks"][2]);
        assert_eq!(two["blocks"][0]["style"]["color"], "#ffffff");
        // Readable where it is: on white.
        assert_eq!(two["blocks"][1], slide(&before, 1)["blocks"][1]);
        assert!(whiten_dark_text(&mut c).is_empty(), "once is enough");
    }

    #[test]
    fn the_words_colours_are_read_from_the_html() {
        assert_eq!(runs("<p>a <span style='COLOR: red ; x:y'>b <b>c</b></span> d</p>"), [
            (None, "a".to_owned()), (Some("red".to_owned()), "b".to_owned()), (Some("red".to_owned()), "c".to_owned()), (None, "d".to_owned())
        ]);
        // A background colour isn't a text colour, a break holds nothing, and broken HTML is no reason to stop.
        assert_eq!(runs("x<br>y<span style=\"background-color:#000\">z"), [(None, "x".to_owned()), (None, "y".to_owned()), (None, "z".to_owned())]);
        assert!(runs("<p>&nbsp;</p>").is_empty());
        assert_eq!(runs("é <span style=\"color:#é").len(), 1);
    }

    #[test]
    fn problems_are_gathered_by_colour_with_the_places_they_show() {
        let found = color_problems(&course());
        assert_eq!(found.iter().map(|p| (hex(p.text), p.places.len(), p.needed)).collect::<Vec<_>>(), [("#333333".to_owned(), 2, 4.5), ("#222222".to_owned(), 1, 4.5)]);
        assert_eq!(found[1].places[0].sample, "dark word", "only the words that are hard to read");
    }

    #[test]
    fn a_fix_changes_those_words_and_nothing_else() {
        let mut c = course();
        let before = c.clone();
        let found = color_problems(&c);
        for p in &found {
            let shade = p.readable_shade().unwrap();
            assert_eq!(recolor(&mut c, p, &Color::try_from(shade).unwrap()), p.places.len());
        }
        assert!(color_problems(&c).is_empty());
        let style = |c: &Course, n: u32| {
            let all: Vec<Block> = c.slides().flat_map(|s| s.all_blocks().into_iter().cloned().collect::<Vec<_>>()).collect();
            serde_json::to_value(all.iter().find(|b| b.id().as_str() == id(n)).unwrap()).unwrap()
        };
        // The same grey on a white card was fine, and stays.
        assert_eq!(style(&c, 0x14), style(&before, 0x14));
        // The light words keep their white and the word its weight.
        let mixed = style(&c, 11);
        assert_eq!(mixed["style"]["color"], "#ffffff");
        assert!(mixed["content"]["en"].as_str().unwrap().starts_with("<p>Light <span style=\"font-weight:bold;color:#"));
        assert_eq!(recolor(&mut c, &found[0], &Color::try_from("#ffffff".to_owned()).unwrap()), 0, "already settled");
    }

    fn problem(text: Rgb, behind: &[Rgb], needed: f64) -> ColorProblem {
        ColorProblem { text, behind: behind.to_vec(), ratio: 1.0, needed, places: vec![] }
    }

    #[test]
    fn a_readable_shade_is_the_nearest_one_that_passes() {
        let shade = |p: &ColorProblem| crate::parse_alpha(&p.readable_shade().unwrap()).unwrap().0;
        let p = problem([51.0; 3], &[[16.0, 32.0, 48.0]], 4.5);
        let ratio = p.ratio_with(shade(&p));
        assert!((4.5..4.8).contains(&ratio), "{ratio}");
        // Dark text on a light ground goes darker, not lighter.
        assert!(shade(&problem([150.0; 3], &[[255.0; 3]], 4.5))[0] < 150.0);
        // Readable on every one of the backgrounds.
        let two = problem([255.0; 3], &[[152.0, 201.0, 183.0], [148.0, 198.0, 180.0]], 4.5);
        assert!(two.ratio_with(shade(&two)) >= 4.5);
        // Large text is taken past the 3:1 it could stop at.
        let large = problem([255.0; 3], &[[103.0, 175.0, 147.0]], 3.0);
        assert!(large.ratio_with(shade(&large)) >= 4.5);
        // A mid grey can't reach 7:1 either way.
        assert_eq!(problem([119.0; 3], &[[119.0; 3]], 7.0).readable_shade(), None);
    }

    #[test]
    fn backgrounds_nobody_can_tell_apart_are_one_choice_and_so_are_two_names_for_a_colour() {
        let slide = |n: u32, bg: &str, color: &str| json!({ "id": id(n), "name": "S", "type": "content", "background": { "color": bg }, "blocks": [text(n + 20, "<p>Hi</p>", color, 16)] });
        let mut c: Course = serde_json::from_value(json!({
            "id": id(1), "metadata": { "title": { "en": "T" } },
            "theme": { "id": "t", "name": "T", "colors": { "background": "#ffffff", "text": "#111111", "primary": "#1d4ed8" } },
            "scenes": [{ "id": id(2), "name": "Scene", "slides": [slide(11, "#98c9b7", "#ffffff"), slide(12, "#97c9b6", "var(--pd-background)"), slide(13, "#203040", "#111111")] }]
        }))
        .unwrap();
        let found = color_problems(&c);
        assert_eq!(found.iter().map(|p| (p.places.len(), p.behind.len())).collect::<Vec<_>>(), [(2, 2), (1, 1)]);
        assert_eq!(recolor(&mut c, &found[0], &Color::try_from("#000000".to_owned()).unwrap()), 2);
        assert_eq!(color_problems(&c).len(), 1);
    }
}
