//! Subtitle editing, apart from the browser: cues made from a highlighted
//! range, from a generated recording's sentences, or from a script fitted
//! to the pauses in a recording; moving their edges; and SRT/WebVTT files.
//!
//! Cues on one slide never overlap and are kept in time order.

use scormcraft_core::schema::CaptionCue;
use scormcraft_core::Id;

use super::peaks::Peaks;

/// Shortest subtitle, in ms.
pub const MIN_CUE_MS: f64 = 200.0;

/// A pause at least this long is a place a sentence can end, in ms.
const MIN_PAUSE_MS: f64 = 120.0;

/// How far a sentence boundary moves to reach a pause, in ms.
const SNAP_REACH_MS: f64 = 1500.0;

/// Which end of a cue is being moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

/// The free time around `at` that no cue covers, other than `except`,
/// within `0..duration`.
fn gap_around(cues: &[CaptionCue], at: f64, duration: f64, except: Option<&Id>) -> (f64, f64) {
    let others = cues.iter().filter(|c| Some(&c.id) != except);
    let mut gap = (0.0, duration);
    for c in others {
        if c.end <= at {
            gap.0 = f64::max(gap.0, c.end);
        } else if c.start >= at {
            gap.1 = f64::min(gap.1, c.start);
        } else {
            return (c.start, c.start);
        }
    }
    gap
}

fn sort(cues: &mut [CaptionCue]) {
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
}

/// Add a cue saying `text` over `start..end`, trimmed to the free time
/// around the range's middle. Returns its id, or `None` if there's no room.
pub fn add_cue(cues: &mut Vec<CaptionCue>, start: f64, end: f64, text: &str, duration: f64) -> Option<Id> {
    let (start, end) = (start.min(end).max(0.0), start.max(end).min(duration));
    let (lo, hi) = gap_around(cues, (start + end) / 2.0, duration, None);
    let (start, end) = (start.max(lo), end.min(hi));
    if end - start < MIN_CUE_MS {
        return None;
    }
    let id = Id::new();
    cues.push(CaptionCue { id: id.clone(), start, end, text: text.to_owned() });
    sort(cues);
    Some(id)
}

/// Move one edge of cue `id` to `ms`, stopping at its neighbours and short
/// of making it shorter than [`MIN_CUE_MS`].
pub fn set_edge(cues: &mut [CaptionCue], id: &Id, edge: Edge, ms: f64, duration: f64) {
    let Some(c) = cues.iter().find(|c| &c.id == id).cloned() else { return };
    let (lo, hi) = gap_around(cues, (c.start + c.end) / 2.0, duration, Some(id));
    let Some(cue) = cues.iter_mut().find(|c| &c.id == id) else { return };
    match edge {
        Edge::Start => cue.start = ms.clamp(lo, (c.end - MIN_CUE_MS).max(lo)),
        Edge::End => cue.end = ms.clamp((c.start + MIN_CUE_MS).min(hi), hi),
    }
}

/// Slide cue `id` to start at `ms`, keeping its length, within the free
/// time it is in.
pub fn move_cue(cues: &mut [CaptionCue], id: &Id, ms: f64, duration: f64) {
    let Some(c) = cues.iter().find(|c| &c.id == id).cloned() else { return };
    let (lo, hi) = gap_around(cues, (c.start + c.end) / 2.0, duration, Some(id));
    let len = c.end - c.start;
    let start = ms.clamp(lo, (hi - len).max(lo));
    if let Some(cue) = cues.iter_mut().find(|c| &c.id == id) {
        cue.start = start;
        cue.end = (start + len).min(hi);
    }
}

/// Split a script into sentences, keeping their punctuation. Line breaks
/// always end one. A sentence ends at `.`, `!`, `?` or `…` (and any closing
/// quotes or brackets) before a space and a word that doesn't start in
/// lower case, so `"Stop!" she said.` stays whole.
pub fn sentences(script: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in script.lines() {
        let chars: Vec<char> = line.chars().collect();
        let mut current = String::new();
        let mut i = 0;
        while i < chars.len() {
            current.push(chars[i]);
            if matches!(chars[i], '.' | '!' | '?' | '…') {
                let mut j = i + 1;
                while j < chars.len() && matches!(chars[j], '"' | '\'' | '”' | '’' | ')') {
                    j += 1;
                }
                let next_word = chars[j..].iter().find(|c| !c.is_whitespace());
                let spaced = j == chars.len() || chars[j].is_whitespace();
                if spaced && next_word.is_none_or(|c| !c.is_lowercase()) {
                    current.extend(&chars[i + 1..j]);
                    push_trimmed(&mut out, &mut current);
                    i = j;
                    continue;
                }
            }
            i += 1;
        }
        push_trimmed(&mut out, &mut current);
    }
    out
}

