//! Block visibility and animation as pure functions of timeline time.
//!
//! Rather than handing animations to CSS, the renderer asks for the exact
//! frame at time `t`. Pausing on a cue point, scrubbing the studio timeline
//! and resuming a course all land on the same frame.
//!
//! With reduced motion (the learner's setting, or the course's), nothing
//! moves: entrances and exits become fades on the same timing, so a slide
//! still builds in order, emphasis effects don't play, and a block on a
//! motion path sits at the path's end.

use std::collections::{BTreeMap, HashMap};

use scormcraft_core::schema::{AnimationType, Block, Easing, MotionPath, PathRun, Timeline, TimelineEntry, TimelineMode};
use scormcraft_core::schema::{BlockKind, CssValue, PropertyTween};
use scormcraft_core::Id;

/// Is the block on screen at `t_ms` on the slide timeline?
pub fn block_visible(block: &Block, state: &str, t_ms: f64) -> bool {
    let b = &block.base;
    if !b.visible || state == "hidden" {
        return false;
    }
    let start = b.start_sec.unwrap_or(0.0) * 1000.0;
    let t = t_ms;
    match b.timeline_mode {
        Some(TimelineMode::Always) => true,
        Some(TimelineMode::UntilEnd) => t >= start,
        Some(TimelineMode::Windowed) | None => match b.duration_sec {
            Some(d) => t >= start && t < start + d * 1000.0,
            None => t >= start,
        },
    }
}

/// Eased progress for a raw fraction `p` in `0..=1`.
pub fn ease(e: Easing, p: f64) -> f64 {
    e.apply(p)
}

/// One animation frame's visual adjustments, to be composed into a style.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    pub opacity: Option<f64>,
    /// CSS transform functions, applied after the block's own transform.
    pub transform: Vec<String>,
    pub filter: Option<String>,
    pub clip: Option<String>,
    /// CSS `transform-origin` for the transforms above.
    pub origin: Option<&'static str>,
    /// How much of the text is typed so far, `0..=1`, while a Typewriter
    /// entrance plays. Blocks without text wipe on in steps instead
    /// ([`Frame::typed_clip`]).
    pub typed: Option<f64>,
    /// Effects playing on one paragraph at a time.
    pub parts: Vec<Part>,
}

/// An effect part way through a text's paragraphs.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    animation: AnimationType,
    easing: Easing,
    raw: f64,
    reduced: bool,
}

impl Frame {
    /// Inline CSS for paragraph `i` of `n`: each takes its turn.
    pub fn part_css(&self, i: usize, n: usize) -> String {
        let mut f = Frame::default();
        for p in &self.parts {
            let raw = (p.raw * n as f64 - i as f64).clamp(0.0, 1.0);
            // A paragraph that has come in is left alone.
            if raw >= 1.0 && is_entrance(p.animation) {
                continue;
            }
            if raw <= 0.0 && is_entrance(p.animation) {
                f.opacity = Some(0.0);
                continue;
            }
            apply(p.animation, ease(p.easing, raw), raw, p.reduced, &mut f);
        }
        f.css()
    }
}

/// Can `a` play a paragraph at a time? Typewriter already goes in order.
pub fn plays_by_paragraph(a: AnimationType) -> bool {
    !matches!(a, AnimationType::None | AnimationType::Typewriter)
}

/// The properties an effect can tween ([`TimelineEntry::properties`]), and
/// the value that leaves the block as it is.
pub const PROPERTIES: [(&str, f64); 6] = [("x", 0.0), ("y", 0.0), ("scale", 1.0), ("rotate", 0.0), ("opacity", 1.0), ("blur", 0.0)];

/// Apply every entry's `properties`. The latest effect to start has the say
/// on each property; before the first one starts, it waits at its `from`.
/// With `reduced` motion only opacity changes over time.
fn tween(entries: &[&TimelineEntry], t_ms: f64, reduced: bool, f: &mut Frame) {
    let mut now: [Option<f64>; 6] = [None; 6];
    for e in entries {
        let Some(props) = &e.properties else { continue };
        for (slot, (name, _)) in now.iter_mut().zip(PROPERTIES) {
            let Some(PropertyTween { from: CssValue::Number(from), to: CssValue::Number(to) }) = props.get(name) else { continue };
            let moves = !reduced || name == "opacity";
            match progress(e, t_ms) {
                Some((raw, _)) => *slot = Some(if moves { from + (to - from) * ease(e.easing, raw) } else { *to }),
                None if slot.is_none() => *slot = Some(if moves { *from } else { *to }),
                None => {}
            }
        }
    }
    let [x, y, scale, rotate, opacity, blur] = now;
    if x.is_some() || y.is_some() {
        f.transform.push(format!("translate({:.2}px, {:.2}px)", x.unwrap_or(0.0), y.unwrap_or(0.0)));
    }
    if let Some(r) = rotate {
        f.transform.push(format!("rotate({r:.2}deg)"));
    }
    if let Some(s) = scale {
        f.transform.push(format!("scale({:.4})", s.max(0.0)));
    }
    if let Some(o) = opacity {
        f.opacity = Some(f.opacity.unwrap_or(1.0) * o.clamp(0.0, 1.0));
    }
    if let Some(b) = blur.filter(|b| *b > 0.0) {
        let blur = format!("blur({b:.2}px)");
        f.filter = Some(f.filter.take().map_or(blur.clone(), |had| format!("{had} {blur}")));
    }
}

