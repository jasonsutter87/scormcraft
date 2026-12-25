//! Courses shared by link: a page on this server where anyone who has the
//! address can take the course, or that another site shows in a frame.
//!
//! A course has one address at most, and it shows one saved revision until
//! another is published at it. The token in the address is kept as it is, not
//! hashed like a review link's: its author has to be able to copy the address
//! again, and all it gives is a course that was made public.

use async_trait::async_trait;
use scormcraft_core::{now, Id, Timestamp};

use crate::rows::{db_time, parse_id, parse_time};
use crate::{Database, Result, StoreError};

#[derive(Debug, Clone, PartialEq)]
pub struct Publication {
    pub tenant_id: Id,
    pub course_id: Id,
    /// The revision learners see, whatever is saved after it.
    pub revision: u64,
    pub token: String,
    pub published_by: Id,
    pub published_at: Timestamp,
}

/// The version of a course to show learners.
#[derive(Debug, Clone, Copy)]
pub struct NewVersion<'a> {
    pub revision: u64,
    /// Every `media/<file>` path it uses.
    pub media: &'a [String],
    /// Whether it scores anything.
    pub scored: bool,
}

/// A published course, to pick from a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedCourse {
    pub course_id: Id,
    pub title: String,
    /// Whether it scores anything, if that is known.
    pub scored: Option<bool>,
}

/// Scoped to a tenant like [`crate::CourseStore`], but for
/// [`PublicationStore::published_at`], whose token is the credential.
#[async_trait]
pub trait PublicationStore: Send + Sync {
    /// Publish a version of a live course. A course already published keeps
    /// its address; one that isn't gets `token`.
    async fn publish(&self, tenant: &Id, course: &Id, version: &NewVersion<'_>, token: &str, by: &Id) -> Result<Publication>;
    /// The tenant's published courses by title, up to `most`.
    async fn published_courses(&self, tenant: &Id, most: u32) -> Result<Vec<PublishedCourse>>;
    /// Where the course is published, if it is.
    async fn publication(&self, tenant: &Id, course: &Id) -> Result<Option<Publication>>;
    /// Whether the version published of a course uses a file.
    async fn publication_uses(&self, tenant: &Id, course: &Id, path: &str) -> Result<bool>;
    /// A published course of the tenant that shows a file, if any does.
    async fn publication_using(&self, tenant: &Id, path: &str) -> Result<Option<Publication>>;
    /// Take the course down. Its address never works again.
    async fn unpublish(&self, tenant: &Id, course: &Id) -> Result<()>;
    /// What is published at an address, on a course that still exists.
    async fn published_at(&self, token: &str) -> Result<Publication>;
}

const SELECT: &str = "SELECT p.tenant_id, p.course_id, p.revision, p.token, p.published_by, p.published_at FROM course_publications p
    JOIN courses c ON c.tenant_id = p.tenant_id AND c.id = p.course_id AND c.deleted_at IS NULL";

fn from_row(row: &libsql::Row) -> Result<Publication> {
    Ok(Publication {
        tenant_id: parse_id(row.get(0)?)?,
        course_id: parse_id(row.get(1)?)?,
        revision: row.get(2)?,
        token: row.get(3)?,
        published_by: parse_id(row.get(4)?)?,
        published_at: parse_time(row.get(5)?)?,
    })
}

#[async_trait]
impl PublicationStore for Database {
    async fn publish(&self, tenant: &Id, course: &Id, version: &NewVersion<'_>, token: &str, by: &Id) -> Result<Publication> {
        let NewVersion { revision, media, scored } = *version;
        let conn = self.conn().await;
        let tx = conn.transaction().await?;
        // The revision has to be there, and the course not deleted.
        let n = tx
            .execute(
                "INSERT INTO course_publications (tenant_id, course_id, revision, token, published_by, published_at, scored)
                 SELECT r.tenant_id, r.course_id, r.revision, ?4, ?5, ?6, ?7 FROM course_revisions r
                 JOIN courses c ON c.tenant_id = r.tenant_id AND c.id = r.course_id AND c.deleted_at IS NULL
                 WHERE r.tenant_id = ?1 AND r.course_id = ?2 AND r.revision = ?3
                 ON CONFLICT (tenant_id, course_id) DO UPDATE SET
                    revision = excluded.revision, published_by = excluded.published_by, published_at = excluded.published_at,
                    scored = excluded.scored",
                libsql::params![tenant.as_str(), course.as_str(), revision, token, by.as_str(), db_time(now()), i64::from(scored)],
            )
            .await?;
        if n == 0 {
            return Err(StoreError::NotFound);
        }
        tx.execute("DELETE FROM publication_media WHERE tenant_id = ?1 AND course_id = ?2", [tenant.as_str(), course.as_str()]).await?;
        for path in media {
            tx.execute(
                "INSERT OR IGNORE INTO publication_media (tenant_id, course_id, path) VALUES (?1, ?2, ?3)",
                [tenant.as_str(), course.as_str(), path.as_str()],
            )
            .await?;
        }
        tx.commit().await?;
        drop(conn);
        self.publication(tenant, course).await?.ok_or(StoreError::NotFound)
    }

