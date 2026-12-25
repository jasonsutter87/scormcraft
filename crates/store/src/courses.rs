//! Course documents with full revision history.
//!
//! A course is stored as its validated JSON document plus a row per slide
//! in `course_slides`. Saves use optimistic concurrency: the caller names the
//! revision it edited, and the save fails with [`StoreError::Conflict`] if
//! someone else saved first.
//!
//! `course_revisions` keeps the documents saved, in the format of the build
//! that saved them, and [`CourseStore::get_revision`] decodes them with
//! today's types. A format change must therefore either keep old documents
//! decodable or rewrite every stored revision in a migration. Old revisions
//! are pruned by a [`RetentionPolicy`](crate::RetentionPolicy): the newest
//! 100 saves of a course, one a day for 90 days, and any labelled one or
//! one a review points at are kept.
//!
//! `list_courses` sorts by timestamp text, which is why every writer uses
//! `rows::db_time`.

use async_trait::async_trait;
use scormcraft_core::schema::{Course, SlideKind};
use scormcraft_core::{now, Id, Timestamp, Validate};
use serde::{Deserialize, Serialize};

use crate::retention::RevisionMeta;
use crate::rows::{db_time, parse_id, parse_time};
use crate::usage::{add_doc_bytes, used};
use crate::{Database, Result, StoreError};

/// A course's revisions are pruned when its revision number is a multiple of
/// this: reading their dates reads every stored document, so it is not done
/// on each save.
const PRUNE_EVERY: u64 = 25;

