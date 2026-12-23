//! Review links and comments.
//!
//! A review link lets one outside reviewer, who has no account, play one
//! revision of a course and comment on it. The link's secret token is shown
//! once, when the link is made; only its SHA-256 is kept, so a lost link is
//! replaced with [`ReviewStore::renew_review_link`], never looked up.
//!
//! A comment is about a slide (or the whole course), optionally pinned to a
//! point on it, and is written either through a link or by a member. Replies
//! answer a top-level comment; a thread is resolved as a whole by resolving
//! its first comment.

use async_trait::async_trait;
use scormcraft_core::review::Reaction;
use scormcraft_core::{now, Id, Timestamp, Validator};
use serde::{Deserialize, Serialize};

use crate::rows::{db_time, parse_id, parse_time};
use crate::{normalize_email, Database, Result, StoreError, User};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewLink {
    pub id: Id,
    pub tenant_id: Id,
    pub course_id: Id,
    /// The revision the reviewer sees, whatever is saved after it.
    pub revision: u64,
    pub reviewer_name: String,
    pub reviewer_email: String,
    pub created_by: Id,
    pub created_at: Timestamp,
    pub expires_at: Timestamp,
    pub revoked_at: Option<Timestamp>,
    /// Comments written through the link, replies included.
    pub comments: u64,
}

impl ReviewLink {
    /// Not withdrawn and not expired.
    pub fn is_live(&self) -> bool {
        self.revoked_at.is_none() && self.expires_at > now()
    }
}

/// A link about to be stored. `token_hash` is `scormcraft_auth::token_hash` of
/// the token handed to the reviewer.
#[derive(Debug, Clone)]
pub struct NewReviewLink<'a> {
    pub course: &'a Id,
    pub revision: u64,
    pub reviewer_name: &'a str,
    pub reviewer_email: &'a str,
    pub created_by: &'a Id,
    pub token_hash: &'a str,
    pub expires_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: Id,
    pub course_id: Id,
    /// The revision the comment was written against.
    pub revision: u64,
    /// The slide it is about; `None` is the course as a whole.
    pub slide_id: Option<Id>,
    /// Where on the slide it points, as fractions of the slide's width and
    /// height from its top-left corner.
    pub x: Option<f64>,
    pub y: Option<f64>,
    /// The comment this one replies to.
    pub parent_id: Option<Id>,
    /// Written by the reviewer holding this link...
    pub link_id: Option<Id>,
    /// ...or by this member.
    pub user_id: Option<Id>,
    pub author_name: String,
    pub body: String,
    pub created_at: Timestamp,
    /// When the thread was resolved; only on a top-level comment.
    pub resolved_at: Option<Timestamp>,
}

/// Who is writing a comment.
#[derive(Debug, Clone, Copy)]
pub enum Author<'a> {
    Reviewer(&'a ReviewLink),
    Member(&'a User),
}

/// What a comment says and where. `revision` is the course revision it is
/// written against.
#[derive(Debug, Clone, Default)]
pub struct NewComment {
    pub revision: u64,
    pub slide_id: Option<Id>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub parent_id: Option<Id>,
    pub body: String,
    /// When it was written, if not now: a comment imported from a review
    /// file keeps the time its reviewer wrote it.
    pub created_at: Option<Timestamp>,
}

/// A course's comment counts for one member.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentCounts {
    pub course_id: Id,
    /// Threads not yet resolved.
    pub open: u64,
    /// Comments by anyone else since the member last looked.
    pub unseen: u64,
}

/// The most reactions one course holds.
pub const MAX_REACTIONS_PER_COURSE: u64 = 10_000;
/// The most of them that are one person's (or one review link's), so nobody
/// can use up everyone's.
pub const MAX_REACTIONS_PER_PERSON: u64 = 500;

/// How many people gave one reaction to one comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactionTally {
    pub comment_id: Id,
    pub reaction: Reaction,
    pub count: u64,
    /// The person asking is one of them.
    pub mine: bool,
}

