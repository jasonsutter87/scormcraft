//! Glossary terms in slide text: each term's first appearance in a text is
//! marked, so a learner can point at it or press it for what it means.

use std::collections::{HashMap, HashSet};

use scormcraft_core::schema::GlossaryEntry;

use crate::html::{chars, Kept};

/// Most terms marked in one text.
const MAX_MARKS: usize = 100;
/// Longest definition in a term's tooltip; pressing the term shows it whole.
const MAX_TITLE: usize = 500;
/// Longest the tooltips of one text may be together. Terms past it are still
/// marked, and say what they mean when pressed.
const MAX_TITLES: usize = 10_000;
/// How many characters of terms may be compared for each character of a text.
/// Real text needs two or three; past it the rest of the text has no marks.
const MAX_STEPS: usize = 20;

/// The glossary, ready to be looked for in text: a tree of its terms'
/// characters, so looking costs the same however many terms there are.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TermIndex {
    /// Each entry's definition, escaped for an attribute.
    titles: Vec<String>,
    /// A number for each character (lower case, as HTML text has it), from 1.
    ids: HashMap<String, u32>,
    /// From a place in the tree, by a character, to the next place. 0 is the start.
    next: HashMap<(u32, u32), u32>,
    /// The entry whose term ends at a place.
    ends: HashMap<u32, usize>,
    /// Texts marked lately.
    kept: Kept,
}