fn push_trimmed(out: &mut Vec<String>, s: &mut String) {
    let t = s.trim();
    if !t.is_empty() {
        out.push(t.to_owned());
    }
    s.clear();
}

/// Words and when they are said, in ms.
type Timed = (String, f64, f64);

/// Whether a letter is written without spaces between words, and wide.
fn is_wide(c: char) -> bool {
    matches!(c, '\u{0e00}'..='\u{0eff}' | '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}' | '\u{20000}'..='\u{3ffff}')
}

fn width(s: &str) -> usize {
    s.chars().map(|c| if is_wide(c) { 2 } else { 1 }).sum()
}

fn join(a: &mut String, b: &str) {
    let tight = a.chars().last().is_some_and(is_wide) && b.chars().next().is_some_and(is_wide);
    if !a.is_empty() && !b.is_empty() && !tight {
        a.push(' ');
    }
    a.push_str(b);
}

/// Cues out of timed words from anywhere: in order, inside the recording,
/// none overlapping. Words left with less than [`MIN_CUE_MS`] join the cue
/// before them, or else the one after, so nothing said goes missing.
fn tidy(timed: impl IntoIterator<Item = Timed>, duration: f64) -> Vec<CaptionCue> {
    let mut timed: Vec<Timed> = timed.into_iter().filter(|(t, s, e)| !t.trim().is_empty() && e > s && *s < duration).collect();
    timed.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut cues: Vec<CaptionCue> = Vec::new();
    // Too short, with nothing before it.
    let mut waiting: Option<Timed> = None;
    for (text, start, end) in timed {
        let (text, end) = (text.trim(), end.min(duration));
        let mut start = start.max(cues.last().map_or(0.0, |c| c.end));
        let mut words = String::new();
        if let Some((w, s, _)) = waiting.take() {
            words = w;
            start = start.min(s);
        }
        join(&mut words, text);
        if end - start >= MIN_CUE_MS {
            cues.push(CaptionCue { id: Id::new(), start, end, text: words });
        } else if let Some(c) = cues.last_mut() {
            if c.text != words {
                join(&mut c.text, &words);
            }
            c.end = c.end.max(end);
        } else {
            waiting = Some((words, start, end));
        }
    }
    if let Some((text, start, _)) = waiting {
        // All there is: give it the time it needs, if the recording has it.
        let end = (start + MIN_CUE_MS).min(duration);
        let start = (end - MIN_CUE_MS).max(0.0);
        if end - start >= MIN_CUE_MS {
            cues.push(CaptionCue { id: Id::new(), start, end, text });
        }
    }
    cues
}

/// Cues for sentences already timed by the speech engine.
pub fn cues_from_timed(timed: impl IntoIterator<Item = Timed>, duration: f64) -> Vec<CaptionCue> {
    tidy(timed, duration)
}

/// The widest a heard subtitle gets: two lines of 42 letters.
const MAX_WIDTH: usize = 84;
/// Lines further apart than this, in ms, are never one sentence.
const SAME_BREATH_MS: f64 = 400.0;

fn ends_sentence(s: &str) -> bool {
    s.trim_end_matches(['"', '\'', '”', '’', ')', '»', '」']).ends_with(['.', '!', '?', '…', '。', '！', '？', '؟', '।'])
}

/// Cues for what was heard in a recording. The listener breaks its lines
/// anywhere, so a sentence is put together first and then, if it is long,
/// split at a good place, sharing out its time by length.
pub fn cues_from_heard(lines: Vec<Timed>, duration: f64) -> Vec<CaptionCue> {
    let mut whole: Vec<CaptionCue> = Vec::new();
    for c in tidy(lines, duration) {
        match whole.last_mut().filter(|p| !ends_sentence(&p.text) && c.start - p.end < SAME_BREATH_MS && width(&p.text) < 3 * MAX_WIDTH) {
            Some(p) => {
                join(&mut p.text, &c.text);
                p.end = c.end;
            }
            None => whole.push(c),
        }
    }
    let mut out = Vec::new();
    for c in whole {
        split(c, &mut out);
    }
    out
}

