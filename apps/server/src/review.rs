//! Review: links that let someone outside the organisation play a course and
//! comment on it, the comments themselves, and the email both sides get.
//!
//! Members share a course from its `review-links` and read and answer its
//! `comments`. A reviewer has no account: their link's token, in the path of
//! every `/review/{token}` request, is the credential. A link shows the
//! revision that was current when it was made, so later edits don't move
//! slides under a reviewer's comments, and it shows a reviewer only the
//! threads they started.
//!
//! A reviewer's comment emails the course's builders
//! (`ReviewStore::course_builders`); a member's reply to a reviewer's thread
//! emails that reviewer.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::Json;
use scormcraft_api::{
    CommentCountsInfo, CommentInfo, CreateReviewLinkRequest, NewCommentRequest, Page, ReactionInfo, RenewReviewLinkRequest, SetReactionRequest,
    ReviewLinkCreated, ReviewLinkInfo, ReviewSession, SetResolvedRequest, MAX_REVIEW_LINK_DAYS, REVIEW_LINK_DAYS,
    REVIEW_PATH,
};
use scormcraft_auth::Permission;
use scormcraft_core::schema::Course;
use scormcraft_core::{now, Id, Timestamp};
use scormcraft_store::{
    Author, Comment, CourseStore, NewComment, NewReviewLink, ReactionTally, ReviewLink, ReviewStore, StoreError, TenantStore, UserStore,
};

use crate::auth::Authed;
use crate::error::{ApiError, ApiPath as Path, ApiResult, JsonBody};
use crate::limit::ClientIp;
use crate::mail::Email;
use crate::{created, tenant_path, AppState};

fn link_info(l: &ReviewLink) -> ReviewLinkInfo {
    ReviewLinkInfo {
        id: l.id.clone(),
        revision: l.revision,
        reviewer_name: l.reviewer_name.clone(),
        reviewer_email: l.reviewer_email.clone(),
        created_by: l.created_by.clone(),
        created_at: l.created_at,
        expires_at: l.expires_at,
        revoked_at: l.revoked_at,
        live: l.is_live(),
        comments: l.comments,
    }
}

/// `for_member` adds which link a comment came through; a reviewer isn't
/// told about other links.
fn comment_info(c: Comment, for_member: bool) -> CommentInfo {
    CommentInfo {
        id: c.id,
        revision: c.revision,
        slide_id: c.slide_id,
        x: c.x,
        y: c.y,
        parent_id: c.parent_id,
        author_name: c.author_name,
        from_reviewer: c.link_id.is_some(),
        link_id: if for_member { c.link_id } else { None },
        body: c.body,
        created_at: c.created_at,
        resolved_at: c.resolved_at,
        reactions: Vec::new(),
    }
}

/// `comment`'s reactions out of a course's tallies.
fn reactions_for(tallies: &[ReactionTally], comment: &Id) -> Vec<ReactionInfo> {
    tallies
        .iter()
        .filter(|t| &t.comment_id == comment)
        .map(|t| ReactionInfo { reaction: t.reaction, count: t.count, mine: t.mine })
        .collect()
}

fn with_reactions(c: Comment, for_member: bool, tallies: &[ReactionTally]) -> CommentInfo {
    let reactions = reactions_for(tallies, &c.id);
    CommentInfo { reactions, ..comment_info(c, for_member) }
}

fn expiry(days: Option<u32>) -> ApiResult<Timestamp> {
    let days = days.unwrap_or(REVIEW_LINK_DAYS);
    if !(1..=MAX_REVIEW_LINK_DAYS).contains(&days) {
        return Err(ApiError::invalid("expiresInDays", format!("must be 1..={MAX_REVIEW_LINK_DAYS}")));
    }
    Ok(now() + chrono::Duration::days(days.into()))
}

pub(crate) fn title(course: &Course) -> String {
    course.metadata.title.resolve(course.metadata.language.as_str(), "en").unwrap_or("Untitled").to_owned()
}

fn slide_name(course: &Course, slide: Option<&Id>) -> Option<String> {
    slide.and_then(|id| course.find_slide(id)).map(|s| s.base.name.clone())
}

