//! One slide: its layout and master, shapes, background, notes,
//! transition, animations and links, assembled into a SCORMCraft slide.

use std::collections::HashMap;

use scormcraft_core::limits::MAX_ITEMS;
use scormcraft_core::schema::{
    is_safe_action_target, Background, BackgroundFit, BackgroundLayer, BackgroundStack, Block, LayerCommon, LinkTarget, Timeline, TimelineEntry, Trigger,
    TriggerAction, TriggerEvent,
};
use scormcraft_core::Id;
use roxmltree::{Document, Node};
use serde_json::{json, Map, Value};

use crate::archive::Package;
use crate::color::{Palette, Theme};
use crate::deck::Deck;
use crate::geom::Space;
use crate::paint::{self, Paint};
use crate::rels::{Link, Rels};
use crate::shapes::{placeholders, Part, Ph, Styles, TitleCandidate, Walker};
use crate::text::LstStyle;
use crate::timing;
use crate::xml;

/// Longest slide name kept.
const MAX_NAME_CHARS: usize = 100;
/// Longest speaker note kept.
const MAX_NOTES_CHARS: usize = 5_000;

/// A part read from the package: its path, text and relationships.
pub struct Loaded {
    pub text: String,
    pub rels: Rels,
}

/// A layout or master, read once for all the slides that use it.
pub struct Sheet<'d> {
    /// `None` when it could not be read.
    doc: Option<&'d Document<'d>>,
    rels: &'d Rels,
    placeholders: Vec<Ph<'d>>,
    /// Elements in it.
    size: usize,
}

impl<'d> Sheet<'d> {
    pub fn new(part: &'d Loaded, doc: Option<&'d Document<'d>>) -> Sheet<'d> {
        let placeholders = doc.and_then(tree).map(placeholders).unwrap_or_default();
        Sheet { doc, rels: &part.rels, placeholders, size: doc.map_or(0, |d| d.root().descendants().len()) }
    }
}

/// What the slides of a deck share.
pub struct Shared<'d> {
    pub presentation: &'d Document<'d>,
    /// Layouts and masters by path.
    pub sheets: HashMap<&'d str, Sheet<'d>>,
    /// Themes by the path of their master.
    pub themes: HashMap<&'d str, Theme>,
}

pub fn load(pkg: &Package, path: &str) -> Option<Loaded> {
    let text = xml::decode(pkg.get(path)?);
    Some(Loaded { rels: Rels::load(pkg, path), text })
}

fn tree<'a, 'b: 'a>(doc: &'a Document<'b>) -> Option<Node<'a, 'b>> {
    xml::child(doc.root_element(), "cSld").and_then(|c| xml::child(c, "spTree"))
}

