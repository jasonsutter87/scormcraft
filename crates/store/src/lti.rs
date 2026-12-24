//! LTI 1.3: the LMSs an organisation has registered, sign-ins under way, and
//! the learners those LMSs send.
//!
//! A learner has no account. They are the LMS's own id for them on one link
//! in it, so the same course placed in two classes is taken, and scored,
//! once in each.

use async_trait::async_trait;
use scormcraft_core::{now, Id, Timestamp};

use crate::rows::{db_time, parse_id, parse_time};
use crate::{Database, Result, StoreError};

/// Most LMSs one organisation may register.
pub const MAX_LTI_PLATFORMS: u64 = 50;

/// An LMS as it is registered. The caller has checked every field. All but the
/// name may be empty: an LMS gives them out once it has our addresses, which
/// hold the id made here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLtiPlatform {
    pub name: String,
    pub issuer: String,
    pub client_id: String,
    pub deployments: Vec<String>,
    /// Where the LMS signs a person in for a tool.
    pub login_url: String,
    /// Where the LMS lists the keys it signs with.
    pub keys_url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LtiPlatform {
    pub id: Id,
    pub tenant_id: Id,
    pub created_at: Timestamp,
    pub settings: NewLtiPlatform,
}

impl NewLtiPlatform {
    /// Whether it says all that a sign-in needs.
    pub fn ready(&self) -> bool {
        [&self.issuer, &self.client_id, &self.login_url, &self.keys_url].iter().all(|v| !v.is_empty())
    }
}

/// A sign-in under way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LtiLogin {
    /// What the LMS has to put in its answer.
    pub nonce: String,
    /// The query the LMS started it with, to start it again.
    pub request: String,
}

/// A person taking a course from an LMS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LtiSession {
    pub platform_id: Id,
    pub tenant_id: Id,
    pub course_id: Id,
    pub deployment: String,
    pub resource_link: String,
    /// None when the LMS didn't say who they are: nothing is kept for them.
    pub learner: Option<String>,
    pub name: Option<String>,
    pub instructor: bool,
    pub context: Option<String>,
    pub context_title: Option<String>,
}

/// Where a learner stands.
#[derive(Debug, Clone, PartialEq)]
pub struct LtiProgress {
    /// The player's own resume text.
    pub state: String,
    pub completed: bool,
    /// None until the course has a pass or fail.
    pub passed: Option<bool>,
    /// 0 to 100, if anything is assessed.
    pub score: Option<f64>,
}

/// Registration is scoped to a tenant. The rest is reached by a platform's id
/// from a launch address, or by a one-time value or a token, whose hash is
/// what is stored.
#[async_trait]
pub trait LtiStore: Send + Sync {
    /// `AlreadyExists` when the tenant has this issuer and client id, and
    /// `TooLarge` at [`MAX_LTI_PLATFORMS`].
    async fn add_lti_platform(&self, tenant: &Id, new: NewLtiPlatform) -> Result<LtiPlatform>;
    async fn update_lti_platform(&self, tenant: &Id, id: &Id, new: NewLtiPlatform) -> Result<LtiPlatform>;
    /// The tenant's LMSs, by name.
    async fn lti_platforms(&self, tenant: &Id) -> Result<Vec<LtiPlatform>>;
    /// Forget an LMS, and with it every learner it sent and where they stood.
    async fn remove_lti_platform(&self, tenant: &Id, id: &Id) -> Result<()>;
    async fn lti_platform(&self, id: &Id) -> Result<LtiPlatform>;

    async fn start_lti_login(&self, platform: &Id, state_hash: &str, login: &LtiLogin, expires_at: Timestamp) -> Result<()>;
    /// A sign-in to this LMS that was started, once: asking again, or too
    /// late, is `NotFound`.
    async fn take_lti_login(&self, platform: &Id, state_hash: &str) -> Result<LtiLogin>;

    async fn create_lti_session(&self, token_hash: &str, session: &LtiSession, expires_at: Timestamp) -> Result<()>;
    async fn lti_session(&self, token_hash: &str) -> Result<LtiSession>;
    /// Delete sign-ins and sessions that have expired; how many went.
    async fn purge_expired_lti(&self) -> Result<u64>;

    async fn lti_progress(&self, session: &LtiSession) -> Result<Option<LtiProgress>>;
    /// Keep where the learner stands. False, and nothing kept, for one the
    /// LMS didn't name.
    async fn save_lti_progress(&self, session: &LtiSession, progress: &LtiProgress) -> Result<bool>;
}

