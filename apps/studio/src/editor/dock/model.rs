//! Where the editor's panels are: which side each is docked on, what shares
//! its place, and which float. Plain data and rules, with no drawing; what is
//! open is kept beside it (see `Ui::pane`), so a closed panel keeps its place.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::page::Rect;

/// A panel of the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PanelId {
    Slides,
    Layers,
    Notes,
    Timeline,
    Format,
    Triggers,
    Animation,
    Review,
}

/// A side of the window panels dock on. Left and right run the full height;
/// top and bottom sit over and under the slide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

    pub fn is_column(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }
}

/// Panels sharing one place, one tab each.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub tabs: Vec<PanelId>,
    /// The tab in front, while it is open.
    pub front: PanelId,
    /// On the left and right, its share of the height beside the others'.
    /// Above and below the slide, its height in px.
    pub size: f64,
}

impl Group {
    fn one(panel: PanelId, size: f64) -> Self {
        Group { tabs: vec![panel], front: panel, size }
    }

    /// The tab showing, given what is open: the front one, else the first open.
    pub fn showing(&self, open: &BTreeSet<PanelId>) -> Option<PanelId> {
        Some(self.front).filter(|p| open.contains(p)).or_else(|| self.tabs.iter().copied().find(|p| open.contains(p)))
    }
}

/// A panel floating over the slide; px from the editor's top left.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Float {
    pub panel: PanelId,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Where a panel can be put.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// On a side, on its own, after what is there.
    Side(Side),
    /// A tab beside this panel.
    Tab(PanelId),
    /// In the same area as this panel, above or below it.
    Above(PanelId),
    Below(PanelId),
    Float { x: f64, y: f64 },
}

/// The smallest a docked group gets, in px, and a floating panel.
pub const MIN_HEIGHT: f64 = 72.0;
pub const MIN_FLOAT: (f64, f64) = (220.0, 140.0);
const MAX_PX: f64 = 4000.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub left: Vec<Group>,
    pub right: Vec<Group>,
    pub top: Vec<Group>,
    pub bottom: Vec<Group>,
    pub left_width: f64,
    pub right_width: f64,
    pub floats: Vec<Float>,
}

impl PanelId {
    pub const ALL: [PanelId; 8] =
        [PanelId::Slides, PanelId::Layers, PanelId::Notes, PanelId::Timeline, PanelId::Format, PanelId::Triggers, PanelId::Animation, PanelId::Review];

    /// The name panels go by in the page's attributes.
    pub fn key(self) -> &'static str {
        match self {
            PanelId::Slides => "slides",
            PanelId::Layers => "layers",
            PanelId::Notes => "notes",
            PanelId::Timeline => "timeline",
            PanelId::Format => "format",
            PanelId::Triggers => "triggers",
            PanelId::Animation => "animation",
            PanelId::Review => "review",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        PanelId::ALL.into_iter().find(|p| p.key() == key)
    }

    /// Narrower than this, a side panel's controls don't fit.
    pub fn min_width(self) -> f64 {
        match self {
            PanelId::Slides => 120.0,
            PanelId::Notes => 180.0,
            PanelId::Layers => 220.0,
            _ => 280.0,
        }
    }

    /// Its first height above or below the slide, its tab included.
    fn height(self) -> f64 {
        match self {
            PanelId::Notes => 96.0,
            PanelId::Timeline => 248.0,
            _ => 240.0,
        }
    }

    /// Its first size when floating.
    pub fn float_size(self) -> (f64, f64) {
        match self {
            PanelId::Timeline => (760.0, 280.0),
            PanelId::Notes => (420.0, 200.0),
            PanelId::Slides | PanelId::Layers => (240.0, 420.0),
            _ => (320.0, 460.0),
        }
    }

    /// Open when the editor has never been arranged.
    fn open_at_first(self, ribbon: bool) -> bool {
        match self {
            PanelId::Slides | PanelId::Notes => true,
            PanelId::Format | PanelId::Triggers => ribbon,
            _ => false,
        }
    }
}

/// What is open before anyone changes it.
pub fn first_open(ribbon: bool) -> BTreeSet<PanelId> {
    PanelId::ALL.into_iter().filter(|p| p.open_at_first(ribbon)).collect()
}

