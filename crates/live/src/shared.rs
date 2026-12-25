//! One window's side of a course that several people are editing.
//!
//! The server puts everyone's edits in one order. A window shows its author's
//! edits at once, before the server has placed them, so it keeps apart what
//! everyone has (`shared`) and what only it has yet. When someone else's edit
//! arrives, that goes into the first, and the window's own are put on top
//! again, which is where the server will place them.
//!
//! One edit is on its way at a time; what is done meanwhile goes in the next.
//!
//! What everyone has can always be saved: an edit that would make it a course
//! that can't be is passed over, by every window alike, and a window sends
//! nothing while its own copy is one. So nobody's mistake keeps the others
//! from saving. Two edits can each be fine and not go together, such as when
//! two people each take one of the last two slides of a scene: the later one
//! stays in the window that made it, for its author to put right.

use std::sync::Arc;

use scormcraft_core::schema::Course;
use scormcraft_core::Validate;
use scormcraft_edit::patch::{merge, Patch};

use crate::{Edited, Has, Position, Saved};

pub struct Shared {
    /// The course as last saved, and the edits everyone has made to it since.
    base: Arc<Course>,
    since: Vec<Edited>,
    pub revision: u64,
    /// The server's record of edits this follows, and how far.
    pub at: Position,
    /// The course with all the edits up to there.
    shared: Arc<Course>,
    /// The edit on its way, the course with it, and its id.
    sent: Option<(Patch, Arc<Course>, String)>,
}

/// An edit that arrived isn't the next one: some were missed.
#[derive(Debug, PartialEq, Eq)]
pub struct Missed;

fn with(patch: &Patch, course: &Arc<Course>) -> Arc<Course> {
    if patch.is_empty() {
        return course.clone();
    }
    // One that doesn't give a course changes nothing, for anyone.
    patch.apply(course).map_or_else(|| course.clone(), |a| Arc::new(a.course))
}

/// The same for the course everyone has, which stays one that can be saved.
fn agreed(patch: &Patch, course: &Arc<Course>) -> Arc<Course> {
    let new = with(patch, course);
    if Arc::ptr_eq(&new, course) || new.check().is_ok() { new } else { course.clone() }
}

fn between(a: &Arc<Course>, b: &Arc<Course>) -> Patch {
    if Arc::ptr_eq(a, b) { Patch::default() } else { Patch::between(a, b) }
}

impl Shared {
    /// `course` as it was read from the server, at `revision`.
    pub fn new(course: Arc<Course>, revision: u64) -> Self {
        Shared { base: course.clone(), since: Vec::new(), revision, at: Position::default(), shared: course, sent: None }
    }

    /// What to say this window has, when it connects.
    pub fn has(&self) -> Has {
        Has { revision: self.revision, at: self.at.clone(), since: self.since.clone() }
    }

    /// The connection is there (again): what others did meanwhile, or, if `at`
    /// is another record than before, all since the course this window has as
    /// saved, its own edits among them. Returns the course to show.
    pub fn joined(&mut self, at: Position, saved: Option<Saved>, edits: Vec<Edited>, doc: &Arc<Course>) -> Arc<Course> {
        let doc = self.catch_up(at, edits, doc);
        if let Some(s) = saved {
            self.saved(s.revision, s.at.seq);
        }
        doc
    }

    fn catch_up(&mut self, at: Position, edits: Vec<Edited>, doc: &Arc<Course>) -> Arc<Course> {
        if self.at.log != at.log {
            let mine = between(&self.shared, doc);
            self.shared = edits.iter().fold(self.base.clone(), |c, e| agreed(&e.patch, &c));
            self.since = edits;
            self.sent = None;
            self.at = at;
            return with(&mine, &self.shared);
        }
        let mut doc = doc.clone();
        for e in edits {
            let own = self.sent.as_ref().is_some_and(|(_, _, id)| *id == e.id);
            // The server sends them in order, from the first one missing.
            if own {
                let _ = self.placed(e.seq);
            } else if let Ok(new) = self.received(e, &doc) {
                doc = new;
            }
        }
        self.at = at;
        // What was on its way and isn't among them never arrived.
        self.sent = None;
        doc
    }

