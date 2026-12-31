//! State shared by the converters: what the whole import has learned, what
//! one slide has learned, and the notes about what could not be carried over.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use scormcraft_core::schema::{Localized, SlideAudio};
use scormcraft_core::{Id, LocaleKey};
use roxmltree::Node;

use crate::archive::Package;
use crate::media::{AssetSink, MediaFiles};
use crate::story::{MediaItem, MediaKind, VarType};

/// Most different messages kept of each kind; a file can name any number of
/// things that can't be imported.
const MAX_NOTES: usize = 200;
/// Longest message, in characters.
const MAX_NOTE_CHARS: usize = 600;

/// Messages for the author, with repeats folded: `count` adds one to a
/// tally that is written out as "N x message" at the end.
#[derive(Debug, Default)]
pub struct Notes {
    lines: Vec<String>,
    counts: BTreeMap<String, usize>,
    more: usize,
}

fn short(note: String) -> String {
    match note.char_indices().nth(MAX_NOTE_CHARS) {
        Some((at, _)) => format!("{}…", &note[..at]),
        None => note,
    }
}

impl Notes {
    pub fn add(&mut self, note: impl Into<String>) {
        let note = short(note.into());
        if self.lines.contains(&note) {
            return;
        }
        if self.lines.len() >= MAX_NOTES {
            self.more += 1;
            return;
        }
        self.lines.push(note);
    }

    /// One more occurrence of something that could not be imported.
    pub fn count(&mut self, what: impl Into<String>) {
        let what = short(what.into());
        if let Some(n) = self.counts.get_mut(&what) {
            *n += 1;
        } else if self.counts.len() >= MAX_NOTES {
            self.more += 1;
        } else {
            self.counts.insert(what, 1);
        }
    }

    pub fn finish(self) -> Vec<String> {
        let tallies = self.counts.into_iter().map(|(what, n)| if n == 1 { what } else { format!("{what} (x{n})") });
        let more = (self.more > 0).then(|| format!("{} more notes are not shown.", self.more));
        self.lines.into_iter().chain(tallies).chain(more).collect()
    }
}

/// What the whole import knows.
pub struct Shared<'p> {
    pub pkg: &'p Package,
    pub files: &'p MediaFiles,
    pub media: HashMap<&'p str, &'p MediaItem>,
    pub assets: AssetSink,
    pub notes: Notes,
    pub locale: LocaleKey,
    /// Author variables by Storyline guid.
    pub vars: HashMap<String, (Id, VarType)>,
    /// The quizzes' score variables (`Quiz1.ScorePercent`). Triggers can test
    /// these, and nothing can set them.
    pub score_vars: HashMap<String, Id>,
    /// SCORMCraft slide ids by Storyline slide guid.
    pub slides: HashMap<String, Id>,
    /// Slide background colours by layout guid.
    pub backgrounds: HashMap<String, String>,
    /// The quiz pass mark, 0..=100.
    pub pass_score: Option<f64>,
    /// Slide names from the file's summary, for slides that carry none.
    pub slide_names: HashMap<String, String>,
    /// Media files the current slide lists, for pictures whose original is gone.
    pub slide_media: Vec<String>,
    /// Pictures matched to a file of a different size, by library guid.
    pub stand_ins: HashMap<String, String>,
    /// The slides before and after each slide, by slide guid.
    pub neighbours: HashMap<String, (Option<Id>, Option<Id>)>,
    /// Slides a trigger shows in a lightbox, which the menu leaves out.
    pub lightbox_slides: HashSet<Id>,
    /// How many more layout objects may be copied onto slides and layers.
    pub layout_budget: usize,
    /// How much more reading of layouts may be done for slides and layers (see [`MAX_LAYOUT_WORK`]).
    pub layout_work: usize,
    /// How many objects each layout and master file draws, and what reading it once costs.
    pub layout_costs: HashMap<usize, (usize, usize)>,
    /// How many more bytes of converted layout objects may be copied onto slides and layers.
    pub layout_bytes: usize,
    /// The converted size of one copy of a layout's objects, once one is built (by layout and master flag).
    pub layout_sizes: HashMap<(usize, bool), usize>,
    /// What each slide shows of its layout, to make slide masters of.
    pub behind: HashMap<Id, crate::masters::Behind>,
}

/// Most layout objects the whole import copies onto slides and layers (each
/// slide and layer shows its layout's objects, so a big layout used by many
/// slides multiplies). Real courses use a small fraction of this.
pub const MAX_LAYOUT_COPIES: usize = 50_000;

