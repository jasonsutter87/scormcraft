//! Where each slide of a course stands in review: draft, in review,
//! approved or changes requested.
//!
//! The store keeps what was set and a fingerprint of the slide when it was
//! set. It does not read course documents: the server compares the
//! fingerprint with the slide as it is now, which is how an edit after
//! approval is noticed (see the server's `workflow` module).

use async_trait::async_trait;
use scormcraft_core::review::ApprovalStatus;
use scormcraft_core::{now, Id, Timestamp};

use crate::rows::{db_time, parse_id, parse_time};
use crate::{Database, Result, StoreError, User};

/// One slide's stored approval. A slide with no row is a draft.
#[derive(Debug, Clone, PartialEq)]
pub struct SlideApproval {
    pub slide_id: Id,
    pub status: ApprovalStatus,
    /// The slide's fingerprint when the status was set.
    pub fingerprint: String,
    pub set_by_name: String,
    pub set_at: Timestamp,
}

/// Scoped to a tenant like the other stores: another tenant's course is
/// indistinguishable from a missing one.
#[async_trait]
pub trait ApprovalStore: Send + Sync {
    /// Set a slide's status. `Draft` clears it. `NotFound` for a course that
    /// isn't the tenant's; the caller has checked the slide is in it.
    async fn set_slide_status(
        &self,
        tenant: &Id,
        course: &Id,
        slide: &Id,
        status: ApprovalStatus,
        fingerprint: &str,
        by: &User,
    ) -> Result<()>;
    /// Every stored status on a course.
    async fn slide_approvals(&self, tenant: &Id, course: &Id) -> Result<Vec<SlideApproval>>;
    /// The live courses of the organisation that have any stored status,
    /// most recently changed first.
    async fn courses_in_review(&self, tenant: &Id, limit: u32) -> Result<Vec<Id>>;
}

#[async_trait]
impl ApprovalStore for Database {
    async fn set_slide_status(
        &self,
        tenant: &Id,
        course: &Id,
        slide: &Id,
        status: ApprovalStatus,
        fingerprint: &str,
        by: &User,
    ) -> Result<()> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT 1 FROM courses WHERE tenant_id = ?1 AND id = ?2 AND deleted_at IS NULL",
                [tenant.as_str(), course.as_str()],
            )
            .await?;
        rows.next().await?.ok_or(StoreError::NotFound)?;
        drop(rows);
        if status == ApprovalStatus::Draft {
            conn.execute(
                "DELETE FROM slide_approvals WHERE tenant_id = ?1 AND course_id = ?2 AND slide_id = ?3",
                [tenant.as_str(), course.as_str(), slide.as_str()],
            )
            .await?;
            return Ok(());
        }
        conn.execute(
            "INSERT INTO slide_approvals (tenant_id, course_id, slide_id, status, fingerprint, set_by, set_by_name, set_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (tenant_id, course_id, slide_id) DO UPDATE SET
                status = excluded.status, fingerprint = excluded.fingerprint, set_by = excluded.set_by,
                set_by_name = excluded.set_by_name, set_at = excluded.set_at",
            libsql::params![
                tenant.as_str(),
                course.as_str(),
                slide.as_str(),
                status.as_str(),
                fingerprint,
                by.id.as_str(),
                scormcraft_core::text::clean_text(&by.name),
                db_time(now())
            ],
        )
        .await?;
        Ok(())
    }

    async fn slide_approvals(&self, tenant: &Id, course: &Id) -> Result<Vec<SlideApproval>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT a.slide_id, a.status, a.fingerprint, a.set_by_name, a.set_at FROM slide_approvals a
                 JOIN courses k ON k.tenant_id = a.tenant_id AND k.id = a.course_id AND k.deleted_at IS NULL
                 WHERE a.tenant_id = ?1 AND a.course_id = ?2 ORDER BY a.set_at, a.slide_id",
                [tenant.as_str(), course.as_str()],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(r) = rows.next().await? {
            // A status this build doesn't know (written by a newer one) is
            // left out, which reads as a draft.
            let Some(status) = ApprovalStatus::parse(&r.get::<String>(1)?) else { continue };
            out.push(SlideApproval {
                slide_id: parse_id(r.get(0)?)?,
                status,
                fingerprint: r.get(2)?,
                set_by_name: r.get(3)?,
                set_at: parse_time(r.get(4)?)?,
            });
        }
        Ok(out)
    }

    async fn courses_in_review(&self, tenant: &Id, limit: u32) -> Result<Vec<Id>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT a.course_id FROM slide_approvals a
                 JOIN courses k ON k.tenant_id = a.tenant_id AND k.id = a.course_id AND k.deleted_at IS NULL
                 WHERE a.tenant_id = ?1 GROUP BY a.course_id ORDER BY MAX(a.set_at) DESC, a.course_id LIMIT ?2",
                libsql::params![tenant.as_str(), limit],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(r) = rows.next().await? {
            out.push(parse_id(r.get(0)?)?);
        }
        Ok(out)
    }
}