    /// What this window has that the others don't, to send now. `None` if there
    /// is nothing, or something is on its way already, or `doc` has a mistake in
    /// it that has to be put right first.
    pub fn next(&mut self, doc: &Arc<Course>) -> Option<(String, Patch)> {
        if self.sent.is_some() {
            return None;
        }
        let patch = between(&self.shared, doc);
        if patch.is_empty() || doc.check().is_err() {
            return None;
        }
        let id = scormcraft_core::Id::new().to_string();
        self.sent = Some((patch.clone(), doc.clone(), id.clone()));
        Some((id, patch))
    }

    /// The edit on its way has its place.
    pub fn placed(&mut self, seq: u64) -> Result<(), Missed> {
        if seq != self.at.seq + 1 {
            return Err(Missed);
        }
        if let Some((patch, course, id)) = self.sent.take() {
            // As `agreed` has it for the others.
            if course.check().is_ok() {
                self.shared = course;
            }
            self.since.push(Edited { seq, id, patch });
        }
        self.at.seq = seq;
        Ok(())
    }

    /// The edit on its way was refused, because someone else holds what it changes. Returns
    /// the course without it.
    pub fn refused(&mut self, doc: &Arc<Course>) -> Arc<Course> {
        match self.sent.take() {
            Some((_, course, _)) => with(&between(&course, doc), &self.shared),
            None => doc.clone(),
        }
    }

    /// The server can't take more just now: it is tried again.
    pub fn unsent(&mut self) {
        self.sent = None;
    }

    /// Someone else's edit. Returns the course to show.
    pub fn received(&mut self, edit: Edited, doc: &Arc<Course>) -> Result<Arc<Course>, Missed> {
        if edit.seq != self.at.seq + 1 {
            return Err(Missed);
        }
        let new = agreed(&edit.patch, &self.shared);
        let old = std::mem::replace(&mut self.shared, new);
        self.at.seq = edit.seq;
        self.since.push(edit);
        Ok(match &mut self.sent {
            None => with(&between(&old, doc), &self.shared),
            Some((patch, course, _)) => {
                let later = between(course, doc);
                *course = with(patch, &self.shared);
                with(&later, course)
            }
        })
    }

    /// Someone saved the course with the edits up to `seq`.
    pub fn saved(&mut self, revision: u64, seq: u64) {
        if revision <= self.revision {
            return;
        }
        let n = self.since.partition_point(|e| e.seq <= seq);
        if n == self.since.len() {
            self.base = self.shared.clone();
            self.since.clear();
        } else {
            for e in self.since.drain(..n) {
                self.base = agreed(&e.patch, &self.base);
            }
        }
        self.revision = revision;
    }

    /// The course to save, if there are edits that aren't yet. Only what
    /// everyone has is saved, so nobody's copy is behind the saved one.
    pub fn to_save(&self) -> Option<Arc<Course>> {
        (!self.since.is_empty()).then(|| self.shared.clone())
    }

    /// Whether the others have all this window has.
    pub fn is_sent(&self, doc: &Arc<Course>) -> bool {
        self.sent.is_none() && (Arc::ptr_eq(&self.shared, doc) || self.shared == *doc)
    }

    /// The server has another version, not made from these edits: saved by a
    /// program, or before the server was restarted. What this window has that isn't in it
    /// is put on it. `None` if someone changed the same things.
    pub fn moved_on(&mut self, course: Arc<Course>, revision: u64, doc: &Arc<Course>) -> Option<Arc<Course>> {
        let merged = Arc::new(merge(&self.base, &course, doc)?);
        *self = Shared::new(course, revision);
        Some(merged)
    }

    /// The server has begun a new record with the course as this window saved
    /// it. `false` if it isn't that course.
    pub fn begun(&mut self, saved: &Saved) -> bool {
        let same = saved.revision == self.revision && self.since.is_empty() && self.sent.is_none();
        if same {
            self.at = saved.at.clone();
        }
        same
    }

    /// This window saved the course by itself, without the others.
    pub fn saved_alone(&mut self, course: Arc<Course>, revision: u64) {
        *self = Shared::new(course, revision);
    }
}
