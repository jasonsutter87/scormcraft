//! WebVTT and SRT captions into SCORMCraft subtitle cues.

use scormcraft_core::schema::{CaptionCue, MAX_AUDIO_MS};
use scormcraft_core::Id;

/// Shortest cue kept, in ms.
const MIN_CUE_MS: f64 = 20.0;

/// Read a caption file. Cues it can't read are skipped; overlapping ones are
/// trimmed to start when the one before ends. Times past `limit_ms` are cut.
pub fn parse(text: &str, limit_ms: f64) -> Vec<CaptionCue> {
    let limit = limit_ms.clamp(0.0, MAX_AUDIO_MS);
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut cues: Vec<CaptionCue> = Vec::new();
    for block in text.split("\n\n") {
        let mut lines = block.lines().skip_while(|l| !l.contains("-->"));
        let Some(timing) = lines.next() else { continue };
        let Some((a, b)) = timing.split_once("-->") else { continue };
        // VTT cue settings follow the end time.
        let b = b.split_whitespace().next().unwrap_or("");
        let (Some(start), Some(end)) = (stamp(a), stamp(b)) else { continue };
        let words: Vec<String> = lines.map(strip_tags).filter(|l| !l.is_empty()).collect();
        if !words.is_empty() {
            cues.push(CaptionCue { id: Id::with_prefix("cue"), start, end: end.min(limit), text: words.join(" ") });
        }
    }
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut last_end = 0.0;
    cues.retain_mut(|c| {
        c.start = c.start.max(last_end);
        let keep = c.end - c.start >= MIN_CUE_MS;
        if keep {
            last_end = c.end;
        }
        keep
    });
    cues
}

/// `hh:mm:ss.mmm`, `mm:ss.mmm` or the SRT comma form, in ms.
fn stamp(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    let mut total = 0.0;
    let parts: Vec<&str> = s.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    for part in &parts {
        let v: f64 = part.parse().ok().filter(|v: &f64| v.is_finite() && *v >= 0.0)?;
        total = total * 60.0 + v;
    }
    Some(total * 1000.0)
}

/// A caption line without `<i>`-style tags and `{\an8}` positioning.
fn strip_tags(line: &str) -> String {
    let mut out = String::new();
    let (mut in_tag, mut in_brace) = (false, false);
    for c in line.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            '{' => in_brace = true,
            '}' if in_brace => in_brace = false,
            c if !in_tag && !in_brace => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(cues: &[CaptionCue]) -> Vec<(f64, f64)> {
        cues.iter().map(|c| (c.start, c.end)).collect()
    }

    #[test]
    fn reads_the_articulate_style() {
        let vtt = "\u{feff}WEBVTT\nKind: captions\nSource: Articulate Closed Captions Editor\n\n00:00:00.075 --> 00:00:06.705\nWelcome.\nThis course\n\n00:00:06.855 --> 00:00:10.838\nan overview.\n";
        let cues = parse(vtt, 20_000.0);
        assert_eq!(spans(&cues), [(75.0, 6705.0), (6855.0, 10_838.0)]);
        assert_eq!(cues[0].text, "Welcome. This course");
    }

    #[test]
    fn files_from_elsewhere_are_tidied() {
        let vtt = "WEBVTT\r\n\r\nintro\r\n00:01.000 --> 00:02.5 align:start\r\n<i>Hi</i> {\\an8}there\r\n\r\nNOTE skipped\r\n\r\n00:02.000 --> 00:04.000\r\nOverlaps\r\n\r\n00:09.000 --> 00:12.000\r\nPast the end\r\n\r\nbroken --> line\r\nx\r\n";
        let cues = parse(vtt, 10_000.0);
        assert_eq!(spans(&cues), [(1000.0, 2500.0), (2500.0, 4000.0), (9000.0, 10_000.0)]);
        assert_eq!(cues[0].text, "Hi there");
        let srt = "1\n00:00:01,000 --> 00:00:02,000\nOne\n";
        assert_eq!(spans(&parse(srt, 5000.0)), [(1000.0, 2000.0)]);
        assert!(parse("garbage", 5000.0).is_empty());
    }
}
