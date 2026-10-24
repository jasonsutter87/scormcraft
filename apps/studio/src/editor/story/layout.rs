//! Story View's geometry: where each scene card and slide thumbnail sits in
//! the map, and the curves that join them. All in map pixels, before the
//! view's pan and zoom.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

/// Sizes the map is laid out with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub thumb_w: f64,
    pub thumb_h: f64,
    /// Room under a thumbnail for its name.
    pub label_h: f64,
    /// Between slides in a scene.
    pub gap: f64,
    /// Inside a scene card, around its slides.
    pub pad: f64,
    pub header_h: f64,
    /// Between scene cards, wide enough for arrows to pass.
    pub scene_gap: f64,
    /// Scene cards wrap to a new row past this width.
    pub max_row: f64,
    pub max_cols: usize,
}

impl Metrics {
    /// Metrics for slides with the given aspect ratio (width over height).
    pub fn for_aspect(aspect: f64) -> Self {
        let thumb_w = 176.0;
        Self {
            thumb_w,
            thumb_h: (thumb_w / aspect.max(0.1)).round(),
            label_h: 30.0,
            gap: 44.0,
            pad: 24.0,
            header_h: 46.0,
            scene_gap: 88.0,
            max_row: 2000.0,
            max_cols: 4,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SceneBox {
    pub rect: Rect,
    /// Each slide's thumbnail, in scene order.
    pub slides: Vec<Rect>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub scenes: Vec<SceneBox>,
    pub width: f64,
    pub height: f64,
}

/// Lay out scene cards left to right, wrapping to a new row when one gets
/// too wide. `counts` is the number of slides in each scene. Slides sit in a
/// grid of at most `max_cols` columns inside their card.
pub fn layout(counts: &[usize], m: &Metrics) -> Layout {
    let cell_h = m.thumb_h + m.label_h;
    let (mut x, mut y, mut row_h) = (0.0f64, 0.0f64, 0.0f64);
    let (mut width, mut height) = (0.0f64, 0.0f64);
    let mut scenes = Vec::with_capacity(counts.len());
    for &n in counts {
        let cols = n.clamp(1, m.max_cols);
        let rows = n.max(1).div_ceil(cols);
        let w = 2.0 * m.pad + cols as f64 * m.thumb_w + (cols - 1) as f64 * m.gap;
        let h = m.header_h + m.pad + rows as f64 * cell_h + (rows - 1) as f64 * m.gap * 0.6 + m.pad;
        if x > 0.0 && x + w > m.max_row {
            x = 0.0;
            y += row_h + m.scene_gap;
            row_h = 0.0;
        }
        let slides = (0..n)
            .map(|i| Rect {
                x: x + m.pad + (i % cols) as f64 * (m.thumb_w + m.gap),
                y: y + m.header_h + (i / cols) as f64 * (cell_h + m.gap * 0.6),
                w: m.thumb_w,
                h: m.thumb_h,
            })
            .collect();
        scenes.push(SceneBox { rect: Rect { x, y, w, h }, slides });
        width = width.max(x + w);
        height = height.max(y + h);
        row_h = row_h.max(h);
        x += w + m.scene_gap;
    }
    Layout { scenes, width, height }
}

/// A cubic bezier from one slide to another, with the point halfway along
/// it for the label.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    /// SVG path data.
    pub d: String,
    pub mid: (f64, f64),
}

/// Parallel edges between the same two slides are spread this far apart.
const LANE: f64 = 14.0;
/// How far from a slide's edge an arrow starts and ends, so the arrowhead
/// doesn't touch the thumbnail's frame.
const STANDOFF: f64 = 4.0;

/// Join `a` to `b`. The curve leaves the side of `a` that faces `b` and
/// arrives at the facing side of `b`: sideways for slides in the same row
/// of the map, otherwise downwards or upwards, which keeps the curve out of
/// the slides between them. `lane` separates edges that
/// would lie on top of each other.
pub fn connect(a: Rect, b: Rect, lane: usize) -> Curve {
    let off = lane as f64 * LANE;
    let same_row = (a.center().1 - b.center().1).abs() < a.h * 0.5;
    let (p0, p3, c1, c2) = if same_row && b.x >= a.right() {
        let (from, to) = ((a.right() + STANDOFF, a.center().1 + off), (b.x - STANDOFF, b.center().1 + off));
        let k = ((to.0 - from.0) / 2.0).max(40.0);
        (from, to, (from.0 + k, from.1), (to.0 - k, to.1))
    } else if same_row && b.right() <= a.x {
        let (from, to) = ((a.x - STANDOFF, a.center().1 + off), (b.right() + STANDOFF, b.center().1 + off));
        let k = ((from.0 - to.0) / 2.0).max(40.0);
        (from, to, (from.0 - k, from.1), (to.0 + k, to.1))
    } else if b.y >= a.y {
        let (from, to) = ((a.center().0 + off, a.bottom() + STANDOFF), (b.center().0 + off, b.y - STANDOFF));
        let k = ((to.1 - from.1) / 2.0).max(40.0);
        (from, to, (from.0, from.1 + k), (to.0, to.1 - k))
    } else {
        let (from, to) = ((a.center().0 + off, a.y - STANDOFF), (b.center().0 + off, b.bottom() + STANDOFF));
        let k = ((from.1 - to.1) / 2.0).max(40.0);
        (from, to, (from.0, from.1 - k), (to.0, to.1 + k))
    };
    let mid = ((p0.0 + 3.0 * c1.0 + 3.0 * c2.0 + p3.0) / 8.0, (p0.1 + 3.0 * c1.1 + 3.0 * c2.1 + p3.1) / 8.0);
    let d = format!(
        "M{:.1} {:.1} C{:.1} {:.1} {:.1} {:.1} {:.1} {:.1}",
        p0.0, p0.1, c1.0, c1.1, c2.0, c2.1, p3.0, p3.1
    );
    Curve { d, mid }
}

/// The zoom and pan that fit a map of `content` into a view of `view`, with
/// `margin` around it, never magnifying past 1:1.
pub fn fit(content: (f64, f64), view: (f64, f64), margin: f64) -> (f64, (f64, f64)) {
    let z = ((view.0 - 2.0 * margin) / content.0.max(1.0)).min((view.1 - 2.0 * margin) / content.1.max(1.0)).clamp(MIN_ZOOM, 1.0);
    (z, (((view.0 - content.0 * z) / 2.0).max(margin.min(view.0 / 2.0)), margin.max((view.1 - content.1 * z) / 2.0)))
}

pub const MIN_ZOOM: f64 = 0.15;
pub const MAX_ZOOM: f64 = 2.5;

/// Zoom by `factor` keeping the map point under `anchor` (a view
/// coordinate) where it is. Returns the new zoom and pan.
pub fn zoom_at(zoom: f64, pan: (f64, f64), factor: f64, anchor: (f64, f64)) -> (f64, (f64, f64)) {
    let z = (zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    let k = z / zoom;
    (z, (anchor.0 - (anchor.0 - pan.0) * k, anchor.1 - (anchor.1 - pan.1) * k))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m() -> Metrics {
        Metrics::for_aspect(16.0 / 9.0)
    }

    #[test]
    fn scenes_run_left_to_right_and_slides_fill_a_grid() {
        let l = layout(&[2, 5], &m());
        assert_eq!(l.scenes.len(), 2);
        let (a, b) = (&l.scenes[0], &l.scenes[1]);
        assert_eq!(a.rect.x, 0.0);
        assert!(b.rect.x >= a.rect.right() + m().scene_gap - 0.01);
        assert_eq!(a.slides.len(), 2);
        // Two slides share a row; five wrap after four.
        assert_eq!(a.slides[0].y, a.slides[1].y);
        assert_eq!(b.slides[0].y, b.slides[3].y);
        assert!(b.slides[4].y > b.slides[0].y);
        assert_eq!(b.slides[4].x, b.slides[0].x);
    }

    #[test]
    fn slides_stay_inside_their_card() {
        let l = layout(&[1, 3, 9, 4], &m());
        for s in &l.scenes {
            for r in &s.slides {
                assert!(r.x >= s.rect.x && r.right() <= s.rect.right(), "{r:?} in {:?}", s.rect);
                assert!(r.y >= s.rect.y && r.bottom() + m().label_h <= s.rect.bottom() + 0.01);
            }
        }
    }

    #[test]
    fn cards_wrap_to_a_new_row_when_too_wide() {
        let tight = Metrics { max_row: 1000.0, ..m() };
        let l = layout(&[4, 4, 4], &tight);
        assert_eq!(l.scenes[0].rect.y, 0.0);
        assert!(l.scenes[1].rect.y > l.scenes[0].rect.bottom(), "second card starts a new row");
        assert_eq!(l.scenes[1].rect.x, 0.0);
        assert!(l.width <= l.scenes.iter().map(|s| s.rect.right()).fold(0.0, f64::max) + 0.01);
    }

    #[test]
    fn an_oversized_card_still_gets_its_own_row_start() {
        let tight = Metrics { max_row: 100.0, ..m() };
        let l = layout(&[2, 2], &tight);
        assert_eq!(l.scenes[0].rect.x, 0.0);
        assert_eq!(l.scenes[1].rect.x, 0.0);
    }

    #[test]
    fn no_scenes_is_an_empty_map() {
        let l = layout(&[], &m());
        assert!(l.scenes.is_empty());
        assert_eq!((l.width, l.height), (0.0, 0.0));
    }

    fn r(x: f64, y: f64) -> Rect {
        Rect { x, y, w: 100.0, h: 60.0 }
    }

    #[test]
    fn a_curve_to_the_right_leaves_east_and_arrives_west() {
        let c = connect(r(0.0, 0.0), r(200.0, 0.0), 0);
        assert!(c.d.starts_with("M104.0 30.0"), "{}", c.d);
        assert!(c.d.ends_with("196.0 30.0"), "{}", c.d);
        assert_eq!(c.mid, (150.0, 30.0));
    }

    #[test]
    fn a_curve_to_the_left_leaves_west() {
        let c = connect(r(200.0, 0.0), r(0.0, 0.0), 0);
        assert!(c.d.starts_with("M196.0 30.0"), "{}", c.d);
        assert!(c.d.ends_with("104.0 30.0"), "{}", c.d);
    }

    #[test]
    fn a_curve_down_a_row_goes_bottom_to_top() {
        let c = connect(r(400.0, 0.0), r(0.0, 200.0), 0);
        assert!(c.d.starts_with("M450.0 64.0"), "{}", c.d);
        assert!(c.d.ends_with("50.0 196.0"), "{}", c.d);
    }

    #[test]
    fn stacked_slides_connect_vertically_and_upward_curves_flip() {
        let down = connect(r(0.0, 0.0), r(0.0, 200.0), 0);
        assert!(down.d.starts_with("M50.0 64.0"));
        let up = connect(r(0.0, 200.0), r(0.0, 0.0), 0);
        assert!(up.d.starts_with("M50.0 196.0"), "{}", up.d);
    }

    #[test]
    fn lanes_separate_parallel_curves() {
        let a = connect(r(0.0, 0.0), r(200.0, 0.0), 0);
        let b = connect(r(0.0, 0.0), r(200.0, 0.0), 1);
        assert_ne!(a.d, b.d);
        assert_eq!(b.mid.1 - a.mid.1, LANE);
    }

    #[test]
    fn fit_shrinks_big_maps_and_centres_small_ones() {
        let (z, pan) = fit((4000.0, 1000.0), (1000.0, 800.0), 40.0);
        assert!((z - 0.23).abs() < 0.01, "{z}");
        assert!(pan.0 >= 40.0 - 0.01);
        let (z, pan) = fit((400.0, 300.0), (1000.0, 800.0), 40.0);
        assert_eq!(z, 1.0, "never magnifies");
        assert_eq!(pan, (300.0, 250.0));
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor_still() {
        let (zoom, pan) = (1.0, (50.0, 20.0));
        let anchor = (300.0, 200.0);
        let before = ((anchor.0 - pan.0) / zoom, (anchor.1 - pan.1) / zoom);
        let (z, p) = zoom_at(zoom, pan, 1.5, anchor);
        let after = ((anchor.0 - p.0) / z, (anchor.1 - p.1) / z);
        assert!((before.0 - after.0).abs() < 1e-9 && (before.1 - after.1).abs() < 1e-9);
        assert_eq!(zoom_at(2.4, pan, 5.0, anchor).0, MAX_ZOOM);
        assert_eq!(zoom_at(0.2, pan, 0.1, anchor).0, MIN_ZOOM);
    }
}
