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

/// Scoped to a tenant like [`crate::CourseStore`], but for
/// [`PublicationStore::published_at`], whose token is the credential.
#[async_trait]
pub trait PublicationStore: Send + Sync {
    /// Publish `revision` of a live course. A course already published keeps
    /// its address; one that isn't gets `token`.
    async fn publish(&self, tenant: &Id, course: &Id, revision: u64, token: &str, by: &Id) -> Result<Publication>;
    /// Where the course is published, if it is.
    async fn publication(&self, tenant: &Id, course: &Id) -> Result<Option<Publication>>;
    /// Every published course of the tenant.
    async fn publications(&self, tenant: &Id) -> Result<Vec<Publication>>;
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
    async fn publish(&self, tenant: &Id, course: &Id, revision: u64, token: &str, by: &Id) -> Result<Publication> {
        let conn = self.conn().await;
        // The revision has to be there, and the course not deleted.
        let n = conn
            .execute(
                "INSERT INTO course_publications (tenant_id, course_id, revision, token, published_by, published_at)
                 SELECT r.tenant_id, r.course_id, r.revision, ?4, ?5, ?6 FROM course_revisions r
                 JOIN courses c ON c.tenant_id = r.tenant_id AND c.id = r.course_id AND c.deleted_at IS NULL
                 WHERE r.tenant_id = ?1 AND r.course_id = ?2 AND r.revision = ?3
                 ON CONFLICT (tenant_id, course_id) DO UPDATE SET
                    revision = excluded.revision, published_by = excluded.published_by, published_at = excluded.published_at",
                libsql::params![tenant.as_str(), course.as_str(), revision, token, by.as_str(), db_time(now())],
            )
            .await?;
        drop(conn);
        if n == 0 {
            return Err(StoreError::NotFound);
        }
        self.publication(tenant, course).await?.ok_or(StoreError::NotFound)
    }

    async fn publication(&self, tenant: &Id, course: &Id) -> Result<Option<Publication>> {
        let conn = self.conn().await;
        let mut rows = conn.query(&format!("{SELECT} WHERE p.tenant_id = ?1 AND p.course_id = ?2"), [tenant.as_str(), course.as_str()]).await?;
        rows.next().await?.as_ref().map(from_row).transpose()
    }

    async fn publications(&self, tenant: &Id) -> Result<Vec<Publication>> {
        let conn = self.conn().await;
        let mut rows = conn.query(&format!("{SELECT} WHERE p.tenant_id = ?1"), [tenant.as_str()]).await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(from_row(&row)?);
        }
        Ok(out)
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
