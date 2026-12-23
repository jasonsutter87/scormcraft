//! The review workflow beside the comments: where each slide stands
//! (draft, in review, approved, changes requested), the queue of courses
//! waiting on review, and a comparison of two saved revisions.
//!
//! Nothing here is written into the course document, so nothing here can
//! reach an export.
//!
//! **Editing an approved slide takes its approval away.** When a status is
//! set, the slide's fingerprint (a SHA-256 of its saved content) is stored
//! with it. An approved slide whose fingerprint no longer matches is shown
//! as in review again, flagged `resetByEdit`, and counts as unapproved. It
//! is worked out when read, so every way a course can be saved is covered
//! without hooks in each. If the slide is edited back to exactly what was
//! approved, its approval stands again, which is right: it is the same slide.
//! Slides in review or with changes requested keep their status when edited:
//! the person who asked for changes decides when they are done.

use std::collections::{HashMap, HashSet};

use axum::extract::State;
use axum::Json;
use scormcraft_api::{
    ApprovalSummary, CourseApprovals, Page, ReviewQueueItem, RevisionDiff, SetApprovalRequest, SlideApprovalInfo, SlideChange,
    SlideChangeKind,
};
use scormcraft_auth::Permission;
use scormcraft_core::review::ApprovalStatus;
use scormcraft_core::schema::{Course, Slide};
use scormcraft_core::Id;
use scormcraft_store::{ApprovalStore, CourseStore, ReviewStore, SlideApproval};
use serde::Deserialize;

use crate::auth::Authed;
use crate::error::{ApiError, ApiPath as Path, ApiQuery, ApiResult, JsonBody};
use crate::review::title;
use crate::AppState;

/// The most courses the queue reads; each one is parsed to count its slides.
const MAX_QUEUE_COURSES: usize = 100;

/// A short stand-in for a slide's saved content.
pub(crate) fn fingerprint(slide: &Slide) -> String {
    // `Value` keeps object keys sorted, so the same slide always gives the same text.
    let value = serde_json::to_value(slide).unwrap_or_default();
    scormcraft_auth::token_hash(&value.to_string())
}

/// Every slide of `course`, with its status as of now.
pub(crate) fn view(course: &Course, rows: &[SlideApproval]) -> CourseApprovals {
    let stored: HashMap<&Id, &SlideApproval> = rows.iter().map(|r| (&r.slide_id, r)).collect();
    let mut summary = ApprovalSummary::default();
    let slides = course
        .slides()
        .map(|slide| {
            let row = stored.get(slide.id());
            let (status, reset_by_edit) = match row {
                None => (ApprovalStatus::Draft, false),
                Some(r) if r.status == ApprovalStatus::Approved && r.fingerprint != fingerprint(slide) => {
                    (ApprovalStatus::InReview, true)
                }
                Some(r) => (r.status, false),
            };
            summary.total += 1;
            match status {
                ApprovalStatus::Draft => summary.draft += 1,
                ApprovalStatus::InReview => summary.in_review += 1,
                ApprovalStatus::Approved => summary.approved += 1,
                ApprovalStatus::ChangesRequested => summary.changes_requested += 1,
            }
            SlideApprovalInfo {
                slide_id: slide.id().clone(),
                name: slide.base.name.clone(),
                status,
                reset_by_edit,
                set_by: row.map(|r| r.set_by_name.clone()),
                set_at: row.map(|r| r.set_at),
            }
        })
        .collect();
    CourseApprovals { slides, summary }
}

/// [`view`], off the threads that answer requests: it reads whole slides.
async fn view_of(course: Course, rows: Vec<SlideApproval>) -> ApiResult<CourseApprovals> {
    scormcraft_store::cpu(move || view(&course, &rows)).await.map_err(|e| ApiError::Internal(e.to_string()))
}

pub async fn approvals(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course)): Path<(Id, Id)>,
) -> ApiResult<Json<CourseApprovals>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    let doc = s.db.get_course(&tenant, &course).await?.course;
    let rows = s.db.slide_approvals(&tenant, &course).await?;
    Ok(Json(view_of(doc, rows).await?))
}

