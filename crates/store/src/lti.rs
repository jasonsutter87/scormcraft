//! LTI 1.3: the LMSs an organisation has registered, sign-ins under way, and
//! the learners those LMSs send.
//!
//! A learner has no account. They are the LMS's own id for them on one link
//! in it, so the same course placed in two classes is taken, and scored,
//! once in each.

use async_trait::async_trait;
use scormcraft_core::{now, Id, Timestamp};

use crate::rows::{db_time, parse_id, parse_time};
use crate::usage::lti_bytes;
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
    /// Where the LMS lets this server in, to send grades and read class lists.
    pub token_url: String,
    /// Who the LMS says it is there, when that isn't `token_url`.
    pub token_audience: String,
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

/// What an LMS offers for one link in it, as its last launch said.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LtiServices {
    /// The link's column in the gradebook.
    pub gradebook: Option<String>,
    pub class_list: Option<String>,
}

/// A link in an LMS that opens a course here: one class taking it.
#[derive(Debug, Clone, PartialEq)]
pub struct LtiClass {
    pub id: Id,
    pub platform_id: Id,
    pub course_id: Id,
    pub course_title: String,
    /// The class's name in the LMS.
    pub title: Option<String>,
    pub services: LtiServices,
    /// Learners who opened it, and who finished.
    pub started: u64,
    pub finished: u64,
}

/// A learner in a class, as this server knows them.
#[derive(Debug, Clone, PartialEq)]
pub struct LtiLearner {
    pub learner: String,
    pub name: Option<String>,
    pub instructor: bool,
    /// Finished now, or at any time before.
    pub finished: bool,
    pub passed: Option<bool>,
    /// Their best score once they have finished; until then, the one so far.
    pub score: Option<f64>,
    pub grade: Option<GradeState>,
}

/// Whether the LMS has a learner's result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GradeState {
    Sent,
    /// It will be tried, or tried again; why it didn't arrive the last time.
    Waiting(Option<String>),
    /// Given up on.
    Failed(String),
}

/// A result to send.
#[derive(Debug, Clone, PartialEq)]
pub struct DueGrade {
    pub link_id: Id,
    pub platform_id: Id,
    pub learner: String,
    pub gradebook: String,
    pub score: Option<f64>,
    /// Milliseconds since 1970.
    pub changed_at: i64,
    /// How often it has been tried.
    pub attempts: u32,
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

    /// `StorageFull` as for [`LtiStore::save_lti_progress`].
    async fn create_lti_session(&self, token_hash: &str, session: &LtiSession, expires_at: Timestamp) -> Result<()>;
    async fn lti_session(&self, token_hash: &str) -> Result<LtiSession>;
    /// Delete sign-ins and sessions that have expired; how many went.
    async fn purge_expired_lti(&self) -> Result<u64>;

    async fn lti_progress(&self, session: &LtiSession) -> Result<Option<LtiProgress>>;
    /// Keep where the learner stands. False, and nothing kept, for one the
    /// LMS didn't name.
    /// A learner who has finished also gets a grade to send: the best they
    /// have had on this link, so a later attempt never lowers it.
    /// `StorageFull` when learners alone would fill the organisation's quota.
    /// What its authors store doesn't count here: a full media library
    /// mustn't cost a learner their place.
    async fn save_lti_progress(&self, session: &LtiSession, progress: &LtiProgress) -> Result<bool>;

    /// The key this server signs with for an LMS, private half included.
    async fn lti_key(&self, platform: &Id) -> Result<Option<Vec<u8>>>;
    /// Keep `key` for an LMS, unless it has one already; the one that is kept.
    async fn keep_lti_key(&self, platform: &Id, key: &[u8]) -> Result<Vec<u8>>;

