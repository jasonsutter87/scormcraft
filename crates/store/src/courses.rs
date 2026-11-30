//! Course documents with full revision history.
//!
//! A course is stored as its validated JSON document plus a row per slide
//! in `course_slides`. Saves use optimistic concurrency: the caller names the
//! revision it edited, and the save fails with [`StoreError::Conflict`] if
//! someone else saved first.
//!
//! `course_revisions` keeps every document ever saved, in the format of the
//! build that saved it, and [`CourseStore::get_revision`] decodes them with
//! today's types. A format change must therefore either keep old documents
//! decodable or rewrite every stored revision in a migration.
//!
//! `list_courses` sorts by timestamp text, which is why every writer uses
//! `rows::db_time`.

use async_trait::async_trait;
use scormcraft_core::schema::{Course, SlideKind};
use scormcraft_core::{now, Id, Timestamp, Validate};
use serde::{Deserialize, Serialize};

use crate::rows::{db_time, parse_id, parse_time};
use crate::{Database, Result, StoreError};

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

#[async_trait]
impl CourseStore for Database {
    async fn create_course(&self, tenant: &Id, course: Course, actor: Option<&Id>) -> Result<CourseRecord> {
        course.check()?;
        let doc = to_json(&course)?;
        let at = now();
        let conn = self.conn().await;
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
        write_slide_index(&tx, tenant, &course).await?;
        tx.commit().await?;
        Ok(CourseRecord { id: course.id.clone(), tenant_id: tenant.clone(), revision: 1, course, created_at: at, updated_at: at })
    }

    async fn get_course(&self, tenant: &Id, id: &Id) -> Result<CourseRecord> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT revision, document, created_at, updated_at FROM courses
                 WHERE id = ?1 AND tenant_id = ?2 AND deleted_at IS NULL",
                [id.as_str(), tenant.as_str()],
            )
            .await?;
        let row = rows.next().await?.ok_or(StoreError::NotFound)?;
        Ok(CourseRecord {
            id: id.clone(),
            tenant_id: tenant.clone(),
            revision: row.get(0)?,
            course: from_json(&row.get::<String>(1)?)?,
            created_at: parse_time(row.get(2)?)?,
            updated_at: parse_time(row.get(3)?)?,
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
        course.check()?;
        let doc = to_json(&course)?;
        let at = now();
        let conn = self.conn().await;
        let tx = conn.transaction().await?;
        let current = current_revision(&tx, tenant, id).await?;
        if current != expected_revision {
            return Err(StoreError::Conflict { expected: expected_revision, current });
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
        write_slide_index(&tx, tenant, &course).await?;
        let mut rows =
            tx.query("SELECT created_at FROM courses WHERE tenant_id = ?1 AND id = ?2", [tenant.as_str(), id.as_str()]).await?;
        let created_at = match rows.next().await? {
            Some(r) => parse_time(r.get(0)?)?,
            None => return Err(StoreError::NotFound),
        };
        drop(rows);
        tx.commit().await?;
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
        let conn = self.conn().await;
        current_revision(&conn, tenant, id).await?;
        let mut rows = conn
            .query(
                "SELECT document FROM course_revisions WHERE tenant_id = ?1 AND course_id = ?2 AND revision = ?3",
                libsql::params![tenant.as_str(), id.as_str(), revision],
            )
            .await?;
        let row = rows.next().await?.ok_or(StoreError::NotFound)?;
        from_json(&row.get::<String>(0)?)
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
