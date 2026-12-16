//! Laying a slide out in a theme pack's layout (see
//! `scormcraft_theme_packs::layout` for what a layout is).
//!
//! The slide's content is read by role ([`crate::Content`]), then poured
//! into a copy of the layout: each slot takes the content block for its
//! role, and each item container is repeated for every item. A content block
//! keeps its id, words, pictures, animations and states; it takes its place,
//! size and look from the slot. Everything else in the layout (panels,
//! shapes, rules) is copied with new ids that start `theme-`, so the next
//! layout knows it drew them: a shape without that mark is the author's, and
//! stays where they put it. The slide's background comes from the layout
//! too: it is part of the look.
//!
//! Nothing is lost. Content the layout has no slot for goes after the
//! nearest slot of a like kind (an item part after the title, a picture
//! after the title), drawn like the lead. A layout's labels are its own
//! words, drawn as written; they are never read back as content.

use scormcraft_core::schema::{Slide, StageSize, Theme};
use scormcraft_core::Id;
use scormcraft_theme_packs::layout::{Part, Slot, LAYOUT_PREFIX};
use scormcraft_theme_packs::TemplateCategory;
use serde_json::{json, Value};

use crate::content::{self, Content, Item};
use crate::Refusal;

/// Fields that are the slot's, not the content's: where the block sits and
/// how it looks.
const LOOK: [&str; 20] = [
    "position", "size", "flow", "colSpan", "layerOrder", "name", "style", "background", "border", "shadow", "shadows", "fill", "rotation",
    "outline", "clip", "opacity", "flipH", "flipV", "fit", "radius",
];

/// `slide` laid out in `layout` (a pack template whose top-level container
/// is named `Layout: …`), on a stage of `stage`. The layout's looks are the
/// pack's own, so nothing is restyled here; the content was restyled for the
/// pack's theme before (see [`apply_pack`]).
pub fn relayout(slide: &Slide, layout: &Slide, stage: StageSize) -> Result<Slide, Refusal> {
    let content = content::read(slide)?;
    let layout_json = serde_json::to_value(layout).map_err(|_| Refusal::UnknownDesign)?;
    let blocks = layout_json.get("blocks").and_then(Value::as_array).cloned().unwrap_or_default();

    let mut fill = Fill { c: content, placed_after: None };
    let mut out: Vec<Value> = blocks.into_iter().flat_map(|b| fill.block(b, None)).collect();
    fill.rest(&mut out);
    for b in &mut out {
        if b.get("name").and_then(Value::as_str).is_some_and(|n| n.starts_with(LAYOUT_PREFIX)) {
            b["position"] = json!({ "x": 0, "y": 0 });
            b["size"] = json!({ "width": stage.width, "height": stage.height });
        }
    }
    out.append(&mut fill.c.kept);

    let mut v = serde_json::to_value(slide).map_err(|_| Refusal::UnknownDesign)?;
    let mut present = Vec::new();
    out.iter().for_each(|b| crate::build::ids(b, &mut present));
    // Animations of the old layout's decoration go with it.
    if let Some(entries) = v.pointer_mut("/timeline/entries").and_then(Value::as_array_mut) {
        entries.retain(|e| e.get("objectId").and_then(Value::as_str).is_some_and(|id| present.iter().any(|p| p == id)));
    }
    let o = v.as_object_mut().expect("a slide is an object");
    o.insert("blocks".into(), Value::Array(out));
    for k in ["background", "backgroundStack"] {
        match layout_json.get(k) {
            Some(x) => o.insert(k.into(), x.clone()),
            None => o.remove(k),
        };
    }
    serde_json::from_value(v).map_err(|_| Refusal::UnknownDesign)
}

/// The category a slide is laid out as: the layout it was given, or a
/// guess from its content.
pub fn category_of(slide: &Slide, first: bool) -> TemplateCategory {
    if let Some(c) = scormcraft_theme_packs::layout::layout_category(slide) {
        return c;
    }
    use scormcraft_core::schema::SlideKind;
    match &slide.kind {
        SlideKind::Quiz { .. } | SlideKind::QuizPool { .. } => return TemplateCategory::Quiz,
        SlideKind::Results { .. } => return TemplateCategory::Summary,
        _ => {}
    }
    if first {
        return TemplateCategory::Cover;
    }
    match content::read(slide) {
        Ok(c) if c.items.len() >= 2 => TemplateCategory::Steps,
        Ok(c) if c.lead.is_none() && c.extras.is_empty() && c.media.is_empty() => TemplateCategory::Divider,
        _ => TemplateCategory::Concept,
    }
}