fn split(cue: CaptionCue, out: &mut Vec<CaptionCue>) {
    let all = width(&cue.text);
    let length = cue.end - cue.start;
    if all <= MAX_WIDTH || length < 2.0 * MIN_CUE_MS {
        return out.push(cue);
    }
    // Near the middle, but rather after a sentence or a comma.
    let mut best: Option<(f64, usize)> = None;
    let mut seen = 0;
    let mut chars = cue.text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        seen += if is_wide(c) { 2 } else { 1 };
        let Some((next_at, next)) = chars.peek().copied() else { break };
        let stop = matches!(next, '。' | '，' | '、' | '！' | '？' | '」' | '）' | '・' | 'ー');
        if !(next.is_whitespace() || (is_wide(c) && is_wide(next) && !stop)) {
            continue;
        }
        let bonus = if ends_sentence(&cue.text[..at + c.len_utf8()]) {
            0.3
        } else if matches!(c, ',' | ';' | ':' | '，' | '、' | '；' | '،') {
            0.2
        } else {
            0.0
        };
        let cost = (seen as f64 / all as f64 - 0.5).abs() - bonus;
        let share = length * seen as f64 / all as f64;
        if share >= MIN_CUE_MS && length - share >= MIN_CUE_MS && best.is_none_or(|(b, _)| cost < b) {
            best = Some((cost, next_at));
        }
    }
    let Some((_, at)) = best else { return out.push(cue) };
    let (a, b) = cue.text.split_at(at);
    let middle = cue.start + length * width(a) as f64 / all as f64;
    split(CaptionCue { id: Id::new(), start: cue.start, end: middle, text: a.trim().to_owned() }, out);
    split(CaptionCue { id: Id::new(), start: middle, end: cue.end, text: b.trim().to_owned() }, out);
}

/// Cues for a script read aloud in a recording: one per sentence, sharing
/// out the speech by length, each boundary moved to the nearest pause.
pub fn fit_script(script: &str, peaks: &Peaks) -> Vec<CaptionCue> {
    let lines = sentences(script);
    let Some((speech_start, speech_end)) = peaks.speech_span() else { return Vec::new() };
    if lines.is_empty() {
        return Vec::new();
    }
    let pauses = peaks.pauses(MIN_PAUSE_MS);
    let weights: Vec<f64> = lines.iter().map(|l| l.chars().filter(|c| c.is_alphanumeric()).count().max(1) as f64).collect();
    let total: f64 = weights.iter().sum();
    let span = speech_end - speech_start;

    // Where each sentence would end at an even speaking rate, then moved to
    // a pause that comes after the previous boundary.
    let mut bounds = vec![speech_start];
    let mut acc = 0.0;
    for w in &weights[..weights.len() - 1] {
        acc += w;
        let guess = speech_start + span * acc / total;
        let prev = *bounds.last().unwrap_or(&speech_start);
        let snapped = pauses
            .iter()
            .map(|(a, b)| (a + b) / 2.0)
            .filter(|m| *m > prev + MIN_CUE_MS && (m - guess).abs() <= SNAP_REACH_MS)
            .min_by(|a, b| (a - guess).abs().total_cmp(&(b - guess).abs()))
            .unwrap_or(guess.max(prev + MIN_CUE_MS));
        bounds.push(snapped.min(speech_end));
    }
    bounds.push(speech_end);
    lines
        .into_iter()
        .zip(bounds.windows(2))
        .filter(|(_, w)| w[1] - w[0] >= MIN_CUE_MS)
        .map(|(text, w)| CaptionCue { id: Id::new(), start: w[0], end: w[1], text })
        .collect()
}

// ---------------------------------------------------------------------------
// Subtitle files
// ---------------------------------------------------------------------------

/// `ms` as `HH:MM:SS<sep>mmm`.
fn stamp(ms: f64, sep: char) -> String {
    let total = ms.max(0.0).round() as u64;
    let (h, m, s, milli) = (total / 3_600_000, total / 60_000 % 60, total / 1000 % 60, total % 1000);
    format!("{h:02}:{m:02}:{s:02}{sep}{milli:03}")
}