    async fn published_courses(&self, tenant: &Id, most: u32) -> Result<Vec<PublishedCourse>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT p.course_id, c.title, p.scored FROM course_publications p
                 JOIN courses c ON c.tenant_id = p.tenant_id AND c.id = p.course_id AND c.deleted_at IS NULL
                 WHERE p.tenant_id = ?1 ORDER BY c.title COLLATE NOCASE, c.id LIMIT ?2",
                libsql::params![tenant.as_str(), most],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(PublishedCourse { course_id: parse_id(row.get(0)?)?, title: row.get(1)?, scored: row.get::<Option<i64>>(2)?.map(|n| n != 0) });
        }
        Ok(out)
    }

    async fn publication(&self, tenant: &Id, course: &Id) -> Result<Option<Publication>> {
        let conn = self.conn().await;
        let mut rows = conn.query(&format!("{SELECT} WHERE p.tenant_id = ?1 AND p.course_id = ?2"), [tenant.as_str(), course.as_str()]).await?;
        rows.next().await?.as_ref().map(from_row).transpose()
    }

    async fn publication_uses(&self, tenant: &Id, course: &Id, path: &str) -> Result<bool> {
        let conn = self.conn().await;
        let mut rows = conn
            .query("SELECT 1 FROM publication_media WHERE tenant_id = ?1 AND path = ?2 AND course_id = ?3", [tenant.as_str(), path, course.as_str()])
            .await?;
        Ok(rows.next().await?.is_some())
    }

    async fn publication_using(&self, tenant: &Id, path: &str) -> Result<Option<Publication>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                &format!("{SELECT} JOIN publication_media m ON m.tenant_id = p.tenant_id AND m.course_id = p.course_id WHERE p.tenant_id = ?1 AND m.path = ?2 LIMIT 1"),
                [tenant.as_str(), path],
            )
            .await?;
        rows.next().await?.as_ref().map(from_row).transpose()
    }

    async fn unpublish(&self, tenant: &Id, course: &Id) -> Result<()> {
        let conn = self.conn().await;
        let n = conn.execute("DELETE FROM course_publications WHERE tenant_id = ?1 AND course_id = ?2", [tenant.as_str(), course.as_str()]).await?;
        if n == 0 { Err(StoreError::NotFound) } else { Ok(()) }
    }

    async fn published_at(&self, token: &str) -> Result<Publication> {
        let conn = self.conn().await;
        let mut rows = conn.query(&format!("{SELECT} WHERE p.token = ?1"), [token]).await?;
        from_row(&rows.next().await?.ok_or(StoreError::NotFound)?)
    }
}

#[cfg(test)]
mod tests {
    use scormcraft_core::schema::Course;

    use super::*;
    use crate::{CourseStore, RetentionPolicy, TenantStore, UserStore};

    #[tokio::test]
    async fn a_published_revision_and_its_files_stay() {
        let db = Database::in_memory().await.unwrap();
        let user = db.create_user("ada@example.com", "Ada", "x").await.unwrap();
        let tenant = db.create_tenant("Acme", "acme").await.unwrap().id;
        let course: Course = serde_json::from_value(serde_json::json!({
            "id": "00000000-0000-4000-8000-000000000001",
            "metadata": { "title": { "en": "T" }, "language": "en", "supportedLocales": ["en"] },
            "scenes": [{ "id": "00000000-0000-4000-8000-000000000002", "name": "S", "slides": [
                { "id": "00000000-0000-4000-8000-000000000003", "name": "A", "type": "content" }
            ] }]
        }))
        .unwrap();
        db.create_course(&tenant, course.clone(), Some(&user.id)).await.unwrap();
        for revision in 1..5 {
            db.update_course(&tenant, &course.id, revision, course.clone(), Some(&user.id)).await.unwrap();
        }
        let id = &course.id;
        let files = ["media/a.png".to_owned(), "media/a.png".to_owned()];
        db.publish(&tenant, id, &NewVersion { revision: 2, media: &files, scored: true }, "one", &user.id).await.unwrap();
        assert!(matches!(db.publish(&tenant, id, &NewVersion { revision: 99, media: &[], scored: true }, "x", &user.id).await, Err(StoreError::NotFound)));
        assert!(db.publication_uses(&tenant, id, "media/a.png").await.unwrap());
        assert_eq!(db.publication_using(&tenant, "media/a.png").await.unwrap().unwrap().revision, 2);

        db.set_retention(RetentionPolicy { keep_last: 1, daily_days: 0 });
        db.prune_revisions(&tenant, id).await.unwrap();
        assert!(db.get_revision(&tenant, id, 2).await.is_ok(), "learners are looking at it");
        assert!(db.get_revision(&tenant, id, 3).await.is_err(), "nobody is looking at this one");

        // Another version, with other files, at the same address.
        let p = db.publish(&tenant, id, &NewVersion { revision: 5, media: &["media/b.png".to_owned()], scored: false }, "two", &user.id).await.unwrap();
        let other = db.create_tenant("Other", "other").await.unwrap().id;
        assert_eq!(db.published_courses(&tenant, 9).await.unwrap(), [PublishedCourse { course_id: id.clone(), title: "T".into(), scored: Some(false) }]);
        assert_eq!(db.published_courses(&other, 9).await.unwrap(), []);
        assert_eq!((p.token.as_str(), p.revision), ("one", 5));
        assert!(!db.publication_uses(&tenant, id, "media/a.png").await.unwrap());
        db.unpublish(&tenant, id).await.unwrap();
        assert_eq!(db.published_courses(&tenant, 9).await.unwrap(), []);
        assert!(!db.publication_uses(&tenant, id, "media/b.png").await.unwrap());
        assert!(matches!(db.published_at("one").await, Err(StoreError::NotFound)));
    }
}