    /// Remember a link that was opened and what the LMS offers for it. What
    /// this launch doesn't mention stays as it was. `StorageFull` as for
    /// [`LtiStore::save_lti_progress`].
    async fn open_lti_link(&self, session: &LtiSession, services: &LtiServices) -> Result<()>;
    /// The classes an LMS of this tenant's has sent learners from.
    async fn lti_classes(&self, tenant: &Id, platform: &Id) -> Result<Vec<LtiClass>>;
    async fn lti_class(&self, tenant: &Id, class: &Id) -> Result<LtiClass>;
    /// Everyone who opened the course from this class.
    async fn lti_learners(&self, class: &Id) -> Result<Vec<LtiLearner>>;

    /// Grades whose time has come, oldest first, where the LMS has a place
    /// for them and a way in.
    async fn due_lti_grades(&self, at: Timestamp, most: u32) -> Result<Vec<DueGrade>>;
    /// The LMS has this grade. One that has changed since is still to send.
    async fn lti_grade_sent(&self, grade: &DueGrade) -> Result<()>;
    /// It didn't arrive: try again at `next`, or give up.
    async fn lti_grade_failed(&self, grade: &DueGrade, why: &str, next: Option<Timestamp>) -> Result<()>;
}

/// What a grade's place in [`LtiStore`] is found by, from a session.
fn link_key(s: &LtiSession) -> [&str; 4] {
    [s.platform_id.as_str(), &s.deployment, &s.resource_link, s.course_id.as_str()]
}

const SELECT: &str = "SELECT id, tenant_id, created_at, name, issuer, client_id, deployments, login_url, keys_url, token_url, token_audience FROM lti_platforms";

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
            token_url: row.get(9)?,
            token_audience: row.get(10)?,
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

