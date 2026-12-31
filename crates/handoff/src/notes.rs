//! What a file can't carry, said once each.

/// Different notes kept.
const MAX_NOTES: usize = 60;

#[derive(Debug, Default)]
pub struct Notes(Vec<(String, usize)>);

impl Notes {
    /// One more of `what` ("animations that …"), counted.
    pub fn add(&mut self, what: impl Into<String>) {
        let what = what.into();
        if let Some((_, n)) = self.0.iter_mut().find(|(w, _)| *w == what) {
            *n += 1;
        } else if self.0.len() < MAX_NOTES {
            self.0.push((what, 1));
        }
    }

    /// The notes, those that happened more than once with how often.
    pub fn finish(self) -> Vec<String> {
        self.0.into_iter().map(|(w, n)| if n > 1 { format!("{w} ({n} times)") } else { w }).collect()
    }
}