/// Set one slide's status. Asking for review, or going back to draft, is
/// part of editing; approving or asking for changes is what a reviewer does,
/// so anyone who may comment can.
pub async fn set_approval(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course, slide)): Path<(Id, Id, Id)>,
    JsonBody(req): JsonBody<SetApprovalRequest>,
) -> ApiResult<Json<CourseApprovals>> {
    let needed = match req.status {
        ApprovalStatus::Approved | ApprovalStatus::ChangesRequested => Permission::Comment,
        ApprovalStatus::Draft | ApprovalStatus::InReview => Permission::EditCourses,
    };
    authed.require(&s, &tenant, needed).await?;
    let rec = s.db.get_course(&tenant, &course).await?;
    let (current, doc) = (rec.revision, rec.course);
    let found = doc.find_slide(&slide).ok_or_else(|| ApiError::invalid("slideId", "is not a slide of this course"))?;
    let print = fingerprint(found);
    if req.revision != current {
        // Saved since they opened it. That is fine if this slide is the same;
        // a revision no longer kept can't show that it is.
        let seen = match s.db.get_revision(&tenant, &course, req.revision).await {
            Ok(c) => c.find_slide(&slide).map(fingerprint),
            Err(scormcraft_store::StoreError::NotFound) => None,
            Err(e) => return Err(e.into()),
        };
        if seen.as_ref() != Some(&print) {
            return Err(ApiError::Conflict { current });
        }
    }
    s.db.set_slide_status(&tenant, &course, &slide, req.status, &print, &authed.user).await?;
    let rows = s.db.slide_approvals(&tenant, &course).await?;
    Ok(Json(view_of(doc, rows).await?))
}

/// Courses with slides in review or open comment threads, the ones that
/// need something first.
pub async fn queue(State(s): State<AppState>, authed: Authed, Path(tenant): Path<Id>) -> ApiResult<Json<Page<ReviewQueueItem>>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    s.limits.review_read.take(authed.user.id.as_str())?;
    let mut ids: Vec<Id> = s.db.courses_in_review(&tenant, MAX_QUEUE_COURSES as u32).await?;
    let open: HashMap<Id, u64> = s.db.comment_counts(&tenant, &authed.user.id).await?.into_iter().map(|c| (c.course_id, c.open)).collect();
    for (id, n) in &open {
        if *n > 0 && !ids.contains(id) && ids.len() < MAX_QUEUE_COURSES {
            ids.push(id.clone());
        }
    }
    let mut items = Vec::new();
    for id in ids {
        let doc = match s.db.get_course(&tenant, &id).await {
            Ok(r) => r.course,
            Err(scormcraft_store::StoreError::NotFound) => continue,
            Err(e) => return Err(e.into()),
        };
        let title = title(&doc);
        let summary = view_of(doc, s.db.slide_approvals(&tenant, &id).await?).await?.summary;
        let open_threads = open.get(&id).copied().unwrap_or(0);
        // Nothing waiting: every slide approved and nothing open.
        if open_threads == 0 && summary.in_review + summary.changes_requested == 0 {
            continue;
        }
        items.push(ReviewQueueItem { course_id: id, title, summary, open_threads });
    }
    // Changes requested first, then what is waiting on a reviewer, then open threads.
    items.sort_by(|a, b| {
        let key = |i: &ReviewQueueItem| (std::cmp::Reverse(i.summary.changes_requested), std::cmp::Reverse(i.summary.in_review), std::cmp::Reverse(i.open_threads));
        key(a).cmp(&key(b)).then_with(|| a.title.cmp(&b.title))
    });
    Ok(Json(Page { items, next_cursor: None }))
}

// ---------------------------------------------------------------------------
// Comparing revisions
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct CompareQuery {
    from: u64,
    to: u64,
}

pub async fn compare(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course)): Path<(Id, Id)>,
    ApiQuery(q): ApiQuery<CompareQuery>,
) -> ApiResult<Json<RevisionDiff>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    s.limits.review_read.take(authed.user.id.as_str())?;
    let from = s.db.get_revision(&tenant, &course, q.from).await?;
    let to = s.db.get_revision(&tenant, &course, q.to).await?;
    let diff = scormcraft_store::cpu(move || diff(&from, &to, q.from, q.to)).await.map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok(Json(diff))
}