/// How many steps a block without text takes to type on.
const TYPE_STEPS: f64 = 12.0;

impl Frame {
    /// Typewriter on a block without text: a wipe that moves in steps, like
    /// keys striking.
    pub fn typed_clip(&self) -> Option<String> {
        let p = self.typed?;
        let shown = (p * TYPE_STEPS).ceil() / TYPE_STEPS;
        Some(format!("inset(0 {:.2}% 0 0)", (1.0 - shown) * 100.0))
    }

    /// Inline CSS for the frame, empty when nothing is animating.
    pub fn css(&self) -> String {
        let mut s = String::new();
        if let Some(o) = self.opacity {
            s.push_str(&format!("opacity:{:.3};", o.clamp(0.0, 1.0)));
        }
        if !self.transform.is_empty() {
            s.push_str(&format!("transform:{};", self.transform.join(" ")));
        }
        if let Some(f) = &self.filter {
            s.push_str(&format!("filter:{f};"));
        }
        if let Some(c) = &self.clip {
            s.push_str(&format!("clip-path:{c};"));
        }
        if let (Some(o), false) = (self.origin, self.transform.is_empty()) {
            s.push_str(&format!("transform-origin:{o};"));
        }
        s
    }
}

/// Animations that bring a block in: it is hidden before they start.
fn is_entrance(a: AnimationType) -> bool {
    use AnimationType::*;
    matches!(a, FadeIn | SlideLeft | SlideRight | SlideUp | SlideDown | ZoomIn | BounceIn | Typewriter | Wipe | Blur | Grow | Flip | SpinIn)
}

/// The size Grow starts from and Shrink ends at.
const GROW_FROM: f64 = 0.6;

fn apply(a: AnimationType, p: f64, raw: f64, reduced: bool, f: &mut Frame) {
    use AnimationType::*;
    let inv = 1.0 - p;
    if reduced {
        match a {
            FadeOut | ZoomOut | Shrink | BounceOut | SlideOutLeft | SlideOutRight | SlideOutUp | SlideOutDown | SpinOut => f.opacity = Some(inv),
            _ if is_entrance(a) => f.opacity = Some(p),
            _ => {}
        }
        return;
    }
    match a {
        None => {}
        FadeIn => f.opacity = Some(p),
        FadeOut => f.opacity = Some(inv),
        SlideLeft => f.transform.push(format!("translateX({:.2}%)", inv * 100.0)),
        SlideRight => f.transform.push(format!("translateX({:.2}%)", -inv * 100.0)),
        SlideUp => f.transform.push(format!("translateY({:.2}%)", inv * 100.0)),
        SlideDown => f.transform.push(format!("translateY({:.2}%)", -inv * 100.0)),
        // Exits carry on past the block's own edge and fade, so a block that
        // is not at the slide's edge still ends up gone.
        SlideOutLeft => {
            f.opacity = Some(inv);
            f.transform.push(format!("translateX({:.2}%)", -p * 100.0));
        }
        SlideOutRight => {
            f.opacity = Some(inv);
            f.transform.push(format!("translateX({:.2}%)", p * 100.0));
        }
        SlideOutUp => {
            f.opacity = Some(inv);
            f.transform.push(format!("translateY({:.2}%)", -p * 100.0));
        }
        SlideOutDown => {
            f.opacity = Some(inv);
            f.transform.push(format!("translateY({:.2}%)", p * 100.0));
        }
        SpinIn => {
            f.opacity = Some(p);
            f.transform.push(format!("rotate({:.2}deg) scale({p:.4})", -inv * 360.0));
        }
        SpinOut => {
            f.opacity = Some(inv);
            f.transform.push(format!("rotate({:.2}deg) scale({inv:.4})", p * 360.0));
        }
        ZoomIn => f.transform.push(format!("scale({p:.4})")),
        ZoomOut => f.transform.push(format!("scale({inv:.4})")),
        // Grow fades in from a little smaller; Zoom comes from nothing.
        Grow => {
            f.opacity = Some(p);
            f.transform.push(format!("scale({:.4})", GROW_FROM + (1.0 - GROW_FROM) * p));
        }
        Shrink => {
            f.opacity = Some(inv);
            f.transform.push(format!("scale({:.4})", 1.0 - (1.0 - GROW_FROM) * p));
        }
        // Bounces whatever the easing, which is what tells it from Zoom.
        BounceIn => f.transform.push(format!("scale({:.4})", ease(Easing::Bounce, raw))),
        BounceOut => f.transform.push(format!("scale({:.4})", ease(Easing::Bounce, 1.0 - raw))),
        Pulse => f.transform.push(format!("scale({:.4})", 1.0 + 0.08 * (raw * std::f64::consts::PI).sin())),
        Shake => f.transform.push(format!("translateX({:.2}px)", 8.0 * (raw * 6.0 * std::f64::consts::PI).sin() * (1.0 - raw))),
        Spin => f.transform.push(format!("rotate({:.2}deg)", p * 360.0)),
        Flip => f.transform.push(format!("perspective(600px) rotateY({:.2}deg)", inv * 90.0)),
        Wipe => f.clip = Some(format!("inset(0 {:.2}% 0 0)", inv * 100.0)),
        // Character by character, at an even pace whatever the easing.
        Typewriter => f.typed = Some(raw),
        Blur => {
            f.opacity = Some(p);
            f.filter = Some(format!("blur({:.2}px)", inv * 12.0));
        }
        Float => f.transform.push(format!("translateY({:.2}px)", -10.0 * (raw * 2.0 * std::f64::consts::PI).sin())),
    }
}

