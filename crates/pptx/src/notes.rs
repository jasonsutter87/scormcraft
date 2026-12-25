//! The import notes: what was changed, dropped or could not be carried over.

/// Most notes kept; a deck with a thousand odd shapes should not drown the
/// ones that matter.
const MAX_NOTES: usize = 200;

#[derive(Debug, Default)]
pub struct Notes {
    list: Vec<String>,
    dropped: usize,
}

impl Notes {
    /// Add a note once; repeats are ignored.
    pub fn add(&mut self, note: impl Into<String>) {
        scormcraft_core::deadline::check();
        let note = note.into();
        if self.list.contains(&note) {
            return;
        }
        if self.list.len() >= MAX_NOTES {
            self.dropped += 1;
            return;
        }
        self.list.push(note);
    }

    pub fn into_vec(mut self) -> Vec<String> {
        if self.dropped > 0 {
            self.list.push(format!("{} more notes were left out.", self.dropped));
        }
        self.list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_are_ignored_and_the_list_is_capped() {
        let mut n = Notes::default();
        n.add("a");
        n.add("a");
        for i in 0..MAX_NOTES + 5 {
            n.add(format!("n{i}"));
        }
        let v = n.into_vec();
        assert_eq!(v.iter().filter(|x| *x == "a").count(), 1);
        assert_eq!(v.len(), MAX_NOTES + 1);
        assert!(v.last().unwrap().contains("6 more"));
    }
}
