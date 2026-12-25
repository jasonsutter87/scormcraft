//! What an import says it left out or changed.

use std::collections::VecDeque;

/// Most notes an import keeps, from its start and from its end: a package can
/// name any number of missing files, and what matters most may come last.
const FIRST: usize = 200;
const LAST: usize = 100;
/// Longest note, in characters: one can quote a path from the package.
const MAX_NOTE_CHARS: usize = 600;

/// A list of notes that stops growing, and then says how many are left out.
#[derive(Debug, Default, Clone)]
pub struct Notes {
    kept: Vec<String>,
    last: VecDeque<String>,
    more: usize,
}

/// Where a list of notes was, to go back to.
pub struct Mark {
    kept: usize,
    last: VecDeque<String>,
    more: usize,
}

impl Notes {
    pub fn push(&mut self, note: impl Into<String>) {
        scormcraft_core::deadline::check();
        let mut note = note.into();
        if let Some((at, _)) = note.char_indices().nth(MAX_NOTE_CHARS) {
            note.truncate(at);
            note.push('…');
        }
        // Said once is enough, and leaves room for the others.
        if self.kept.contains(&note) || self.last.contains(&note) {
            return;
        }
        if self.kept.len() < FIRST {
            self.kept.push(note);
            return;
        }
        if self.last.len() >= LAST {
            self.last.pop_front();
            self.more += 1;
        }
        self.last.push_back(note);
    }

    pub fn extend(&mut self, notes: impl IntoIterator<Item = String>) {
        notes.into_iter().for_each(|n| self.push(n));
    }

    pub fn append(&mut self, other: Notes) {
        self.extend(other.kept);
        self.extend(other.last);
        self.more += other.more;
    }

    /// Has a note with `words` in it been kept?
    pub fn say(&self, words: &str) -> bool {
        self.kept.iter().chain(&self.last).any(|n| n.contains(words))
    }

    pub fn mark(&self) -> Mark {
        Mark { kept: self.kept.len(), last: self.last.clone(), more: self.more }
    }

    /// Takes back the notes made since `mark`.
    pub fn back_to(&mut self, mark: Mark) {
        self.kept.truncate(mark.kept);
        (self.last, self.more) = (mark.last, mark.more);
    }

    pub fn into_vec(self) -> Vec<String> {
        let mut out = self.kept;
        if self.more > 0 {
            out.push(format!("{} more notes are not shown.", self.more));
        }
        out.extend(self.last);
        out
    }
}

impl std::ops::Deref for Notes {
    type Target = [String];
    fn deref(&self) -> &[String] {
        &self.kept
    }
}

impl From<Vec<String>> for Notes {
    fn from(notes: Vec<String>) -> Self {
        let mut out = Self::default();
        out.extend(notes);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_stop_growing_and_say_so() {
        let mut n = Notes::default();
        n.extend((0..1_000).map(|i| format!("note {i}")));
        let mut all = Notes::from(vec!["é".repeat(5_000); 500]);
        all.append(n);
        let all = all.into_vec();
        assert_eq!(all.len(), FIRST + 1 + LAST);
        assert_eq!(all[0].chars().count(), MAX_NOTE_CHARS + 1);
        assert_eq!(all[FIRST], "701 more notes are not shown.");
        assert_eq!(all.last().unwrap(), "note 999", "the last ones are kept too");
    }

    #[test]
    fn notes_can_be_taken_back_when_the_list_is_full() {
        for before in [5, FIRST, FIRST + LAST, 1_000] {
            let mut n = Notes::default();
            n.extend((0..before).map(|i| format!("note {i}")));
            let (mark, was) = (n.mark(), n.clone().into_vec());
            n.extend((0..500).map(|i| format!("trial {i}")));
            assert!(n.say("trial 499"));
            n.back_to(mark);
            assert_eq!(n.into_vec(), was);
        }
    }
}