/// A comment's slide must be in the course it is written against.
fn check_slide(course: &Course, req: &NewCommentRequest) -> ApiResult<()> {
    match &req.slide_id {
        Some(id) if course.find_slide(id).is_none() => Err(ApiError::invalid("slideId", "is not a slide of this course")),
        _ => Ok(()),
    }
}

fn indent(text: &str) -> String {
    text.lines().map(|l| format!("    {l}")).collect::<Vec<_>>().join("\n")
}

/// The live link behind a token. Anything else is `401`, the same as a bad
/// session: the token is the reviewer's credential.
async fn live(s: &AppState, token: &str) -> ApiResult<ReviewLink> {
    match s.db.live_review_link(&scormcraft_auth::token_hash(token)).await {
        Ok(l) => Ok(l),
        Err(StoreError::NotFound) => Err(ApiError::ReviewLinkInvalid),
        Err(e) => Err(e.into()),
    }
}

/// The media paths of recently shown revisions. A revision never changes,
/// so the answer can't go stale; the cache is emptied when it fills.
#[derive(Default)]
pub struct MediaCache(std::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<std::collections::HashSet<String>>>>);

const MEDIA_CACHE_ENTRIES: usize = 64;

impl MediaCache {
    fn get(&self, key: &str) -> Option<std::sync::Arc<std::collections::HashSet<String>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).get(key).cloned()
    }

    fn put(&self, key: String, paths: std::sync::Arc<std::collections::HashSet<String>>) {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= MEDIA_CACHE_ENTRIES {
            map.clear();
        }
        map.insert(key, paths);
    }
}

/// Count a reviewer's request against its link and its address, before the
/// shared course is read and parsed for it.
fn throttle(s: &AppState, link: &ReviewLink, ip: &str) -> ApiResult<()> {
    s.limits.review_view(link.id.as_str(), ip)
}

/// Email a reviewer their link. False when email isn't set up.
async fn send_link(s: &AppState, link: &ReviewLink, token: &str, from: &str) -> ApiResult<bool> {
    if !s.mailer.sends() {
        return Ok(false);
    }
    let course = s.db.get_revision(&link.tenant_id, &link.course_id, link.revision).await?;
    let org = s.db.get_tenant(&link.tenant_id).await?.name;
    let url = format!("{}{REVIEW_PATH}{token}", s.config.public_url);
    let until = link.expires_at.format("%-d %B %Y");
    let title = title(&course);
    s.mailer.send(Email {
        to: link.reviewer_email.clone(),
        subject: format!("{from} asked you to review “{title}”"),
        text: format!(
            "Hi {name},\n\n{from} at {org} would like your comments on “{title}”.\n\n\
             Open the course here, no account needed:\n{url}\n\n\
             Play through it and use Comment to leave a note on any slide. The link is for you \
             alone and works until {until}.\n",
            name = link.reviewer_name,
        ),
    });
    Ok(true)
}

/// Tell the course's builders about a reviewer's comment.
async fn tell_builders(s: &AppState, link: &ReviewLink, course: &Course, c: &Comment) -> ApiResult<()> {
    let title = title(course);
    let on = slide_name(course, c.slide_id.as_ref()).map(|n| format!(", on the slide “{n}”")).unwrap_or_default();
    let (what, verb) = if c.parent_id.is_some() { ("reply", "replied") } else { ("comment", "commented") };
    let url = format!("{}/courses/{}", s.config.public_url, link.course_id);
    for builder in s.db.course_builders(&link.tenant_id, &link.course_id).await? {
        s.mailer.send(Email {
            to: builder.email,
            subject: format!("{} {verb} on “{title}”", c.author_name),
            text: format!(
                "{who} {verb} on “{title}”{on}:\n\n{body}\n\nSee the {what} and answer it in SCORMCraft (Review, in the top bar):\n{url}\n",
                who = c.author_name,
                body = indent(&c.body),
            ),
        });
    }
    Ok(())
}