impl Layout {
    /// The layout to begin with: the Classic skin's has Triggers over
    /// Properties on the right; the others have one place there for all.
    pub fn first(ribbon: bool) -> Self {
        use PanelId::*;
        let right = if ribbon {
            vec![Group::one(Triggers, 1.0), Group { tabs: vec![Format, Animation, Review], front: Format, size: 2.0 }]
        } else {
            vec![Group { tabs: vec![Format, Animation, Triggers, Review], front: Format, size: 1.0 }]
        };
        Layout {
            left: vec![Group::one(Slides, 1.0), Group::one(Layers, 1.0)],
            right,
            top: vec![],
            bottom: vec![Group::one(Notes, Notes.height()), Group::one(Timeline, Timeline.height())],
            left_width: if ribbon { 176.0 } else { 196.0 },
            right_width: if ribbon { 330.0 } else { 320.0 },
            floats: vec![],
        }
    }

    pub fn side(&self, side: Side) -> &Vec<Group> {
        match side {
            Side::Left => &self.left,
            Side::Right => &self.right,
            Side::Top => &self.top,
            Side::Bottom => &self.bottom,
        }
    }

    pub fn side_mut(&mut self, side: Side) -> &mut Vec<Group> {
        match side {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
            Side::Top => &mut self.top,
            Side::Bottom => &mut self.bottom,
        }
    }

    /// Where a docked panel is: the side and the group's number on it.
    pub fn find(&self, panel: PanelId) -> Option<(Side, usize)> {
        Side::ALL.into_iter().find_map(|s| Some((s, self.side(s).iter().position(|g| g.tabs.contains(&panel))?)))
    }

    pub fn float(&self, panel: PanelId) -> Option<&Float> {
        self.floats.iter().find(|f| f.panel == panel)
    }

    /// Whether `panel` can be seen where it is, given what is open.
    pub fn is_showing(&self, panel: PanelId, open: &BTreeSet<PanelId>) -> bool {
        open.contains(&panel)
            && match self.find(panel) {
                Some((side, i)) => self.side(side)[i].showing(open) == Some(panel),
                None => true,
            }
    }

    /// Bring `panel`'s tab to the front, or the panel over other floating ones.
    pub fn bring_forward(&mut self, panel: PanelId) {
        if let Some((side, i)) = self.find(panel) {
            self.side_mut(side)[i].front = panel;
        } else if let Some(i) = self.floats.iter().position(|f| f.panel == panel) {
            let f = self.floats.remove(i);
            self.floats.push(f);
        }
    }

    fn take(&mut self, panel: PanelId) {
        self.floats.retain(|f| f.panel != panel);
        if let Some((side, i)) = self.find(panel) {
            let groups = self.side_mut(side);
            let g = &mut groups[i];
            g.tabs.retain(|p| *p != panel);
            match g.tabs.first() {
                None => {
                    groups.remove(i);
                }
                Some(first) if g.front == panel => g.front = *first,
                Some(_) => {}
            }
        }
    }

    /// Put `panel` at `to`, in front there. Nothing changes when it is there already.
    pub fn place(&mut self, panel: PanelId, to: Place) {
        match to {
            Place::Float { x, y } => {
                let (width, height) = self.float(panel).map_or(panel.float_size(), |f| (f.width, f.height));
                self.take(panel);
                self.floats.push(Float { panel, x: x.max(0.0), y: y.max(0.0), width, height });
            }
            Place::Side(side) => {
                self.take(panel);
                let groups = self.side(side);
                let size = if side.is_column() {
                    if groups.is_empty() { 1.0 } else { groups.iter().map(|g| g.size).sum::<f64>() / groups.len() as f64 }
                } else {
                    panel.height()
                };
                self.side_mut(side).push(Group::one(panel, size));
            }
            Place::Tab(by) => {
                if by == panel || self.find(by).is_none() {
                    return;
                }
                self.take(panel);
                if let Some((side, i)) = self.find(by) {
                    let g = &mut self.side_mut(side)[i];
                    g.tabs.push(panel);
                    g.front = panel;
                }
            }
            Place::Above(by) | Place::Below(by) => {
                let Some((side, i)) = self.find(by) else { return };
                // Split off from its own group: the rest of the group is what it goes beside.
                let Some(by) = (if by == panel { self.side(side)[i].tabs.iter().copied().find(|p| *p != panel) } else { Some(by) }) else { return };
                self.take(panel);
                let Some((side, i)) = self.find(by) else { return };
                let groups = self.side_mut(side);
                let size = if side.is_column() {
                    groups[i].size /= 2.0;
                    groups[i].size
                } else {
                    panel.height()
                };
                let at = if matches!(to, Place::Above(_)) { i } else { i + 1 };
                groups.insert(at, Group::one(panel, size));
            }
        }
    }