/// The top-level keys whose values differ between two JSON objects.
fn differing_keys(a: &serde_json::Value, b: &serde_json::Value, skip: &[&str]) -> Vec<String> {
    let empty = serde_json::Map::new();
    let (a, b) = (a.as_object().unwrap_or(&empty), b.as_object().unwrap_or(&empty));
    let mut keys: Vec<&String> = a.keys().chain(b.keys()).filter(|k| !skip.contains(&k.as_str())).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter().filter(|k| a.get(*k) != b.get(*k)).cloned().collect()
}

/// Positions in `seq` that belong to one longest rising run. A slide whose
/// place is outside it has been moved; the rest only shifted because others
/// were added, removed or moved.
fn stays_put(seq: &[usize]) -> HashSet<usize> {
    let mut tails: Vec<usize> = Vec::new();
    let mut prev: Vec<Option<usize>> = vec![None; seq.len()];
    for (i, &v) in seq.iter().enumerate() {
        let at = tails.partition_point(|&t| seq[t] < v);
        prev[i] = at.checked_sub(1).map(|p| tails[p]);
        if at == tails.len() {
            tails.push(i);
        } else {
            tails[at] = i;
        }
    }
    let mut out = HashSet::new();
    let mut cur = tails.last().copied();
    while let Some(i) = cur {
        out.insert(i);
        cur = prev[i];
    }
    out
}

/// A slide as the comparison sees it.
struct Flat<'a> {
    id: &'a Id,
    scene: &'a Id,
    name: &'a str,
    json: serde_json::Value,
}

fn flatten(c: &Course) -> Vec<Flat<'_>> {
    c.scenes
        .iter()
        .flat_map(|sc| {
            sc.slides.iter().map(move |sl| Flat { id: sl.id(), scene: &sc.id, name: &sl.base.name, json: serde_json::to_value(sl).unwrap_or_default() })
        })
        .collect()
}

pub(crate) fn diff(from: &Course, to: &Course, from_rev: u64, to_rev: u64) -> RevisionDiff {
    let (old, new) = (flatten(from), flatten(to));
    let old_at: HashMap<&Id, usize> = old.iter().enumerate().map(|(i, f)| (f.id, i)).collect();
    let new_ids: HashSet<&Id> = new.iter().map(|f| f.id).collect();

    // Course settings other than the slides themselves.
    let (a, b) = (serde_json::to_value(from).unwrap_or_default(), serde_json::to_value(to).unwrap_or_default());
    let mut course_fields = differing_keys(&a, &b, &["scenes", "id", "schemaVersion"]);
    let scenes = |c: &Course| c.scenes.iter().map(|s| (s.id.clone(), s.name.clone())).collect::<Vec<_>>();
    if scenes(from) != scenes(to) {
        course_fields.push("scenes".into());
        course_fields.sort();
    }

    // Of the slides both have, the ones that keep their relative order.
    let common: Vec<(usize, usize)> = new.iter().enumerate().filter_map(|(i, f)| old_at.get(f.id).map(|&o| (i, o))).collect();
    let rising = stays_put(&common.iter().map(|&(_, o)| o).collect::<Vec<_>>());
    let in_place: HashSet<usize> = common.iter().enumerate().filter(|(k, _)| rising.contains(k)).map(|(_, &(i, _))| i).collect();

    let mut slides = Vec::new();
    let mut unchanged = 0;
    for (i, f) in new.iter().enumerate() {
        let change = |change, fields| SlideChange { slide_id: f.id.clone(), name: f.name.to_owned(), change, fields };
        let Some(&o) = old_at.get(f.id) else {
            slides.push(change(SlideChangeKind::Added, vec![]));
            continue;
        };
        let fields = differing_keys(&old[o].json, &f.json, &[]);
        if !fields.is_empty() {
            slides.push(change(SlideChangeKind::Changed, fields));
        } else if old[o].scene != f.scene || !in_place.contains(&i) {
            slides.push(change(SlideChangeKind::Moved, vec![]));
        } else {
            unchanged += 1;
        }
    }
    for f in old.iter().filter(|f| !new_ids.contains(f.id)) {
        slides.push(SlideChange { slide_id: f.id.clone(), name: f.name.to_owned(), change: SlideChangeKind::Removed, fields: vec![] });
    }
    RevisionDiff { from: from_rev, to: to_rev, course_fields, slides, unchanged }
}