/// Most bytes (as JSON) of layout objects the whole import copies onto slides
/// and layers: the objects' own size counts, so a few heavy ones (many
/// states, long paths or text) cost what they weigh. Kept under the 16 MiB a
/// server accepts for a whole course, so heavy layouts stop early rather than
/// being built and then refused.
pub const MAX_LAYOUT_BYTES: usize = 12 * 1024 * 1024;

/// Most work the whole import spends reading layouts: a layout is read again
/// for every slide and layer built on it, and what is in it costs time even
/// when nothing comes out. One unit is an XML node, or 16 bytes of its
/// attributes and text. Real courses use a small fraction of this.
pub const MAX_LAYOUT_WORK: usize = 20_000_000;

/// What reading everything under `node` costs, in units of [`MAX_LAYOUT_WORK`].
fn weight(node: Node) -> usize {
    node.descendants().map(|n| 1 + (n.attributes().map(|a| a.value().len()).sum::<usize>() + n.text().map_or(0, str::len)) / 16).sum()
}

/// Which parsed file a node is in.
fn file_key(node: Node) -> usize {
    std::ptr::from_ref(node.document()) as usize
}

/// Counts the bytes a value serialises to without keeping them.
struct Counter(usize);

impl std::io::Write for Counter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.len();
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'p> Shared<'p> {
    /// How many objects a copy of `layout` draws, and what reading it costs.
    /// Each file is looked through once, however many slides and layers use it.
    pub fn layout_cost(&mut self, layout: &Layout, show_master: bool) -> (usize, usize) {
        [layout.shown_master(show_master), Some(layout.node)].into_iter().flatten().fold((0, 0), |(objects, work), n| {
            let cost = self.layout_costs.entry(file_key(n)).or_insert_with(|| (crate::slide::layout_objects(n).len(), weight(n)));
            (objects + cost.0, work + cost.1)
        })
    }

    /// Take one copy of `layout` from the budgets, and the key to charge it
    /// by; none (and a note) when one is spent, or when a copy of the layout
    /// is known to be more than what is left of the byte budget.
    pub fn spend_layout(&mut self, layout: &Layout, show_master: bool) -> Option<(usize, bool)> {
        let key = (file_key(layout.node), show_master);
        let (n, work) = self.layout_cost(layout, show_master);
        let heavy = self.layout_sizes.get(&key).is_some_and(|size| *size > self.layout_bytes);
        if n > self.layout_budget || work > self.layout_work || heavy || self.layout_bytes == 0 {
            self.notes.count("slides and layers beyond the import's limit for objects copied from layouts did not show them");
            return None;
        }
        self.layout_budget -= n;
        self.layout_work -= work;
        Some(key)
    }

    /// Charge the converted `blocks` (one copy of layout `key`) to the byte
    /// budget; they are dropped when it cannot cover them.
    pub fn charge_layout(&mut self, key: (usize, bool), blocks: Vec<scormcraft_core::schema::Block>) -> Vec<scormcraft_core::schema::Block> {
        let mut counter = Counter(0);
        let _ = serde_json::to_writer(&mut counter, &blocks);
        self.layout_sizes.entry(key).or_insert(counter.0);
        if counter.0 > self.layout_bytes {
            self.layout_bytes = 0;
            self.notes.count("slides and layers beyond the import's limit for objects copied from layouts did not show them");
            return Vec::new();
        }
        self.layout_bytes -= counter.0;
        blocks
    }

    pub fn localized<const MAX: usize>(&self, text: impl Into<String>) -> Localized<MAX> {
        Localized(BTreeMap::from([(self.locale.clone(), text.into())]))
    }

    /// The upload placeholder for a library entry's file, with the entry.
    pub fn asset(&mut self, guid: &str) -> Option<(String, &'p MediaItem)> {
        let item = *self.media.get(guid)?;
        let path = match self.files.path(guid) {
            Some(p) => p.to_owned(),
            None => self.stand_in(guid, item)?,
        };
        let label = item.display_name.clone();
        let placeholder = self.assets.intern(self.pkg, &path, &label)?;
        Some((placeholder, item))
    }

    /// The pixel size of a library picture's file, when it is a PNG, JPEG or GIF.
    pub fn image_size(&mut self, guid: &str) -> Option<(f64, f64)> {
        let item = *self.media.get(guid)?;
        let path = match self.files.path(guid) {
            Some(p) => p.to_owned(),
            None => self.stand_in(guid, item)?,
        };
        scormcraft_core::media::image_size(self.pkg.get(&path)?)
    }

    /// A picture the author cropped or resized is stored as that edited copy,
    /// of a different size than the library records. It is the largest file of
    /// its kind that the slide lists and no library entry claims.
    fn stand_in(&mut self, guid: &str, item: &MediaItem) -> Option<String> {
        if let Some(p) = self.stand_ins.get(guid) {
            return Some(p.clone());
        }
        if item.kind != MediaKind::Image {
            return None;
        }
        let ext = crate::media::extensions(item);
        let taken: HashSet<&String> = self.stand_ins.values().collect();
        let best = self
            .slide_media
            .iter()
            .filter(|p| self.files.is_unclaimed(p) && !taken.contains(p))
            .filter(|p| p.rsplit_once('.').is_some_and(|(_, e)| ext.contains(&e.to_ascii_lowercase().as_str())))
            .max_by_key(|p| self.pkg.len_of(p).unwrap_or(0))?
            .clone();
        self.stand_ins.insert(guid.to_owned(), best.clone());
        self.notes.count("pictures were matched to the edited (cropped or resized) copy of their original");
        Some(best)
    }

    /// The text of a library entry's file (captions).
    pub fn file_text(&self, guid: &str) -> Option<String> {
        let bytes = self.pkg.get(self.files.path(guid)?)?;
        Some(String::from_utf8_lossy(bytes).into_owned())
    }
}