    /// The same layout made whole: every panel in exactly one place, with
    /// sizes that can be drawn. For one read back from storage.
    pub fn mended(mut self, ribbon: bool) -> Self {
        let mut seen = BTreeSet::new();
        for side in Side::ALL {
            let (least, usual) = if side.is_column() { (0.01, 1.0) } else { (MIN_HEIGHT, 240.0) };
            let groups = self.side_mut(side);
            for g in groups.iter_mut() {
                g.tabs.retain(|p| seen.insert(*p));
                if let (false, Some(first)) = (g.tabs.contains(&g.front), g.tabs.first()) {
                    g.front = *first;
                }
                g.size = within(g.size, least, usual);
            }
            groups.retain(|g| !g.tabs.is_empty());
        }
        self.floats.retain(|f| seen.insert(f.panel));
        for f in &mut self.floats {
            (f.x, f.y) = (within(f.x, 0.0, 80.0), within(f.y, 0.0, 80.0));
            (f.width, f.height) = (within(f.width, MIN_FLOAT.0, 320.0), within(f.height, MIN_FLOAT.1, 320.0));
        }
        let first = Layout::first(ribbon);
        self.left_width = within(self.left_width, 120.0, first.left_width);
        self.right_width = within(self.right_width, 120.0, first.right_width);
        for p in PanelId::ALL.into_iter().filter(|p| !seen.contains(p)) {
            let side = first.find(p).map_or(Side::Right, |(s, _)| s);
            self.place(p, Place::Side(side));
        }
        self
    }
}

fn within(v: f64, least: f64, usual: f64) -> f64 {
    if v.is_finite() { v.clamp(least, MAX_PX) } else { usual }
}

/// A docked group on screen, by the panel it shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown {
    pub panel: PanelId,
    pub rect: Rect,
}

/// How near the editor's edge a drag docks on that side.
const EDGE: f64 = 28.0;
/// The height of a panel's strip of tabs.
const TABS: f64 = 30.0;

/// Where a panel dropped at (`x`, `y`) goes, and the box to show for it.
/// The pair of sizes is the panel's when floating, and `grab` where the pointer
/// holds the panel, from its corner.
pub fn drop_at(x: f64, y: f64, editor: Rect, groups: &[Shown], (width, height): (f64, f64), grab: (f64, f64)) -> (Place, Rect) {
    let over = groups.iter().find(|g| g.rect.contains(x, y));
    // Onto a panel's tabs is to join them, even along the editor's edge.
    if let Some(g) = over.filter(|g| y - g.rect.top <= TABS) {
        return (Place::Tab(g.panel), g.rect);
    }
    let strip = |side: Side| match side {
        Side::Left => Rect { width: 200.0f64.min(editor.width / 3.0), ..editor },
        Side::Right => {
            let width = 300.0f64.min(editor.width / 3.0);
            Rect { left: editor.right() - width, width, ..editor }
        }
        Side::Top => Rect { height: editor.height / 4.0, ..editor },
        Side::Bottom => Rect { top: editor.bottom() - editor.height / 4.0, height: editor.height / 4.0, ..editor },
    };
    let near = [
        (Side::Left, x - editor.left),
        (Side::Right, editor.right() - x),
        (Side::Top, y - editor.top),
        (Side::Bottom, editor.bottom() - y),
    ];
    if let Some((side, _)) = near.into_iter().filter(|(_, d)| *d < EDGE).min_by(|a, b| a.1.total_cmp(&b.1)) {
        return (Place::Side(side), strip(side));
    }
    if let Some(g) = over {
        let r = g.rect;
        let half = Rect { height: r.height / 2.0, ..r };
        // The top and bottom quarters split; its middle joins.
        return match (y - r.top) / r.height.max(1.0) {
            f if f < 0.3 => (Place::Above(g.panel), half),
            f if f > 0.75 => (Place::Below(g.panel), Rect { top: r.top + r.height / 2.0, ..half }),
            _ => (Place::Tab(g.panel), r),
        };
    }
    let (left, top) = ((x - grab.0).max(editor.left), (y - grab.1).max(editor.top));
    (Place::Float { x: left - editor.left, y: top - editor.top }, Rect { left, top, width, height })
}

#[cfg(test)]
mod tests {
    use super::PanelId::*;
    use super::*;

    fn everyone_once(l: &Layout) {
        let mut all: Vec<_> = Side::ALL.into_iter().flat_map(|s| l.side(s)).flat_map(|g| g.tabs.clone()).chain(l.floats.iter().map(|f| f.panel)).collect();
        all.sort();
        assert_eq!(all, PanelId::ALL);
        assert!(Side::ALL.into_iter().flat_map(|s| l.side(s)).all(|g| g.tabs.contains(&g.front) && g.size > 0.0));
    }