/// Convert the slide at `path` (number `index`, from zero). `None` when the
/// part cannot be read at all.
pub fn convert(deck: &mut Deck, index: usize, path: &str, shared: &Shared) -> Option<Value> {
    let label = format!("Slide {}", index + 1);
    let pkg = deck.pkg;
    let Some(slide) = load(pkg, path) else {
        deck.notes.add(format!("{label}: its part is missing from the deck."));
        return None;
    };
    if !deck.spend(xml::reading(&slide.text) + slide.rels.cost) {
        return None;
    }
    let Ok(doc) = xml::parse(&slide.text) else {
        deck.notes.add(format!("{label}: its XML could not be read (malformed, or too large or too deeply nested)."));
        return None;
    };
    let sheet = |p: String| pkg.resolve_key(&p).and_then(|k| shared.sheets.get_key_value(k));
    let layout = slide.rels.first_of("slideLayout").and_then(sheet).map(|(_, s)| s);
    let (master_path, master) = layout.and_then(|l| l.rels.first_of("slideMaster")).and_then(sheet).unzip();
    let default_style = xml::child(shared.presentation.root_element(), "defaultTextStyle");
    // The shared parts are read once but looked through for every slide.
    let looked_at = xml::cost(&doc, &slide.text) + layout.map_or(0, |l| l.size) + master.map_or(0, |m| m.size) + default_style.map_or(0, |d| d.descendants().len());
    if !deck.spend(looked_at) {
        return None;
    }
    let (layout_doc, master_doc) = (layout.and_then(|l| l.doc), master.and_then(|m| m.doc));
    let empty_rels = Rels::default();

    // Colour map: the slide's override, else the layout's, else the master's.
    let clr_map = [Some(&doc), layout_doc]
        .into_iter()
        .flatten()
        .find_map(|d| xml::child(d.root_element(), "clrMapOvr").and_then(|o| xml::child(o, "overrideClrMapping")))
        .or_else(|| master_doc.and_then(|d| xml::child(d.root_element(), "clrMap")));
    let pal = Palette::new(master_path.and_then(|p| shared.themes.get(p)).cloned().unwrap_or_else(Theme::office), clr_map);

    let styles = Styles {
        default: LstStyle::read(default_style, &pal),
        title: master_style(master_doc, "titleStyle", &pal),
        body: master_style(master_doc, "bodyStyle", &pal),
        other: master_style(master_doc, "otherStyle", &pal),
    };

    let space = Space::slide(deck.k);
    let show_master = xml::attr(doc.root_element(), "showMasterSp") != Some("0");
    let layout_shows_master = layout_doc.is_none_or(|d| xml::attr(d.root_element(), "showMasterSp") != Some("0"));

    let mut w = Walker::new(&mut *deck, &pal, &styles, label.clone());
    let mut blocks: Vec<Block> = Vec::new();
    if show_master && layout_shows_master {
        if let (Some(d), Some(m)) = (master_doc.and_then(tree), master) {
            w.walk(d, &Part { rels: m.rels, layout_phs: &[], master_phs: &[] }, &space, 0, &mut blocks);
        }
    }
    if show_master {
        if let (Some(d), Some(l)) = (layout_doc.and_then(tree), layout) {
            w.walk(d, &Part { rels: l.rels, layout_phs: &[], master_phs: &[] }, &space, 0, &mut blocks);
        }
    }
    w.on_slide = true;
    if let Some(t) = tree(&doc) {
        w.walk(t, &Part { rels: &slide.rels, layout_phs: layout.map_or(&[], |l| &l.placeholders), master_phs: master.map_or(&[], |m| &m.placeholders) }, &space, 0, &mut blocks);
    }
    let (titles, links, shape_ids) = (std::mem::take(&mut w.titles), std::mem::take(&mut w.links), std::mem::take(&mut w.shape_ids));
    drop(w);

    let id = deck.slide_ids.get(path).cloned().unwrap_or_else(|| Id::with_prefix("slide"));
    let cname = xml::child(doc.root_element(), "cSld").and_then(|c| xml::attr(c, "name"));
    let name = slide_name(&titles, cname, index);

    let mut slide_json = Map::new();
    slide_json.insert("id".into(), json!(id));
    slide_json.insert("name".into(), json!(name));
    slide_json.insert("type".into(), json!("content"));
    slide_json.insert("blocks".into(), serde_json::to_value(&blocks).unwrap_or(Value::Null));

    if let Some(n) = notes_text(deck, &slide.rels, &label) {
        slide_json.insert("notes".into(), json!(n));
    }

    // Background: the slide's, else the layout's, else the master's.
    let bg_sources = [(Some(&doc), &slide.rels), (layout_doc, layout.map_or(&empty_rels, |l| l.rels)), (master_doc, master.map_or(&empty_rels, |m| m.rels))];
    if let Some((bg, stack)) = bg_sources.iter().find_map(|(d, rels)| d.and_then(|d| background(deck, d, rels, &pal, &label))) {
        if let Some(bg) = bg {
            slide_json.insert("background".into(), serde_json::to_value(bg).unwrap_or(Value::Null));
        }
        if let Some(stack) = stack {
            slide_json.insert("backgroundStack".into(), serde_json::to_value(stack).unwrap_or(Value::Null));
        }
    }

    // Transition and timed advance.
    let tr = timing::read_transition(doc.root_element());
    if let Some(t) = &tr.transition {
        slide_json.insert("transition".into(), serde_json::to_value(t).unwrap_or(Value::Null));
    }
    if let Some(name) = &tr.unsupported {
        deck.notes.add(format!("{label}: the \"{name}\" transition is not supported and was left out."));
    }
    if let Some(ms) = tr.advance_after_ms {
        slide_json.insert("advanceBehavior".into(), json!("auto"));
        slide_json.insert("advanceDelayMs".into(), json!(ms.min(3_600_000)));
    }

    // Entrance animations.
    let anim = timing::read_animations(doc.root_element());
    for why in &anim.unsupported {
        deck.notes.add(format!("{label}: {why} are not supported and were left out."));
    }
    if let Some(tl) = timeline(&anim, &shape_ids) {
        slide_json.insert("timeline".into(), serde_json::to_value(tl).unwrap_or(Value::Null));
    }

    // Links on shapes and text.
    let triggers = triggers(deck, &links, &label);
    if !triggers.is_empty() {
        slide_json.insert("triggers".into(), serde_json::to_value(triggers).unwrap_or(Value::Null));
    }
    Some(Value::Object(slide_json))
}