/// A document above this size is parsed on a blocking thread, outside the
/// database lock, so a large course doesn't stall the server's other work.
const PARSE_OFF_THREAD: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseRecord {
    pub id: Id,
    pub tenant_id: Id,
    /// Starts at 1 and increases by one per save.
    pub revision: u64,
    pub course: Course,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseSummary {
    pub id: Id,
    pub title: String,
    pub revision: u64,
    pub slide_count: u64,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevisionInfo {
    pub revision: u64,
    pub saved_by: Option<Id>,
    pub saved_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideIndexEntry {
    pub slide_id: Id,
    pub scene_id: Id,
    pub position: u32,
    pub name: String,
    pub kind: String,
}

/// All operations are scoped to a tenant; another tenant's course is
/// indistinguishable from a missing one. Course ids are unique within a
/// tenant, so two tenants may each have a course with the same id.
#[async_trait]
pub trait CourseStore: Send + Sync {
    async fn create_course(&self, tenant: &Id, course: Course, actor: Option<&Id>) -> Result<CourseRecord>;
    async fn get_course(&self, tenant: &Id, id: &Id) -> Result<CourseRecord>;
    async fn list_courses(&self, tenant: &Id) -> Result<Vec<CourseSummary>>;
    /// Save a new revision. `expected_revision` is the revision the edit was
    /// based on.
    async fn update_course(
        &self,
        tenant: &Id,
        id: &Id,
        expected_revision: u64,
        course: Course,
        actor: Option<&Id>,
    ) -> Result<CourseRecord>;
    /// Soft delete; the history is kept.
    async fn delete_course(&self, tenant: &Id, id: &Id) -> Result<()>;
    async fn list_revisions(&self, tenant: &Id, id: &Id) -> Result<Vec<RevisionInfo>>;
    async fn get_revision(&self, tenant: &Id, id: &Id, revision: u64) -> Result<Course>;
    async fn slide_index(&self, tenant: &Id, id: &Id) -> Result<Vec<SlideIndexEntry>>;
}

fn title_of(c: &Course) -> String {
    let lang = c.metadata.language.as_str();
    c.metadata.title.resolve(lang, "en").unwrap_or("Untitled").to_owned()
}

/// The slide's `type` tag as serde writes it, for `course_slides.kind`.
fn kind_name(k: &SlideKind) -> &'static str {
    match k {
        SlideKind::Content => "content",
        SlideKind::Quiz { .. } => "quiz",
        SlideKind::QuizPool { .. } => "quiz-pool",
        SlideKind::Results { .. } => "results",
    }
}

fn to_json(c: &Course) -> Result<String> {
    serde_json::to_string(c).map_err(|e| StoreError::Corrupt(e.to_string()))
}

fn from_json(s: &str) -> Result<Course> {
    serde_json::from_str(s).map_err(|e| StoreError::Corrupt(e.to_string()))
}

/// Parse a stored document. The caller has already let go of the database.
async fn parse(doc: String) -> Result<Course> {
    if doc.len() < PARSE_OFF_THREAD {
        return from_json(&doc);
    }
    crate::cpu(move || from_json(&doc)).await.map_err(|e| StoreError::Corrupt(e.to_string()))?
}

/// `StorageFull` when `extra` more bytes of documents don't fit the quota.
async fn check_room(conn: &libsql::Connection, quota: u64, tenant: &Id, extra: u64) -> Result<()> {
    if quota > 0 && used(conn, tenant).await?.saturating_add(extra) > quota {
        return Err(StoreError::StorageFull { quota });
    }
    Ok(())
}

async fn write_slide_index(tx: &libsql::Connection, tenant: &Id, course: &Course) -> Result<()> {
    tx.execute(
        "DELETE FROM course_slides WHERE tenant_id = ?1 AND course_id = ?2",
        [tenant.as_str(), course.id.as_str()],
    )
    .await?;
    let mut position = 0i64;
    for scene in &course.scenes {
        for slide in &scene.slides {
            tx.execute(
                "INSERT INTO course_slides (tenant_id, course_id, slide_id, scene_id, position, name, kind)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                libsql::params![
                    tenant.as_str(),
                    course.id.as_str(),
                    slide.id().as_str(),
                    scene.id.as_str(),
                    position,
                    slide.base.name.as_str(),
                    kind_name(&slide.kind)
                ],
            )
            .await?;
            position += 1;
        }
    }
    Ok(())
}

/// Latest revision of a live course owned by `tenant`.
async fn current_revision(conn: &libsql::Connection, tenant: &Id, id: &Id) -> Result<u64> {
    let mut rows = conn
        .query(
            "SELECT revision FROM courses WHERE id = ?1 AND tenant_id = ?2 AND deleted_at IS NULL",
            [id.as_str(), tenant.as_str()],
        )
        .await?;
    let row = rows.next().await?.ok_or(StoreError::NotFound)?;
    Ok(row.get::<u64>(0)?)
}

/// Validate a course off the async runtime: the check is linear in the
/// course, but a course can be megabytes, and a worker thread is not for that.
async fn checked(course: Course) -> Result<Course> {
    let done = crate::cpu(move || course.check().map(|()| course)).await;
    Ok(done.map_err(|e| std::io::Error::other(e.to_string()))??)
}

#[async_trait]
impl CourseStore for Database {
    async fn create_course(&self, tenant: &Id, course: Course, actor: Option<&Id>) -> Result<CourseRecord> {
        let course = checked(course).await?;
        let doc = to_json(&course)?;
        let at = now();
        let conn = self.conn().await;
        check_room(&conn, self.storage_quota(), tenant, doc.len() as u64).await?;
        let tx = conn.transaction().await?;
        // Ids are unique per tenant (migration 5), so this only ever reports
        // a course the caller's own tenant has, deleted or not.
        let mut exists =
            tx.query("SELECT 1 FROM courses WHERE tenant_id = ?1 AND id = ?2", [tenant.as_str(), course.id.as_str()]).await?;
        if exists.next().await?.is_some() {
            return Err(StoreError::AlreadyExists);
        }
        drop(exists);
        tx.execute(
            "INSERT INTO courses (id, tenant_id, title, revision, document, created_at, updated_at)
             VALUES (?1, ?2, ?3, 1, ?4, ?5, ?5)",
            libsql::params![course.id.as_str(), tenant.as_str(), title_of(&course), doc.as_str(), db_time(at)],
        )
        .await?;
        tx.execute(
            "INSERT INTO course_revisions (tenant_id, course_id, revision, document, saved_by, saved_at)
             VALUES (?1, ?2, 1, ?3, ?4, ?5)",
            libsql::params![tenant.as_str(), course.id.as_str(), doc.as_str(), actor.map(|a| a.to_string()), db_time(at)],
        )
        .await?;
        add_doc_bytes(&tx, tenant, doc.len() as i64).await?;
        write_slide_index(&tx, tenant, &course).await?;
        tx.commit().await?;
        Ok(CourseRecord { id: course.id.clone(), tenant_id: tenant.clone(), revision: 1, course, created_at: at, updated_at: at })
    }

    async fn get_course(&self, tenant: &Id, id: &Id) -> Result<CourseRecord> {
        // Read under the lock, parse after it is let go.
        let (revision, doc, created_at, updated_at) = {
            let conn = self.conn().await;
            let mut rows = conn
                .query(
                    "SELECT revision, document, created_at, updated_at FROM courses
                     WHERE id = ?1 AND tenant_id = ?2 AND deleted_at IS NULL",
                    [id.as_str(), tenant.as_str()],
                )
                .await?;
            let row = rows.next().await?.ok_or(StoreError::NotFound)?;
            (row.get::<u64>(0)?, row.get::<String>(1)?, row.get::<String>(2)?, row.get::<String>(3)?)
        };
        Ok(CourseRecord {
            id: id.clone(),
            tenant_id: tenant.clone(),
            revision,
            course: parse(doc).await?,
            created_at: parse_time(created_at)?,
            updated_at: parse_time(updated_at)?,
        })
    }

    async fn list_courses(&self, tenant: &Id) -> Result<Vec<CourseSummary>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT c.id, c.title, c.revision, c.updated_at,
                        (SELECT COUNT(*) FROM course_slides s WHERE s.tenant_id = c.tenant_id AND s.course_id = c.id)
                 FROM courses c WHERE c.tenant_id = ?1 AND c.deleted_at IS NULL
                 ORDER BY c.updated_at DESC",
                [tenant.as_str()],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(CourseSummary {
                id: parse_id(row.get(0)?)?,
                title: row.get(1)?,
                revision: row.get(2)?,
                updated_at: parse_time(row.get(3)?)?,
                slide_count: row.get(4)?,
            });
        }
        Ok(out)
    }

    async fn update_course(
        &self,
        tenant: &Id,
        id: &Id,
        expected_revision: u64,
        course: Course,
        actor: Option<&Id>,
    ) -> Result<CourseRecord> {
        if &course.id != id {
            let mut v = scormcraft_core::Validator::default();
            v.error("id", "does not match the course being updated");
            v.finish()?;
        }
        let course = checked(course).await?;
        let doc = to_json(&course)?;
        let at = now();
        let quota = self.storage_quota();
        let mut pruned = false;
        let (next, created_at) = loop {
            let conn = self.conn().await;
            let tx = conn.transaction().await?;
            let current = current_revision(&tx, tenant, id).await?;
            if current != expected_revision {
                return Err(StoreError::Conflict { expected: expected_revision, current });
            }
            if let Err(full) = check_room(&tx, quota, tenant, doc.len() as u64).await {
                drop(tx);
                drop(conn);
                // Full: old revisions beyond the retention policy may free room.
                if !pruned && self.prune_revisions(tenant, id).await? > 0 {
                    pruned = true;
                    continue;
                }
                return Err(full);
            }
            let next = current + 1;
            tx.execute(
                "UPDATE courses SET title = ?1, revision = ?2, document = ?3, updated_at = ?4
                 WHERE tenant_id = ?5 AND id = ?6",
                libsql::params![title_of(&course), next, doc.as_str(), db_time(at), tenant.as_str(), id.as_str()],
            )
            .await?;
            tx.execute(
                "INSERT INTO course_revisions (tenant_id, course_id, revision, document, saved_by, saved_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                libsql::params![tenant.as_str(), id.as_str(), next, doc.as_str(), actor.map(|a| a.to_string()), db_time(at)],
            )
            .await?;
            add_doc_bytes(&tx, tenant, doc.len() as i64).await?;
            write_slide_index(&tx, tenant, &course).await?;
            let mut rows =
                tx.query("SELECT created_at FROM courses WHERE tenant_id = ?1 AND id = ?2", [tenant.as_str(), id.as_str()]).await?;
            let created_at = match rows.next().await? {
                Some(r) => parse_time(r.get(0)?)?,
                None => return Err(StoreError::NotFound),
            };
            drop(rows);
            tx.commit().await?;
            break (next, created_at);
        };
        if next % PRUNE_EVERY == 0 {
            // Housekeeping: a failure must not fail the save.
            if let Err(e) = self.prune_revisions(tenant, id).await {
                eprintln!("could not prune old revisions: {e}");
            }
        }
        Ok(CourseRecord { id: id.clone(), tenant_id: tenant.clone(), revision: next, course, created_at, updated_at: at })
    }

    async fn delete_course(&self, tenant: &Id, id: &Id) -> Result<()> {
        let conn = self.conn().await;
        let n = conn
            .execute(
                "UPDATE courses SET deleted_at = ?1 WHERE id = ?2 AND tenant_id = ?3 AND deleted_at IS NULL",
                libsql::params![db_time(now()), id.as_str(), tenant.as_str()],
            )
            .await?;
        if n == 0 { Err(StoreError::NotFound) } else { Ok(()) }
    }

    async fn list_revisions(&self, tenant: &Id, id: &Id) -> Result<Vec<RevisionInfo>> {
        let conn = self.conn().await;
        current_revision(&conn, tenant, id).await?;
        let mut rows = conn
            .query(
                "SELECT revision, saved_by, saved_at FROM course_revisions
                 WHERE tenant_id = ?1 AND course_id = ?2 ORDER BY revision DESC",
                [tenant.as_str(), id.as_str()],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(RevisionInfo {
                revision: row.get(0)?,
                saved_by: row.get::<Option<String>>(1)?.map(parse_id).transpose()?,
                saved_at: parse_time(row.get(2)?)?,
            });
        }
        Ok(out)
    }

    async fn get_revision(&self, tenant: &Id, id: &Id, revision: u64) -> Result<Course> {
        let doc = {
            let conn = self.conn().await;
            current_revision(&conn, tenant, id).await?;
            let mut rows = conn
                .query(
                    "SELECT document FROM course_revisions WHERE tenant_id = ?1 AND course_id = ?2 AND revision = ?3",
                    libsql::params![tenant.as_str(), id.as_str(), revision],
                )
                .await?;
            rows.next().await?.ok_or(StoreError::NotFound)?.get::<String>(0)?
        };
        parse(doc).await
    }

    async fn slide_index(&self, tenant: &Id, id: &Id) -> Result<Vec<SlideIndexEntry>> {
        let conn = self.conn().await;
        current_revision(&conn, tenant, id).await?;
        let mut rows = conn
            .query(
                "SELECT slide_id, scene_id, position, name, kind FROM course_slides
                 WHERE tenant_id = ?1 AND course_id = ?2 ORDER BY position",
                [tenant.as_str(), id.as_str()],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(SlideIndexEntry {
                slide_id: parse_id(row.get(0)?)?,
                scene_id: parse_id(row.get(1)?)?,
                position: row.get(2)?,
                name: row.get(3)?,
                kind: row.get(4)?,
            });
        }
        Ok(out)
    }
}