/// Where to look for a layout when the pack has none for a category: the
/// category itself, then the nearest others.
pub fn fallbacks(c: TemplateCategory) -> &'static [TemplateCategory] {
    use TemplateCategory::*;
    match c {
        Cover => &[Cover, Divider, Concept],
        Divider => &[Divider, Cover, Concept],
        Concept => &[Concept, Steps, Divider],
        Steps => &[Steps, Checklist, Summary, Concept],
        Checklist => &[Checklist, Steps, Summary, Concept],
        Summary => &[Summary, Checklist, Steps, Concept],
        Quiz => &[Quiz, Concept],
        Series => &[Series, Concept, Steps],
        Other => &[Other, Concept],
    }
}

struct Fill {
    c: Content,
    /// The last slot filled, as (path of indexes is not kept; just the
    /// look), so leftovers can be drawn like the lead.
    placed_after: Option<Value>,
}

fn name(b: &Value) -> Option<&str> {
    b.get("name").and_then(Value::as_str)
}

fn slot(b: &Value) -> Option<Slot> {
    Slot::parse(name(b)?)
}

/// A copy of `b` and everything in it with new ids, marked as the theme's.
fn fresh(mut b: Value) -> Value {
    if let Some(o) = b.as_object_mut() {
        o.insert("id".into(), json!(Id::with_prefix(content::THEME_ID_PREFIX).to_string()));
        if let Some(Value::Array(ch)) = o.get_mut("children") {
            let old = std::mem::take(ch);
            *ch = old.into_iter().map(fresh).collect();
        }
    }
    b
}

/// The content block `c` in the place and look of the slot `s`.
fn place(c: &Value, s: &Value, slot_name: &str) -> Value {
    let mut b = c.clone();
    let o = b.as_object_mut().expect("a block is an object");
    for k in LOOK {
        o.remove(k);
    }
    if let Some(so) = s.as_object() {
        for k in LOOK {
            if let Some(v) = so.get(k) {
                o.insert(k.into(), v.clone());
            }
        }
    }
    // A text keeps its own text-only settings the slot doesn't set.
    if let (Some(cs), Some(st)) = (c.get("style").and_then(Value::as_object), o.get_mut("style").and_then(Value::as_object_mut)) {
        if let (Some(v), false) = (cs.get("overflow"), st.contains_key("overflow")) {
            st.insert("overflow".into(), v.clone());
        }
    }
    o.insert("name".into(), json!(slot_name));
    b
}

/// A slot's sample text replaced by `text`, for numbers the layout draws.
fn with_text(mut b: Value, text: &str) -> Value {
    if let Some(m) = b.get_mut("content").and_then(Value::as_object_mut) {
        for v in m.values_mut() {
            *v = json!(format!("<p>{text}</p>"));
        }
    }
    b
}

impl Fill {
    /// The blocks that stand for layout block `b`: the content for a slot,
    /// nothing for an empty one, a copy for decoration. `item` is the item
    /// being filled when inside an item container.
    fn block(&mut self, b: Value, item: Option<(usize, &mut Item, usize)>) -> Vec<Value> {
        match slot(&b) {
            Some(Slot::Eyebrow) => self.one(|c| c.eyebrow.take(), &b, "Eyebrow"),
            Some(Slot::Title) => self.one(|c| c.title.take(), &b, "Title"),
            Some(Slot::Lead) => self.one(|c| c.lead.take(), &b, "Lead"),
            Some(Slot::Footer) => self.one(|c| c.footer.take(), &b, "Footer"),
            Some(Slot::Extra) => {
                let extras = std::mem::take(&mut self.c.extras);
                self.placed_after = Some(b.clone());
                extras.iter().map(|e| place(e, &b, "Extra")).collect()
            }
            Some(Slot::Button) => self.one(|c| (!c.buttons.is_empty()).then(|| c.buttons.remove(0)), &b, "Button"),
            Some(Slot::Media) => self.one(|c| (!c.media.is_empty()).then(|| c.media.remove(0)), &b, "Media"),
            Some(Slot::Part(_, part)) => match item {
                Some((n, it, digits)) => {
                    let nm = Slot::Part(n, part).name();
                    match part {
                        Part::Mark => it.mark.take().map(|m| vec![place(&m, &b, &nm)]).unwrap_or_default(),
                        Part::Title => it.title.take().map(|m| vec![place(&m, &b, &nm)]).unwrap_or_default(),
                        Part::Body => std::mem::take(&mut it.body).iter().map(|m| place(m, &b, &nm)).collect(),
                        // An item that has its own mark (S, T, O, P) shows it here.
                        Part::Number if it.mark.is_some() => {
                            let m = it.mark.take().expect("checked");
                            vec![place(&m, &b, &Slot::Part(n, Part::Mark).name())]
                        }
                        Part::Number => {
                            let num = format!("{n:0digits$}");
                            let mut d = fresh(with_text(b, &num));
                            d["name"] = json!(nm);
                            vec![d]
                        }
                        Part::Check => {
                            let mut d = fresh(b);
                            d["name"] = json!(nm);
                            vec![d]
                        }
                    }
                }
                // A part outside its item: the layout check refuses these.
                None => Vec::new(),
            },
            // Item containers are handled by their parent's list; labels
            // are the layout's own, like its shapes.
            Some(Slot::Item(_) | Slot::Label) | None => {
                let mut d = fresh(b);
                if let Some(Value::Array(ch)) = d.get_mut("children") {
                    let old = std::mem::take(ch);
                    let holds_items = !old.is_empty() && old.iter().all(|b| matches!(slot(b), Some(Slot::Item(_))));
                    let free = is_free(&d);
                    let filled = self.list(old, item, free);
                    // A panel made only to hold the items goes when there are none.
                    if holds_items && filled.is_empty() {
                        return Vec::new();
                    }
                    if let Some(Value::Array(ch)) = d.get_mut("children") {
                        *ch = filled;
                    }
                }
                vec![d]
            }
        }
    }