const SELECT: &str = "SELECT id, tenant_id, created_at, name, issuer, client_id, deployments, login_url, keys_url FROM lti_platforms";

fn platform(row: &libsql::Row) -> Result<LtiPlatform> {
    Ok(LtiPlatform {
        id: parse_id(row.get(0)?)?,
        tenant_id: parse_id(row.get(1)?)?,
        created_at: parse_time(row.get(2)?)?,
        settings: NewLtiPlatform {
            name: row.get(3)?,
            issuer: row.get(4)?,
            client_id: row.get(5)?,
            deployments: serde_json::from_str(&row.get::<String>(6)?).map_err(|e| StoreError::Corrupt(e.to_string()))?,
            login_url: row.get(7)?,
            keys_url: row.get(8)?,
        },
    })
}

fn deployments(new: &NewLtiPlatform) -> Result<String> {
    serde_json::to_string(&new.deployments).map_err(|e| StoreError::Corrupt(e.to_string()))
}

/// Whether the tenant has registered this issuer and client id, on an LMS
/// other than `but`.
async fn taken(tx: &libsql::Transaction, tenant: &Id, new: &NewLtiPlatform, but: &str) -> Result<bool> {
    if new.issuer.is_empty() || new.client_id.is_empty() {
        return Ok(false);
    }
    let mut rows = tx
        .query(
            "SELECT 1 FROM lti_platforms WHERE tenant_id = ?1 AND issuer = ?2 AND client_id = ?3 AND id != ?4",
            [tenant.as_str(), new.issuer.as_str(), new.client_id.as_str(), but],
        )
        .await?;
    Ok(rows.next().await?.is_some())
}

#[async_trait]
impl LtiStore for Database {
    async fn add_lti_platform(&self, tenant: &Id, new: NewLtiPlatform) -> Result<LtiPlatform> {
        let made = LtiPlatform { id: Id::new(), tenant_id: tenant.clone(), created_at: now(), settings: new };
        let new = &made.settings;
        let conn = self.conn().await;
        let tx = conn.transaction().await?;
        if taken(&tx, tenant, new, "").await? {
            return Err(StoreError::AlreadyExists);
        }
        let n = tx
            .execute(
                "INSERT INTO lti_platforms (id, tenant_id, created_at, name, issuer, client_id, deployments, login_url, keys_url)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9
                 WHERE (SELECT COUNT(*) FROM lti_platforms WHERE tenant_id = ?2) < ?10",
                libsql::params![
                    made.id.as_str(),
                    tenant.as_str(),
                    db_time(made.created_at),
                    new.name.as_str(),
                    new.issuer.as_str(),
                    new.client_id.as_str(),
                    deployments(new)?,
                    new.login_url.as_str(),
                    new.keys_url.as_str(),
                    MAX_LTI_PLATFORMS
                ],
            )
            .await?;
        if n == 0 {
            return Err(StoreError::TooLarge { limit: MAX_LTI_PLATFORMS });
        }
        tx.commit().await?;
        Ok(made)
    }

    async fn update_lti_platform(&self, tenant: &Id, id: &Id, new: NewLtiPlatform) -> Result<LtiPlatform> {
        let conn = self.conn().await;
        let tx = conn.transaction().await?;
        if taken(&tx, tenant, &new, id.as_str()).await? {
            return Err(StoreError::AlreadyExists);
        }
        let n = tx
            .execute(
                "UPDATE lti_platforms SET name = ?3, issuer = ?4, client_id = ?5, deployments = ?6, login_url = ?7, keys_url = ?8
                 WHERE tenant_id = ?1 AND id = ?2",
                libsql::params![
                    tenant.as_str(),
                    id.as_str(),
                    new.name.as_str(),
                    new.issuer.as_str(),
                    new.client_id.as_str(),
                    deployments(&new)?,
                    new.login_url.as_str(),
                    new.keys_url.as_str()
                ],
            )
            .await?;
        if n == 0 {
            return Err(StoreError::NotFound);
        }
        tx.commit().await?;
        drop(conn);
        self.lti_platform(id).await
    }

