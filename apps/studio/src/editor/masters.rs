//! Slide masters: a frame of blocks (a logo, a footer) and a background that
//! every slide using the master draws behind its own. A master is made from
//! a slide or from nothing, edited on its own (`sources.rs`), and picked per
//! slide there or in Slide properties.

use dioxus::prelude::*;
use scormcraft_core::schema::{Course, SlideMaster};
use scormcraft_core::Id;
use scormcraft_edit::{with_fresh_ids, Op};

use super::Doc;

/// A new master holding copies of `slide`'s blocks and its background, or
/// nothing. No slide changes. Returns its id.
pub fn make_master(doc: Doc, slide: Option<&Id>) -> Option<Id> {
    let course = doc.course.peek().clone();
    let from = match slide {
        Some(id) => Some(course.find_slide(id)?),
        None => None,
    };
    let base = from.map(|s| s.base.name.trim()).filter(|n| !n.is_empty()).unwrap_or("Slide");
    let name = (1..)
        .map(|n| if n == 1 { format!("{base} master") } else { format!("{base} master {n}") })
        .find(|n| course.slide_masters.iter().all(|m| &m.name != n))?;
    let id = Id::new();
    let master = SlideMaster {
        id: id.clone(),
        name,
        blocks: from.map(|s| s.base.blocks.iter().map(with_fresh_ids).collect()).unwrap_or_default(),
        background: from.and_then(|s| s.base.background.clone()),
        a11y: None,
        placeholders: vec![],
    };
    let mut masters = course.slide_masters.clone();
    masters.push(master);
    let made = doc.edit(Op::SetSlideMasters { masters }, None);
    doc.seal();
    made.then_some(id)
}

/// How many slides have master `id` behind them.
pub fn uses(course: &Course, id: &Id) -> usize {
    course.slides().filter(|s| s.base.slide_master_id.as_ref() == Some(id)).count()
}

/// Put master `id` behind every slide, as one undo step.
pub fn use_everywhere(doc: Doc, id: &Id) {
    let ops: Vec<Op> = doc
        .course
        .peek()
        .slides()
        .filter(|s| s.base.slide_master_id.as_ref() != Some(id))
        .map(|s| {
            let mut s = s.clone();
            s.base.slide_master_id = Some(id.clone());
            Op::ReplaceSlide { slide: s }
        })
        .collect();
    if !ops.is_empty() {
        doc.edit(Op::Batch { ops }, None);
        doc.seal();
    }
}

/// Remove master `id`; slides that used it go back to having none.
pub fn delete_master(doc: Doc, id: &Id) {
    let course = doc.course.peek().clone();
    let masters = course.slide_masters.iter().filter(|m| &m.id != id).cloned().collect();
    let mut ops = vec![Op::SetSlideMasters { masters }];
    for s in course.slides().filter(|s| s.base.slide_master_id.as_ref() == Some(id)) {
        let mut s = s.clone();
        s.base.slide_master_id = None;
        ops.push(Op::ReplaceSlide { slide: s });
    }
    doc.edit(Op::Batch { ops }, None);
    doc.seal();
}
