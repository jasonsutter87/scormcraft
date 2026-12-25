//! Undo and redo over [`Op`]s.
//!
//! Undo goes back to when the course was opened, within two bounds that keep
//! memory in check: at most [`MAX_STEPS`] steps, and at most
//! [`MAX_WHOLE_COURSE_STEPS`] steps that each hold a full copy of the course
//! (restoring a revision, replacing the course). Older steps are forgotten.
//! It lives only as long as the editor; it is not saved with the course
//! (saved revisions are the server's history). Each step holds the inverse
//! of one edit, usually a single block or slide, and runs of typing or
//! dragging merge into one step, so even a long session stays small.

use scormcraft_core::schema::Course;

use crate::ops::{apply, Op, Result};
use crate::Patch;

/// Most undo steps kept.
pub const MAX_STEPS: usize = 2_000;
/// Undo steps kept from before others joined.
const MAX_SHARED_STEPS: usize = 100;
/// Most undo steps that hold a whole copy of the course.
pub const MAX_WHOLE_COURSE_STEPS: usize = 3;

struct Entry {
    undo: Op,
    /// Consecutive edits with the same key (one drag, one typing burst)
    /// merge into a single undo step.
    key: Option<String>,
}

#[derive(Default)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Op>,
    /// Bumped on every change, so callers can tell when to save.
    version: u64,
    /// Whether others edit the course too.
    shared: bool,
}


impl History {
    /// Apply an edit. With a `coalesce` key equal to the previous edit's,
    /// the two become one undo step; the step keeps the earlier inverse, so
    /// undo returns to before the whole run. Only coalesce edits that replace
    /// the same thing (moving one block, editing one text).
    pub fn apply(&mut self, course: &mut Course, op: Op, coalesce: Option<&str>) -> Result<()> {
        let before = self.shared.then(|| course.clone());
        let mut undo = apply(course, op)?;
        if let Some(before) = before {
            undo = Op::Patch { patch: Patch::between(course, &before) };
        }
        self.version += 1;
        self.redo.clear();
        if let (Some(k), Some(last)) = (coalesce, self.undo.last_mut()) {
            if last.key.as_deref() == Some(k) {
                // Alone, the first inverse is enough: nothing else has changed since.
                if let (Op::Patch { patch: newer }, Op::Patch { patch: older }) = (undo, &mut last.undo) {
                    *older = newer.then_older(older);
                }
                return Ok(());
            }
        }
        self.undo.push(Entry { undo, key: coalesce.map(String::from) });
        self.trim();
        Ok(())
    }

    /// Someone else has changed the course, and may again. An undo step often
    /// holds a whole slide or course as it was, which would take their work
    /// away, so from here on each says only what it changes back. `course`
    /// is the course before their change.
    pub fn share(&mut self, course: &Course) {
        if self.shared {
            return;
        }
        self.shared = true;
        self.undo.drain(..self.undo.len().saturating_sub(MAX_SHARED_STEPS));
        let keep = self.redo.len().saturating_sub(MAX_SHARED_STEPS);
        self.redo.drain(..keep);
        let convert = |steps: &mut dyn Iterator<Item = &mut Op>| {
            let mut now = course.clone();
            for op in steps {
                let mut next = now.clone();
                if apply(&mut next, op.clone()).is_err() {
                    break;
                }
                *op = Op::Patch { patch: Patch::between(&now, &next) };
                now = next;
            }
        };
        convert(&mut self.undo.iter_mut().rev().map(|e| &mut e.undo));
        convert(&mut self.redo.iter_mut().rev());
        self.seal();
    }

    /// What undo (or redo) would do next.
    pub fn next(&self, redo: bool) -> Option<&Op> {
        if redo { self.redo.last() } else { self.undo.last().map(|e| &e.undo) }
    }

    /// Forget the oldest steps past the bounds above.
    fn trim(&mut self) {
        if self.undo.len() > MAX_STEPS {
            self.undo.drain(..self.undo.len() - MAX_STEPS);
        }
        let whole = |e: &Entry| matches!(e.undo, Op::ReplaceCourse { .. });
        let heavy = self.undo.iter().filter(|e| whole(e)).count();
        if heavy > MAX_WHOLE_COURSE_STEPS {
            // Drop everything up to and including the oldest step that is
            // over the bound; nothing older could be undone past it anyway.
            let mut over = heavy - MAX_WHOLE_COURSE_STEPS;
            let mut cut = 0;
            for (i, e) in self.undo.iter().enumerate() {
                if whole(e) {
                    over -= 1;
                    if over == 0 {
                        cut = i + 1;
                        break;
                    }
                }
            }
            self.undo.drain(..cut);
        }
        let redo_heavy = self.redo.iter().filter(|o| matches!(o, Op::ReplaceCourse { .. })).count();
        if redo_heavy > MAX_WHOLE_COURSE_STEPS {
            let mut over = redo_heavy - MAX_WHOLE_COURSE_STEPS;
            self.redo.retain(|o| !(matches!(o, Op::ReplaceCourse { .. }) && over > 0 && { over -= 1; true }));
        }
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
        self.trim();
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