/// Where one play of an effect is at `t_ms`: `None` before it starts,
/// otherwise the raw progress (`0..=1`) of the current repeat and whether
/// every repeat has finished. Odd repeats of an alternating effect run
/// backwards.
fn progress(e: &TimelineEntry, t_ms: f64) -> Option<(f64, bool)> {
    if t_ms < e.start_time {
        return None;
    }
    let total = e.total_duration();
    if total <= 0.0 || t_ms >= e.start_time + total {
        let backwards = e.alternate && e.repeat.max(1).is_multiple_of(2);
        return Some((if backwards { 0.0 } else { 1.0 }, true));
    }
    let plays = (t_ms - e.start_time) / e.duration;
    let n = plays.floor();
    let p = plays - n;
    let backwards = e.alternate && !(n as u64).is_multiple_of(2);
    Some((if backwards { 1.0 - p } else { p }, false))
}

/// Each object's own effects. A slide may hold hundreds of objects and
/// thousands of effects, and each object is given only what moves it.
pub fn by_object(timeline: Option<&Timeline>) -> HashMap<Id, Timeline> {
    let mut out: HashMap<Id, Timeline> = HashMap::new();
    let Some(t) = timeline else { return out };
    for e in &t.entries {
        // Properties with other names do nothing.
        let known = |p: &BTreeMap<String, PropertyTween>| PROPERTIES.iter().filter_map(|(name, _)| p.get_key_value(*name)).map(|(k, v)| (k.clone(), v.clone())).collect();
        let e = TimelineEntry { properties: e.properties.as_ref().map(known), object_id: e.object_id.clone(), ..*e };
        let own = out.entry(e.object_id.clone()).or_insert_with(|| Timeline { duration: t.duration, entries: Vec::new(), cue_points: Vec::new(), auto_advance: t.auto_advance, looping: t.looping });
        own.entries.push(e);
    }
    out
}

/// The frame for `block` at `t_ms`, combining every timeline entry that
/// targets it and its motion paths.
pub fn frame(block: &Block, timeline: Option<&Timeline>, t_ms: f64) -> Frame {
    frame_with(block, timeline, t_ms, false)
}

/// [`frame`], with `reduced` motion: fades instead of movement, and motion
/// paths at their end.
pub fn frame_with(block: &Block, timeline: Option<&Timeline>, t_ms: f64, reduced: bool) -> Frame {
    frame_runs(block, timeline, t_ms, reduced, 0.0, &BTreeMap::new())
}

/// [`frame_with`], with the runs of triggered motion paths: `path_ms` is the
/// player's path clock and `runs` says when each path was started.
pub fn frame_runs(block: &Block, timeline: Option<&Timeline>, t_ms: f64, reduced: bool, path_ms: f64, runs: &BTreeMap<Id, PathRun>) -> Frame {
    let mut f = Frame::default();
    // Far enough on that every path has finished.
    motion_paths(block, if reduced { 1.0e12 } else { t_ms }, &mut f, if reduced { 1.0e12 } else { path_ms }, runs);
    let Some(t) = timeline else { return f };
    let mut entries: Vec<&TimelineEntry> = t.entries.iter().filter(|e| &e.object_id == block.id()).collect();
    entries.sort_by(|a, b| a.start_time.total_cmp(&b.start_time));
    for e in &entries {
        let Some((raw, done)) = progress(e, t_ms) else {
            // Not started: entrances keep the block hidden; nothing else
            // later in the list applies yet.
            if is_entrance(e.animation) {
                f.opacity = Some(0.0);
            }
            break;
        };
        if e.origin.is_some() {
            f.origin = e.origin.map(|o| o.css());
        }
        if done {
            // Finished entrances leave no trace; finished exits stay applied.
            if !is_entrance(e.animation) && !matches!(e.animation, AnimationType::Pulse | AnimationType::Shake | AnimationType::Float | AnimationType::Spin) {
                apply(e.animation, ease(e.easing, raw), raw, reduced, &mut f);
            }
            continue;
        }
        if e.by_paragraph && plays_by_paragraph(e.animation) && matches!(block.kind, BlockKind::Text { .. }) {
            f.parts.push(Part { animation: e.animation, easing: e.easing, raw, reduced });
            continue;
        }
        apply(e.animation, ease(e.easing, raw), raw, reduced, &mut f);
    }
    tween(&entries, t_ms, reduced, &mut f);
    f
}

