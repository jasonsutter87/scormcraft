//! What an import says it left out or changed.

/// Most notes an import keeps: a package can name any number of missing files.
const MAX_NOTES: usize = 300;
/// Longest note, in characters: one can quote a path from the package.
const MAX_NOTE_CHARS: usize = 600;

/// A list of notes that stops growing, and then says how many more there were.
#[derive(Debug, Default, Clone)]
pub struct Notes {
    kept: Vec<String>,
    more: usize,
}

impl Notes {
    pub fn push(&mut self, note: impl Into<String>) {
        let mut note = note.into();
        if let Some((at, _)) = note.char_indices().nth(MAX_NOTE_CHARS) {
            note.truncate(at);
            note.push('…');
        }
        // Said once is enough, and leaves room for the others.
        if self.kept.contains(&note) {
            return;
        }
        if self.kept.len() >= MAX_NOTES {
            self.more += 1;
            return;
        }
        self.kept.push(note);
    }

    pub fn extend(&mut self, notes: impl IntoIterator<Item = String>) {
        notes.into_iter().for_each(|n| self.push(n));
    }

    pub fn append(&mut self, other: Notes) {
        self.extend(other.kept);
        self.more += other.more;
    }

    /// Takes back the notes after the first `len`.
    pub fn truncate(&mut self, len: usize) {
        self.kept.truncate(len);
    }

    pub fn into_vec(self) -> Vec<String> {
        let mut out = self.kept;
        if self.more > 0 {
            out.push(format!("{} more notes are not shown.", self.more));
        }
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
        assert_eq!(all.len(), MAX_NOTES + 1);
        assert_eq!(all[0].chars().count(), MAX_NOTE_CHARS + 1);
        assert_eq!(all.last().unwrap(), "701 more notes are not shown.");
    }
}
