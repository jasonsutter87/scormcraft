//! Editing courses: every change is an [`Op`], applying it yields its
//! inverse, and [`History`] turns those into undo and redo. Used by the
//! studio; ops are plain data, so they can also travel to the server.

pub mod history;
pub mod ops;
pub mod prune;

pub use history::History;
pub use ops::{apply, find_block, locate, with_fresh_ids, slide_with_fresh_ids, EditError, Op, Parent};
pub use prune::{prune_course, prune_slide, remove_blocks, remove_layer, remove_scene, remove_slide, Removed};