/// Tell a reviewer a member answered their thread, if it is theirs and
/// their link still works.
async fn tell_reviewer(s: &AppState, tenant: &Id, course: &Id, thread: &Comment, reply: &Comment) -> ApiResult<()> {
    let Some(link_id) = &thread.link_id else { return Ok(()) };
    let link = s.db.review_link(tenant, course, link_id).await?;
    if !link.is_live() {
        return Ok(());
    }
    let shared = s.db.get_revision(tenant, course, link.revision).await?;
    let title = title(&shared);
    s.mailer.send(Email {
        to: link.reviewer_email,
        subject: format!("{} replied to your comment on “{title}”", reply.author_name),
        text: format!(
            "{who} replied to your comment on “{title}”:\n\n{body}\n\n\
             Open the review link you were sent to see the conversation and answer.\n",
            who = reply.author_name,
            body = indent(&reply.body),
        ),
    });
    Ok(())
}

// ---------------------------------------------------------------------------
// Members
// ---------------------------------------------------------------------------

/// A course's links, newest first. Not paginated: a course is shared with
/// few people.
pub async fn links(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course)): Path<(Id, Id)>,
) -> ApiResult<Json<Page<ReviewLinkInfo>>> {
    authed.require(&s, &tenant, Permission::Publish).await?;
    let items = s.db.review_links(&tenant, &course).await?.iter().map(link_info).collect();
    Ok(Json(Page { items, next_cursor: None }))
}

pub async fn create_link(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course)): Path<(Id, Id)>,
    JsonBody(req): JsonBody<CreateReviewLinkRequest>,
) -> ApiResult<Response> {
    authed.require(&s, &tenant, Permission::Publish).await?;
    let expires_at = expiry(req.expires_in_days)?;
    if s.mailer.sends() && !req.email.trim().is_empty() {
        s.limits.mail(authed.user.id.as_str(), tenant.as_str(), &req.email)?;
    }
    let revision = s.db.get_course(&tenant, &course).await?.revision;
    let token = scormcraft_auth::new_session_token();
    let link = s
        .db
        .create_review_link(
            &tenant,
            NewReviewLink {
                course: &course,
                revision,
                reviewer_name: &req.name,
                reviewer_email: &req.email,
                created_by: &authed.user.id,
                token_hash: &scormcraft_auth::token_hash(&token),
                expires_at,
            },
        )
        .await?;
    let emailed = send_link(&s, &link, &token, &authed.user.name).await?;
    let location = tenant_path(&tenant, &format!("courses/{course}/review-links/{}", link.id));
    created(location, ReviewLinkCreated { link: link_info(&link), path: format!("{REVIEW_PATH}{token}"), token, emailed })
}

pub async fn link(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course, link)): Path<(Id, Id, Id)>,
) -> ApiResult<Json<ReviewLinkInfo>> {
    authed.require(&s, &tenant, Permission::Publish).await?;
    Ok(Json(link_info(&s.db.review_link(&tenant, &course, &link).await?)))
}

/// Withdraw a link. Its comments stay.
pub async fn revoke_link(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course, link)): Path<(Id, Id, Id)>,
) -> ApiResult<StatusCode> {
    authed.require(&s, &tenant, Permission::Publish).await?;
    s.db.revoke_review_link(&tenant, &course, &link).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A new token for a link (the old one stops working), emailed again. For a
/// reviewer who lost theirs, or a withdrawn or expired link. The reviewer
/// still sees the revision first shared; share again for a new round.
pub async fn renew_link(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course, link)): Path<(Id, Id, Id)>,
    JsonBody(req): JsonBody<RenewReviewLinkRequest>,
) -> ApiResult<Json<ReviewLinkCreated>> {
    authed.require(&s, &tenant, Permission::Publish).await?;
    let expires_at = expiry(req.expires_in_days)?;
    if s.mailer.sends() {
        let to = s.db.review_link(&tenant, &course, &link).await?.reviewer_email;
        if !to.trim().is_empty() {
            s.limits.mail(authed.user.id.as_str(), tenant.as_str(), &to)?;
        }
    }
    let token = scormcraft_auth::new_session_token();
    let link = s.db.renew_review_link(&tenant, &course, &link, &scormcraft_auth::token_hash(&token), expires_at).await?;
    let emailed = send_link(&s, &link, &token, &authed.user.name).await?;
    Ok(Json(ReviewLinkCreated { link: link_info(&link), path: format!("{REVIEW_PATH}{token}"), token, emailed }))
}