impl Database {
    /// Keep what `tx` did, unless it added to what the tenant's learners take
    /// (`before`) and that is now past the quota.
    async fn commit_if_room(&self, tx: libsql::Transaction, tenant: &Id, before: u64) -> Result<()> {
        let (quota, after) = (self.storage_quota(), lti_bytes(&tx, tenant).await?);
        if quota > 0 && after > quota && after > before {
            return Err(StoreError::StorageFull { quota });
        }
        Ok(tx.commit().await?)
    }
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
                "INSERT INTO lti_platforms (id, tenant_id, created_at, name, issuer, client_id, deployments, login_url, keys_url, token_url, token_audience)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11
                 WHERE (SELECT COUNT(*) FROM lti_platforms WHERE tenant_id = ?2) < ?12",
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
                    new.token_url.as_str(),
                    new.token_audience.as_str(),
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
                "UPDATE lti_platforms SET name = ?3, issuer = ?4, client_id = ?5, deployments = ?6, login_url = ?7, keys_url = ?8,
                    token_url = ?9, token_audience = ?10
                 WHERE tenant_id = ?1 AND id = ?2",
                libsql::params![
                    tenant.as_str(),
                    id.as_str(),
                    new.name.as_str(),
                    new.issuer.as_str(),
                    new.client_id.as_str(),
                    deployments(&new)?,
                    new.login_url.as_str(),
                    new.keys_url.as_str(),
                    new.token_url.as_str(),
                    new.token_audience.as_str()
                ],
            )
            .await?;
        if n == 0 {
            return Err(StoreError::NotFound);
        }
        // What didn't arrive may do so now.
        tx.execute(
            "UPDATE lti_grades SET attempts = 0, next_try_at = ?2
             WHERE (sent_at IS NULL OR sent_at < changed_at) AND link_id IN (SELECT id FROM lti_links WHERE platform_id = ?1)",
            libsql::params![id.as_str(), now().timestamp_millis()],
        )
        .await?;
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
        // Anyone can start one, so those that ran out don't wait for the hourly sweep.
        conn.execute("DELETE FROM lti_logins WHERE expires_at < ?1", [db_time(now())]).await?;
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
        let tx = conn.transaction().await?;
        let before = lti_bytes(&tx, &s.tenant_id).await?;
        tx.execute(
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
        self.commit_if_room(tx, &s.tenant_id, before).await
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
        let tx = conn.transaction().await?;
        let before = lti_bytes(&tx, &s.tenant_id).await?;
        tx.execute(
            "INSERT INTO lti_progress (platform_id, deployment, resource_link, learner, tenant_id, course_id, state, completed, passed, score, updated_at,
                name, instructor)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT (platform_id, deployment, resource_link, learner, course_id) DO UPDATE SET
                state = excluded.state, completed = excluded.completed, passed = excluded.passed, score = excluded.score, updated_at = excluded.updated_at,
                name = COALESCE(excluded.name, name), instructor = excluded.instructor",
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
                db_time(now()),
                s.name.as_deref(),
                i64::from(s.instructor)
            ],
        )
        .await?;
        if p.completed && !s.instructor {
            let [platform, deployment, link, course] = link_key(s);
            tx.execute(
                "INSERT INTO lti_grades (link_id, learner, score, changed_at, next_try_at)
                 SELECT id, ?5, ?6, ?7, ?7 FROM lti_links WHERE platform_id = ?1 AND deployment = ?2 AND resource_link = ?3 AND course_id = ?4
                 ON CONFLICT (link_id, learner) DO UPDATE SET
                    score = excluded.score, changed_at = MAX(excluded.changed_at, changed_at + 1), next_try_at = excluded.next_try_at, attempts = 0
                 WHERE excluded.score IS NOT NULL AND (score IS NULL OR excluded.score > score)",
                libsql::params![platform, deployment, link, course, learner.as_str(), p.score, now().timestamp_millis()],
            )
            .await?;
        }
        self.commit_if_room(tx, &s.tenant_id, before).await?;
        Ok(true)
    }

    async fn lti_key(&self, platform: &Id) -> Result<Option<Vec<u8>>> {
        let conn = self.conn().await;
        let mut rows = conn.query("SELECT pkcs8 FROM lti_platform_keys WHERE platform_id = ?1", [platform.as_str()]).await?;
        Ok(rows.next().await?.map(|r| r.get(0)).transpose()?)
    }

    async fn keep_lti_key(&self, platform: &Id, key: &[u8]) -> Result<Vec<u8>> {
        {
            let conn = self.conn().await;
            // Nothing for an LMS that has been removed meanwhile.
            conn.execute(
                "INSERT OR IGNORE INTO lti_platform_keys (platform_id, pkcs8, created_at) SELECT id, ?2, ?3 FROM lti_platforms WHERE id = ?1",
                libsql::params![platform.as_str(), key.to_vec(), db_time(now())],
            )
            .await?;
        }
        self.lti_key(platform).await?.ok_or(StoreError::NotFound)
    }

    async fn open_lti_link(&self, s: &LtiSession, services: &LtiServices) -> Result<()> {
        let [platform, deployment, link, course] = link_key(s);
        let conn = self.conn().await;
        let tx = conn.transaction().await?;
        let before = lti_bytes(&tx, &s.tenant_id).await?;
        tx.execute(
            "INSERT INTO lti_links (id, platform_id, deployment, resource_link, course_id, tenant_id, context_title, gradebook, class_list, opened_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT (platform_id, deployment, resource_link, course_id) DO UPDATE SET
                context_title = COALESCE(excluded.context_title, context_title), gradebook = COALESCE(excluded.gradebook, gradebook),
                class_list = COALESCE(excluded.class_list, class_list), opened_at = excluded.opened_at",
            libsql::params![
                Id::new().as_str(),
                platform,
                deployment,
                link,
                course,
                s.tenant_id.as_str(),
                s.context_title.as_deref(),
                services.gradebook.as_deref(),
                services.class_list.as_deref(),
                db_time(now())
            ],
        )
        .await?;
        self.commit_if_room(tx, &s.tenant_id, before).await
    }

    async fn lti_classes(&self, tenant: &Id, platform: &Id) -> Result<Vec<LtiClass>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(&format!("{CLASSES} WHERE l.tenant_id = ?1 AND l.platform_id = ?2 ORDER BY l.opened_at DESC, l.id"), [tenant.as_str(), platform.as_str()])
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(class(&row)?);
        }
        Ok(out)
    }

    async fn lti_class(&self, tenant: &Id, id: &Id) -> Result<LtiClass> {
        let conn = self.conn().await;
        let mut rows = conn.query(&format!("{CLASSES} WHERE l.tenant_id = ?1 AND l.id = ?2"), [tenant.as_str(), id.as_str()]).await?;
        class(&rows.next().await?.ok_or(StoreError::NotFound)?)
    }

    async fn lti_learners(&self, class: &Id) -> Result<Vec<LtiLearner>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT p.learner, p.name, p.instructor, p.completed, p.passed, p.score, g.score, g.changed_at, g.sent_at, g.next_try_at, g.error
                 FROM lti_links l
                 JOIN lti_progress p ON p.platform_id = l.platform_id AND p.deployment = l.deployment AND p.resource_link = l.resource_link AND p.course_id = l.course_id
                 LEFT JOIN lti_grades g ON g.link_id = l.id AND g.learner = p.learner
                 WHERE l.id = ?1 ORDER BY p.name COLLATE NOCASE, p.learner",
                [class.as_str()],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            let graded: Option<i64> = row.get(7)?;
            let (sent, next, error) = (row.get::<Option<i64>>(8)?, row.get::<Option<i64>>(9)?, row.get::<Option<String>>(10)?);
            out.push(LtiLearner {
                learner: row.get(0)?,
                name: row.get(1)?,
                instructor: row.get::<i64>(2)? != 0,
                finished: graded.is_some() || row.get::<i64>(3)? != 0,
                passed: row.get::<Option<i64>>(4)?.map(|n| n != 0),
                score: if graded.is_some() { row.get(6)? } else { row.get(5)? },
                grade: graded.map(|changed| match (sent, next) {
                    (Some(at), _) if at >= changed => GradeState::Sent,
                    (_, Some(_)) => GradeState::Waiting(error),
                    (_, None) => GradeState::Failed(error.unwrap_or_default()),
                }),
            });
        }
        Ok(out)
    }

    async fn due_lti_grades(&self, at: Timestamp, most: u32) -> Result<Vec<DueGrade>> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT g.link_id, l.platform_id, g.learner, l.gradebook, g.score, g.changed_at, g.attempts
                 FROM lti_grades g JOIN lti_links l ON l.id = g.link_id JOIN lti_platforms p ON p.id = l.platform_id
                 WHERE g.next_try_at <= ?1 AND l.gradebook IS NOT NULL AND p.token_url != ''
                 ORDER BY g.next_try_at LIMIT ?2",
                libsql::params![at.timestamp_millis(), most],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(DueGrade {
                link_id: parse_id(row.get(0)?)?,
                platform_id: parse_id(row.get(1)?)?,
                learner: row.get(2)?,
                gradebook: row.get(3)?,
                score: row.get(4)?,
                changed_at: row.get(5)?,
                attempts: row.get(6)?,
            });
        }
        Ok(out)
    }

    async fn lti_grade_sent(&self, g: &DueGrade) -> Result<()> {
        let conn = self.conn().await;
        conn.execute(
            "UPDATE lti_grades SET sent_at = ?3, error = NULL, attempts = 0, next_try_at = CASE WHEN changed_at = ?3 THEN NULL ELSE next_try_at END
             WHERE link_id = ?1 AND learner = ?2",
            libsql::params![g.link_id.as_str(), g.learner.as_str(), g.changed_at],
        )
        .await?;
        Ok(())
    }

    async fn lti_grade_failed(&self, g: &DueGrade, why: &str, next: Option<Timestamp>) -> Result<()> {
        let conn = self.conn().await;
        // One that has changed since has its own turn coming.
        conn.execute(
            "UPDATE lti_grades SET error = ?4, attempts = attempts + 1, next_try_at = ?5 WHERE link_id = ?1 AND learner = ?2 AND changed_at = ?3",
            libsql::params![g.link_id.as_str(), g.learner.as_str(), g.changed_at, why, next.map(|t| t.timestamp_millis())],
        )
        .await?;
        Ok(())
    }
}