    fn one(&mut self, take: impl FnOnce(&mut Content) -> Option<Value>, s: &Value, nm: &str) -> Vec<Value> {
        self.placed_after = Some(s.clone());
        take(&mut self.c).map(|c| vec![place(&c, s, nm)]).unwrap_or_default()
    }

    /// A list of sibling layout blocks. The item containers among them are
    /// repeated for the slide's items: item 1 in the first, and so on; items
    /// past the last container repeat it, shifted by the step between the
    /// last two when the list is placed freely.
    fn list(&mut self, blocks: Vec<Value>, mut item: Option<(usize, &mut Item, usize)>, free: bool) -> Vec<Value> {
        let shells: Vec<Value> = blocks.iter().filter(|b| matches!(slot(b), Some(Slot::Item(_)))).cloned().collect();
        let mut out = Vec::new();
        let mut items_done = false;
        for b in blocks {
            if matches!(slot(&b), Some(Slot::Item(_))) {
                if items_done || item.is_some() {
                    continue;
                }
                items_done = true;
                let items = std::mem::take(&mut self.c.items);
                for (i, mut it) in items.into_iter().enumerate() {
                    let n = i + 1;
                    let shell = shells[i.min(shells.len() - 1)].clone();
                    let digits = digits_of(&shell);
                    let mut shell = shell;
                    if i >= shells.len() && free {
                        shift(&mut shell, &shells, i);
                    }
                    let mut built = self.block_in_item(shell, n, &mut it, digits);
                    built["name"] = json!(Slot::Item(n).name());
                    out.push(built);
                    // Parts the shell had no slot for go in after it.
                    for extra in it.mark.into_iter().chain(it.title).chain(it.body) {
                        self.c.extras.push(extra);
                    }
                }
                continue;
            }
            let reborrow = item.as_mut().map(|(n, it, d)| (*n, &mut **it, *d));
            out.extend(self.block(b, reborrow));
        }
        out
    }

    fn block_in_item(&mut self, shell: Value, n: usize, it: &mut Item, digits: usize) -> Value {
        let mut d = fresh(shell);
        let free = is_free(&d);
        if let Some(Value::Array(ch)) = d.get_mut("children") {
            let old = std::mem::take(ch);
            let filled = self.list(old, Some((n, it, digits)), free);
            if let Some(Value::Array(ch)) = d.get_mut("children") {
                *ch = filled;
            }
        }
        d
    }

    /// What no slot took: drawn like the lead (or the last slot filled),
    /// after the heading, in the top-level container.
    fn rest(&mut self, out: &mut Vec<Value>) {
        let c = &mut self.c;
        let mut left: Vec<Value> = Vec::new();
        left.extend(c.eyebrow.take());
        left.extend(c.title.take());
        left.extend(c.lead.take());
        left.append(&mut c.extras);
        for it in std::mem::take(&mut c.items) {
            left.extend(it.mark);
            left.extend(it.title);
            left.extend(it.body);
        }
        left.extend(c.footer.take());
        let mut media = std::mem::take(&mut c.media);
        let mut buttons = std::mem::take(&mut c.buttons);
        if left.is_empty() && media.is_empty() && buttons.is_empty() {
            return;
        }
        let look = self.placed_after.clone().unwrap_or_else(|| json!({ "flow": { "width": "fill", "height": "hug" } }));
        let mut extra: Vec<Value> = left.iter().map(|t| place(t, &look, "Extra")).collect();
        extra.extend(media.drain(..).map(|m| {
            let mut m = m;
            m["flow"] = json!({ "width": "fill", "height": { "fixed": 240 } });
            m
        }));
        extra.append(&mut buttons);
        // Into the top-level container if it flows, else freely placed below.
        match out.iter_mut().find(|b| name(b).is_some_and(|n| n.starts_with(LAYOUT_PREFIX)) && b.get("children").is_some()) {
            Some(root) if root.get("layout").and_then(Value::as_str).is_some_and(|l| l != "free") => {
                if let Some(Value::Array(ch)) = root.get_mut("children") {
                    ch.extend(extra);
                }
            }
            _ => out.extend(extra),
        }
    }
}