/// Every comment on the course, oldest first. Not paginated, like slides.
pub async fn comments(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course)): Path<(Id, Id)>,
) -> ApiResult<Json<Page<CommentInfo>>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    let tallies = s.db.reactions(&tenant, &course, Author::Member(&authed.user)).await?;
    let items = s.db.comments(&tenant, &course).await?.into_iter().map(|c| with_reactions(c, true, &tallies)).collect();
    Ok(Json(Page { items, next_cursor: None }))
}

/// A member's comment or reply. A reply to a reviewer's thread emails them.
pub async fn add_comment(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course)): Path<(Id, Id)>,
    JsonBody(req): JsonBody<NewCommentRequest>,
) -> ApiResult<Response> {
    authed.require(&s, &tenant, Permission::Comment).await?;
    s.limits.comment.take(authed.user.id.as_str())?;
    let thread = match &req.parent_id {
        Some(p) => Some(s.db.get_comment(&tenant, &course, p).await.map_err(|e| match e {
            StoreError::NotFound => ApiError::invalid("parentId", "is not a comment on this course"),
            other => other.into(),
        })?),
        None => None,
    };
    // A reply joins its thread's revision; a new comment is about the
    // course as it is now.
    let (revision, against) = match &thread {
        Some(t) => (t.revision, s.db.get_revision(&tenant, &course, t.revision).await?),
        None => {
            let rec = s.db.get_course(&tenant, &course).await?;
            (rec.revision, rec.course)
        }
    };
    check_slide(&against, &req)?;
    let new = NewComment { revision, slide_id: req.slide_id, x: req.x, y: req.y, parent_id: req.parent_id, body: req.body, created_at: None };
    let c = s.db.add_comment(&tenant, &course, Author::Member(&authed.user), new).await?;
    if let Some(t) = &thread {
        tell_reviewer(&s, &tenant, &course, t, &c).await?;
    }
    created(tenant_path(&tenant, &format!("courses/{course}/comments")), comment_info(c, true))
}

pub async fn set_resolved(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course, comment)): Path<(Id, Id, Id)>,
    JsonBody(req): JsonBody<SetResolvedRequest>,
) -> ApiResult<Json<CommentInfo>> {
    authed.require(&s, &tenant, Permission::Comment).await?;
    Ok(Json(comment_info(s.db.set_resolved(&tenant, &course, &comment, req.resolved).await?, true)))
}

/// A member adds or takes back a reaction. Answers with the comment's
/// reactions as they now are.
pub async fn set_reaction(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course, comment)): Path<(Id, Id, Id)>,
    JsonBody(req): JsonBody<SetReactionRequest>,
) -> ApiResult<Json<Vec<ReactionInfo>>> {
    authed.require(&s, &tenant, Permission::Comment).await?;
    s.limits.comment.take(authed.user.id.as_str())?;
    let who = Author::Member(&authed.user);
    s.db.set_reaction(&tenant, &course, &comment, who, req.reaction, req.on).await?;
    Ok(Json(reactions_for(&s.db.reactions(&tenant, &course, who).await?, &comment)))
}

/// The member has read the course's comments: they stop counting as unseen.
pub async fn mark_seen(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course)): Path<(Id, Id)>,
) -> ApiResult<StatusCode> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    s.db.mark_seen(&tenant, &course, &authed.user.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Open and unseen counts for every course with comments.
pub async fn counts(
    State(s): State<AppState>,
    authed: Authed,
    Path(tenant): Path<Id>,
) -> ApiResult<Json<Page<CommentCountsInfo>>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    let items = s
        .db
        .comment_counts(&tenant, &authed.user.id)
        .await?
        .into_iter()
        .map(|c| CommentCountsInfo { course_id: c.course_id, open: c.open, unseen: c.unseen })
        .collect();
    Ok(Json(Page { items, next_cursor: None }))
}

// ---------------------------------------------------------------------------
// Reviewers
// ---------------------------------------------------------------------------

pub async fn session(State(s): State<AppState>, ClientIp(ip): ClientIp, Path(token): Path<String>) -> ApiResult<Json<ReviewSession>> {
    let link = live(&s, &token).await?;
    throttle(&s, &link, &ip)?;
    let course = s.db.get_revision(&link.tenant_id, &link.course_id, link.revision).await?;
    Ok(Json(ReviewSession {
        organization: s.db.get_tenant(&link.tenant_id).await?.name,
        shared_by: s.db.get_user(&link.created_by).await?.name,
        reviewer_name: link.reviewer_name,
        revision: link.revision,
        expires_at: link.expires_at,
        course,
    }))
}