pub fn to_srt(cues: &[CaptionCue]) -> String {
    cues.iter()
        .enumerate()
        .map(|(i, c)| format!("{}\n{} --> {}\n{}\n", i + 1, stamp(c.start, ','), stamp(c.end, ','), c.text))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn to_vtt(cues: &[CaptionCue]) -> String {
    let body: String = cues
        .iter()
        .map(|c| {
            let text = c.text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            format!("\n{} --> {}\n{}\n", stamp(c.start, '.'), stamp(c.end, '.'), text)
        })
        .collect();
    format!("WEBVTT\n{body}")
}

/// `[HH:]MM:SS(.|,)mmm` in ms.
fn parse_stamp(s: &str) -> Option<f64> {
    let s = s.trim();
    let (clock, frac) = s.split_once(['.', ',']).unwrap_or((s, "0"));
    let parts: Vec<f64> = clock.split(':').map(|p| p.parse::<u32>().ok().map(f64::from)).collect::<Option<_>>()?;
    let secs = match parts.as_slice() {
        [m, s] => m * 60.0 + s,
        [h, m, s] => h * 3600.0 + m * 60.0 + s,
        _ => return None,
    };
    let frac: String = frac.chars().take_while(char::is_ascii_digit).take(3).collect();
    let milli = format!("{frac:0<3}").parse::<f64>().ok()?;
    Some(secs * 1000.0 + milli)
}

/// Strip markup such as `<i>` or `{\an8}` from a subtitle line.
fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut depth = None;
    for ch in line.chars() {
        match (depth, ch) {
            (None, '<') => depth = Some('>'),
            (None, '{') => depth = Some('}'),
            (Some(close), c) if c == close => depth = None,
            (None, c) => out.push(c),
            _ => {}
        }
    }
    out.trim().to_owned()
}

/// Read an SRT or WebVTT file. Cues it can't read, and those after the end
/// of the recording, are skipped; the rest are made to fit ([`tidy`]).
pub fn parse_subtitles(text: &str, duration: f64) -> Vec<CaptionCue> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let webvtt = text.split_whitespace().next() == Some("WEBVTT");
    let mut cues = Vec::new();
    for block in text.split("\n\n") {
        let mut lines = block.lines().skip_while(|l| !l.contains("-->"));
        let Some(timing) = lines.next() else { continue };
        let Some((a, b)) = timing.split_once("-->") else { continue };
        // VTT cue settings follow the end time.
        let b = b.split_whitespace().next().unwrap_or("");
        let (Some(start), Some(end)) = (parse_stamp(a), parse_stamp(b)) else { continue };
        let words: Vec<String> = lines.map(plain).filter(|l| !l.is_empty()).collect();
        if !words.is_empty() {
            let mut text = words.join(" ");
            if webvtt {
                // Strip real tags first. Decode &amp; last so &amp;lt; stays literal &lt;.
                text = text.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
            }
            cues.push((text, start, end));
        }
    }
    tidy(cues, duration)
}

