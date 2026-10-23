//! Undo and redo over [`Op`]s.

use podium_core::schema::Course;

use crate::ops::{apply, Op, Result};

/// Undo entries kept before the oldest are dropped.
pub const DEFAULT_LIMIT: usize = 200;

struct Entry {
    undo: Op,
    /// Consecutive edits with the same key (one drag, one typing burst)
    /// merge into a single undo step.
    key: Option<String>,
}

pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Op>,
    limit: usize,
    /// Bumped on every change, so callers can tell when to save.
    version: u64,
}

impl Default for History {
    fn default() -> Self {
        Self { undo: Vec::new(), redo: Vec::new(), limit: DEFAULT_LIMIT, version: 0 }
    }
}

impl History {
    /// Apply an edit. With a `coalesce` key equal to the previous edit's,
    /// the two become one undo step; the step keeps the earlier inverse, so
    /// undo returns to before the whole run. Only coalesce edits that replace
    /// the same thing (moving one block, editing one text).
    pub fn apply(&mut self, course: &mut Course, op: Op, coalesce: Option<&str>) -> Result<()> {
        let undo = apply(course, op)?;
        self.version += 1;
        self.redo.clear();
        if let (Some(k), Some(last)) = (coalesce, self.undo.last()) {
            if last.key.as_deref() == Some(k) {
                return Ok(());
            }
        }
        self.undo.push(Entry { undo, key: coalesce.map(String::from) });
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
        Ok(())
    }

    /// End the current coalescing run, e.g. when a drag ends.
    pub fn seal(&mut self) {
        if let Some(last) = self.undo.last_mut() {
            last.key = None;
        }
    }

    pub fn undo(&mut self, course: &mut Course) -> Result<bool> {
        let Some(entry) = self.undo.pop() else { return Ok(false) };
        let redo = apply(course, entry.undo)?;
        self.redo.push(redo);
        self.version += 1;
        Ok(true)
    }

    pub fn redo(&mut self, course: &mut Course) -> Result<bool> {
        let Some(op) = self.redo.pop() else { return Ok(false) };
        let undo = apply(course, op)?;
        self.undo.push(Entry { undo, key: None });
        self.version += 1;
        Ok(true)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn version(&self) -> u64 {
        self.version
    }
}