/// Move the block along each of its motion paths that has started. A path
/// starts when the block appears unless it sets its own start, and leaves
/// the block at its end once finished, as PowerPoint does. A path that waits
/// for a trigger moves the block only once the player has run it.
fn motion_paths(block: &Block, t_ms: f64, f: &mut Frame, path_ms: f64, runs: &BTreeMap<Id, PathRun>) {
    let appears = block.base.start_sec.unwrap_or(0.0) * 1000.0;
    let at = &block.base.position;
    let (mut dx, mut dy, mut turn) = (0.0, 0.0, None);
    let mut heading = |dir: (f64, f64)| {
        if dir.0.abs() + dir.1.abs() > 1e-9 {
            turn = Some(dir.1.atan2(dir.0).to_degrees());
        }
    };
    for m in block.base.motion_paths.iter().filter(|m| !m.on_trigger) {
        let start = m.start_time.unwrap_or(appears);
        if t_ms < start {
            continue;
        }
        let raw = if m.duration <= 0.0 { 1.0 } else { ((t_ms - start) / m.total_duration()).min(1.0) };
        let p = m.progress(raw);
        let (x, y) = m.point(at, p);
        dx += x;
        dy += y;
        if m.orient_to_path && m.auto_reverse {
            // Facing the way it is going, there and back.
            let (x2, y2) = m.point(at, m.progress(raw + 0.01));
            let (x1, y1) = m.point(at, m.progress(raw - 0.01));
            heading((x2 - x1, y2 - y1));
        } else if m.orient_to_path {
            let (x2, y2) = m.point(at, (p + 0.01).min(1.0));
            let (x1, y1) = m.point(at, (p - 0.01).max(0.0));
            heading((x2 - x1, y2 - y1));
        }
    }
    // The object sits where the latest run it has had left it.
    let latest = block
        .base
        .motion_paths
        .iter()
        .filter(|m| m.on_trigger)
        .filter_map(|m| runs.get(&m.id).filter(|r| path_ms >= r.start_ms).map(|r| (m, r)))
        .max_by(|a, b| a.1.start_ms.total_cmp(&b.1.start_ms));
    if let Some((m, run)) = latest {
        let raw = if m.duration <= 0.0 { 1.0 } else { ((path_ms - run.start_ms) / m.total_duration()).min(1.0) };
        let base = (run.base_x, run.base_y);
        let (x, y) = m.run_offset(at, base, raw);
        dx += x;
        dy += y;
        if m.orient_to_path {
            let (x2, y2) = m.run_offset(at, base, (raw + 0.01).min(1.0));
            let (x1, y1) = m.run_offset(at, base, (raw - 0.01).max(0.0));
            heading((x2 - x1, y2 - y1));
        }
    }
    if dx != 0.0 || dy != 0.0 {
        f.transform.push(format!("translate({dx:.2}px, {dy:.2}px)"));
    }
    if let Some(deg) = turn {
        f.transform.push(format!("rotate({deg:.2}deg)"));
    }
}