const CLASSES: &str = "SELECT l.id, l.platform_id, l.course_id, c.title, l.context_title, l.gradebook, l.class_list,
    (SELECT COUNT(*) FROM lti_progress p WHERE p.platform_id = l.platform_id AND p.deployment = l.deployment AND p.resource_link = l.resource_link
        AND p.course_id = l.course_id AND p.instructor = 0),
    (SELECT COUNT(*) FROM lti_grades g WHERE g.link_id = l.id)
    FROM lti_links l JOIN courses c ON c.tenant_id = l.tenant_id AND c.id = l.course_id";

fn class(row: &libsql::Row) -> Result<LtiClass> {
    Ok(LtiClass {
        id: parse_id(row.get(0)?)?,
        platform_id: parse_id(row.get(1)?)?,
        course_id: parse_id(row.get(2)?)?,
        course_title: row.get(3)?,
        title: row.get(4)?,
        services: LtiServices { gradebook: row.get(5)?, class_list: row.get(6)? },
        started: row.get(7)?,
        finished: row.get(8)?,
    })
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
            token_url: "https://lms.example/token".into(),
            token_audience: String::new(),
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

    fn result(completed: bool, score: Option<f64>) -> LtiProgress {
        LtiProgress { state: "p1.x".into(), completed, passed: None, score }
    }

    fn offers() -> LtiServices {
        LtiServices { gradebook: Some("https://lms.example/li/1".into()), class_list: None }
    }

    #[tokio::test]
    async fn the_gradebook_gets_a_learners_best() {
        let (db, _, _, ada) = setup().await;
        db.open_lti_link(&ada, &offers()).await.unwrap();
        let due = async || db.due_lti_grades(now() + Duration::from_secs(1), 10).await.unwrap();

        db.save_lti_progress(&ada, &result(false, Some(90.0))).await.unwrap();
        assert_eq!(due().await, [], "not before they finish");
        db.save_lti_progress(&ada, &result(true, Some(60.0))).await.unwrap();
        let first = due().await.remove(0);
        assert_eq!((first.score, first.learner.as_str(), first.gradebook.as_str()), (Some(60.0), "u1", "https://lms.example/li/1"));
        db.lti_grade_sent(&first).await.unwrap();
        assert_eq!(due().await, []);

        // Again: worse, the same, and unscored change nothing.
        for score in [Some(40.0), Some(60.0), None] {
            db.save_lti_progress(&ada, &result(true, score)).await.unwrap();
            assert_eq!(due().await, [], "{score:?}");
        }
        db.save_lti_progress(&ada, &result(true, Some(80.0))).await.unwrap();
        let second = due().await.remove(0);
        assert_eq!(second.score, Some(80.0));
        assert!(second.changed_at > first.changed_at);
        // Better still while that one is on its way: it isn't lost.
        db.save_lti_progress(&ada, &result(true, Some(100.0))).await.unwrap();
        db.lti_grade_sent(&second).await.unwrap();
        db.lti_grade_failed(&second, "late news", None).await.unwrap();
        assert_eq!(due().await[0].score, Some(100.0));

        // A teacher trying it out, someone unnamed, and a course with no score.
        db.save_lti_progress(&LtiSession { learner: Some("t".into()), instructor: true, ..ada.clone() }, &result(true, Some(100.0))).await.unwrap();
        db.save_lti_progress(&LtiSession { learner: None, ..ada.clone() }, &result(true, Some(100.0))).await.unwrap();
        db.save_lti_progress(&LtiSession { learner: Some("u3".into()), ..ada.clone() }, &result(true, None)).await.unwrap();
        let mut who: Vec<_> = due().await.into_iter().map(|g| (g.learner, g.score)).collect();
        who.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(who, [("u1".to_owned(), Some(100.0)), ("u3".to_owned(), None)]);
    }

    #[tokio::test]
    async fn a_grade_waits_for_an_lms_that_can_take_it() {
        let (db, tenant, one, ada) = setup().await;
        let soon = now() + Duration::from_secs(5);
        let shut = NewLtiPlatform { token_url: String::new(), ..lms("Canvas", "one") };
        db.update_lti_platform(&tenant, &one.id, shut).await.unwrap();
        db.open_lti_link(&ada, &LtiServices::default()).await.unwrap();
        db.save_lti_progress(&ada, &result(true, Some(50.0))).await.unwrap();
        assert_eq!(db.due_lti_grades(soon, 10).await.unwrap(), [], "no column");
        db.open_lti_link(&ada, &offers()).await.unwrap();
        // A launch that doesn't mention it doesn't take it away.
        db.open_lti_link(&ada, &LtiServices::default()).await.unwrap();
        assert_eq!(db.due_lti_grades(soon, 10).await.unwrap(), [], "no way in");
        db.update_lti_platform(&tenant, &one.id, lms("Canvas", "one")).await.unwrap();
        let g = db.due_lti_grades(soon, 10).await.unwrap().remove(0);

        let class = db.lti_classes(&tenant, &one.id).await.unwrap().remove(0);
        let state = async || db.lti_learners(&class.id).await.unwrap()[0].grade.clone().unwrap();
        assert_eq!(state().await, GradeState::Waiting(None));
        db.lti_grade_failed(&g, "it answered 500", Some(soon + Duration::from_secs(60))).await.unwrap();
        assert_eq!(state().await, GradeState::Waiting(Some("it answered 500".into())));
        assert_eq!(db.due_lti_grades(soon, 10).await.unwrap(), []);
        db.lti_grade_failed(&g, "it answered 403", None).await.unwrap();
        assert_eq!(state().await, GradeState::Failed("it answered 403".into()));
        // Saving how the LMS is connected tries again, but not what has arrived.
        db.update_lti_platform(&tenant, &one.id, lms("Canvas", "one")).await.unwrap();
        let g = db.due_lti_grades(soon, 10).await.unwrap().remove(0);
        assert_eq!(g.attempts, 0);
        db.lti_grade_sent(&g).await.unwrap();
        db.update_lti_platform(&tenant, &one.id, lms("Canvas", "one")).await.unwrap();
        assert_eq!((state().await, db.due_lti_grades(soon, 10).await.unwrap()), (GradeState::Sent, vec![]));
    }

    #[tokio::test]
    async fn a_class_shows_who_started_and_who_finished() {
        let (db, tenant, one, ada) = setup().await;
        let other = db.create_tenant("Other", "other").await.unwrap().id;
        let bob = LtiSession { learner: Some("u2".into()), name: None, ..ada.clone() };
        let teacher = LtiSession { learner: Some("t".into()), name: Some("Zed".into()), instructor: true, ..ada.clone() };
        db.open_lti_link(&LtiSession { context_title: Some("Biology".into()), ..ada.clone() }, &offers()).await.unwrap();
        db.open_lti_link(&LtiSession { resource_link: "link-b".into(), ..ada.clone() }, &offers()).await.unwrap();
        db.save_lti_progress(&ada, &result(true, Some(70.0))).await.unwrap();
        // Taking it again doesn't undo having finished.
        db.save_lti_progress(&ada, &result(false, Some(10.0))).await.unwrap();
        db.save_lti_progress(&bob, &result(false, Some(20.0))).await.unwrap();
        db.save_lti_progress(&teacher, &result(true, None)).await.unwrap();

        let all = db.lti_classes(&tenant, &one.id).await.unwrap();
        let class = all.iter().find(|c| c.title.as_deref() == Some("Biology")).unwrap();
        assert_eq!((all.len(), class.course_title.as_str(), class.started, class.finished), (2, "T", 2, 1));
        assert_eq!(&db.lti_class(&tenant, &class.id).await.unwrap(), class);
        assert!(matches!(db.lti_class(&other, &class.id).await, Err(StoreError::NotFound)));
        assert_eq!(db.lti_classes(&other, &one.id).await.unwrap(), []);
        let who: Vec<_> = db.lti_learners(&class.id).await.unwrap().into_iter().map(|l| (l.learner, l.finished, l.score, l.instructor)).collect();
        assert_eq!(who, [("u2".into(), false, Some(20.0), false), ("u1".into(), true, Some(70.0), false), ("t".into(), true, None, true)]);

        db.remove_lti_platform(&tenant, &one.id).await.unwrap();
        assert!(matches!(db.lti_class(&tenant, &class.id).await, Err(StoreError::NotFound)));
    }

    #[tokio::test]
    async fn each_lms_has_a_key_and_the_first_kept_stays() {
        let (db, tenant, one, _) = setup().await;
        let two = db.add_lti_platform(&tenant, lms("Two", "two")).await.unwrap();
        assert_eq!(db.lti_key(&one.id).await.unwrap(), None);
        assert_eq!(db.keep_lti_key(&one.id, b"one").await.unwrap(), b"one");
        assert_eq!(db.keep_lti_key(&one.id, b"other").await.unwrap(), b"one");
        assert_eq!(db.keep_lti_key(&two.id, b"two").await.unwrap(), b"two");
        db.remove_lti_platform(&tenant, &one.id).await.unwrap();
        assert_eq!(db.lti_key(&one.id).await.unwrap(), None);
        assert!(matches!(db.keep_lti_key(&one.id, b"late").await, Err(StoreError::NotFound)));
    }

    #[tokio::test]
    async fn a_sign_in_clears_away_those_that_ran_out() {
        let (db, _, one, _) = setup().await;
        for n in 0..3 {
            db.start_lti_login(&one.id, &format!("old{n}"), &login("n"), now() - Duration::from_secs(1)).await.unwrap();
        }
        db.start_lti_login(&one.id, "new", &login("n"), now() + Duration::from_secs(60)).await.unwrap();
        let conn = db.conn().await;
        let mut rows = conn.query("SELECT COUNT(*) FROM lti_logins", ()).await.unwrap();
        assert_eq!(rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(), 1);
    }

    #[tokio::test]
    async fn learners_are_counted_and_can_fill_no_more_than_the_quota() {
        let (db, tenant, one, ada) = setup().await;
        let soon = now() + Duration::from_secs(60);
        let used = async || db.storage_used(&tenant).await.unwrap();
        let place = |size: usize| LtiProgress { state: "a".repeat(size), completed: true, passed: None, score: None };
        let empty = used().await;
        db.open_lti_link(&ada, &offers()).await.unwrap();
        db.create_lti_session("t1", &ada, soon).await.unwrap();
        let opened = used().await;
        assert!(opened > empty + 700);
        db.save_lti_progress(&ada, &place(1000)).await.unwrap();
        assert!(used().await >= opened + 1300);
        let before = used().await;
        db.save_lti_progress(&ada, &place(400)).await.unwrap();
        db.open_lti_link(&ada, &offers()).await.unwrap();
        assert_eq!(used().await, before - 600, "a change counts once");

        // Courses fill the quota: that alone stops no learner.
        db.set_storage_quota(3000);
        db.save_lti_progress(&ada, &place(500)).await.unwrap();
        // Learners do.
        let bob = LtiSession { learner: Some("u2".into()), ..ada.clone() };
        assert!(matches!(db.save_lti_progress(&bob, &place(5000)).await, Err(StoreError::StorageFull { .. })));
        assert!(db.lti_progress(&bob).await.unwrap().is_none(), "nothing is kept");
        let grades = db.due_lti_grades(soon, 10).await.unwrap();
        assert_eq!(grades.len(), 1);
        db.set_storage_quota(1);
        assert!(matches!(db.create_lti_session("t2", &ada, soon).await, Err(StoreError::StorageFull { .. })));
        assert!(matches!(db.open_lti_link(&LtiSession { resource_link: "b".into(), ..ada.clone() }, &offers()).await, Err(StoreError::StorageFull { .. })));
        // One who takes no more room than before still can.
        db.save_lti_progress(&ada, &place(500)).await.unwrap();
        db.open_lti_link(&ada, &offers()).await.unwrap();

        db.remove_lti_platform(&tenant, &one.id).await.unwrap();
        assert_eq!(used().await, empty, "all of it goes with the LMS");
    }
}
