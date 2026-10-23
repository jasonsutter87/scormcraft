//! Block visibility and animation as pure functions of timeline time.
//!
//! Rather than handing animations to CSS, the renderer asks for the exact
//! frame at time `t`. Pausing on a cue point, scrubbing the studio timeline
//! and resuming a course all land on the same frame.

use podium_core::schema::{AnimationType, Block, Easing, Timeline, TimelineEntry, TimelineMode};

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
    let p = p.clamp(0.0, 1.0);
    match e {
        Easing::Linear => p,
        Easing::EaseIn => p * p * p,
        Easing::EaseOut => 1.0 - (1.0 - p).powi(3),
        Easing::Ease | Easing::EaseInOut => {
            if p < 0.5 { 4.0 * p * p * p } else { 1.0 - (-2.0 * p + 2.0).powi(3) / 2.0 }
        }
        Easing::Bounce => {
            let (n, d) = (7.5625, 2.75);
            if p < 1.0 / d {
                n * p * p
            } else if p < 2.0 / d {
                let p = p - 1.5 / d;
                n * p * p + 0.75
            } else if p < 2.5 / d {
                let p = p - 2.25 / d;
                n * p * p + 0.9375
            } else {
                let p = p - 2.625 / d;
                n * p * p + 0.984375
            }
        }
    }
}

/// One animation frame's visual adjustments, to be composed into a style.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    pub opacity: Option<f64>,
    /// CSS transform functions, applied after the block's own transform.
    pub transform: Vec<String>,
    pub filter: Option<String>,
    pub clip: Option<String>,
}

impl Frame {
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
        s
    }
}

/// Animations that bring a block in: it is hidden before they start.
fn is_entrance(a: AnimationType) -> bool {
    use AnimationType::*;
    matches!(a, FadeIn | SlideLeft | SlideRight | SlideUp | SlideDown | ZoomIn | BounceIn | Typewriter | Wipe | Blur | Grow | Flip)
}

fn apply(a: AnimationType, p: f64, raw: f64, f: &mut Frame) {
    use AnimationType::*;
    let inv = 1.0 - p;
    match a {
        None => {}
        FadeIn => f.opacity = Some(p),
        FadeOut => f.opacity = Some(inv),
        SlideLeft => f.transform.push(format!("translateX({:.2}%)", inv * 100.0)),
        SlideRight => f.transform.push(format!("translateX({:.2}%)", -inv * 100.0)),
        SlideUp => f.transform.push(format!("translateY({:.2}%)", inv * 100.0)),
        SlideDown => f.transform.push(format!("translateY({:.2}%)", -inv * 100.0)),
        ZoomIn | Grow | BounceIn => f.transform.push(format!("scale({p:.4})")),
        ZoomOut | Shrink | BounceOut => f.transform.push(format!("scale({inv:.4})")),
        Pulse => f.transform.push(format!("scale({:.4})", 1.0 + 0.08 * (raw * std::f64::consts::PI).sin())),
        Shake => f.transform.push(format!("translateX({:.2}px)", 8.0 * (raw * 6.0 * std::f64::consts::PI).sin() * (1.0 - raw))),
        Spin => f.transform.push(format!("rotate({:.2}deg)", p * 360.0)),
        Flip => f.transform.push(format!("perspective(600px) rotateY({:.2}deg)", inv * 90.0)),
        Typewriter | Wipe => f.clip = Some(format!("inset(0 {:.2}% 0 0)", inv * 100.0)),
        Blur => {
            f.opacity = Some(p);
            f.filter = Some(format!("blur({:.2}px)", inv * 12.0));
        }
        Float => f.transform.push(format!("translateY({:.2}px)", -10.0 * (raw * 2.0 * std::f64::consts::PI).sin())),
    }
}

/// The frame for `block` at `t_ms`, combining every timeline entry that
/// targets it.
pub fn frame(block: &Block, timeline: Option<&Timeline>, t_ms: f64) -> Frame {
    let mut f = Frame::default();
    let Some(t) = timeline else { return f };
    let mut entries: Vec<&TimelineEntry> = t.entries.iter().filter(|e| &e.object_id == block.id()).collect();
    entries.sort_by(|a, b| a.start_time.total_cmp(&b.start_time));
    for e in entries {
        if t_ms < e.start_time {
            // Not started: entrances keep the block hidden; nothing else
            // later in the list applies yet.
            if is_entrance(e.animation) {
                f.opacity = Some(0.0);
            }
            break;
        }
        let raw = if e.duration <= 0.0 { 1.0 } else { ((t_ms - e.start_time) / e.duration).min(1.0) };
        if raw >= 1.0 {
            // Finished entrances leave no trace; finished exits stay applied.
            if !is_entrance(e.animation) && !matches!(e.animation, AnimationType::Pulse | AnimationType::Shake | AnimationType::Float | AnimationType::Spin) {
                apply(e.animation, 1.0, 1.0, &mut f);
            }
            continue;
        }
        apply(e.animation, ease(e.easing, raw), raw, &mut f);
    }
    f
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

    #[test]
    fn easing_endpoints() {
        for e in [Easing::Linear, Easing::Ease, Easing::EaseIn, Easing::EaseOut, Easing::EaseInOut, Easing::Bounce] {
            assert!((ease(e, 0.0)).abs() < 1e-9, "{e:?}");
            assert!((ease(e, 1.0) - 1.0).abs() < 1e-9, "{e:?}");
        }
    }
}