/// An object once it has become a block: what triggers need to know.
#[derive(Debug, Clone)]
pub struct Placed {
    pub id: Id,
    pub start_ms: f64,
    pub dur_ms: f64,
    /// The object stays until the slide (or layer) ends.
    pub until_end: bool,
    /// The layer it sits in.
    pub layer: Option<Id>,
    /// Length of the slide or layer timeline it is on, in ms.
    pub len_ms: f64,
    /// The variable a slider is bound to.
    pub variable: Option<Id>,
}

/// Whose trigger list a trigger came from.
#[derive(Debug, Clone)]
pub enum Owner {
    Slide,
    /// A layer, with the length of its timeline in ms.
    Layer(Id, f64),
    Object(Placed),
}

pub struct Pending<'d> {
    pub owner: Owner,
    pub trig: Node<'d, 'd>,
}

/// What one slide has learned while its objects were converted.
#[derive(Default)]
pub struct Scope<'d> {
    /// Blocks by the guid of the object they came from.
    pub shapes: HashMap<String, Placed>,
    /// State names each block has, besides the built-in ones.
    pub states: HashMap<Id, Vec<String>>,
    pub layers: HashMap<String, Id>,
    pub pending: Vec<Pending<'d>>,
    /// Objects the slide's interaction replaces (the choices, the title ...).
    pub exclude: HashSet<String>,
    /// The first narration on the slide itself.
    pub audio: Option<SlideAudio>,
    pub audio_start_ms: f64,
    /// The slide layout's placeholders by guid: an object filling one
    /// (`<ph g="…">`) takes the fill and alignment it doesn't set itself.
    pub placeholders: Rc<HashMap<String, Node<'d, 'd>>>,
    /// Motion paths by guid, and those found so far, waiting for their blocks.
    pub paths: HashMap<String, Id>,
    pub path_nodes: Vec<crate::path::PendingPath<'d>>,
    /// Guids of the motion paths that a trigger starts.
    pub triggered: HashSet<String>,
    /// The slides before and after this one.
    pub previous_slide: Option<Id>,
    pub next_slide: Option<Id>,
}

/// Where in the slide a list of objects sits.
#[derive(Clone)]
pub struct Frame {
    /// Absolute position of the enclosing group, which children are
    /// relative to.
    pub origin: (f64, f64),
    pub layer: Option<Id>,
    /// Groups around the objects.
    pub depth: usize,
    /// Over-deep groups flattened on the way here (bounded, so the walk stays shallow).
    pub flattened: usize,
    /// Length of the slide or layer timeline, in ms.
    pub len_ms: f64,
}

/// A slide layout: what the slides (and layers) built on it draw and take
/// their theme from.
pub struct Layout<'d> {
    pub node: Node<'d, 'd>,
    /// The colours and fonts of the layout's master.
    pub scheme: Option<Rc<crate::text::Scheme>>,
    /// The layout's master, when the layout shows the master's objects.
    pub master: Option<Node<'d, 'd>>,
    /// The layout's placeholders by guid, found once for every slide and layer built on it.
    pub placeholders: Rc<HashMap<String, Node<'d, 'd>>>,
}

impl<'d> Layout<'d> {
    /// The master, when both the layout and what is built on it show its objects.
    pub fn shown_master(&self, show: bool) -> Option<Node<'d, 'd>> {
        self.master.filter(|_| show && self.node.attribute("showMasterSp") == Some("true"))
    }
}

/// Layouts by either guid slides and layers name them by.
pub type Layouts<'d> = HashMap<String, Layout<'d>>;