    #[test]
    fn every_panel_always_has_one_place() {
        for ribbon in [true, false] {
            for p in PanelId::ALL {
                for q in PanelId::ALL {
                    for to in [Place::Side(Side::Top), Place::Side(Side::Left), Place::Tab(q), Place::Above(q), Place::Below(q), Place::Float { x: 5.0, y: 5.0 }] {
                        let mut l = Layout::first(ribbon);
                        l.place(p, to);
                        everyone_once(&l);
                        l.place(q, to);
                        everyone_once(&l);
                        assert_eq!(l.clone().mended(ribbon), l);
                    }
                }
            }
        }
    }

    #[test]
    fn tabs_join_and_split() {
        let mut l = Layout::first(false);
        l.place(Notes, Place::Tab(Timeline));
        assert_eq!(l.bottom.len(), 1);
        assert_eq!((l.bottom[0].tabs.clone(), l.bottom[0].front), (vec![Timeline, Notes], Notes));
        l.place(Notes, Place::Above(Notes));
        assert_eq!(l.bottom.iter().map(|g| g.front).collect::<Vec<_>>(), [Notes, Timeline]);
        let before = l.clone();
        l.place(Notes, Place::Below(Notes));
        assert_eq!(l, before, "alone in its place, there is nothing to split from");
        l.place(Format, Place::Below(Slides));
        assert_eq!(l.left.iter().map(|g| g.front).collect::<Vec<_>>(), [Slides, Format, Layers]);
        assert_eq!(l.right[0].front, Animation);
    }

    #[test]
    fn a_closed_tab_gives_way_and_keeps_its_place() {
        let mut l = Layout::first(false);
        l.bring_forward(Triggers);
        let open = BTreeSet::from([Format, Triggers]);
        assert!(l.is_showing(Triggers, &open) && !l.is_showing(Format, &open));
        assert!(l.is_showing(Format, &BTreeSet::from([Format])));
        assert_eq!(l.right[0].front, Triggers);
        l.place(Review, Place::Float { x: -4.0, y: 2.0 });
        assert_eq!(l.float(Review).unwrap().x, 0.0);
        assert!(l.is_showing(Review, &BTreeSet::from([Review])));
    }

    #[test]
    fn a_damaged_layout_is_mended() {
        let mut l = Layout::first(true);
        l.left[0].tabs = vec![Slides, Slides, Notes];
        l.left[0].size = f64::NAN;
        l.right.clear();
        l.top.push(Group { tabs: vec![], front: Review, size: -3.0 });
        l.floats.push(Float { panel: Slides, x: 1e12, y: f64::INFINITY, width: 1.0, height: 1.0 });
        l.right_width = -5.0;
        let l = l.mended(true);
        everyone_once(&l);
        assert!(l.floats.is_empty() && l.top.is_empty());
        assert_eq!(l.right_width, 120.0);
        assert!(l.find(Format).is_some_and(|(s, _)| s == Side::Right));
    }

    #[test]
    fn a_drop_goes_where_the_pointer_is() {
        let r = |left, top, width, height| Rect { left, top, width, height };
        let editor = r(0.0, 100.0, 1400.0, 700.0);
        let groups = [Shown { panel: Slides, rect: r(0.0, 100.0, 200.0, 700.0) }, Shown { panel: Notes, rect: r(212.0, 700.0, 860.0, 96.0) }];
        let at = |x, y| drop_at(x, y, editor, &groups, (320.0, 460.0), (20.0, 10.0)).0;
        assert_eq!(at(5.0, 400.0), Place::Side(Side::Left));
        assert_eq!(at(1395.0, 400.0), Place::Side(Side::Right));
        assert_eq!(at(700.0, 110.0), Place::Side(Side::Top));
        assert_eq!(at(700.0, 795.0), Place::Side(Side::Bottom));
        assert_eq!(at(100.0, 115.0), Place::Tab(Slides));
        assert_eq!(at(5.0, 115.0), Place::Tab(Slides));
        assert_eq!(at(100.0, 200.0), Place::Above(Slides));
        assert_eq!(at(100.0, 450.0), Place::Tab(Slides));
        assert_eq!(at(100.0, 700.0), Place::Below(Slides));
        assert_eq!(at(700.0, 400.0), Place::Float { x: 680.0, y: 290.0 });
    }

    #[test]
    fn keys_go_both_ways() {
        for p in PanelId::ALL {
            assert_eq!(PanelId::from_key(p.key()), Some(p));
            assert_eq!(serde_json::to_value(p).unwrap(), p.key());
        }
    }
}
