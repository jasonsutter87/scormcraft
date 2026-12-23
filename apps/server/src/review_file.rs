//! Review without accounts, for the desktop app: a review copy of a course
//! to send out, and the comments file that comes back.
//!
//! These are plain functions on the server's state, called by the desktop app
//! in-process. No route reaches them, so a hosted server can't be asked to
//! make a copy or import a file this way (it has review links for that).

use std::collections::HashSet;

use scormcraft_core::{now, Id};
use scormcraft_export::{parse_review_file, review_copy as build_review_copy, zip_files, ReviewFile};
use scormcraft_store::{
    Author, CourseStore, NewComment, NewReviewLink, ReviewStore, StoreError, User,
};

use crate::error::ApiError;
use crate::export::{checked, collect_media, collect_media_where, file_stem, player_missing_message, read_player};
use crate::AppState;

/// The reviewer address on links made for imported comments. Not a real
/// address; nothing is ever sent to it.
pub const IMPORTED_EMAIL: &str = "imported@scormcraft.invalid";

/// The most reviewers whose comments may be imported into one course (each
/// one is kept as a withdrawn review link).
pub const MAX_IMPORTED_REVIEWERS: usize = 50;

/// How far outside the time a course has existed an imported comment's date
/// may fall (clocks differ; a day is plenty).
const DATE_SLACK_DAYS: i64 = 1;

/// A review copy of a course.
pub struct ReviewCopyFiles {
    /// A name for the copy, without an extension (`Safety-101-review`).
    pub name: String,
    /// Paths relative to the copy's root, with their bytes.
    pub files: Vec<(String, Vec<u8>)>,
}

impl ReviewCopyFiles {
    pub fn zip(&self) -> Result<Vec<u8>, String> {
        zip_files(&self.files).map_err(|e| e.to_string())
    }
}

fn message(e: ApiError) -> String {
    match e {
        ApiError::Unavailable(m) | ApiError::PayloadTooLarge(m) | ApiError::Internal(m) => m,
        ApiError::Invalid(issues) => match issues.first() {
            Some(first) => format!("The course doesn't pass validation, so it can't be packaged: {first}"),
            None => "The course doesn't pass validation, so it can't be packaged.".to_owned(),
        },
        other => format!("{other:?}"),
    }
}