/// The path's offset from the block's own position at eased progress `p`
/// (see [`MotionPath::point`]).
pub fn path_point(m: &MotionPath, block: &Block, p: f64) -> (f64, f64) {
    m.point(&block.base.position, p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn block(extra: serde_json::Value) -> Block {
        let mut b = json!({ "id": "00000001-0000-4000-8000-000000000000", "type": "shape", "shape": "circle",
                            "position": { "x": 0, "y": 0 }, "size": { "width": 1, "height": 1 } });
        b.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(b).unwrap()
    }

    #[test]
    fn timeline_windows() {
        let b = block(json!({ "startSec": 1, "durationSec": 2 }));
        assert!(!block_visible(&b, "normal", 500.0));
        assert!(block_visible(&b, "normal", 1500.0));
        assert!(!block_visible(&b, "normal", 3000.0));
        assert!(!block_visible(&b, "hidden", 1500.0));
        let always = block(json!({ "startSec": 5, "timelineMode": "always" }));
        assert!(block_visible(&always, "normal", 0.0));
    }

    #[test]
    fn fade_in_frames() {
        let b = block(json!({}));
        let t: Timeline = serde_json::from_value(json!({ "entries": [
            { "objectId": "00000001-0000-4000-8000-000000000000", "startTime": 1000, "duration": 1000, "animation": "fadeIn", "easing": "linear" },
            { "objectId": "00000001-0000-4000-8000-000000000000", "startTime": 4000, "duration": 1000, "animation": "fadeOut", "easing": "linear" }
        ]})).unwrap();
        assert_eq!(frame(&b, Some(&t), 0.0).opacity, Some(0.0));
        assert_eq!(frame(&b, Some(&t), 1500.0).opacity, Some(0.5));
        assert_eq!(frame(&b, Some(&t), 3000.0), Frame::default());
        assert_eq!(frame(&b, Some(&t), 4500.0).opacity, Some(0.5));
        assert_eq!(frame(&b, Some(&t), 9000.0).opacity, Some(0.0));
    }

    /// The frame halfway through a one-second `animation` with `easing`.
    fn halfway(animation: &str, easing: &str) -> Frame {
        let t: Timeline = serde_json::from_value(json!({ "entries": [
            { "objectId": "00000001-0000-4000-8000-000000000000", "startTime": 0, "duration": 1000, "animation": animation, "easing": easing }
        ]})).unwrap();
        frame(&block(json!({})), Some(&t), 500.0)
    }

    #[test]
    fn fly_out_leaves_in_its_direction_and_stays_gone() {
        let t = |animation: &str| -> Timeline {
            serde_json::from_value(json!({ "entries": [
                { "objectId": "00000001-0000-4000-8000-000000000000", "startTime": 0, "duration": 1000, "animation": animation, "easing": "linear" }
            ]})).unwrap()
        };
        let b = block(json!({}));
        for (name, moved) in [
            ("slideOutLeft", "translateX(-50.00%)"),
            ("slideOutRight", "translateX(50.00%)"),
            ("slideOutUp", "translateY(-50.00%)"),
            ("slideOutDown", "translateY(50.00%)"),
        ] {
            let mid = frame(&b, Some(&t(name)), 500.0);
            assert_eq!((mid.transform.as_slice(), mid.opacity), ([moved.to_owned()].as_slice(), Some(0.5)), "{name}");
            let end = frame(&b, Some(&t(name)), 2000.0);
            assert_eq!(end.opacity, Some(0.0), "{name} leaves the block gone");
        }
        assert_eq!(frame(&b, Some(&t("slideOutLeft")), 0.0).opacity, Some(1.0), "an exit starts with the block in place");
    }

    #[test]
    fn each_object_gets_only_its_own_effects() {
        let t: Timeline = serde_json::from_value(json!({ "entries": [
            { "objectId": "00000001-0000-4000-8000-000000000000", "startTime": 0, "duration": 1000, "animation": "none", "easing": "linear",
              "properties": { "x": { "from": 0, "to": 100 }, "other": { "from": 0, "to": 1 } } },
            { "objectId": "00000002-0000-4000-8000-000000000000", "startTime": 0, "duration": 1000, "animation": "fadeIn" }
        ]})).unwrap();
        let b = block(json!({}));
        let mine = &by_object(Some(&t))[b.id()];
        assert_eq!(mine.entries.len(), 1);
        assert_eq!(mine.entries[0].properties.as_ref().unwrap().keys().collect::<Vec<_>>(), ["x"]);
        let (all, own) = (frame(&b, Some(&t), 500.0), frame(&b, Some(mine), 500.0));
        assert_eq!((all.transform, all.opacity), (own.transform, own.opacity));
    }

    #[test]
    fn spin_in_turns_up_from_nothing_and_spin_out_turns_away() {
        let timeline = |animation: &str| -> Timeline {
            serde_json::from_value(json!({ "entries": [
                { "objectId": "00000001-0000-4000-8000-000000000000", "startTime": 1000, "duration": 1000, "animation": animation, "easing": "linear" }
            ]})).unwrap()
        };
        let b = block(json!({}));
        let (spin_in, spin_out) = (timeline("spinIn"), timeline("spinOut"));
        assert_eq!(frame(&b, Some(&spin_in), 0.0).opacity, Some(0.0), "hidden until it starts");
        let mid = frame(&b, Some(&spin_in), 1500.0);
        assert_eq!((mid.opacity, mid.transform), (Some(0.5), vec!["rotate(-180.00deg) scale(0.5000)".to_owned()]));
        assert_eq!(frame(&b, Some(&spin_in), 3000.0), Frame::default());
        let out = frame(&b, Some(&spin_out), 1500.0);
        assert_eq!((out.opacity, out.transform), (Some(0.5), vec!["rotate(180.00deg) scale(0.5000)".to_owned()]));
        assert_eq!(frame(&b, Some(&spin_out), 3000.0).opacity, Some(0.0));
    }

    #[test]
    fn no_two_entrances_look_alike() {
        let names = ["fadeIn", "slideLeft", "slideRight", "slideUp", "slideDown", "zoomIn", "bounceIn", "typewriter", "wipe", "blur", "grow", "flip"];
        let frames: Vec<Frame> = names.iter().map(|n| halfway(n, "linear")).collect();
        for (i, a) in frames.iter().enumerate() {
            for (j, b) in frames.iter().enumerate().skip(i + 1) {
                assert_ne!(a, b, "{} looks like {}", names[i], names[j]);
            }
        }
        // Typewriter types at an even pace whatever the easing.
        assert_eq!(halfway("typewriter", "easeIn").typed, Some(0.5));
        // Grow starts from a little smaller and fades; Bounce bounces even when linear.
        assert_eq!(halfway("grow", "linear").opacity, Some(0.5));
        assert_ne!(halfway("bounceIn", "linear"), halfway("zoomIn", "linear"));
        assert_ne!(halfway("shrink", "linear"), halfway("zoomOut", "linear"));
    }

    #[test]
    fn typewriter_steps_on_blocks_without_text() {
        let f = Frame { typed: Some(0.5), ..Frame::default() };
        assert_eq!(f.typed_clip().as_deref(), Some("inset(0 50.00% 0 0)"));
        let f = Frame { typed: Some(0.51), ..Frame::default() };
        // The next step, not a smooth wipe.
        assert_eq!(f.typed_clip().as_deref(), Some("inset(0 41.67% 0 0)"));
    }

    #[test]
    fn easing_endpoints() {
        for e in [Easing::Linear, Easing::Ease, Easing::EaseIn, Easing::EaseOut, Easing::EaseInOut, Easing::Bounce] {
            assert!((ease(e, 0.0)).abs() < 1e-9, "{e:?}");
            assert!((ease(e, 1.0) - 1.0).abs() < 1e-9, "{e:?}");
        }
    }

    #[test]
    fn properties_tween_hold_and_hand_over() {
        let b = block(serde_json::json!({}));
        let t: Timeline = serde_json::from_value(serde_json::json!({ "duration": 0, "entries": [
            { "objectId": b.id(), "startTime": 1000, "duration": 1000, "animation": "none", "easing": "linear",
              "properties": { "x": { "from": 0, "to": 100 }, "opacity": { "from": 0, "to": 1 }, "color": { "from": "red", "to": "blue" } } },
            { "objectId": b.id(), "startTime": 3000, "duration": 1000, "animation": "none", "easing": "linear",
              "properties": { "x": { "from": 100, "to": 300 } } }
        ] })).unwrap();
        let at = |ms| frame(&b, Some(&t), ms);
        assert_eq!(at(0.0).opacity, Some(0.0), "waits at its first value");
        assert_eq!((at(1500.0).opacity, at(1500.0).transform), (Some(0.5), vec!["translate(50.00px, 0.00px)".to_owned()]));
        assert_eq!(at(2500.0).transform, ["translate(100.00px, 0.00px)"], "stays where it got to");
        assert_eq!(at(3500.0).transform, ["translate(200.00px, 0.00px)"], "the next effect takes over, and doesn't add");
        assert_eq!(frame_with(&b, Some(&t), 1500.0, true).transform, ["translate(100.00px, 0.00px)"], "reduced motion goes straight there");
    }

    #[test]
    fn paragraphs_take_turns() {
        let b = block(serde_json::json!({ "type": "text", "content": { "en": "<p>a</p><p>b</p>" } }));
        let t: Timeline = serde_json::from_value(serde_json::json!({ "duration": 0, "entries": [
            { "objectId": b.id(), "startTime": 1000, "duration": 1000, "animation": "fadeIn", "easing": "linear", "byParagraph": true }
        ] })).unwrap();
        let at = |ms| frame(&b, Some(&t), ms);
        assert_eq!(at(0.0).opacity, Some(0.0));
        let half = at(1250.0);
        assert_eq!((half.opacity, half.part_css(0, 2), half.part_css(1, 2)), (None, "opacity:0.500;".to_owned(), "opacity:0.000;".to_owned()));
        assert_eq!(at(1750.0).part_css(0, 2), "");
        assert_eq!(at(1750.0).part_css(1, 2), "opacity:0.500;");
        assert_eq!(at(2000.0), Frame::default());
    }

    #[test]
    fn repeats_alternate_and_origin() {
        let b = block(json!({}));
        let t: Timeline = serde_json::from_value(json!({ "entries": [
            { "objectId": "00000001-0000-4000-8000-000000000000", "startTime": 0, "duration": 1000, "animation": "fadeOut",
              "easing": "linear", "repeat": 2, "alternate": true, "origin": "top-left" }
        ]})).unwrap();
        assert_eq!(frame(&b, Some(&t), 500.0).opacity, Some(0.5));
        // Second play runs backwards: 1.25 plays in is 25% faded, not 25%.
        assert_eq!(frame(&b, Some(&t), 1250.0).opacity, Some(0.25));
        // An even number of alternating plays ends where it began.
        assert_eq!(frame(&b, Some(&t), 5000.0).opacity, Some(1.0));
        let spun: Timeline = serde_json::from_value(json!({ "entries": [
            { "objectId": "00000001-0000-4000-8000-000000000000", "startTime": 0, "duration": 1000, "animation": "spin",
              "easing": "linear", "origin": "bottom-right" }
        ]})).unwrap();
        let css = frame(&b, Some(&spun), 500.0).css();
        assert!(css.contains("transform-origin:100% 100%;"), "{css}");
    }

    fn path(kind: &str, extra: serde_json::Value) -> Block {
        let mut m = json!({ "id": "00000002-0000-4000-8000-000000000000", "objectId": "00000001-0000-4000-8000-000000000000",
                            "type": kind, "endPosition": { "x": 200, "y": 0 }, "duration": 1000, "easing": "linear" });
        m.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        block(json!({ "position": { "x": 50, "y": 60 }, "motionPaths": [m] }))
    }

    fn close(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
    }

    #[test]
    fn motion_path_shapes() {
        let pt = |b: &Block, p| path_point(&b.base.motion_paths[0], b, p);
        let line = path("line", json!({}));
        assert!(close(pt(&line, 0.5), (100.0, 0.0)));
        let arc = path("arc", json!({}));
        assert!(close(pt(&arc, 0.5), (100.0, -100.0)), "arcs go over the top: {:?}", pt(&arc, 0.5));
        assert!(close(pt(&arc, 1.0), (200.0, 0.0)));
        let circle = path("circle", json!({}));
        assert!(close(pt(&circle, 0.5), (200.0, 0.0)));
        assert!(close(pt(&circle, 1.0), (0.0, 0.0)));
        let lp = path("loop", json!({}));
        assert!(close(pt(&lp, 0.0), (0.0, 0.0)) && close(pt(&lp, 1.0), (200.0, 0.0)));
        assert!(pt(&lp, 0.5).1 < -1.0, "the loop rises halfway");
        let custom = path("custom", json!({ "points": [{ "x": 100, "y": 100 }] }));
        // Two equal legs of length √(100²+100²): halfway is the waypoint.
        assert!(close(pt(&custom, 0.5), (100.0, 100.0)));
        let absolute = path("line", json!({ "relative": false, "startPosition": { "x": 50, "y": 60 }, "endPosition": { "x": 150, "y": 60 } }));
        assert!(close(pt(&absolute, 1.0), (100.0, 0.0)));
    }

    #[test]
    fn motion_paths_move_from_when_the_block_appears() {
        let b = path("line", json!({}));
        assert_eq!(frame(&b, None, 500.0).transform, vec!["translate(100.00px, 0.00px)".to_owned()]);
        assert_eq!(frame(&b, None, 9000.0).transform, vec!["translate(200.00px, 0.00px)".to_owned()]);
        let later = path("line", json!({ "startTime": 2000 }));
        assert!(frame(&later, None, 1000.0).transform.is_empty());
        let back = path("line", json!({ "reverse": true }));
        assert_eq!(frame(&back, None, 0.0).transform, vec!["translate(200.00px, 0.00px)".to_owned()]);
    }

    #[test]
    fn a_smooth_path_curves_through_its_points() {
        let points = json!([{ "x": 50, "y": 80 }, { "x": 150, "y": -80 }]);
        let bent = path("custom", json!({ "points": points }));
        let smooth = path("custom", json!({ "points": points, "smooth": true }));
        let walk = |b: &Block| (0..=2000).map(|i| path_point(&b.base.motion_paths[0], b, i as f64 / 2000.0)).collect::<Vec<_>>();
        let (bent, smooth) = (walk(&bent), walk(&smooth));
        // Same ends, and still through every point.
        assert!(close(smooth[0], (0.0, 0.0)) && close(smooth[2000], (200.0, 0.0)));
        for q in [(50.0, 80.0), (150.0, -80.0)] {
            assert!(smooth.iter().any(|p| (p.0 - q.0).hypot(p.1 - q.1) < 1.0), "misses {q:?}");
        }
        // No corner: the direction never changes by much from step to step.
        let sharpest = |w: &[(f64, f64)]| {
            let dirs: Vec<f64> = w.windows(2).map(|w| (w[1].1 - w[0].1).atan2(w[1].0 - w[0].0)).collect();
            dirs.windows(2).map(|d| (d[1] - d[0]).sin().abs()).fold(0.0, f64::max)
        };
        assert!(sharpest(&bent) > 0.8, "the straight one turns corners");
        assert!(sharpest(&smooth) < 0.5, "a corner is left: {}", sharpest(&smooth));
        // With no points between its ends there is nothing to curve.
        let straight = path("custom", json!({ "smooth": true }));
        assert!(close(path_point(&straight.base.motion_paths[0], &straight, 0.5), (100.0, 0.0)));
    }

    #[test]
    fn a_path_that_plays_back_returns_to_where_it_began() {
        let at = |b: &Block, ms| frame(b, None, ms).transform;
        let b = path("line", json!({ "autoReverse": true }));
        assert_eq!(at(&b, 500.0), ["translate(100.00px, 0.00px)"]);
        assert_eq!(at(&b, 1000.0), ["translate(200.00px, 0.00px)"]);
        assert_eq!(at(&b, 1500.0), ["translate(100.00px, 0.00px)"]);
        assert!(at(&b, 2000.0).is_empty() && at(&b, 9000.0).is_empty());
        // Run backwards, it ends at the path's end, where it began.
        let back = path("line", json!({ "autoReverse": true, "reverse": true }));
        assert_eq!(at(&back, 0.0), ["translate(200.00px, 0.00px)"]);
        assert!(at(&back, 1000.0).is_empty());
        assert_eq!(at(&back, 9000.0), ["translate(200.00px, 0.00px)"]);
        // Turning to follow it, the object faces the way it is going.
        let turns = path("line", json!({ "autoReverse": true, "orientToPath": true }));
        assert_eq!(at(&turns, 500.0)[1], "rotate(0.00deg)");
        assert_eq!(at(&turns, 1500.0)[1], "rotate(180.00deg)");
    }

    #[test]
    fn a_run_that_plays_back_leaves_the_block_where_it_was() {
        let b = triggered(json!({ "autoReverse": true }));
        let runs = run(PATH_ID, 0.0, (30.0, 0.0));
        let at = |ms| frame_runs(&b, None, 0.0, false, ms, &runs).transform;
        assert_eq!(at(1000.0), ["translate(230.00px, 0.00px)"]);
        assert_eq!(at(1500.0), ["translate(130.00px, 0.00px)"]);
        assert_eq!(at(9000.0), ["translate(30.00px, 0.00px)"]);
    }

    fn triggered(extra: serde_json::Value) -> Block {
        let mut extra = extra;
        extra.as_object_mut().unwrap().insert("onTrigger".into(), json!(true));
        path("line", extra)
    }

    fn run(path_id: &str, start_ms: f64, base: (f64, f64)) -> BTreeMap<Id, PathRun> {
        BTreeMap::from([(Id::try_from(path_id).unwrap(), PathRun { start_ms, base_x: base.0, base_y: base.1, done: false })])
    }

    const PATH_ID: &str = "00000002-0000-4000-8000-000000000000";

    #[test]
    fn a_path_that_waits_for_a_trigger_does_not_play_on_the_timeline() {
        let b = triggered(json!({}));
        assert!(frame(&b, None, 500.0).transform.is_empty());
        assert!(frame_runs(&b, None, 500.0, false, 500.0, &BTreeMap::new()).transform.is_empty());
    }

    #[test]
    fn a_run_moves_the_block_from_when_it_started() {
        let b = triggered(json!({}));
        let runs = run(PATH_ID, 1000.0, (0.0, 0.0));
        assert!(frame_runs(&b, None, 0.0, false, 500.0, &runs).transform.is_empty());
        assert_eq!(frame_runs(&b, None, 0.0, false, 1500.0, &runs).transform, vec!["translate(100.00px, 0.00px)".to_owned()]);
        assert_eq!(frame_runs(&b, None, 0.0, false, 9000.0, &runs).transform, vec!["translate(200.00px, 0.00px)".to_owned()]);
        // Reduced motion: at the end.
        assert_eq!(frame_runs(&b, None, 0.0, true, 0.0, &runs).transform, vec!["translate(200.00px, 0.00px)".to_owned()]);
    }

    #[test]
    fn a_relative_run_carries_on_from_where_the_block_was() {
        let b = triggered(json!({}));
        let runs = run(PATH_ID, 0.0, (200.0, 30.0));
        assert_eq!(frame_runs(&b, None, 0.0, false, 0.0, &runs).transform, vec!["translate(200.00px, 30.00px)".to_owned()]);
        assert_eq!(frame_runs(&b, None, 0.0, false, 5000.0, &runs).transform, vec!["translate(400.00px, 30.00px)".to_owned()]);
        // An absolute path ignores where the block was.
        let abs = triggered(json!({ "relative": false, "startPosition": { "x": 50, "y": 60 }, "endPosition": { "x": 150, "y": 60 } }));
        assert_eq!(frame_runs(&abs, None, 0.0, false, 5000.0, &runs).transform, vec!["translate(100.00px, 0.00px)".to_owned()]);
    }

    #[test]
    fn running_a_path_backwards_returns_along_it() {
        let b = triggered(json!({ "reverse": true }));
        let runs = run(PATH_ID, 0.0, (200.0, 0.0));
        assert_eq!(frame_runs(&b, None, 0.0, false, 0.0, &runs).transform, vec!["translate(200.00px, 0.00px)".to_owned()]);
        assert_eq!(frame_runs(&b, None, 0.0, false, 500.0, &runs).transform, vec!["translate(100.00px, 0.00px)".to_owned()]);
        assert!(frame_runs(&b, None, 0.0, false, 5000.0, &runs).transform.is_empty());
    }
}
