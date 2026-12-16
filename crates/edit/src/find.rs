//! Find and replace across a whole course: every text a learner can meet
//! (slides, layers, masters, components, questions, feedback, alt text, the
//! glossary, button labels) and the speaker notes.
//!
//! Rich text is searched as it reads, not as it is stored: a word that is
//! half bold is still found, `&amp;` is `&`, and replacing it keeps the
//! markup around it.

use scormcraft_core::schema::Course;
use scormcraft_core::{Id, Validate};
use serde_json::Value;

/// What a text is, for the list of results.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextKind {
    Text,
    Label,
    Question,
    Answer,
    Feedback,
    AltText,
    Name,
    Description,
    Notes,
    Subtitle,
    Glossary,
    Resource,
}

/// Where a text is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// On a slide: its id and its place in the course, from 1.
    Slide { id: Id, number: usize, name: String },
    Master(String),
    Component(String),
    Pool(String),
    /// The course's own: its title, scenes, glossary, player.
    Course,
}

/// One text in one language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourseText {
    /// JSON pointer to it in the course document.
    pub path: String,
    pub kind: TextKind,
    pub place: Place,
    /// The layer it is on, when not on the slide itself.
    pub layer: Option<Id>,
    /// The block it belongs to.
    pub block: Option<Id>,
    /// The language it is in, when it has one for each language. Otherwise it
    /// is in the course's own.
    pub locale: Option<String>,
    /// Rich text, stored as HTML.
    pub html: bool,
    pub text: String,
}

/// What to look for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub find: String,
    pub match_case: bool,
    pub whole_word: bool,
}

/// A match, with a little of the text on either side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub before: String,
    pub found: String,
    pub after: String,
}

/// Why a replacement was turned down.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReplaceError {
    /// The result would not be a valid course: a slide left without a name,
    /// or a text past its length limit. Holds the first problem.
    #[error("{0}")]
    Invalid(String),
    #[error("the course could not be rewritten")]
    Rewrite,
}

// ---------------------------------------------------------------------------
// Collecting the texts
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct At {
    place: Place,
    layer: Option<Id>,
    block: Option<Id>,
}

/// Every text in `course`, in the order the course is stored: its own texts,
/// then slide by slide.
pub fn texts(course: &Course) -> Vec<CourseText> {
    let mut out = Vec::new();
    if let Ok(json) = serde_json::to_value(course) {
        let mut number = 0;
        let at = At { place: Place::Course, layer: None, block: None };
        walk(&json, &mut String::new(), "", &at, &mut number, &mut out);
    }
    // The course's own texts first, then slides in order, then what they share.
    out.sort_by_key(|t| match &t.place {
        Place::Course => (0, 0),
        Place::Slide { number, .. } => (1, *number),
        Place::Pool(_) => (2, 0),
        Place::Master(_) => (3, 0),
        Place::Component(_) => (4, 0),
    });
    out
}

fn id_of(map: &serde_json::Map<String, Value>) -> Option<Id> {
    serde_json::from_value(map.get("id")?.clone()).ok()
}

/// Text by language: the kind of a field that holds one.
fn localized_kind(key: &str) -> Option<TextKind> {
    Some(match key {
        "content" => TextKind::Text,
        "label" => TextKind::Label,
        "prompt" => TextKind::Question,
        "text" | "match" => TextKind::Answer,
        "feedback" | "correct" | "incorrect" | "message" => TextKind::Feedback,
        "alt" | "altText" => TextKind::AltText,
        "title" => TextKind::Name,
        "description" => TextKind::Description,
        _ => return None,
    })
}

/// Text in one language: the kind of the field `key` of an item in `list`.
fn plain_kind(list: &str, key: &str) -> Option<TextKind> {
    Some(match (list, key) {
        ("scenes" | "slides", "name") | ("chapters", "title") => TextKind::Name,
        ("slides", "notes") => TextKind::Notes,
        ("captions", "text") => TextKind::Subtitle,
        ("glossary", "term" | "definition") => TextKind::Glossary,
        ("resources", "title") => TextKind::Resource,
        ("acceptedAnswers", "value") => TextKind::Answer,
        (_, "ariaLabel") => TextKind::AltText,
        (_, "submitLabel") => TextKind::Label,
        _ => return None,
    })
}