/// Make the review copy of the course as last saved.
pub async fn review_copy(s: &AppState, tenant: &Id, course: &Id) -> Result<ReviewCopyFiles, String> {
    let dir = s.config.player_dir.clone().ok_or_else(|| player_missing_message(s.config.desktop).to_owned())?;
    let desktop = s.config.desktop;
    let record = s.db.get_course(tenant, course).await.map_err(|e| e.to_string())?;
    let revision = record.revision;
    let course = checked(record.course).await.map_err(message)?;
    let media = collect_media(s, tenant, &course).await.map_err(message)?;
    let title = {
        let language = course.metadata.language.as_str();
        course.metadata.title.resolve(language, language).unwrap_or_default().to_owned()
    };
    let files = tokio::task::spawn_blocking(move || {
        let player = read_player(&dir, desktop).map_err(message)?;
        build_review_copy(&course, revision, |src| media.get(src).cloned(), &player).map(|c| c.files).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(ReviewCopyFiles { name: format!("{}-review", file_stem(&title)), files })
}

/// A course as last saved, with the files that slide pictures show, for a
/// review document made in the desktop app.
pub struct SavedCourse {
    /// A name for the document, without an extension (`Safety-101-review`).
    pub name: String,
    pub course: scormcraft_core::schema::Course,
    pub media: Vec<(scormcraft_core::MediaSrc, Vec<u8>)>,
}

/// The course as last saved, and the files of it that `want` picks.
pub async fn saved_course(s: &AppState, tenant: &Id, course: &Id, want: impl Fn(&scormcraft_core::MediaSrc) -> bool) -> Result<SavedCourse, String> {
    let record = s.db.get_course(tenant, course).await.map_err(|e| e.to_string())?;
    let course = checked(record.course).await.map_err(message)?;
    let media = collect_media_where(s, tenant, &course, want).await.map_err(message)?.into_iter().collect();
    let title = {
        let language = course.metadata.language.as_str();
        course.metadata.title.resolve(language, language).unwrap_or_default().to_owned()
    };
    Ok(SavedCourse { name: format!("{}-review", file_stem(&title)), course, media })
}

/// What an import did.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportReport {
    pub reviewer: String,
    pub added: usize,
    /// Comments already imported from the same file (or an earlier one).
    pub already_there: usize,
    /// Comments on a slide the course no longer has, which were left out.
    pub missing_slide: usize,
    /// The revision the review copy was made from, and the course's now,
    /// when they differ.
    pub revision_differs: Option<(u64, u64)>,
}

impl ImportReport {
    /// One or two sentences for the person who imported.
    pub fn summary(&self) -> String {
        let comments = |k: usize| if k == 1 { "1 comment".to_owned() } else { format!("{k} comments") };
        let were = |k: usize| if k == 1 { "was" } else { "were" };
        let mut out = if self.added == 0 && self.already_there > 0 {
            format!("Nothing new: {} from {} {} already here.", comments(self.already_there), self.reviewer, were(self.already_there))
        } else {
            let mut o = format!("Imported {} from {}.", comments(self.added), self.reviewer);
            if self.already_there > 0 {
                o.push_str(&format!(" {} {} already here.", comments(self.already_there), were(self.already_there)));
            }
            o
        };
        if self.missing_slide > 0 {
            out.push_str(&format!(" {} {} on a slide this course no longer has, so not imported.", comments(self.missing_slide), were(self.missing_slide)));
        }
        if let Some((file, now)) = self.revision_differs {
            out.push_str(&format!(" Note: the review copy was made from version {file}, and the course is now at version {now}; some comments may point at things that moved."));
        }
        out
    }
}

/// Import a reviewer's comments file into `course`, as comments by the
/// reviewer's name. The file is untrusted: see `scormcraft_export::parse_review_file`.
///
/// Comments land in the existing review model: one withdrawn link per reviewer
/// name holds them, so they show in the Review pane as that reviewer's. Importing
/// a file again adds nothing.
pub async fn import_review_file(s: &AppState, tenant: &Id, course: &Id, actor: &User, bytes: &[u8]) -> Result<ImportReport, String> {
    let file = parse_review_file(bytes).map_err(|e| e.to_string())?;
    if &file.course_id != course {
        return Err("That review file is for a different course. Open the course it was made from and import it there.".into());
    }
    let record = s.db.get_course(tenant, course).await.map_err(|e| match e {
        StoreError::NotFound => "That course no longer exists.".to_owned(),
        e => e.to_string(),
    })?;
    // Slides are checked against the revision the reviewer saw, and today's.
    let seen = if file.revision == record.revision { None } else { s.db.get_revision(tenant, course, file.revision).await.ok() };
    let has_slide = |id: &Id| record.course.find_slide(id).is_some() || seen.as_ref().is_some_and(|c| c.find_slide(id).is_some());

    // A date from long before the course, or in the future, is not a real
    // one: refuse the file rather than let it pin comments to the top or
    // bottom of the list.
    let earliest = record.created_at - chrono::Duration::days(DATE_SLACK_DAYS);
    let latest = now() + chrono::Duration::days(DATE_SLACK_DAYS);
    for (i, c) in file.comments.iter().enumerate() {
        if c.created_at < earliest || c.created_at > latest {
            return Err(format!(
                "Comment {} is dated {}, which is not a time this course has existed. The file looks altered, so nothing was imported.",
                i + 1,
                c.created_at.format("%-d %B %Y")
            ));
        }
    }
    if file.exported_at < earliest || file.exported_at > latest {
        return Err("That review file's export date is not a time this course has existed. The file looks altered, so nothing was imported.".into());
    }

    let link = reviewer_link(s, tenant, course, actor, &file).await?;
    let mut known: HashSet<String> = s
        .db
        .comments(tenant, course)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|c| c.link_id.as_ref() == Some(&link.id))
        .map(|c| fingerprint(c.slide_id.as_ref(), c.x.zip(c.y), &c.body, c.created_at.timestamp_millis()))
        .collect();

    let mut report = ImportReport {
        reviewer: file.reviewer.clone(),
        added: 0,
        already_there: 0,
        missing_slide: 0,
        revision_differs: (file.revision != record.revision).then_some((file.revision, record.revision)),
    };
    for c in &file.comments {
        if c.slide_id.as_ref().is_some_and(|id| !has_slide(id)) {
            report.missing_slide += 1;
            continue;
        }
        let key = fingerprint(c.slide_id.as_ref(), c.pin, &c.text, c.created_at.timestamp_millis());
        if !known.insert(key) {
            report.already_there += 1;
            continue;
        }
        let new = NewComment {
            revision: file.revision,
            slide_id: c.slide_id.clone(),
            x: c.pin.map(|p| p.0),
            y: c.pin.map(|p| p.1),
            parent_id: None,
            body: c.text.clone(),
            created_at: Some(c.created_at),
        };
        s.db.add_comment(tenant, course, Author::Reviewer(&link), new).await.map_err(|e| e.to_string())?;
        report.added += 1;
    }
    Ok(report)
}

/// What makes an imported comment the same one: where, what and when.
fn fingerprint(slide: Option<&Id>, pin: Option<(f64, f64)>, body: &str, at_ms: i64) -> String {
    let pin = pin.map(|(x, y)| format!("{:.6},{:.6}", x, y)).unwrap_or_default();
    format!("{}|{pin}|{at_ms}|{}", slide.map(Id::as_str).unwrap_or(""), body.trim())
}

/// The withdrawn link that holds this reviewer's imported comments, made the
/// first time. Its token is random and thrown away, and it is withdrawn, so
/// it can never be used to open anything.
async fn reviewer_link(s: &AppState, tenant: &Id, course: &Id, actor: &User, file: &ReviewFile) -> Result<scormcraft_store::ReviewLink, String> {
    let links = s.db.review_links(tenant, course).await.map_err(|e| e.to_string())?;
    if let Some(l) = links.iter().find(|l| l.reviewer_email == IMPORTED_EMAIL && l.reviewer_name == file.reviewer) {
        return Ok(l.clone());
    }
    let imported = links.iter().filter(|l| l.reviewer_email == IMPORTED_EMAIL).count();
    if imported >= MAX_IMPORTED_REVIEWERS {
        return Err(format!(
            "Comments from {MAX_IMPORTED_REVIEWERS} different reviewers have already been imported into this course, which is the most it keeps."
        ));
    }
    let token = scormcraft_auth::new_session_token();
    let link = s
        .db
        .create_review_link(
            tenant,
            NewReviewLink {
                course,
                revision: file.revision,
                reviewer_name: &file.reviewer,
                reviewer_email: IMPORTED_EMAIL,
                created_by: &actor.id,
                token_hash: &scormcraft_auth::token_hash(&token),
                expires_at: now() + chrono::Duration::days(1),
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    s.db.revoke_review_link(tenant, course, &link.id).await.map_err(|e| e.to_string())
}