/// Whether a container or group places its children freely, not in flow.
fn is_free(b: &Value) -> bool {
    !matches!(b.get("layout").and_then(Value::as_str), Some("row" | "column" | "grid"))
}

/// How many digits a layout writes item numbers with: 2 for `01`.
fn digits_of(shell: &Value) -> usize {
    fn find(b: &Value) -> Option<usize> {
        if matches!(slot(b), Some(Slot::Part(_, Part::Number))) {
            let text = content::plain(b);
            return Some(if text.len() >= 2 && text.starts_with('0') { text.len() } else { 1 });
        }
        b.get("children").and_then(Value::as_array)?.iter().find_map(find)
    }
    find(shell).unwrap_or(1)
}

/// Move a repeated item container on by the step between the layout's
/// last two, once for each item past them.
fn shift(shell: &mut Value, shells: &[Value], i: usize) {
    let pos = |b: &Value, k: &str| b.get("position").and_then(|p| p.get(k)).and_then(Value::as_f64).unwrap_or(0.0);
    if shells.len() < 2 {
        return;
    }
    let (a, b) = (&shells[shells.len() - 2], &shells[shells.len() - 1]);
    let times = (i + 1 - shells.len()) as f64;
    let (dx, dy) = (pos(b, "x") - pos(a, "x"), pos(b, "y") - pos(a, "y"));
    shell["position"] = json!({ "x": pos(b, "x") + dx * times, "y": pos(b, "y") + dy * times });
}

/// What applying a pack does to a course: its new theme and fonts, and
/// every slide that changed.
#[derive(Debug, Clone)]
pub struct Applied {
    pub theme: Theme,
    pub fonts: scormcraft_core::schema::FontRegistry,
    pub slides: Vec<Slide>,
    /// Slides that kept their layout: no text to lay out, or a trigger that
    /// points at the old layout's decoration. They are still restyled.
    pub kept: usize,
}

/// Apply `pack` to `course`, as the studio's **Apply to this course** does.
/// The pack's theme (with `colorway` merged in) replaces the course's, its
/// fonts join the course's, and every slide is restyled. When the pack has
/// layouts, every slide is also rebuilt in the layout for its category, so
/// the whole course takes the pack's layout and keeps every word.
pub fn apply_pack(course: &scormcraft_core::schema::Course, pack: &scormcraft_theme_packs::ThemePack, colorway: Option<&str>) -> Applied {
    let mut fonts = course.fonts.clone();
    fonts.extend(scormcraft_theme_packs::font_registry(&pack.fonts));
    let mut theme = pack.themed(colorway);
    if theme.player.is_none() {
        theme.player = course.theme.player.clone();
    }
    if theme.logo.is_none() {
        theme.logo = course.theme.logo.clone();
    }
    scormcraft_theme_packs::keep_saved_styles(&course.theme, &mut theme);
    let mut kept = 0;
    let slides = course
        .slides()
        .enumerate()
        .filter_map(|(i, s)| {
            let restyled = scormcraft_theme_packs::restyle_slide(s, &course.theme, &theme);
            let category = category_of(s, i == 0);
            let layout = fallbacks(category).iter().find_map(|c| pack.layout(*c));
            let out = match layout.map(|l| relayout(&restyled, l, course.stage_size)) {
                Some(Ok(mut laid)) => {
                    // The slide remembers what it is, not the layout it fell back to.
                    name_category(&mut laid, category);
                    laid
                }
                Some(Err(_)) => {
                    kept += 1;
                    restyled
                }
                None => restyled,
            };
            (out != *s).then_some(out)
        })
        .collect();
    Applied { theme, fonts, slides, kept }
}

fn name_category(slide: &mut Slide, category: TemplateCategory) {
    for b in &mut slide.base.blocks {
        if b.base.name.as_deref().is_some_and(|n| n.starts_with(LAYOUT_PREFIX)) {
            b.base.name = Some(format!("{LAYOUT_PREFIX}{}", category.key()));
        }
    }
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