fn master_style(master: Option<&Document>, which: &str, pal: &Palette) -> LstStyle {
    let style = master.and_then(|d| xml::child(d.root_element(), "txStyles")).and_then(|t| xml::child(t, which));
    LstStyle::read(style, pal)
}

/// The slide's name: its title placeholder, else its largest text.
fn slide_name(titles: &[TitleCandidate], cname: Option<&str>, index: usize) -> String {
    let clean = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let usable = |t: &&TitleCandidate| !clean(&t.text).is_empty();
    let pick = titles.iter().filter(usable).find(|t| t.is_title).or_else(|| {
        // Short fragments (a lone number, an initial) rarely name a slide.
        let pool: Vec<&TitleCandidate> = titles.iter().filter(usable).collect();
        let long: Vec<&TitleCandidate> = pool.iter().copied().filter(|t| clean(&t.text).chars().count() >= 4).collect();
        let pool = if long.is_empty() { pool } else { long };
        pool.into_iter().fold(None, |best: Option<&TitleCandidate>, t| match best {
            Some(b) if b.px >= t.px => Some(b),
            _ => Some(t),
        })
    });
    if let Some(t) = pick {
        return clean(&t.text).chars().take(MAX_NAME_CHARS).collect();
    }
    let generic = |n: &str| n.strip_prefix("Slide ").is_some_and(|r| r.trim().chars().all(|c| c.is_ascii_digit()));
    match cname.map(clean).filter(|n| !n.is_empty() && !generic(n)) {
        Some(n) => n.chars().take(MAX_NAME_CHARS).collect(),
        None => format!("Slide {}", index + 1),
    }
}

/// The speaker notes: the notes page's body placeholder, a line per paragraph.
fn notes_text(deck: &mut Deck, rels: &Rels, label: &str) -> Option<String> {
    let path = rels.first_of("notesSlide")?;
    let text = xml::decode(deck.pkg.get(&path)?);
    if !deck.spend(xml::reading(&text)) {
        return None;
    }
    let doc = xml::parse(&text).ok()?;
    if !deck.spend(xml::cost(&doc, &text)) {
        return None;
    }
    let mut lines: Vec<String> = Vec::new();
    for sp in xml::descendants(doc.root_element(), "sp") {
        let is_body = xml::find(sp, "ph").is_some_and(|p| xml::attr(p, "type") == Some("body"));
        let Some(body) = xml::child(sp, "txBody").filter(|_| is_body) else { continue };
        for p in xml::children(body, "p") {
            let mut line = String::new();
            for c in p.children().filter(|c| c.is_element()) {
                match c.tag_name().name() {
                    "r" | "fld" => line.push_str(&xml::child(c, "t").map(xml::text_of).unwrap_or_default()),
                    "br" => line.push('\n'),
                    _ => {}
                }
            }
            lines.push(line.trim_end().to_owned());
        }
    }
    let joined = lines.join("\n");
    let joined = joined.trim();
    if joined.is_empty() {
        return None;
    }
    if joined.chars().count() > MAX_NOTES_CHARS {
        deck.notes.add(format!("{label}: the speaker notes were cut to {MAX_NOTES_CHARS} characters."));
    }
    Some(joined.chars().take(MAX_NOTES_CHARS).collect())
}