/// `ms` for people: `1:05.3`.
pub fn clock(ms: f64) -> String {
    let tenths = (ms.max(0.0) / 100.0).round() as u64;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(start: f64, end: f64, text: &str) -> CaptionCue {
        CaptionCue { id: Id::new(), start, end, text: text.into() }
    }

    fn spans(cues: &[CaptionCue]) -> Vec<(f64, f64)> {
        cues.iter().map(|c| (c.start, c.end)).collect()
    }

    #[test]
    fn a_highlighted_range_becomes_a_cue_that_fits_between_its_neighbours() {
        let mut cues = vec![cue(1000.0, 2000.0, "a"), cue(4000.0, 5000.0, "b")];
        let id = add_cue(&mut cues, 1500.0, 4500.0, "new", 10_000.0).unwrap();
        assert_eq!(spans(&cues), [(1000.0, 2000.0), (2000.0, 4000.0), (4000.0, 5000.0)]);
        assert_eq!(cues[1].id, id);
        // Dragged right to left, and past the end of the recording.
        add_cue(&mut cues, 12_000.0, 6000.0, "end", 10_000.0).unwrap();
        assert_eq!(cues.last().map(|c| (c.start, c.end)), Some((6000.0, 10_000.0)));
        // Inside an existing cue there is no room.
        assert!(add_cue(&mut cues, 1200.0, 1800.0, "x", 10_000.0).is_none());
        assert!(add_cue(&mut cues, 5000.0, 5100.0, "too short", 10_000.0).is_none());
    }

    #[test]
    fn edges_and_moves_stop_at_neighbours() {
        let mut cues = vec![cue(1000.0, 2000.0, "a"), cue(3000.0, 4000.0, "b")];
        let (a, b) = (cues[0].id.clone(), cues[1].id.clone());
        set_edge(&mut cues, &a, Edge::End, 3500.0, 9000.0);
        assert_eq!(cues[0].end, 3000.0);
        set_edge(&mut cues, &a, Edge::Start, 2950.0, 9000.0);
        assert_eq!(cues[0].start, 3000.0 - MIN_CUE_MS);
        set_edge(&mut cues, &b, Edge::End, 20_000.0, 9000.0);
        assert_eq!(cues[1].end, 9000.0);
        move_cue(&mut cues, &b, 0.0, 9000.0);
        assert_eq!((cues[1].start, cues[1].end), (3000.0, 9000.0), "it can't pass the cue before");
        let mut cues = vec![cue(1000.0, 2000.0, "a")];
        let a = cues[0].id.clone();
        move_cue(&mut cues, &a, 8500.0, 9000.0);
        assert_eq!((cues[0].start, cues[0].end), (8000.0, 9000.0));
    }

    #[test]
    fn scripts_split_into_sentences() {
        let s = sentences("Welcome back. Ready? \"Let's go!\" said Sam.\nNo stop here\n\n  Wait… Then e.g. this is fine.");
        // A quote that ends in "!" stays with who said it.
        assert_eq!(s, ["Welcome back.", "Ready?", "\"Let's go!\" said Sam.", "No stop here", "Wait…", "Then e.g. this is fine."]);
        assert_eq!(sentences("He said \"stop.\" Then left."), ["He said \"stop.\"", "Then left."]);
        assert!(sentences("  \n ").is_empty());
    }

    #[test]
    fn timed_sentences_become_cues_in_order() {
        let cues = cues_from_timed(timed(&[("Two.", 1200.0, 2000.0), ("One.", 0.0, 1000.0), (" ", 2000.0, 2500.0), ("Bad.", 3000.0, 3000.0)]), 9000.0);
        assert_eq!(texts(&cues), ["One.", "Two."]);
    }

    fn timed(lines: &[(&str, f64, f64)]) -> Vec<Timed> {
        lines.iter().map(|(t, s, e)| (t.to_string(), *s, *e)).collect()
    }

    fn texts(cues: &[CaptionCue]) -> Vec<&str> {
        cues.iter().map(|c| c.text.as_str()).collect()
    }

    #[test]
    fn heard_lines_fit_the_recording_and_no_word_goes_missing() {
        // The recogniser runs past a 5 s recording, and over the line before.
        let cues = cues_from_heard(timed(&[("One.", 0.0, 2000.0), ("Two.", 1900.0, 5200.0)]), 5000.0);
        assert_eq!(spans(&cues), [(0.0, 2000.0), (2000.0, 5000.0)]);
        // Written to a file and read back, they stay.
        for file in [to_srt(&cues), to_vtt(&cues)] {
            assert_eq!(spans(&parse_subtitles(&file, 5000.0)), spans(&cues));
        }
        // Only 150 ms left for the second: its words join the first.
        let cues = cues_from_heard(timed(&[("One.", 0.0, 2000.0), ("Two.", 1900.0, 2150.0)]), 5000.0);
        assert_eq!((texts(&cues), spans(&cues)), (vec!["One. Two."], vec![(0.0, 2150.0)]));
        // At the start there is only the one after.
        let cues = cues_from_heard(timed(&[("Oh.", 0.0, 100.0), ("Hello.", 100.0, 1000.0)]), 5000.0);
        assert_eq!((texts(&cues), spans(&cues)), (vec!["Oh. Hello."], vec![(0.0, 1000.0)]));
        let cues = cues_from_heard(timed(&[("Oh.", 4950.0, 5000.0)]), 5000.0);
        assert_eq!(spans(&cues), [(4800.0, 5000.0)]);
        assert!(cues_from_heard(vec![], 5000.0).is_empty());
    }

    #[test]
    fn heard_sentences_are_put_together_and_long_ones_split_well() {
        let cues = cues_from_heard(
            timed(&[
                ("Welcome.", 0.0, 1000.0),
                ("In the next 10 minutes, you will learn how to spot a hazard, who to call, and where to", 1000.0, 7000.0),
                ("meet outside.", 7000.0, 8000.0),
                ("Next", 9000.0, 10_000.0),
            ]),
            10_000.0,
        );
        assert_eq!(texts(&cues), ["Welcome.", "In the next 10 minutes, you will learn how to spot a hazard,", "who to call, and where to meet outside.", "Next"]);
        assert!(cues.windows(2).all(|w| w[0].end <= w[1].start) && cues[1].end == cues[2].start);
        assert_eq!((cues[1].start, cues[2].end), (1000.0, 8000.0));
        // No spaces to split at.
        let long = "消防安全コースへようこそ".repeat(8);
        let cues = cues_from_heard(timed(&[(&long, 0.0, 9000.0)]), 9000.0);
        assert!(cues.len() > 1 && cues.iter().all(|c| width(&c.text) <= MAX_WIDTH));
        assert_eq!(texts(&cues).concat(), long);
    }

    /// Speech with silences at 0-300, 1900-2300 and 4100-4500 ms of 5 s.
    fn speech() -> Peaks {
        let bucket = 10.0;
        let level: Vec<f32> = (0..500)
            .map(|i| {
                let t = i as f64 * bucket;
                let quiet = t < 300.0 || (1900.0..2300.0).contains(&t) || t >= 4100.0;
                if quiet { 0.002 } else { 0.6 }
            })
            .collect();
        Peaks::from_levels(level, bucket)
    }

    #[test]
    fn a_script_is_fitted_to_the_pauses() {
        let cues = fit_script("The first sentence is here. And then a second one.", &speech());
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].start, 300.0);
        assert_eq!(cues[0].end, 2100.0, "the boundary moves to the middle of the pause");
        assert_eq!((cues[1].start, cues[1].end), (2100.0, 4100.0));
        assert!(fit_script("", &speech()).is_empty());
        assert!(fit_script("Words.", &Peaks::from_levels(vec![0.0; 100], 10.0)).is_empty(), "silence has nothing to fit");
    }

    #[test]
    fn subtitle_files_round_trip() {
        let cues = vec![cue(0.0, 1500.0, "Hello there."), cue(1500.0, 3_723_456.0, "Long one.")];
        let srt = to_srt(&cues);
        assert!(srt.starts_with("1\n00:00:00,000 --> 00:00:01,500\nHello there.\n"), "{srt}");
        assert!(srt.contains("01:02:03,456"));
        let vtt = to_vtt(&cues);
        assert!(vtt.starts_with("WEBVTT\n\n00:00:00.000 --> 00:00:01.500\n"), "{vtt}");
        for text in [srt, vtt] {
            let back = parse_subtitles(&text, 4_000_000.0);
            assert_eq!(spans(&back), spans(&cues));
            assert_eq!(back[1].text, "Long one.");
        }
    }

    #[test]
    fn webvtt_escapes_are_read_once_and_only_after_removing_markup() {
        let vtt = "\u{feff}WEBVTT Lesson\r\n\r\n00:00.400 --> 00:01.900\r\n<i>R&amp;<b>D</b></i>: 2 &lt; 3 &gt; 1, &lt;tag&gt; and &amp;lt;\r\n";
        let cues = parse_subtitles(vtt, 2000.0);
        assert_eq!(spans(&cues), [(400.0, 1900.0)]);
        assert_eq!(cues[0].text, "R&D: 2 < 3 > 1, <tag> and &lt;");
    }

    #[test]
    fn webvtt_writes_plain_subtitles_as_text_and_srt_keeps_its_spelling() {
        let text = "R&D: <b> and &lt;";
        let vtt = to_vtt(&[cue(0.0, 1000.0, text)]);
        assert!(vtt.contains("R&amp;D: &lt;b&gt; and &amp;lt;"));
        assert_eq!(parse_subtitles(&vtt, 1000.0)[0].text, text);

        let srt = to_srt(&[cue(0.0, 1000.0, "R&D: &lt;b&gt;")]);
        assert_eq!(parse_subtitles(&srt, 1000.0)[0].text, "R&D: &lt;b&gt;");
    }

    #[test]
    fn subtitle_files_from_elsewhere_are_tidied() {
        let vtt = "\u{feff}WEBVTT\r\n\r\nintro\r\n00:01.000 --> 00:02.5 align:start\r\n<i>Hi</i> {\\an8}there\r\nfriend\r\n\r\nNOTE skipped\r\n\r\n00:02.000 --> 00:04.000\r\nOverlaps\r\n\r\n00:09.000 --> 00:12.000\r\nPast the end\r\n\r\nbroken --> line\r\nx\r\n";
        let cues = parse_subtitles(vtt, 10_000.0);
        assert_eq!(spans(&cues), [(1000.0, 2500.0), (2500.0, 4000.0), (9000.0, 10_000.0)]);
        assert_eq!(cues[0].text, "Hi there friend");
    }

    #[test]
    fn clock_reads_minutes_seconds_and_tenths() {
        assert_eq!(clock(0.0), "0:00.0");
        assert_eq!(clock(65_340.0), "1:05.3");
        assert_eq!(clock(-5.0), "0:00.0");
    }
}