impl Database {
    /// The revision the course is at, without reading it; `None` if there is no such course.
    pub async fn course_revision(&self, tenant: &Id, id: &Id) -> Result<Option<u64>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query("SELECT revision FROM courses WHERE id = ?1 AND tenant_id = ?2 AND deleted_at IS NULL", [id.as_str(), tenant.as_str()])
            .await?;
        Ok(rows.next().await?.map(|r| r.get(0)).transpose()?)
    }

    /// Remove the revisions of one course that the retention policy no longer
    /// keeps; how many were removed. The current revision, the published one, labelled ones and
    /// ones a live review link (not revoked or expired) or an unresolved comment points at stay.
    pub async fn prune_revisions(&self, tenant: &Id, course: &Id) -> Result<usize> {
        let policy = self.retention();
        if !policy.prunes() {
            return Ok(0);
        }
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT revision, saved_at,
                        label IS NOT NULL
                        OR revision IN (SELECT revision FROM review_links WHERE tenant_id = ?1 AND course_id = ?2
                                        AND revoked_at IS NULL AND datetime(expires_at) > datetime(?3))
                        OR revision IN (SELECT revision FROM course_publications WHERE tenant_id = ?1 AND course_id = ?2)
                        OR revision IN (SELECT revision FROM review_comments WHERE tenant_id = ?1 AND course_id = ?2 AND resolved_at IS NULL)
                 FROM course_revisions WHERE tenant_id = ?1 AND course_id = ?2",
                [tenant.as_str(), course.as_str(), db_time(now()).as_str()],
            )
            .await?;
        let mut metas = Vec::new();
        while let Some(row) = rows.next().await? {
            metas.push(RevisionMeta { revision: row.get(0)?, saved_at: parse_time(row.get(1)?)?, protected: row.get::<i64>(2)? != 0 });
        }
        drop(rows);
        let gone = policy.prunable(&metas, now());
        if gone.is_empty() {
            return Ok(0);
        }
        let tx = conn.transaction().await?;
        let mut freed = 0i64;
        for revision in &gone {
            let mut rows = tx
                .query(
                    "SELECT length(CAST(document AS BLOB)) FROM course_revisions WHERE tenant_id = ?1 AND course_id = ?2 AND revision = ?3",
                    libsql::params![tenant.as_str(), course.as_str(), *revision],
                )
                .await?;
            freed += rows.next().await?.map(|r| r.get::<i64>(0)).transpose()?.unwrap_or(0);
            drop(rows);
            tx.execute(
                "DELETE FROM course_revisions WHERE tenant_id = ?1 AND course_id = ?2 AND revision = ?3",
                libsql::params![tenant.as_str(), course.as_str(), *revision],
            )
            .await?;
        }
        add_doc_bytes(&tx, tenant, -freed).await?;
        tx.commit().await?;
        Ok(gone.len())
    }

    /// [`prune_revisions`](Self::prune_revisions) for every course that has
    /// more revisions than the policy keeps outright. For a start-up and
    /// periodic sweep; returns how many revisions were removed.
    pub async fn prune_all_revisions(&self) -> Result<usize> {
        let policy = self.retention();
        if !policy.prunes() {
            return Ok(0);
        }
        let courses = {
            let conn = self.conn().await;
            let mut rows = conn
                .query(
                    "SELECT tenant_id, course_id FROM course_revisions GROUP BY tenant_id, course_id HAVING COUNT(*) > ?1",
                    [policy.keep_last as i64],
                )
                .await?;
            let mut out = Vec::new();
            while let Some(row) = rows.next().await? {
                out.push((parse_id(row.get(0)?)?, parse_id(row.get(1)?)?));
            }
            out
        };
        let mut removed = 0;
        for (tenant, course) in courses {
            removed += self.prune_revisions(&tenant, &course).await?;
        }
        Ok(removed)
    }

    /// Give a revision a label (or take it off with `None`). A labelled
    /// revision is never pruned.
    pub async fn label_revision(&self, tenant: &Id, course: &Id, revision: u64, label: Option<&str>) -> Result<()> {
        let conn = self.conn().await;
        let n = conn
            .execute(
                "UPDATE course_revisions SET label = ?1 WHERE tenant_id = ?2 AND course_id = ?3 AND revision = ?4",
                libsql::params![label.map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()), tenant.as_str(), course.as_str(), revision],
            )
            .await?;
        if n == 0 { Err(StoreError::NotFound) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample(n: u32) -> Course {
        let id = |k: u32| format!("{k:08x}-0000-4000-8000-000000000000");
        serde_json::from_value(json!({
            "id": id(1),
            "metadata": { "title": { "en": format!("Safety {n}") } },
            "scenes": [{ "id": id(2), "name": "Intro", "slides": [{ "id": id(3), "name": "Welcome", "type": "content" }] }]
        }))
        .unwrap()
    }

    async fn backdate(db: &Database, tenant: &Id, course: &Id, revision: u64, at: Timestamp) {
        db.conn()
            .await
            .execute(
                "UPDATE course_revisions SET saved_at = ?1 WHERE tenant_id = ?2 AND course_id = ?3 AND revision = ?4",
                libsql::params![db_time(at), tenant.as_str(), course.as_str(), revision],
            )
            .await
            .unwrap();
    }

    /// 130 saves; the old ones are given dates; the default policy (the last
    /// 100, one a day for 90 days, and anything labelled or shared for review)
    /// keeps exactly the right ones.
    #[tokio::test]
    async fn pruning_keeps_the_last_100_one_a_day_and_named_or_shared_revisions() {
        use crate::{ReviewStore, TenantStore, UserStore};
        let db = Database::in_memory().await.unwrap();
        let tenant = db.create_tenant("Acme", "acme").await.unwrap().id;
        let user = db.create_user("ada@example.com", "Ada", "x").await.unwrap();
        let first = db.create_course(&tenant, sample(0), None).await.unwrap();
        let course = first.id.clone();
        // Saves prune on their own every so often; hold that off while setting up.
        db.set_retention(crate::RetentionPolicy { keep_last: 0, daily_days: 90 });
        for n in 1..130u32 {
            db.update_course(&tenant, &course, u64::from(n), sample(n), None).await.unwrap();
        }
        assert_eq!(db.list_revisions(&tenant, &course).await.unwrap().len(), 130);

        let midnight = |days_ago: i64| {
            let d = (now() - chrono::Duration::days(days_ago)).date_naive().and_hms_opt(0, 0, 0).unwrap();
            Timestamp::from_naive_utc_and_offset(d, chrono::Utc)
        };
        // 1-10: long ago (a label on 3, a review link on 5).
        for r in 1..=10 {
            backdate(&db, &tenant, &course, r, midnight(200) + chrono::Duration::hours(r as i64)).await;
        }
        db.label_revision(&tenant, &course, 3, Some("Approved by legal")).await.unwrap();
        db.create_review_link(
            &tenant,
            crate::NewReviewLink {
                course: &course,
                revision: 5,
                reviewer_name: "Grace",
                reviewer_email: "grace@example.com",
                created_by: &user.id,
                token_hash: "t",
                expires_at: now() + chrono::Duration::days(7),
            },
        )
        .await
        .unwrap();
        // 11-20: 40 days ago, two saves a day.
        for r in 11..=20u64 {
            backdate(&db, &tenant, &course, r, midnight(40 - ((r as i64 - 11) / 2)) + chrono::Duration::hours(1 + (r as i64 % 2))).await;
        }
        // 21-30: just past the 90 days.
        for r in 21..=30 {
            backdate(&db, &tenant, &course, r, midnight(95) + chrono::Duration::hours(r as i64 - 20)).await;
        }

        db.set_retention(crate::RetentionPolicy::default());
        let removed = db.prune_revisions(&tenant, &course).await.unwrap();
        let kept: Vec<u64> = db.list_revisions(&tenant, &course).await.unwrap().iter().rev().map(|r| r.revision).collect();
        let mut expected: Vec<u64> = vec![3, 5, 12, 14, 16, 18, 20];
        expected.extend(31..=130);
        assert_eq!(kept, expected);
        assert_eq!(removed, 130 - expected.len());
        // The total the quota reads matches what is left.
        let mut rows = db
            .conn()
            .await
            .query("SELECT SUM(length(CAST(document AS BLOB))) FROM course_revisions WHERE tenant_id = ?1", [tenant.as_str()])
            .await
            .unwrap();
        let actual = rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap() as u64;
        drop(rows);
        assert_eq!(db.storage_used(&tenant).await.unwrap(), actual);
        // Pruning again finds nothing more, and the course still reads.
        assert_eq!(db.prune_revisions(&tenant, &course).await.unwrap(), 0);
        assert_eq!(db.get_course(&tenant, &course).await.unwrap().revision, 130);
        assert!(db.get_revision(&tenant, &course, 3).await.is_ok(), "a named revision can still be restored");
    }

    #[tokio::test]
    async fn only_live_review_links_pin_revisions() {
        use crate::{ReviewStore, TenantStore, UserStore};
        let db = Database::in_memory().await.unwrap();
        let tenant = db.create_tenant("Acme", "acme").await.unwrap().id;
        let user = db.create_user("ada@example.com", "Ada", "x").await.unwrap();
        let course = db.create_course(&tenant, sample(0), None).await.unwrap().id;
        db.set_retention(crate::RetentionPolicy { keep_last: 0, daily_days: 90 });
        for n in 1..5u32 {
            db.update_course(&tenant, &course, u64::from(n), sample(n), None).await.unwrap();
        }
        let link = |revision: u64, hash: &'static str, expires_at: Timestamp| (revision, hash, expires_at);
        let mut ids = Vec::new();
        for (revision, hash, expires_at) in [
            link(1, "a", now() + chrono::Duration::days(7)),
            link(2, "b", now() + chrono::Duration::days(7)),
            link(3, "c", now() - chrono::Duration::days(1)),
        ] {
            let l = db
                .create_review_link(&tenant, crate::NewReviewLink { course: &course, revision, reviewer_name: "G", reviewer_email: "g@example.com", created_by: &user.id, token_hash: hash, expires_at })
                .await
                .unwrap();
            ids.push(l.id);
        }
        db.revoke_review_link(&tenant, &course, &ids[1]).await.unwrap();
        db.set_retention(crate::RetentionPolicy { keep_last: 1, daily_days: 0 });
        db.prune_revisions(&tenant, &course).await.unwrap();
        let kept: Vec<u64> = db.list_revisions(&tenant, &course).await.unwrap().iter().rev().map(|r| r.revision).collect();
        // 1: live link. 2: revoked. 3: expired. 5: newest.
        assert_eq!(kept, vec![1, 5]);
    }

    #[tokio::test]
    async fn pruning_off_keeps_everything() {
        use crate::TenantStore;
        let db = Database::in_memory().await.unwrap();
        db.set_retention(crate::RetentionPolicy { keep_last: 0, daily_days: 90 });
        let tenant = db.create_tenant("Acme", "acme").await.unwrap().id;
        let first = db.create_course(&tenant, sample(0), None).await.unwrap();
        for n in 1..30u32 {
            db.update_course(&tenant, &first.id, u64::from(n), sample(n), None).await.unwrap();
        }
        assert_eq!(db.prune_all_revisions().await.unwrap(), 0);
        assert_eq!(db.list_revisions(&tenant, &first.id).await.unwrap().len(), 30);
    }

    #[test]
    fn kind_name_matches_the_serde_tag() {
        let id = "00000001-0000-4000-8000-000000000000";
        let question = json!({ "id": id, "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true });
        for raw in [
            json!({ "type": "content" }),
            json!({ "type": "quiz", "question": question }),
            json!({ "type": "quiz-pool", "poolId": id }),
            json!({ "type": "results" }),
        ] {
            let kind: SlideKind = serde_json::from_value(raw.clone()).unwrap();
            assert_eq!(kind_name(&kind), raw["type"]);
        }
    }
}
