//! Slide masters: a frame of blocks (a logo, a footer) and a background that
//! every slide using the master draws behind its own. A master is made from
//! a slide, and picked per slide in Slide properties.

use dioxus::prelude::*;
use scormcraft_core::schema::SlideMaster;
use scormcraft_core::Id;
use scormcraft_edit::{with_fresh_ids, Op};

use super::Doc;

/// A new master holding copies of `slide`'s blocks and its background. The
/// slide itself doesn't change.
pub fn make_master(doc: Doc, slide: &Id) {
    let course = doc.course.peek().clone();
    let Some(s) = course.find_slide(slide) else { return };
    let base = if s.base.name.trim().is_empty() { "Slide".to_owned() } else { s.base.name.clone() };
    let name = (1..)
        .map(|n| if n == 1 { format!("{base} master") } else { format!("{base} master {n}") })
        .find(|n| course.slide_masters.iter().all(|m| &m.name != n))
        .expect("a free name");
    let master = SlideMaster {
        id: Id::new(),
        name,
        blocks: s.base.blocks.iter().map(with_fresh_ids).collect(),
        background: s.base.background.clone(),
        a11y: None,
        placeholders: vec![],
    };
    let mut masters = course.slide_masters.clone();
    masters.push(master);
    doc.edit(Op::SetSlideMasters { masters }, None);
    doc.seal();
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