impl TermIndex {
    pub fn new(entries: &[GlossaryEntry]) -> Self {
        let mut index = Self::default();
        for (i, e) in entries.iter().enumerate() {
            let definition = e.definition.trim();
            let short: String = definition.chars().take(MAX_TITLE).collect();
            index.titles.push(escape(&short) + if short.len() < definition.len() { "…" } else { "" });
            // A term without a word or a meaning, or one given twice, marks
            // nothing; it keeps its place, so positions match the glossary's.
            let term = escape(e.term.trim());
            if term.is_empty() || definition.is_empty() {
                continue;
            }
            let mut node = 0;
            for c in chars(&term).map(str::to_lowercase) {
                let id = index.ids.len() as u32 + 1;
                let id = *index.ids.entry(c).or_insert(id);
                let place = index.next.len() as u32 + 1;
                node = *index.next.entry((node, id)).or_insert(place);
            }
            index.ends.entry(node).or_insert(i);
        }
        index
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    /// Sanitized rich text with each term's first appearance made a control
    /// that says which entry it is (`data-term`). Whole words only, in any
    /// case; text that is already a link is left alone.
    pub fn mark(&self, html: &str) -> String {
        if self.is_empty() {
            return html.to_owned();
        }
        self.kept.get_or(html, || self.marked(html))
    }

    fn marked(&self, html: &str) -> String {
        let mut out = String::with_capacity(html.len() + 128);
        let mut done = HashSet::new();
        let mut links = 0usize;
        let mut titles = MAX_TITLES;
        let mut steps = html.len().saturating_mul(MAX_STEPS);
        let mut rest = html;
        while !rest.is_empty() {
            // The sanitizer writes `>` in an attribute as `&gt;`, so the next
            // one is always the tag's end.
            if rest.starts_with('<') {
                let end = rest.find('>').map_or(rest.len(), |i| i + 1);
                let tag = &rest[..end];
                if tag.starts_with("<a ") || tag == "<a>" {
                    links += 1;
                } else if tag == "</a>" {
                    links = links.saturating_sub(1);
                }
                out.push_str(tag);
                rest = &rest[end..];
                continue;
            }
            let end = rest.find('<').unwrap_or(rest.len());
            if links > 0 {
                out.push_str(&rest[..end]);
            } else {
                self.mark_run(&rest[..end], &mut done, (&mut steps, &mut titles), &mut out);
            }
            rest = &rest[end..];
        }
        out
    }

    /// `steps` is what is left of the work this text may take, `titles` of its tooltips.
    fn mark_run(&self, run: &str, done: &mut HashSet<usize>, (steps, titles): (&mut usize, &mut usize), out: &mut String) {
        let text: Vec<&str> = chars(run).collect();
        // A character in no term is 0, where every walk ends.
        let ids: Vec<u32> = text.iter().map(|c| self.ids.get(c.to_lowercase().as_str()).copied().unwrap_or(0)).collect();
        let mut at = 0;
        while at < text.len() {
            let mut found = None;
            let inside = at > 0 && joined(text[at - 1], text[at]);
            if !inside && ids[at] != 0 && done.len() < MAX_MARKS {
                let (mut node, mut end) = (0u32, at);
                while let Some(next) = ids.get(end).filter(|id| **id != 0 && *steps > 0).and_then(|id| self.next.get(&(node, *id))) {
                    *steps -= 1;
                    end += 1;
                    node = *next;
                    let whole = !text.get(end).is_some_and(|after| joined(text[end - 1], after));
                    // The longest wins, so a later one replaces it.
                    found = self.ends.get(&node).copied().filter(|i| whole && !done.contains(i)).map(|i| (i, end)).or(found);
                }
            }
            let Some((i, end)) = found else {
                out.push_str(text[at]);
                at += 1;
                continue;
            };
            done.insert(i);
            let title = Some(self.titles[i].as_str()).filter(|t| t.len() <= *titles).unwrap_or_default();
            *titles -= title.len();
            out.push_str(&format!(
                "<span class=\"scormcraft-term\" role=\"button\" tabindex=\"0\" data-term=\"{i}\" title=\"{title}\">{}</span>",
                text[at..end].concat()
            ));
            at = end;
        }
    }
}

/// Whether two neighbouring characters are in one word. Thai, Chinese,
/// Japanese and Korean words aren't reliably set apart by spaces, so there a
/// term counts wherever it stands.
fn joined(a: &str, b: &str) -> bool {
    let word = |s: &str| {
        let mut cs = s.chars();
        let c = cs.next().unwrap_or(' ');
        // More than one character is an entity such as `&amp;`.
        cs.next().is_none() && c.is_alphanumeric() && !matches!(c as u32, 0x0E00..=0x0EFF | 0x2E80..)
    };
    word(a) && word(b)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(entries: &[(&str, &str)]) -> TermIndex {
        let e: Vec<_> = entries.iter().map(|(t, d)| GlossaryEntry { term: (*t).into(), definition: (*d).into() }).collect();
        TermIndex::new(&e)
    }

    /// The marked words, with the entry each one is.
    fn marked(i: &TermIndex, html: &str) -> Vec<String> {
        let out = i.mark(html);
        out.split("data-term=\"").skip(1).map(|s| {
            let n = &s[..s.find('"').unwrap()];
            let word = &s[s.find('>').unwrap() + 1..s.find("</span>").unwrap()];
            format!("{n}:{word}")
        }).collect()
    }

    #[test]
    fn the_first_whole_word_is_marked_in_any_case() {
        let i = index(&[("PPE", "Protective equipment"), ("hazard", "Something that can harm")]);
        assert_eq!(marked(&i, "<p>Wear ppe. A <b>Hazard</b> needs PPE; hazards are not marked.</p>"), ["0:ppe", "1:Hazard"]);
        assert_eq!(i.mark("<p>Nothing here</p>"), "<p>Nothing here</p>");
        assert_eq!(
            i.mark("PPE"),
            "<span class=\"scormcraft-term\" role=\"button\" tabindex=\"0\" data-term=\"0\" title=\"Protective equipment\">PPE</span>"
        );
    }

    #[test]
    fn the_longest_term_wins_and_positions_match_the_glossary() {
        let i = index(&[("risk", "Chance of harm"), ("risk", "Again"), ("empty", " "), ("risk assessment", "Finding risks")]);
        assert_eq!(marked(&i, "A risk assessment lists each risk. Empty."), ["3:risk assessment", "0:risk"]);
    }

    #[test]
    fn links_entities_and_markup_are_left_whole() {
        let i = index(&[("amp", "Amplifier"), ("R&D", "Research"), ("span", "Width"), ("example", "One of many")]);
        let html = "<p><span style=\"color:#fff\">Fish &amp; chips</span> <a href=\"https://example.com\">example</a></p>";
        assert_eq!(i.mark(html), html);
        assert_eq!(marked(&i, "Our R&amp;D amp"), ["1:R&amp;D", "0:amp"]);
    }

    #[test]
    fn many_long_terms_that_start_alike_dont_slow_a_text() {
        // Characters of a script without spaces, so a term may start at any of them.
        let terms: Vec<String> = (0..500).map(|i| format!("{}{i:03}", "\u{5b89}".repeat(252))).collect();
        let entries: Vec<(&str, &str)> = terms.iter().map(|t| (t.as_str(), "What it means")).collect();
        let i = index(&entries);
        let text = "\u{5b89}".repeat(5_000);
        let start = std::time::Instant::now();
        for _ in 0..20 {
            assert_eq!(i.mark(&text), text);
        }
        assert!(start.elapsed().as_secs() < 5, "took {:?}", start.elapsed());
        assert_eq!(marked(&i, &format!("x {}", terms[7])), [format!("7:{}", terms[7])], "a long term is still found");
    }

    #[test]
    fn a_shorter_term_is_marked_when_the_longer_one_already_was() {
        let i = index(&[("fire", "Heat"), ("fire door", "Keeps fire in")]);
        assert_eq!(marked(&i, "Fire door, fire door, fires"), ["1:Fire door", "0:fire"]);
    }

    #[test]
    fn a_definition_stays_inside_its_attribute() {
        let i = index(&[("x", "\"><img src=x onerror=alert(1)>")]);
        let out = i.mark("x");
        assert!(!out.contains("<img") && out.contains("title=\"&quot;&gt;&lt;img"), "{out}");
    }

    #[test]
    fn scripts_without_spaces_match_inside_a_sentence() {
        let i = index(&[("安全", "No harm"), ("안전", "No harm")]);
        assert_eq!(marked(&i, "职业安全第一"), ["0:安全"]);
        assert_eq!(marked(&i, "안전은 중요합니다"), ["1:안전"]);
    }

    #[test]
    fn the_tooltips_of_one_text_are_held_to_a_length() {
        let long = "d".repeat(MAX_TITLE);
        let words: Vec<String> = (0..80).map(|n| format!("word{n}x")).collect();
        let entries: Vec<(&str, &str)> = words.iter().map(|w| (w.as_str(), long.as_str())).collect();
        let i = index(&entries);
        let html = words.join(" ");
        assert!(i.mark(&html).len() < 25_000);
        assert_eq!(marked(&i, &html).len(), 80, "all are marked");
    }
}