/// The `media/<file>` paths one revision of a course uses.
pub(crate) async fn used_media(s: &AppState, tenant: &Id, course: &Id, revision: u64) -> ApiResult<std::sync::Arc<std::collections::HashSet<String>>> {
    let key = format!("{tenant}/{course}/{revision}");
    if let Some(used) = s.review_media.get(&key) {
        return Ok(used);
    }
    let course = s.db.get_revision(tenant, course, revision).await?;
    // Off the async threads: walking a big course takes a while.
    let used = tokio::task::spawn_blocking(move || {
        scormcraft_export::media_refs(&course).iter().map(|m| m.as_str().to_owned()).collect::<std::collections::HashSet<_>>()
    })
    .await
    .map_err(|e| ApiError::Internal(e.to_string()))?;
    let used = std::sync::Arc::new(used);
    s.review_media.put(key, used.clone());
    Ok(used)
}

/// The shared course's media, as `media/<file>` resolves for members.
pub async fn media(
    State(s): State<AppState>,
    ClientIp(ip): ClientIp,
    Path((token, file)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let link = live(&s, &token).await?;
    throttle(&s, &link, &ip)?;
    // Only the files the shared course uses: a link to one course isn't a
    // key to the rest of the organisation's media.
    let used = used_media(&s, &link.tenant_id, &link.course_id, link.revision).await?;
    let path = format!("media/{file}");
    if !used.contains(&path) {
        return Err(ApiError::NotFound);
    }
    crate::assets::media_file(&s, &link.tenant_id, &file, &headers).await
}

/// The reviewer's own threads, with the replies to them.
pub async fn reviewer_comments(State(s): State<AppState>, ClientIp(ip): ClientIp, Path(token): Path<String>) -> ApiResult<Json<Page<CommentInfo>>> {
    let link = live(&s, &token).await?;
    throttle(&s, &link, &ip)?;
    let tallies = s.db.reactions(&link.tenant_id, &link.course_id, Author::Reviewer(&link)).await?;
    let items = s.db.link_threads(&link).await?.into_iter().map(|c| with_reactions(c, false, &tallies)).collect();
    Ok(Json(Page { items, next_cursor: None }))
}

/// A reviewer's comment or reply, emailed to the course's builders.
pub async fn reviewer_comment(
    State(s): State<AppState>,
    ClientIp(ip): ClientIp,
    Path(token): Path<String>,
    JsonBody(req): JsonBody<NewCommentRequest>,
) -> ApiResult<Response> {
    let link = live(&s, &token).await?;
    throttle(&s, &link, &ip)?;
    s.limits.review_comment.take(link.id.as_str())?;
    let course = s.db.get_revision(&link.tenant_id, &link.course_id, link.revision).await?;
    check_slide(&course, &req)?;
    let new =
        NewComment { revision: link.revision, slide_id: req.slide_id, x: req.x, y: req.y, parent_id: req.parent_id, body: req.body, created_at: None };
    let c = s.db.add_comment(&link.tenant_id, &link.course_id, Author::Reviewer(&link), new).await?;
    tell_builders(&s, &link, &course, &c).await?;
    created(format!("{}{REVIEW_PATH}{token}/comments", scormcraft_api::API_PREFIX), comment_info(c, false))
}

/// A reviewer's reaction, inside their own threads only.
pub async fn reviewer_reaction(
    State(s): State<AppState>,
    ClientIp(ip): ClientIp,
    Path((token, comment)): Path<(String, Id)>,
    JsonBody(req): JsonBody<SetReactionRequest>,
) -> ApiResult<Json<Vec<ReactionInfo>>> {
    let link = live(&s, &token).await?;
    throttle(&s, &link, &ip)?;
    s.limits.review_comment.take(link.id.as_str())?;
    let who = Author::Reviewer(&link);
    s.db.set_reaction(&link.tenant_id, &link.course_id, &comment, who, req.reaction, req.on).await?;
    Ok(Json(reactions_for(&s.db.reactions(&link.tenant_id, &link.course_id, who).await?, &comment)))
}