/// `list` is the field the value sits in, or the list it is an item of.
fn walk(v: &Value, path: &mut String, list: &str, at: &At, number: &mut usize, out: &mut Vec<CourseText>) {
    let len = path.len();
    match v {
        Value::Object(map) => {
            let mut at = at.clone();
            let name = || map.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
            match (list, id_of(map)) {
                ("slides", Some(id)) => {
                    *number += 1;
                    at.place = Place::Slide { id, number: *number, name: name() };
                }
                ("slideMasters", _) => at.place = Place::Master(name()),
                ("components", _) => at.place = Place::Component(name()),
                ("questionPools", _) => at.place = Place::Pool(name()),
                ("layers", id @ Some(_)) => at.layer = id,
                (_, id @ Some(_)) if map.contains_key("position") && map.contains_key("size") && map.contains_key("type") => at.block = id,
                _ => {}
            }
            let rich = matches!(map.get("type").and_then(Value::as_str), Some("text" | "marker"))
                // A component copy's own words for one of its blocks.
                || path.rsplit('/').nth(1) == Some("changes");
            for (key, child) in map {
                path.push('/');
                path.push_str(&key.replace('~', "~0").replace('/', "~1"));
                let mut push = |path: String, locale: Option<&String>, kind, html, text: &str| {
                    if !text.is_empty() {
                        out.push(CourseText { path, kind, place: at.place.clone(), layer: at.layer.clone(), block: at.block.clone(), locale: locale.cloned(), html, text: text.to_owned() });
                    }
                };
                match (child, localized_kind(key)) {
                    (Value::Object(by_locale), Some(kind)) if by_locale.values().all(Value::is_string) => {
                        for (locale, text) in by_locale {
                            push(format!("{path}/{locale}"), Some(locale), kind, rich && key == "content", text.as_str().unwrap_or_default());
                        }
                    }
                    (Value::String(text), _) => {
                        if let Some(kind) = plain_kind(list, key) {
                            push(path.clone(), None, kind, false, text);
                        }
                    }
                    _ => walk(child, path, key, &at, number, out),
                }
                path.truncate(len);
            }
        }
        Value::Array(items) => {
            for (i, child) in items.iter().enumerate() {
                path.push_str(&format!("/{i}"));
                match child {
                    // A typed answer the slide's text box accepts.
                    Value::String(text) if list == "acceptedAnswers" => {
                        out.push(CourseText { path: path.clone(), kind: TextKind::Answer, place: at.place.clone(), layer: at.layer.clone(), block: at.block.clone(), locale: None, html: false, text: text.clone() });
                    }
                    _ => walk(child, path, list, at, number, out),
                }
                path.truncate(len);
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Matching
// ---------------------------------------------------------------------------

/// A character as it reads, and the bytes of the source that make it.
struct Unit {
    /// `None` is a break no match runs across: the end of a paragraph.
    ch: Option<char>,
    start: usize,
    end: usize,
}

/// Elements that don't end a line of text.
const INLINE: &[&str] = &["a", "abbr", "b", "bdi", "bdo", "cite", "code", "del", "em", "font", "i", "ins", "kbd", "mark", "q", "s", "small", "span", "strike", "strong", "sub", "sup", "u"];

fn units(text: &str, html: bool) -> Vec<Unit> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while let Some(c) = text[i..].chars().next() {
        let rest = &text[i..];
        if html && c == '<' {
            let end = i + rest.find('>').map_or(rest.len(), |n| n + 1);
            let name: String = rest[1..].trim_start_matches('/').chars().take_while(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
            if !INLINE.contains(&name.as_str()) {
                out.push(Unit { ch: None, start: end, end });
            }
            i = end;
            continue;
        }
        let (ch, len) = if html && c == '&' { entity(rest).unwrap_or((c, 1)) } else { (c, c.len_utf8()) };
        out.push(Unit { ch: Some(ch), start: i, end: i + len });
        i += len;
    }
    out
}

/// The character `&…;` at the start of `s` stands for, and its length.
fn entity(s: &str) -> Option<(char, usize)> {
    let end = s.bytes().take(12).position(|b| b == b';')?;
    let name = &s[1..end];
    let ch = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        _ => {
            let n = name.strip_prefix('#')?;
            let code = match n.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => n.parse().ok()?,
            };
            char::from_u32(code)?
        }
    };
    Some((ch, end + 1))
}

/// Whether two characters count as the same. Any space is a space.
fn same(a: char, b: char, match_case: bool) -> bool {
    a == b || (a.is_whitespace() && b.is_whitespace()) || (!match_case && a.to_lowercase().eq(b.to_lowercase()))
}

/// The matches in `units`, as ranges, none overlapping.
fn matches(units: &[Unit], q: &Query) -> Vec<std::ops::Range<usize>> {
    let find: Vec<char> = q.find.chars().collect();
    let mut out = Vec::new();
    if find.is_empty() {
        return out;
    }
    let word = |i: Option<usize>| i.and_then(|i| units.get(i)).and_then(|u| u.ch).is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut i = 0;
    while i + find.len() <= units.len() {
        let end = i + find.len();
        let hit = units[i..end].iter().zip(&find).all(|(u, f)| u.ch.is_some_and(|c| same(c, *f, q.match_case)));
        if hit && !(q.whole_word && (word(i.checked_sub(1)) || word(Some(end)))) {
            out.push(i..end);
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// How much of the text shows on either side of a match.
const CONTEXT: usize = 48;

/// The matches for `q` in `text`.
pub fn find_in(text: &CourseText, q: &Query) -> Vec<Hit> {
    let units = units(&text.text, text.html);
    matches(&units, q).into_iter().map(|r| hit(&units, r)).collect()
}

/// The first match for `q` in `text`, and how many there are.
pub fn first_in(text: &CourseText, q: &Query) -> Option<(Hit, usize)> {
    let units = units(&text.text, text.html);
    let found = matches(&units, q);
    Some((hit(&units, found.first()?.clone()), found.len()))
}

/// The text at `r`, with a little on either side.
fn hit(units: &[Unit], r: std::ops::Range<usize>) -> Hit {
    let read = |r: &[Unit]| r.iter().map(|u| u.ch.filter(|c| !c.is_whitespace()).unwrap_or(' ')).collect::<String>();
    let (from, to) = (r.start.saturating_sub(CONTEXT), (r.end + CONTEXT).min(units.len()));
    let (mut before, mut after) = (read(&units[from..r.start]).trim_start().to_owned(), read(&units[r.end..to]).trim_end().to_owned());
    if from > 0 {
        before.insert(0, '…');
    }
    if to < units.len() {
        after.push('…');
    }
    Hit { before, found: read(&units[r]), after }
}

// ---------------------------------------------------------------------------
// Words
// ---------------------------------------------------------------------------

/// The words in `units` a spelling check should look at, as ranges. Left out:
/// addresses, variables (`%Name%`), words with digits, words all in capitals
/// (initials), words with a capital inside (iPhone) and single letters.
fn words(units: &[Unit]) -> Vec<std::ops::Range<usize>> {
    let letter = |i: usize| units.get(i).and_then(|u| u.ch).is_some_and(|c| c.is_alphabetic() || matches!(c, '\u{300}'..='\u{36f}'));
    let mut out = Vec::new();
    let mut i = 0;
    while i < units.len() {
        let gap = |u: &Unit| u.ch.is_none_or(char::is_whitespace);
        if gap(&units[i]) {
            i += 1;
            continue;
        }
        let end = units[i..].iter().position(gap).map_or(units.len(), |n| i + n);
        let is = |at: usize, c: char| units[at].ch == Some(c);
        let odd = (i..end).any(|k| {
            is(k, '@') || is(k, '_') || is(k, '\\') || is(k, '%')
                || (is(k, '.') && k > i && letter(k - 1) && k + 1 < end && letter(k + 1))
                || (is(k, '/') && k + 1 < end && is(k + 1, '/'))
        });
        let mut k = i;
        while !odd && k < end {
            let part = |k: usize| letter(k) || units[k].ch.is_some_and(char::is_numeric);
            if !part(k) {
                k += 1;
                continue;
            }
            let mut to = k + 1;
            while to < end && (part(to) || (matches!(units[to].ch, Some('\'' | '’')) && to + 1 < end && letter(to + 1))) {
                to += 1;
            }
            let chars: Vec<char> = units[k..to].iter().filter_map(|u| u.ch).collect();
            let letters = chars.iter().filter(|c| c.is_alphabetic()).count();
            if letters > 1 && !chars.iter().any(|c| c.is_numeric()) && !chars[1..].iter().any(|c| c.is_uppercase()) {
                out.push(k..to);
            }
            k = to;
        }
        i = end;
    }
    out
}

/// A misspelt word in a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misspelling {
    /// Which of the text's checked words it is, from 0.
    pub nth: usize,
    pub hit: Hit,
}

/// The words of `text` that `bad` turns down, in order.
pub fn misspellings(text: &str, html: bool, bad: impl Fn(&str) -> bool) -> Vec<Misspelling> {
    let units = units(text, html);
    words(&units)
        .into_iter()
        .enumerate()
        .filter(|(_, r)| bad(&units[r.clone()].iter().filter_map(|u| u.ch).collect::<String>()))
        .map(|(nth, r)| Misspelling { nth, hit: hit(&units, r) })
        .collect()
}

/// `html` with the words `bad` turns down wrapped in `<span class="{class}">`,
/// markup inside a word kept.
pub fn mark_words(html: &str, class: &str, bad: impl Fn(&str) -> bool) -> String {
    let units = units(html, true);
    let mut out = String::with_capacity(html.len() + 64);
    let mut copied = 0;
    for r in words(&units) {
        if !bad(&units[r.clone()].iter().filter_map(|u| u.ch).collect::<String>()) {
            continue;
        }
        // One span for each run of letters no tag interrupts.
        let mut from = r.start;
        for i in r.clone() {
            if i + 1 == r.end || units[i + 1].start != units[i].end {
                out.push_str(&html[copied..units[from].start]);
                out.push_str(&format!("<span class=\"{class}\">{}</span>", &html[units[from].start..units[i].end]));
                copied = units[i].end;
                from = i + 1;
            }
        }
    }
    out.push_str(&html[copied..]);
    out
}

/// `text` with its `nth` checked word replaced, if that word is still `word`.
pub fn replace_word(text: &str, html: bool, nth: usize, word: &str, with: &str) -> Option<String> {
    let units = units(text, html);
    let r = words(&units).into_iter().nth(nth)?;
    if units[r.clone()].iter().filter_map(|u| u.ch).collect::<String>() != word {
        return None;
    }
    Some(splice(text, html, &units, &[r], |_| with.to_owned()))
}

/// `course` with the word at each of `places` (a text, and which of its
/// checked words) replaced. All of them must still say `word`.
pub fn correct(course: &Course, places: &[(&CourseText, usize)], word: &str, with: &str) -> Result<Course, ReplaceError> {
    let mut json = serde_json::to_value(course).map_err(|_| ReplaceError::Rewrite)?;
    // Last first: two words put in for one would move those after it.
    for (t, nth) in places.iter().rev() {
        let Some(Value::String(s)) = json.pointer_mut(&t.path) else { return Err(ReplaceError::Rewrite) };
        *s = replace_word(s, t.html, *nth, word, with).ok_or(ReplaceError::Rewrite)?;
    }
    checked(course, json)
}

/// The replacement in the case of what it replaces, as a word processor does
/// it: "safety" to "security" makes "Safety" "Security" and "SAFETY"
/// "SECURITY". Only when case is ignored and the replacement was typed in
/// lower case, so "iPhone" stays as typed.
fn in_case_of(found: &[Unit], with: &str, match_case: bool) -> String {
    let letters: Vec<char> = found.iter().filter_map(|u| u.ch).filter(|c| c.is_alphabetic()).collect();
    let upper = |c: &char| c.is_uppercase();
    if match_case || with.chars().any(char::is_uppercase) || !letters.first().is_some_and(upper) {
        return with.to_owned();
    }
    if letters.len() > 1 && letters.iter().all(upper) {
        return with.to_uppercase();
    }
    let mut rest = with.chars();
    rest.next().map(|c| c.to_uppercase().chain(rest).collect()).unwrap_or_default()
}

/// `text` with every match replaced, and how many there were. The markup
/// inside and around a match stays; the new words take the look of the
/// match's first letter.
fn replace_in(text: &str, html: bool, q: &Query, with: &str) -> (String, usize) {
    let units = units(text, html);
    let found = matches(&units, q);
    let out = splice(text, html, &units, &found, |r| in_case_of(r, with, q.match_case));
    (out, found.len())
}

/// `text` with each of `found` replaced by `with`. The markup inside and
/// around stays; the new words take the look of the first letter.
fn splice(text: &str, html: bool, units: &[Unit], found: &[std::ops::Range<usize>], with: impl Fn(&[Unit]) -> String) -> String {
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for r in found {
        out.push_str(&text[copied..units[r.start].start]);
        let with = with(&units[r.clone()]);
        out.push_str(&if html { with.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") } else { with });
        copied = units[r.start].end;
        // Tags between the matched letters are kept, the letters are not.
        for u in &units[r.start + 1..r.end] {
            out.push_str(&text[copied..u.start]);
            copied = u.end;
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// `course` with the matches in `texts` replaced, and how many there were.
pub fn replace<'a>(course: &Course, texts: impl IntoIterator<Item = &'a CourseText>, q: &Query, with: &str) -> Result<(Course, usize), ReplaceError> {
    let mut json = serde_json::to_value(course).map_err(|_| ReplaceError::Rewrite)?;
    let mut count = 0;
    for t in texts {
        let Some(Value::String(s)) = json.pointer_mut(&t.path) else { continue };
        let (next, n) = replace_in(s, t.html, q, with);
        *s = next;
        count += n;
    }
    Ok((checked(course, json)?, count))
}

/// The rewritten course, if it is as valid as it was.
fn checked(course: &Course, json: Value) -> Result<Course, ReplaceError> {
    let next: Course = serde_json::from_value(json).map_err(|e| ReplaceError::Invalid(e.to_string()))?;
    // A course that already had a problem may still be edited.
    if let (Err(e), Ok(())) = (next.check(), course.check()) {
        return Err(ReplaceError::Invalid(e.0.first().map(ToString::to_string).unwrap_or_default()));
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id(n: u32) -> String {
        format!("00000000-0000-4000-8000-{n:012}")
    }

    fn course() -> Course {
        let block = |n: u32, extra: Value| {
            let mut b = json!({ "id": id(n), "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 50 } });
            b.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            b
        };
        serde_json::from_value(json!({
            "id": id(1),
            "metadata": { "title": { "en": "Acme safety" } },
            "scenes": [{ "id": id(2), "name": "Start", "slides": [
                { "id": id(3), "name": "Welcome to Acme", "type": "content", "notes": "Say Acme slowly.",
                  "blocks": [
                    block(10, json!({ "type": "text", "content": { "en": "<p>Ac<strong>me</strong> &amp; you</p><p>ACME</p>", "fr": "<p>Chez Acme</p>" } })),
                    block(11, json!({ "type": "button", "label": { "en": "Visit Acme" } })),
                    block(12, json!({ "type": "video", "src": "https://acme.example/a.mp4", "captions": { "en": "media/acme.vtt" } })),
                  ],
                  "layers": [{ "id": id(20), "name": "More", "blocks": [block(21, json!({ "type": "text", "content": { "en": "<p>Acmeville</p>" } }))] }] },
                { "id": id(4), "name": "Check", "type": "quiz", "question": {
                    "id": id(30), "type": "multiple-choice", "prompt": { "en": "Who is Acme?" },
                    "feedback": { "correct": { "en": "Yes, Acme." } },
                    "choices": [{ "id": id(31), "text": { "en": "Acme" }, "correct": true, "feedback": { "en": "Acme it is" } }, { "id": id(32), "text": { "en": "Not us" } }] } }
            ] }]
        }))
        .unwrap()
    }

    fn q(find: &str) -> Query {
        Query { find: find.into(), ..Query::default() }
    }

    fn count(c: &Course, q: &Query) -> usize {
        texts(c).iter().map(|t| find_in(t, q).len()).sum()
    }

    #[test]
    fn every_text_is_found_and_addresses_are_not() {
        let c = course();
        let found: Vec<_> = texts(&c).into_iter().filter(|t| !find_in(t, &q("acme")).is_empty()).collect();
        let kinds: Vec<_> = found.iter().map(|t| t.kind).collect();
        for k in [TextKind::Name, TextKind::Notes, TextKind::Text, TextKind::Label, TextKind::Question, TextKind::Answer, TextKind::Feedback] {
            assert!(kinds.contains(&k), "{k:?} missing from {kinds:?}");
        }
        assert!(found.iter().all(|t| !t.text.contains("example") && !t.text.contains("vtt")));
        // Title, slide name, notes, text twice, French, button, layer, prompt,
        // question feedback, choice, choice feedback.
        assert_eq!(count(&c, &q("acme")), 12);
        let layered = found.iter().find(|t| t.layer.is_some()).unwrap();
        assert_eq!(layered.block.as_ref().unwrap().to_string(), id(21));
        assert!(matches!(&layered.place, Place::Slide { number: 1, .. }));
    }

    #[test]
    fn case_and_whole_words_narrow_the_search() {
        let c = course();
        assert_eq!(count(&c, &Query { match_case: true, ..q("ACME") }), 1);
        assert_eq!(count(&c, &Query { whole_word: true, ..q("acme") }), 11);
        assert_eq!(count(&c, &q("")), 0);
    }

    #[test]
    fn rich_text_is_read_as_it_looks_and_keeps_its_markup() {
        let html = "<p>Ac<strong>me</strong> &amp;&nbsp;you</p><p>ACME</p>";
        assert_eq!(replace_in(html, true, &q("acme & you"), "R&D <us>"), ("<p>R&amp;D &lt;us&gt;<strong></strong></p><p>ACME</p>".into(), 1));
        // Never across a paragraph, and never inside a tag.
        assert_eq!(replace_in(html, true, &q("youacme"), "x").1, 0);
        assert_eq!(replace_in(html, true, &q("strong"), "x").1, 0);
        // Plain text is not markup.
        assert_eq!(replace_in("a < b &amp; c", false, &q("&amp;"), "&"), ("a < b & c".into(), 1));
        // Letters outside ASCII, and case that changes length.
        assert_eq!(replace_in("École İstanbul", false, &q("école"), "é"), ("É İstanbul".into(), 1));
        assert_eq!(replace_in("aaa", false, &q("aa"), "b"), ("ba".into(), 1));
    }

    fn looked_at(text: &str, html: bool) -> Vec<String> {
        misspellings(text, html, |_| true).into_iter().map(|m| m.hit.found).collect()
    }

    #[test]
    fn only_real_words_are_checked() {
        assert_eq!(looked_at("Don’t mail a@b.com, see https://x.example/teh or example.com.", false), ["Don’t", "mail", "see", "or"]);
        assert_eq!(looked_at("The LMS on an iPhone 15 scored %Quiz.Points% in Q3, and/or 'twice'.", false), ["The", "on", "an", "scored", "in", "and", "or", "twice"]);
        assert_eq!(looked_at("<p>re<b>ci</b>eve</p><p>well-known</p>", true), ["recieve", "well", "known"]);
        assert_eq!(looked_at("École naïve", false), ["École", "naïve"]);
    }

    #[test]
    fn misspelt_words_are_marked_and_corrected_in_place() {
        let bad = |w: &str| w == "recieve";
        let html = "<p>We recieve &amp; <i>re<b>ci</b>eve</i> it</p>";
        assert_eq!(
            mark_words(html, "x", bad),
            "<p>We <span class=\"x\">recieve</span> &amp; <i><span class=\"x\">re</span><b><span class=\"x\">ci</span></b><span class=\"x\">eve</span></i> it</p>"
        );
        assert_eq!(mark_words(html, "x", |_| false), html);
        let found = misspellings(html, true, bad);
        assert_eq!(found.iter().map(|m| m.nth).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(replace_word(html, true, 1, "recieve", "receive").unwrap(), "<p>We receive &amp; <i>re<b>ci</b>eve</i> it</p>");
        assert_eq!(replace_word(html, true, 2, "recieve", "receive").unwrap(), "<p>We recieve &amp; <i>receive<b></b></i> it</p>");
        assert!(replace_word(html, true, 0, "recieve", "receive").is_none(), "the text has changed since");
    }

    #[test]
    fn one_word_of_the_course_is_corrected() {
        let c = course();
        let notes = texts(&c).into_iter().find(|t| t.kind == TextKind::Notes).unwrap();
        let next = correct(&c, &[(&notes, 1)], "Acme", "Globex").unwrap();
        assert_eq!(texts(&next).into_iter().find(|t| t.kind == TextKind::Notes).unwrap().text, "Say Globex slowly.");
        assert_eq!(count(&next, &q("acme")), 11);
        let twice = CourseText { path: notes.path.clone(), ..notes.clone() };
        let mut two = c.clone();
        two.scenes[0].slides[0].base.notes = Some("alot and alot".into());
        let next = correct(&two, &[(&twice, 0), (&twice, 2)], "alot", "a lot").unwrap();
        assert_eq!(next.scenes[0].slides[0].base.notes.as_deref(), Some("a lot and a lot"));
        let french = texts(&c).into_iter().find(|t| t.text.contains("Chez")).unwrap();
        assert_eq!((french.locale.as_deref(), notes.locale), (Some("fr"), None));
    }

    #[test]
    fn a_replacement_follows_the_case_of_what_it_replaces() {
        let swap = |text: &str, q: &Query, with: &str| replace_in(text, false, q, with).0;
        assert_eq!(swap("Safety, safety, SAFETY", &q("safety"), "security"), "Security, security, SECURITY");
        assert_eq!(swap("Phone", &q("phone"), "iPhone"), "iPhone");
        assert_eq!(swap("Safety", &Query { match_case: true, ..q("Safety") }, "security"), "security");
        assert_eq!(swap("Safety first", &q("safety "), ""), "first");
    }

    #[test]
    fn replacing_changes_only_the_texts_chosen() {
        let c = course();
        let all = texts(&c);
        let (next, n) = replace(&c, &all, &q("acme"), "Globex").unwrap();
        assert_eq!((n, count(&next, &q("acme")), count(&next, &q("globex"))), (12, 0, 12));
        assert!(serde_json::to_string(&next).unwrap().contains("https://acme.example/a.mp4"));
        let labels = all.iter().filter(|t| t.kind == TextKind::Label);
        let (next, n) = replace(&c, labels, &q("acme"), "Globex").unwrap();
        assert_eq!((n, count(&next, &q("acme"))), (1, 11));
    }

    #[test]
    fn a_replacement_that_breaks_the_course_is_turned_down() {
        let c = course();
        assert!(matches!(replace(&c, &texts(&c), &q("Check"), ""), Err(ReplaceError::Invalid(_))));
    }
}
