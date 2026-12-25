//! State shared by every slide of one import.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use scormcraft_core::Id;

use crate::archive::Package;
use crate::assets::AssetSink;
use crate::chart;
use crate::geom::{EMU_PER_PX, STAGE_WIDTH};
use crate::notes::Notes;
use crate::xml;

pub struct Deck<'p> {
    pub pkg: &'p Package,
    /// Stage pixels per EMU.
    pub k: f64,
    /// Stage pixels per point of font size.
    pub px_per_pt: f64,
    pub assets: AssetSink,
    pub notes: Notes,
    pub locale: String,
    /// Slide part path to the slide's SCORMCraft id.
    pub slide_ids: HashMap<String, Id>,
    /// The slides' ids in deck order.
    pub slide_order: Vec<Id>,
    /// Charts read so far, by part: many frames can show the same one.
    charts: RefCell<HashMap<String, FoundChart>>,
    /// Elements that may still be read or looked through.
    work: Cell<usize>,
}

/// Most elements read or looked through for one import, however often the
/// deck names the same part. Five hundred slides may use 80,000 each, forty
/// times what a full one does.
const MAX_WORK: usize = 40_000_000;
/// Longest chart title kept; each frame that shows the chart copies it.
const MAX_TITLE: usize = 500;

/// A chart's title and the chart (see [`Deck::chart`]).
type FoundChart = (Option<String>, Option<chart::Found>);

impl<'p> Deck<'p> {
    pub fn new(pkg: &'p Package, slide_width_emu: f64, locale: String) -> Deck<'p> {
        let k = STAGE_WIDTH / slide_width_emu;
        // 96 dpi: a point is 4/3 of a CSS pixel, before scaling to the stage.
        let px_per_pt = (96.0 / 72.0) * k * EMU_PER_PX;
        Deck { pkg, k, px_per_pt, assets: AssetSink::default(), notes: Notes::default(), locale, slide_ids: HashMap::new(), slide_order: Vec::new(), charts: RefCell::default(), work: Cell::new(MAX_WORK) }
    }

    /// Pays for looking through `elements`; false once the import has done
    /// all the work it may.
    pub fn spend(&self, elements: usize) -> bool {
        scormcraft_core::deadline::check();
        let left = self.work.get().checked_sub(elements);
        self.work.set(left.unwrap_or(0));
        left.is_some()
    }

    /// The work an import may do is used up.
    pub fn spent(&self) -> bool {
        self.work.get() == 0
    }

    /// Register a package file as an asset; its placeholder path.
    pub fn intern(&mut self, path: &str) -> Option<String> {
        self.assets.intern(self.pkg, path)
    }

    /// The first or last slide's id.
    pub fn edge_slide(&self, first: bool) -> Option<Id> {
        if first { self.slide_order.first() } else { self.slide_order.last() }.cloned()
    }

    /// A chart part's title, if it has one, and the chart, if it is of a kind
    /// SCORMCraft draws.
    pub fn chart(&self, path: &str) -> FoundChart {
        if let Some(found) = self.charts.borrow().get(path) {
            return found.clone();
        }
        let found = self.read_chart(path);
        self.charts.borrow_mut().insert(path.to_owned(), found.clone());
        found
    }

    fn read_chart(&self, path: &str) -> FoundChart {
        let Some(bytes) = self.pkg.get(path) else { return (None, None) };
        let text = xml::decode(bytes);
        let Ok(doc) = xml::parse(&text) else { return (None, None) };
        if !self.spend(xml::cost(&doc, &text)) {
            return (None, None);
        }
        let root = doc.root_element();
        // An axis can have a title too.
        let own = xml::find(root, "chart").and_then(|c| xml::child(c, "title"));
        let title = own.map(|t| xml::descendants(t, "t").map(xml::text_of).collect::<String>());
        let title = title.map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TITLE).collect::<String>()).filter(|t| !t.is_empty());
        let mut found = chart::read(root);
        if let Some(f) = &mut found {
            // A title without words of its own shows the name of the only series.
            let named = || (own.is_some() && f.names.len() == 1).then(|| f.names[0].clone()).filter(|n| !n.is_empty());
            f.title = title.clone().or_else(named);
        }
        (title, found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widescreen_decks_are_one_to_one() {
        let pkg = Package::default();
        let d = Deck::new(&pkg, 12_192_000.0, "en".into());
        assert!((d.k * 12_192_000.0 - 1280.0).abs() < 1e-9);
        // 18pt text is 24 CSS pixels at 1280 wide.
        assert!((d.px_per_pt * 18.0 - 24.0).abs() < 1e-9);
    }

    #[test]
    fn narrower_decks_are_enlarged_to_the_stage() {
        let pkg = Package::default();
        let d = Deck::new(&pkg, 9_144_000.0, "en".into());
        assert!((d.px_per_pt * 18.0 - 24.0 * 1280.0 / 960.0).abs() < 1e-9);
    }
}