type Bg = (Option<Background>, Option<BackgroundStack>);

/// The first `p:bg` of a part, as a SCORMCraft background; `None` if the part
/// sets none.
fn background(deck: &mut Deck, doc: &Document, rels: &Rels, pal: &Palette, label: &str) -> Option<Bg> {
    let bg = xml::child(doc.root_element(), "cSld").and_then(|c| xml::child(c, "bg"))?;
    let paint = if let Some(pr) = xml::child(bg, "bgPr") {
        paint::read_fill(pr, pal, None)
    } else {
        xml::child(bg, "bgRef").and_then(|r| pal.color_in(r, None)).map(Paint::Solid)
    }?;
    Some(match &paint {
        Paint::Solid(c) | Paint::Pattern(c) => {
            if matches!(paint, Paint::Pattern(_)) {
                deck.notes.add(format!("{label}: a pattern background was replaced by its foreground colour."));
            }
            (Some(Background { color: scormcraft_core::Color::try_from(c.css()).ok(), image: None, fit: BackgroundFit::Cover }), None)
        }
        Paint::Nothing => (None, None),
        Paint::Gradient { .. } => match paint::gradient_fill(&paint) {
            Some(fill) => (None, Some(BackgroundStack { layers: vec![BackgroundLayer::Gradient { fill, common: LayerCommon::default() }], ..Default::default() })),
            None => (None, None),
        },
        Paint::Picture(rid) => {
            let src = rels.path(rid).and_then(|p| deck.intern(&p));
            match src {
                Some(src) => (Some(Background { color: None, image: Some(src), fit: BackgroundFit::Fill }), None),
                None => {
                    deck.notes.add(format!("{label}: a background picture is missing from the deck."));
                    (None, None)
                }
            }
        }
    })
}

/// Timeline entries for the mapped effects.
fn timeline(anim: &timing::Animations, shape_ids: &HashMap<u32, Vec<Id>>) -> Option<Timeline> {
    let mut entries = Vec::new();
    // Shapes may share an id, so one effect can move them all.
    for e in &anim.effects {
        for id in shape_ids.get(&e.spid).into_iter().flatten().take(MAX_ITEMS + 1 - entries.len()) {
            entries.push(TimelineEntry::new(id.clone(), e.animation, e.start_ms, e.duration_ms));
        }
    }
    if entries.is_empty() {
        return None;
    }
    let end = entries.iter().map(|e| e.start_time + e.duration).fold(0.0, f64::max);
    Some(Timeline { duration: end, entries, cue_points: Vec::new(), auto_advance: false, looping: false })
}

/// Click triggers for the links collected from shapes and text.
fn triggers(deck: &mut Deck, links: &[(Id, Link)], label: &str) -> Vec<Trigger> {
    let mut out = Vec::new();
    for (block, link) in links {
        let action = match link {
            Link::Url(u) if is_safe_action_target(true, u) && u.to_ascii_lowercase().starts_with("https://") => {
                Some(TriggerAction::OpenUrl { url: u.clone(), target: LinkTarget::Blank })
            }
            Link::Url(_) => {
                deck.notes.add(format!("{label}: a shape link was dropped; only https links are kept."));
                None
            }
            Link::Slide(path) => match deck.slide_ids.get(path) {
                Some(id) => Some(TriggerAction::GoToSlide { slide_id: id.clone() }),
                None => {
                    deck.notes.add(format!("{label}: a link to a slide outside the deck was dropped."));
                    None
                }
            },
            Link::Next => Some(TriggerAction::NextSlide),
            Link::Prev => Some(TriggerAction::PrevSlide),
            Link::First | Link::Last => deck.edge_slide(matches!(link, Link::First)).map(|id| TriggerAction::GoToSlide { slide_id: id }),
        };
        if let Some(action) = action {
            out.push(Trigger {
                id: Id::with_prefix("trigger"),
                name: None,
                event: TriggerEvent::Click { target_id: block.clone() },
                conditions: Vec::new(),
                state_conditions: Vec::new(),
                actions: vec![action],
                once: false,
                enabled: true,
            });
        }
    }
    out
}