/// Who a reaction belongs to, as stored.
fn reactor(author: Author<'_>) -> String {
    match author {
        Author::Reviewer(l) => format!("l:{}", l.id),
        Author::Member(u) => format!("u:{}", u.id),
    }
}

/// Scoped to a tenant like [`crate::CourseStore`]: another tenant's course,
/// link or comment is indistinguishable from a missing one.
#[async_trait]
pub trait ReviewStore: Send + Sync {
    async fn create_review_link(&self, tenant: &Id, link: NewReviewLink<'_>) -> Result<ReviewLink>;
    /// A course's links, newest first, withdrawn and expired ones included.
    async fn review_links(&self, tenant: &Id, course: &Id) -> Result<Vec<ReviewLink>>;
    async fn review_link(&self, tenant: &Id, course: &Id, link: &Id) -> Result<ReviewLink>;
    /// Withdraw a link. Its comments stay.
    async fn revoke_review_link(&self, tenant: &Id, course: &Id, link: &Id) -> Result<ReviewLink>;
    /// Give a link a new token and expiry; the old token stops working. A
    /// withdrawn link comes back.
    async fn renew_review_link(&self, tenant: &Id, course: &Id, link: &Id, token_hash: &str, expires_at: Timestamp)
        -> Result<ReviewLink>;
    /// The live link with this token, on a course that still exists.
    /// `NotFound` for an unknown, expired or withdrawn one.
    async fn live_review_link(&self, token_hash: &str) -> Result<ReviewLink>;

    async fn add_comment(&self, tenant: &Id, course: &Id, author: Author<'_>, comment: NewComment) -> Result<Comment>;
    async fn get_comment(&self, tenant: &Id, course: &Id, id: &Id) -> Result<Comment>;
    /// Every comment on a course, oldest first.
    async fn comments(&self, tenant: &Id, course: &Id) -> Result<Vec<Comment>>;
    /// The threads a reviewer started, with every reply in them, oldest first.
    async fn link_threads(&self, link: &ReviewLink) -> Result<Vec<Comment>>;
    /// Resolve or reopen a thread, by its top-level comment.
    async fn set_resolved(&self, tenant: &Id, course: &Id, id: &Id, resolved: bool) -> Result<Comment>;

    /// Add (`on`) or take back one reaction of a person's on a comment. Giving
    /// the same reaction twice is the same as once. A reviewer can only react
    /// inside the threads they started; any other comment is `NotFound`.
    async fn set_reaction(&self, tenant: &Id, course: &Id, comment: &Id, who: Author<'_>, reaction: Reaction, on: bool)
        -> Result<()>;
    /// Every reaction on a course's comments, counted, and whether `viewer`
    /// gave each one.
    async fn reactions(&self, tenant: &Id, course: &Id, viewer: Author<'_>) -> Result<Vec<ReactionTally>>;

    /// The member has now seen the course's comments.
    async fn mark_seen(&self, tenant: &Id, course: &Id, user: &Id) -> Result<()>;
    /// Counts for each live course with comments.
    async fn comment_counts(&self, tenant: &Id, user: &Id) -> Result<Vec<CommentCounts>>;
    /// Who builds the course and is told about its comments: members who
    /// can edit and have saved it or shared it for review. When there are
    /// none, the organisation's owners.
    async fn course_builders(&self, tenant: &Id, course: &Id) -> Result<Vec<User>>;
}

const LINK_COLUMNS: &str = "l.id, l.tenant_id, l.course_id, l.revision, l.reviewer_name, l.reviewer_email, l.created_by,
    l.created_at, l.expires_at, l.revoked_at,
    (SELECT COUNT(*) FROM review_comments c WHERE c.link_id = l.id)";

fn link_from(row: &libsql::Row) -> Result<ReviewLink> {
    Ok(ReviewLink {
        id: parse_id(row.get(0)?)?,
        tenant_id: parse_id(row.get(1)?)?,
        course_id: parse_id(row.get(2)?)?,
        revision: row.get(3)?,
        reviewer_name: row.get(4)?,
        reviewer_email: row.get(5)?,
        created_by: parse_id(row.get(6)?)?,
        created_at: parse_time(row.get(7)?)?,
        expires_at: parse_time(row.get(8)?)?,
        revoked_at: row.get::<Option<String>>(9)?.map(parse_time).transpose()?,
        comments: row.get(10)?,
    })
}

const COMMENT_COLUMNS: &str =
    "id, course_id, revision, slide_id, x, y, parent_id, link_id, user_id, author_name, body, created_at, resolved_at";

fn comment_from(row: &libsql::Row) -> Result<Comment> {
    let id = |i: i32| -> Result<Option<Id>> { row.get::<Option<String>>(i)?.map(parse_id).transpose() };
    Ok(Comment {
        id: parse_id(row.get(0)?)?,
        course_id: parse_id(row.get(1)?)?,
        revision: row.get(2)?,
        slide_id: id(3)?,
        x: row.get(4)?,
        y: row.get(5)?,
        parent_id: id(6)?,
        link_id: id(7)?,
        user_id: id(8)?,
        author_name: row.get(9)?,
        body: row.get(10)?,
        created_at: parse_time(row.get(11)?)?,
        resolved_at: row.get::<Option<String>>(12)?.map(parse_time).transpose()?,
    })
}

async fn collect<T>(mut rows: libsql::Rows, f: impl Fn(&libsql::Row) -> Result<T>) -> Result<Vec<T>> {
    let mut out = Vec::new();
    while let Some(r) = rows.next().await? {
        out.push(f(&r)?);
    }
    Ok(out)
}

async fn course_exists(conn: &libsql::Connection, tenant: &Id, course: &Id) -> Result<()> {
    let mut rows = conn
        .query(
            "SELECT 1 FROM courses WHERE tenant_id = ?1 AND id = ?2 AND deleted_at IS NULL",
            [tenant.as_str(), course.as_str()],
        )
        .await?;
    rows.next().await?.map(|_| ()).ok_or(StoreError::NotFound)
}

async fn link_by_id(conn: &libsql::Connection, tenant: &Id, course: &Id, link: &Id) -> Result<ReviewLink> {
    let mut rows = conn
        .query(
            &format!("SELECT {LINK_COLUMNS} FROM review_links l WHERE l.tenant_id = ?1 AND l.course_id = ?2 AND l.id = ?3"),
            [tenant.as_str(), course.as_str(), link.as_str()],
        )
        .await?;
    link_from(&rows.next().await?.ok_or(StoreError::NotFound)?)
}

async fn comment_by_id(conn: &libsql::Connection, tenant: &Id, course: &Id, id: &Id) -> Result<Comment> {
    let mut rows = conn
        .query(
            &format!("SELECT {COMMENT_COLUMNS} FROM review_comments WHERE tenant_id = ?1 AND course_id = ?2 AND id = ?3"),
            [tenant.as_str(), course.as_str(), id.as_str()],
        )
        .await?;
    comment_from(&rows.next().await?.ok_or(StoreError::NotFound)?)
}

/// A pin coordinate: absent, or a fraction of the slide.
fn check_fraction(v: &mut Validator, field: &str, value: Option<f64>) {
    if value.is_some_and(|f| !(0.0..=1.0).contains(&f)) {
        v.error(field, "must be between 0 and 1");
    }
}

#[async_trait]
impl ReviewStore for Database {
    async fn create_review_link(&self, tenant: &Id, link: NewReviewLink<'_>) -> Result<ReviewLink> {
        let mut v = Validator::default();
        let cleaned = scormcraft_core::text::clean_text(link.reviewer_name);
        let name = cleaned.as_str();
        v.len_between("name", name, 1, scormcraft_core::limits::MAX_NAME);
        let email = normalize_email(link.reviewer_email);
        if email.is_none() {
            v.error("email", "is not a valid email address");
        }
        v.finish()?;
        let id = Id::new();
        let conn = self.conn().await;
        course_exists(&conn, tenant, link.course).await?;
        conn.execute(
            "INSERT INTO review_links (id, tenant_id, course_id, revision, token_hash, reviewer_name, reviewer_email,
                                       created_by, created_at, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            libsql::params![
                id.as_str(),
                tenant.as_str(),
                link.course.as_str(),
                link.revision,
                link.token_hash,
                name,
                email.expect("validated"),
                link.created_by.as_str(),
                db_time(now()),
                db_time(link.expires_at)
            ],
        )
        .await?;
        link_by_id(&conn, tenant, link.course, &id).await
    }

    async fn review_links(&self, tenant: &Id, course: &Id) -> Result<Vec<ReviewLink>> {
        let conn = self.conn().await;
        course_exists(&conn, tenant, course).await?;
        let rows = conn
            .query(
                &format!(
                    "SELECT {LINK_COLUMNS} FROM review_links l WHERE l.tenant_id = ?1 AND l.course_id = ?2
                     ORDER BY l.created_at DESC, l.id DESC"
                ),
                [tenant.as_str(), course.as_str()],
            )
            .await?;
        collect(rows, link_from).await
    }

    async fn review_link(&self, tenant: &Id, course: &Id, link: &Id) -> Result<ReviewLink> {
        link_by_id(&*self.conn().await, tenant, course, link).await
    }

    async fn revoke_review_link(&self, tenant: &Id, course: &Id, link: &Id) -> Result<ReviewLink> {
        let conn = self.conn().await;
        conn.execute(
            "UPDATE review_links SET revoked_at = COALESCE(revoked_at, ?1) WHERE tenant_id = ?2 AND course_id = ?3 AND id = ?4",
            libsql::params![db_time(now()), tenant.as_str(), course.as_str(), link.as_str()],
        )
        .await?;
        link_by_id(&conn, tenant, course, link).await
    }

    async fn renew_review_link(
        &self,
        tenant: &Id,
        course: &Id,
        link: &Id,
        token_hash: &str,
        expires_at: Timestamp,
    ) -> Result<ReviewLink> {
        let conn = self.conn().await;
        course_exists(&conn, tenant, course).await?;
        let n = conn
            .execute(
                "UPDATE review_links SET token_hash = ?1, expires_at = ?2, revoked_at = NULL
                 WHERE tenant_id = ?3 AND course_id = ?4 AND id = ?5",
                libsql::params![token_hash, db_time(expires_at), tenant.as_str(), course.as_str(), link.as_str()],
            )
            .await?;
        if n == 0 {
            return Err(StoreError::NotFound);
        }
        link_by_id(&conn, tenant, course, link).await
    }

    async fn live_review_link(&self, token_hash: &str) -> Result<ReviewLink> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                &format!(
                    "SELECT {LINK_COLUMNS} FROM review_links l
                     JOIN courses c ON c.tenant_id = l.tenant_id AND c.id = l.course_id AND c.deleted_at IS NULL
                     WHERE l.token_hash = ?1"
                ),
                [token_hash],
            )
            .await?;
        let link = link_from(&rows.next().await?.ok_or(StoreError::NotFound)?)?;
        if link.is_live() { Ok(link) } else { Err(StoreError::NotFound) }
    }

    async fn add_comment(&self, tenant: &Id, course: &Id, author: Author<'_>, c: NewComment) -> Result<Comment> {
        let mut v = Validator::default();
        // However a comment arrives, it is plain text: no control or bidi characters.
        let cleaned = scormcraft_core::text::clean_text(&c.body);
        let body = cleaned.as_str();
        v.len_between("body", body, 1, scormcraft_core::limits::MAX_TEXT);
        check_fraction(&mut v, "x", c.x);
        check_fraction(&mut v, "y", c.y);
        if c.x.is_some() != c.y.is_some() {
            v.error("x", "a pin needs both x and y");
        }
        if c.x.is_some() && c.slide_id.is_none() {
            v.error("slideId", "a pin needs the slide it is on");
        }
        v.finish()?;

        let conn = self.conn().await;
        course_exists(&conn, tenant, course).await?;
        if let Author::Reviewer(link) = author {
            if (&link.tenant_id, &link.course_id) != (tenant, course) {
                return Err(StoreError::NotFound);
            }
        }
        // A reply answers a thread's first comment, and a reviewer may only
        // answer threads they started.
        if let Some(parent) = &c.parent_id {
            let p = match comment_by_id(&conn, tenant, course, parent).await {
                Ok(p) => Some(p),
                Err(StoreError::NotFound) => None,
                Err(e) => return Err(e),
            };
            let ok = match (&p, author) {
                (Some(p), _) if p.parent_id.is_some() => false,
                (Some(p), Author::Reviewer(link)) => p.link_id.as_ref() == Some(&link.id),
                (Some(_), Author::Member(_)) => true,
                (None, _) => false,
            };
            if !ok {
                let mut v = Validator::default();
                v.error("parentId", "is not a thread you can reply to");
                v.finish()?;
            }
        }
        let comment = Comment {
            id: Id::new(),
            course_id: course.clone(),
            revision: c.revision,
            slide_id: c.slide_id,
            x: c.x,
            y: c.y,
            parent_id: c.parent_id,
            link_id: match author {
                Author::Reviewer(l) => Some(l.id.clone()),
                Author::Member(_) => None,
            },
            user_id: match author {
                Author::Member(u) => Some(u.id.clone()),
                Author::Reviewer(_) => None,
            },
            author_name: scormcraft_core::text::clean_text(match author {
                Author::Reviewer(l) => &l.reviewer_name,
                Author::Member(u) => &u.name,
            }),
            body: body.to_owned(),
            created_at: c.created_at.map_or_else(now, |t| t.min(now())),
            resolved_at: None,
        };
        let id_text = |id: &Option<Id>| id.as_ref().map(|i| i.to_string());
        conn.execute(
            &format!("INSERT INTO review_comments (tenant_id, {COMMENT_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, NULL)"),
            libsql::params![
                tenant.as_str(),
                comment.id.as_str(),
                course.as_str(),
                comment.revision,
                id_text(&comment.slide_id),
                comment.x,
                comment.y,
                id_text(&comment.parent_id),
                id_text(&comment.link_id),
                id_text(&comment.user_id),
                comment.author_name.as_str(),
                comment.body.as_str(),
                db_time(comment.created_at)
            ],
        )
        .await?;
        Ok(comment)
    }

    async fn get_comment(&self, tenant: &Id, course: &Id, id: &Id) -> Result<Comment> {
        comment_by_id(&*self.conn().await, tenant, course, id).await
    }

    async fn comments(&self, tenant: &Id, course: &Id) -> Result<Vec<Comment>> {
        let conn = self.conn().await;
        course_exists(&conn, tenant, course).await?;
        let rows = conn
            .query(
                &format!(
                    "SELECT {COMMENT_COLUMNS} FROM review_comments WHERE tenant_id = ?1 AND course_id = ?2
                     ORDER BY created_at, id"
                ),
                [tenant.as_str(), course.as_str()],
            )
            .await?;
        collect(rows, comment_from).await
    }

    async fn link_threads(&self, link: &ReviewLink) -> Result<Vec<Comment>> {
        let conn = self.conn().await;
        let rows = conn
            .query(
                &format!(
                    "SELECT {COMMENT_COLUMNS} FROM review_comments
                     WHERE tenant_id = ?1 AND course_id = ?2 AND (link_id = ?3 OR parent_id IN
                         (SELECT id FROM review_comments WHERE link_id = ?3 AND parent_id IS NULL))
                     ORDER BY created_at, id"
                ),
                [link.tenant_id.as_str(), link.course_id.as_str(), link.id.as_str()],
            )
            .await?;
        collect(rows, comment_from).await
    }

    async fn set_resolved(&self, tenant: &Id, course: &Id, id: &Id, resolved: bool) -> Result<Comment> {
        let conn = self.conn().await;
        let c = comment_by_id(&conn, tenant, course, id).await?;
        if c.parent_id.is_some() {
            let mut v = Validator::default();
            v.error("comment", "is a reply; resolve the thread's first comment");
            v.finish()?;
        }
        let at = resolved.then(|| db_time(now()));
        conn.execute(
            "UPDATE review_comments SET resolved_at = ?1 WHERE tenant_id = ?2 AND course_id = ?3 AND id = ?4",
            libsql::params![at, tenant.as_str(), course.as_str(), id.as_str()],
        )
        .await?;
        comment_by_id(&conn, tenant, course, id).await
    }

    async fn set_reaction(&self, tenant: &Id, course: &Id, comment: &Id, who: Author<'_>, reaction: Reaction, on: bool) -> Result<()> {
        let conn = self.conn().await;
        course_exists(&conn, tenant, course).await?;
        if let Author::Reviewer(link) = who {
            if (&link.tenant_id, &link.course_id) != (tenant, course) {
                return Err(StoreError::NotFound);
            }
        }
        let c = comment_by_id(&conn, tenant, course, comment).await?;
        if let Author::Reviewer(link) = who {
            let root = match &c.parent_id {
                Some(p) => comment_by_id(&conn, tenant, course, p).await?,
                None => c.clone(),
            };
            if root.link_id.as_ref() != Some(&link.id) {
                return Err(StoreError::NotFound);
            }
        }
        if on {
            // Bounded, so a link or a script can't grow a course's reactions without end.
            let mut rows = conn
                .query(
                    "SELECT COUNT(*), COALESCE(SUM(reactor = ?3), 0) FROM review_reactions WHERE tenant_id = ?1 AND course_id = ?2",
                    libsql::params![tenant.as_str(), course.as_str(), reactor(who)],
                )
                .await?;
            let (held, theirs): (u64, u64) = match rows.next().await? {
                Some(r) => (r.get(0)?, r.get(1)?),
                None => (0, 0),
            };
            drop(rows);
            if theirs >= MAX_REACTIONS_PER_PERSON {
                let mut v = Validator::default();
                v.error("reaction", "you have added as many reactions to this course as one person can");
                v.finish()?;
            }
            if held >= MAX_REACTIONS_PER_COURSE {
                let mut v = Validator::default();
                v.error("reaction", "this course has as many reactions as it can hold");
                v.finish()?;
            }
            conn.execute(
                "INSERT OR IGNORE INTO review_reactions (tenant_id, course_id, comment_id, reactor, reaction, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                libsql::params![tenant.as_str(), course.as_str(), comment.as_str(), reactor(who), reaction.as_str(), db_time(now())],
            )
            .await?;
        } else {
            conn.execute(
                "DELETE FROM review_reactions WHERE tenant_id = ?1 AND course_id = ?2 AND comment_id = ?3 AND reactor = ?4 AND reaction = ?5",
                libsql::params![tenant.as_str(), course.as_str(), comment.as_str(), reactor(who), reaction.as_str()],
            )
            .await?;
        }
        Ok(())
    }

    async fn reactions(&self, tenant: &Id, course: &Id, viewer: Author<'_>) -> Result<Vec<ReactionTally>> {
        let conn = self.conn().await;
        course_exists(&conn, tenant, course).await?;
        let rows = conn
            .query(
                "SELECT comment_id, reaction, COUNT(*), SUM(reactor = ?3) FROM review_reactions
                 WHERE tenant_id = ?1 AND course_id = ?2 GROUP BY comment_id, reaction ORDER BY comment_id, reaction",
                libsql::params![tenant.as_str(), course.as_str(), reactor(viewer)],
            )
            .await?;
        let all = collect(rows, |r| Ok((parse_id(r.get(0)?)?, r.get::<String>(1)?, r.get::<u64>(2)?, r.get::<u64>(3)? > 0))).await?;
        // A name this build doesn't know (written by a newer one) is skipped.
        Ok(all
            .into_iter()
            .filter_map(|(comment_id, name, count, mine)| Reaction::parse(&name).map(|reaction| ReactionTally { comment_id, reaction, count, mine }))
            .collect())
    }

    async fn mark_seen(&self, tenant: &Id, course: &Id, user: &Id) -> Result<()> {
        let conn = self.conn().await;
        course_exists(&conn, tenant, course).await?;
        conn.execute(
            "INSERT INTO review_seen (tenant_id, course_id, user_id, seen_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (tenant_id, course_id, user_id) DO UPDATE SET seen_at = excluded.seen_at",
            libsql::params![tenant.as_str(), course.as_str(), user.as_str(), db_time(now())],
        )
        .await?;
        Ok(())
    }

    async fn comment_counts(&self, tenant: &Id, user: &Id) -> Result<Vec<CommentCounts>> {
        let conn = self.conn().await;
        let rows = conn
            .query(
                "SELECT c.course_id,
                        SUM(c.parent_id IS NULL AND c.resolved_at IS NULL),
                        SUM((c.user_id IS NULL OR c.user_id <> ?2) AND (s.seen_at IS NULL OR c.created_at > s.seen_at))
                 FROM review_comments c
                 JOIN courses k ON k.tenant_id = c.tenant_id AND k.id = c.course_id AND k.deleted_at IS NULL
                 LEFT JOIN review_seen s ON s.tenant_id = c.tenant_id AND s.course_id = c.course_id AND s.user_id = ?2
                 WHERE c.tenant_id = ?1
                 GROUP BY c.course_id ORDER BY c.course_id",
                [tenant.as_str(), user.as_str()],
            )
            .await?;
        collect(rows, |r| Ok(CommentCounts { course_id: parse_id(r.get(0)?)?, open: r.get(1)?, unseen: r.get(2)? })).await
    }

    async fn course_builders(&self, tenant: &Id, course: &Id) -> Result<Vec<User>> {
        let conn = self.conn().await;
        let user = |r: &libsql::Row| -> Result<User> {
            Ok(User { id: parse_id(r.get(0)?)?, email: r.get(1)?, name: r.get(2)?, created_at: parse_time(r.get(3)?)? })
        };
        let rows = conn
            .query(
                "SELECT u.id, u.email, u.name, u.created_at FROM users u
                 JOIN memberships m ON m.user_id = u.id AND m.tenant_id = ?1 AND m.role IN ('owner', 'admin', 'author')
                    AND m.suspended_at IS NULL
                 WHERE u.id IN (SELECT saved_by FROM course_revisions WHERE tenant_id = ?1 AND course_id = ?2)
                    OR u.id IN (SELECT created_by FROM review_links WHERE tenant_id = ?1 AND course_id = ?2)
                 ORDER BY u.email",
                [tenant.as_str(), course.as_str()],
            )
            .await?;
        let builders = collect(rows, user).await?;
        if !builders.is_empty() {
            return Ok(builders);
        }
        let rows = conn
            .query(
                "SELECT u.id, u.email, u.name, u.created_at FROM users u
                 JOIN memberships m ON m.user_id = u.id AND m.tenant_id = ?1 AND m.role = 'owner'
                    AND m.suspended_at IS NULL ORDER BY u.email",
                [tenant.as_str()],
            )
            .await?;
        collect(rows, user).await
    }
}