    async fn lti_platforms(&self, tenant: &Id) -> Result<Vec<LtiPlatform>> {
        let conn = self.conn().await;
        let mut rows = conn.query(&format!("{SELECT} WHERE tenant_id = ?1 ORDER BY name COLLATE NOCASE, id"), [tenant.as_str()]).await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(platform(&row)?);
        }
        Ok(out)
    }

    async fn remove_lti_platform(&self, tenant: &Id, id: &Id) -> Result<()> {
        let conn = self.conn().await;
        let n = conn.execute("DELETE FROM lti_platforms WHERE tenant_id = ?1 AND id = ?2", [tenant.as_str(), id.as_str()]).await?;
        if n == 0 { Err(StoreError::NotFound) } else { Ok(()) }
    }

    async fn lti_platform(&self, id: &Id) -> Result<LtiPlatform> {
        let conn = self.conn().await;
        let mut rows = conn.query(&format!("{SELECT} WHERE id = ?1"), [id.as_str()]).await?;
        platform(&rows.next().await?.ok_or(StoreError::NotFound)?)
    }

    async fn start_lti_login(&self, platform: &Id, state_hash: &str, login: &LtiLogin, expires_at: Timestamp) -> Result<()> {
        let conn = self.conn().await;
        conn.execute(
            "INSERT INTO lti_logins (state_hash, platform_id, nonce, request, expires_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            [state_hash, platform.as_str(), &login.nonce, &login.request, db_time(expires_at).as_str()],
        )
        .await?;
        Ok(())
    }

    async fn take_lti_login(&self, platform: &Id, state_hash: &str) -> Result<LtiLogin> {
        let conn = self.conn().await;
        let tx = conn.transaction().await?;
        let mut rows = tx
            .query("SELECT nonce, request, expires_at FROM lti_logins WHERE state_hash = ?1 AND platform_id = ?2", [state_hash, platform.as_str()])
            .await?;
        let row = rows.next().await?.ok_or(StoreError::NotFound)?;
        let login = LtiLogin { nonce: row.get(0)?, request: row.get(1)? };
        let ends = parse_time(row.get(2)?)?;
        drop(rows);
        tx.execute("DELETE FROM lti_logins WHERE state_hash = ?1", [state_hash]).await?;
        tx.commit().await?;
        if ends <= now() { Err(StoreError::NotFound) } else { Ok(login) }
    }

    async fn create_lti_session(&self, token_hash: &str, s: &LtiSession, expires_at: Timestamp) -> Result<()> {
        let conn = self.conn().await;
        conn.execute(
            "INSERT INTO lti_sessions (token_hash, platform_id, tenant_id, course_id, deployment, resource_link, learner, name, instructor,
                context, context_title, expires_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            libsql::params![
                token_hash,
                s.platform_id.as_str(),
                s.tenant_id.as_str(),
                s.course_id.as_str(),
                s.deployment.as_str(),
                s.resource_link.as_str(),
                s.learner.as_deref(),
                s.name.as_deref(),
                i64::from(s.instructor),
                s.context.as_deref(),
                s.context_title.as_deref(),
                db_time(expires_at)
            ],
        )
        .await?;
        Ok(())
    }

    async fn lti_session(&self, token_hash: &str) -> Result<LtiSession> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT platform_id, tenant_id, course_id, deployment, resource_link, learner, name, instructor, context, context_title, expires_at
                 FROM lti_sessions WHERE token_hash = ?1",
                [token_hash],
            )
            .await?;
        let row = rows.next().await?.ok_or(StoreError::NotFound)?;
        if parse_time(row.get(10)?)? <= now() {
            return Err(StoreError::NotFound);
        }
        Ok(LtiSession {
            platform_id: parse_id(row.get(0)?)?,
            tenant_id: parse_id(row.get(1)?)?,
            course_id: parse_id(row.get(2)?)?,
            deployment: row.get(3)?,
            resource_link: row.get(4)?,
            learner: row.get(5)?,
            name: row.get(6)?,
            instructor: row.get::<i64>(7)? != 0,
            context: row.get(8)?,
            context_title: row.get(9)?,
        })
    }

    async fn purge_expired_lti(&self) -> Result<u64> {
        let conn = self.conn().await;
        let at = db_time(now());
        let logins = conn.execute("DELETE FROM lti_logins WHERE expires_at < ?1", [at.as_str()]).await?;
        Ok(logins + conn.execute("DELETE FROM lti_sessions WHERE expires_at < ?1", [at.as_str()]).await?)
    }

    async fn lti_progress(&self, s: &LtiSession) -> Result<Option<LtiProgress>> {
        let Some(learner) = &s.learner else { return Ok(None) };
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT state, completed, passed, score FROM lti_progress
                 WHERE platform_id = ?1 AND deployment = ?2 AND resource_link = ?3 AND learner = ?4 AND course_id = ?5",
                [s.platform_id.as_str(), &s.deployment, &s.resource_link, learner, s.course_id.as_str()],
            )
            .await?;
        let Some(row) = rows.next().await? else { return Ok(None) };
        Ok(Some(LtiProgress {
            state: row.get(0)?,
            completed: row.get::<i64>(1)? != 0,
            passed: row.get::<Option<i64>>(2)?.map(|n| n != 0),
            score: row.get(3)?,
        }))
    }

    async fn save_lti_progress(&self, s: &LtiSession, p: &LtiProgress) -> Result<bool> {
        let Some(learner) = &s.learner else { return Ok(false) };
        let conn = self.conn().await;
        conn.execute(
            "INSERT INTO lti_progress (platform_id, deployment, resource_link, learner, tenant_id, course_id, state, completed, passed, score, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT (platform_id, deployment, resource_link, learner, course_id) DO UPDATE SET
                state = excluded.state, completed = excluded.completed, passed = excluded.passed, score = excluded.score, updated_at = excluded.updated_at",
            libsql::params![
                s.platform_id.as_str(),
                s.deployment.as_str(),
                s.resource_link.as_str(),
                learner.as_str(),
                s.tenant_id.as_str(),
                s.course_id.as_str(),
                p.state.as_str(),
                i64::from(p.completed),
                p.passed.map(i64::from),
                p.score,
                db_time(now())
            ],
        )
        .await?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use scormcraft_core::schema::Course;

    use super::*;
    use crate::{CourseStore, TenantStore};

    fn lms(name: &str, client: &str) -> NewLtiPlatform {
        NewLtiPlatform {
            name: name.into(),
            issuer: "https://lms.example".into(),
            client_id: client.into(),
            deployments: vec!["1".into(), "2".into()],
            login_url: "https://lms.example/auth".into(),
            keys_url: "https://lms.example/keys".into(),
        }
    }

    fn login(nonce: &str) -> LtiLogin {
        LtiLogin { nonce: nonce.into(), request: "iss=x".into() }
    }

    async fn setup() -> (Database, Id, LtiPlatform, LtiSession) {
        let db = Database::in_memory().await.unwrap();
        let tenant = db.create_tenant("Acme", "acme").await.unwrap().id;
        let course: Course = serde_json::from_value(serde_json::json!({
            "id": "00000000-0000-4000-8000-000000000001",
            "metadata": { "title": { "en": "T" }, "language": "en", "supportedLocales": ["en"] },
            "scenes": [{ "id": "00000000-0000-4000-8000-000000000002", "name": "S", "slides": [
                { "id": "00000000-0000-4000-8000-000000000003", "name": "A", "type": "content" }
            ] }]
        }))
        .unwrap();
        db.create_course(&tenant, course.clone(), None).await.unwrap();
        let platform = db.add_lti_platform(&tenant, lms("Canvas", "one")).await.unwrap();
        let session = LtiSession {
            platform_id: platform.id.clone(),
            tenant_id: tenant.clone(),
            course_id: course.id,
            deployment: "1".into(),
            resource_link: "link-a".into(),
            learner: Some("u1".into()),
            name: Some("Ada".into()),
            instructor: false,
            context: Some("c1".into()),
            context_title: None,
        };
        (db, tenant, platform, session)
    }

    #[tokio::test]
    async fn an_organisation_sees_and_changes_only_its_own_lmss() {
        let (db, tenant, one, _) = setup().await;
        let other = db.create_tenant("Other", "other").await.unwrap().id;
        assert!(matches!(db.add_lti_platform(&tenant, lms("Again", "one")).await, Err(StoreError::AlreadyExists)));
        db.add_lti_platform(&other, lms("Theirs", "one")).await.unwrap();
        let two = db.add_lti_platform(&tenant, lms("blackboard", "two")).await.unwrap();
        let names: Vec<_> = db.lti_platforms(&tenant).await.unwrap().into_iter().map(|p| p.settings.name).collect();
        assert_eq!(names, ["blackboard", "Canvas"]);

        assert!(matches!(db.update_lti_platform(&tenant, &two.id, lms("x", "one")).await, Err(StoreError::AlreadyExists)));
        assert!(matches!(db.update_lti_platform(&other, &one.id, lms("x", "three")).await, Err(StoreError::NotFound)));
        assert!(matches!(db.remove_lti_platform(&other, &one.id).await, Err(StoreError::NotFound)));
        let changed = db.update_lti_platform(&tenant, &one.id, lms("Canvas 2", "one")).await.unwrap();
        assert_eq!((changed.id, changed.settings.name.as_str()), (one.id, "Canvas 2"));

        // Any number may still be waiting for what their LMS gives out.
        let blank = NewLtiPlatform { issuer: String::new(), client_id: String::new(), ..lms("New", "") };
        assert!(!blank.ready() && lms("x", "y").ready());
        for _ in 0..2 {
            db.add_lti_platform(&tenant, blank.clone()).await.unwrap();
        }
        for n in 4..MAX_LTI_PLATFORMS {
            db.add_lti_platform(&tenant, lms("More", &format!("m{n}"))).await.unwrap();
        }
        assert!(matches!(db.add_lti_platform(&tenant, lms("Over", "over")).await, Err(StoreError::TooLarge { .. })));
    }

    #[tokio::test]
    async fn a_sign_in_is_answered_once_in_time_and_by_its_own_lms() {
        let (db, tenant, one, _) = setup().await;
        let two = db.add_lti_platform(&tenant, lms("Two", "two")).await.unwrap();
        let soon = now() + Duration::from_secs(60);
        db.start_lti_login(&one.id, "s1", &login("n1"), soon).await.unwrap();
        assert!(matches!(db.take_lti_login(&two.id, "s1").await, Err(StoreError::NotFound)));
        assert_eq!(db.take_lti_login(&one.id, "s1").await.unwrap(), login("n1"));
        assert!(matches!(db.take_lti_login(&one.id, "s1").await, Err(StoreError::NotFound)), "used up");

        db.start_lti_login(&one.id, "s2", &login("n2"), now() - Duration::from_secs(1)).await.unwrap();
        assert!(matches!(db.take_lti_login(&one.id, "s2").await, Err(StoreError::NotFound)), "too late");
    }

    #[tokio::test]
    async fn progress_is_kept_for_each_learner_on_each_link() {
        let (db, tenant, one, ada) = setup().await;
        let soon = now() + Duration::from_secs(60);
        db.create_lti_session("t1", &ada, soon).await.unwrap();
        assert_eq!(db.lti_session("t1").await.unwrap(), ada);
        assert!(db.lti_progress(&ada).await.unwrap().is_none());

        let half = LtiProgress { state: "p1.x".into(), completed: false, passed: None, score: None };
        let done = LtiProgress { state: "p1.y".into(), completed: true, passed: Some(false), score: Some(62.5) };
        assert!(db.save_lti_progress(&ada, &half).await.unwrap());
        assert!(db.save_lti_progress(&ada, &done).await.unwrap());
        assert_eq!(db.lti_progress(&ada).await.unwrap(), Some(done.clone()));
        for other in [
            LtiSession { learner: Some("u2".into()), ..ada.clone() },
            LtiSession { resource_link: "link-b".into(), ..ada.clone() },
            LtiSession { deployment: "2".into(), ..ada.clone() },
        ] {
            assert!(db.lti_progress(&other).await.unwrap().is_none(), "{other:?}");
        }
        let nobody = LtiSession { learner: None, ..ada.clone() };
        assert!(!db.save_lti_progress(&nobody, &done).await.unwrap());
        assert!(db.lti_progress(&nobody).await.unwrap().is_none());

        // Expired ones don't work, and are swept up.
        db.create_lti_session("t2", &ada, now() - Duration::from_secs(1)).await.unwrap();
        db.start_lti_login(&one.id, "s", &login("n"), now() - Duration::from_secs(1)).await.unwrap();
        assert!(matches!(db.lti_session("t2").await, Err(StoreError::NotFound)));
        assert_eq!(db.purge_expired_lti().await.unwrap(), 2);

        // Forgetting the LMS forgets its learners.
        db.remove_lti_platform(&tenant, &one.id).await.unwrap();
        assert!(matches!(db.lti_session("t1").await, Err(StoreError::NotFound)));
        assert!(db.lti_progress(&ada).await.unwrap().is_none());
    }
}
