//! Typed client for SCORMCraft's HTTP API.
//!
//! In the browser the studio is served from the API's origin, so the
//! HttpOnly session cookie rides along automatically; in the Mac app the
//! server inside the app keeps it (see `crate::http`). Every request carries
//! the CSRF header the server requires on cookie-authenticated writes.

use crate::http::{Req, Resp};
use crate::trf;
use scormcraft_api::{
    AddMemberRequest, CourseApprovals, ReactionInfo, ReviewQueueItem, RevisionDiff, SetApprovalRequest, SetReactionRequest, AssetInfo, ChangePasswordRequest, UpdateAccountRequest, AssetUsage, RevisionInfo, CancelInvitationRequest, CommentCountsInfo, MembersInfo, CommentInfo, CourseResponse, CourseSummary, CreateReviewLinkRequest, ErrorBody,
    GenerateVoiceoverRequest, ListenInfo, ListenResponse, ImportResponse, LoginRequest, Me, NewCommentRequest, Page, RenewReviewLinkRequest, ReviewLinkCreated,
    ReviewLinkInfo, ReviewSession, SessionResponse, SetResolvedRequest, SignupRequest, ThemePackResponse, UpdateCourseRequest,
    VoiceoverResponse, VoicesResponse, API_PREFIX, CSRF_HEADER, MAX_PAGE_SIZE, REVIEW_PATH,
};
use scormcraft_core::review::{ApprovalStatus, Reaction};
use scormcraft_core::schema::Course;
use scormcraft_core::Id;
use serde::de::DeserializeOwned;

#[derive(Debug, Clone, PartialEq)]
pub struct ApiError {
    pub status: u16,
    pub body: ErrorBody,
}

impl ApiError {
    fn network(e: impl std::fmt::Display) -> Self {
        ApiError { status: 0, body: ErrorBody { error: "network".into(), message: e.to_string(), issues: vec![], current_revision: None, notes: vec![] } }
    }

    pub fn is_unauthorized(&self) -> bool {
        self.status == 401
    }

    /// A readable message, including the first few validation issues.
    pub fn describe(&self) -> String {
        let mut s = self.body.message.clone();
        for i in self.body.issues.iter().take(5) {
            s.push_str(&format!("\n{i}"));
        }
        if self.body.issues.len() > 5 {
            s.push('\n');
            s.push_str(&trf!("…and {count} more", count = self.body.issues.len() - 5));
        }
        // A failed import says what it changed on the way; that explains the issues.
        for n in &self.body.notes {
            s.push_str(&format!("\n- {n}"));
        }
        s
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.describe())
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

/// A request with the CSRF header.
fn req(method: &'static str, path: impl Into<String>) -> Req {
    Req::new(method, path).header(CSRF_HEADER, "1")
}

/// The error a failed response describes.
fn failure(res: &Resp) -> ApiError {
    let status = res.status;
    let body = serde_json::from_slice::<ErrorBody>(&res.body).unwrap_or_else(|_| ErrorBody {
        error: "http".into(),
        message: trf!("HTTP {status}", status = status),
        issues: vec![],
        current_revision: None,
        notes: vec![],
    });
    ApiError { status, body }
}

async fn finish<T: DeserializeOwned>(req: Req) -> ApiResult<T> {
    let res = crate::http::send(req).await.map_err(ApiError::network)?;
    if (200..300).contains(&res.status) {
        if res.status == 204 || res.body.is_empty() {
            return serde_json::from_str("null").map_err(ApiError::network);
        }
        return serde_json::from_slice::<T>(&res.body).map_err(ApiError::network);
    }
    Err(failure(&res))
}

/// Every page of a list endpoint, concatenated.
async fn get_all<T: DeserializeOwned>(path: &str) -> ApiResult<Vec<T>> {
    let mut items = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let sep = if path.contains('?') { '&' } else { '?' };
        let mut url = format!("{path}{sep}limit={MAX_PAGE_SIZE}");
        if let Some(c) = &cursor {
            url.push_str(&format!("&cursor={c}"));
        }
        let page: Page<T> = get(&url).await?;
        items.extend(page.items);
        match page.next_cursor {
            Some(c) => cursor = Some(c),
            None => return Ok(items),
        }
    }
}

async fn get<T: DeserializeOwned>(path: &str) -> ApiResult<T> {
    finish(req("GET", path)).await
}

async fn send_json<T: DeserializeOwned, B: serde::Serialize>(method: &'static str, path: impl Into<String>, body: &B) -> ApiResult<T> {
    let json = serde_json::to_vec(body).map_err(ApiError::network)?;
    finish(req(method, path).header("content-type", "application/json").body(json)).await
}

pub async fn me() -> ApiResult<Me> {
    get("/api/v1/me").await
}

pub async fn signup(req: &SignupRequest) -> ApiResult<SessionResponse> {
    send_json("POST", "/api/v1/auth/signup", req).await
}

/// Whether this server takes sign-ups right now: open, or closed with no
/// account yet. When closed, people join by invitation. Assumed open when the
/// server can't say, so a sign-up is still tried and answered clearly.
pub async fn signup_open() -> bool {
    #[derive(serde::Deserialize)]
    struct Status {
        open: bool,
    }
    get::<Status>("/api/v1/auth/signup").await.map(|s| s.open).unwrap_or(true)
}

pub async fn login(req: &LoginRequest) -> ApiResult<SessionResponse> {
    send_json("POST", "/api/v1/auth/login", req).await
}

pub async fn update_me(req: &UpdateAccountRequest) -> ApiResult<Me> {
    send_json("PATCH", "/api/v1/me", req).await
}

pub async fn change_password(req: &ChangePasswordRequest) -> ApiResult<()> {
    send_json("POST", "/api/v1/me/password", req).await
}

pub async fn logout() -> ApiResult<()> {
    finish(req("POST", "/api/v1/auth/logout")).await
}

fn courses(tenant: &Id) -> String {
    format!("{API_PREFIX}/tenants/{tenant}/courses")
}

pub async fn list_courses(tenant: &Id) -> ApiResult<Vec<CourseSummary>> {
    get_all(&courses(tenant)).await
}

pub async fn create_course(tenant: &Id, course: &Course) -> ApiResult<CourseResponse> {
    send_json("POST", courses(tenant), course).await
}

pub async fn get_course(tenant: &Id, id: &Id) -> ApiResult<CourseResponse> {
    get(&format!("{}/{id}", courses(tenant))).await
}

/// The course with only its first slide, for its card in the library.
pub async fn course_cover(tenant: &Id, id: &Id) -> ApiResult<Course> {
    get(&format!("{}/{id}/cover", courses(tenant))).await
}

/// `with`: which of everyone's edits `course` has, when it is saved together.
pub async fn save_course(tenant: &Id, id: &Id, revision: u64, course: &Course, with: Option<String>) -> ApiResult<CourseResponse> {
    let body = UpdateCourseRequest { revision, course: course.clone() };
    let json = serde_json::to_vec(&body).map_err(ApiError::network)?;
    let mut put = req("PUT", format!("{}/{id}", courses(tenant))).header("content-type", "application/json");
    if let Some(with) = with {
        put = put.header(scormcraft_api::LIVE_HEADER, with);
    }
    finish(put.body(json)).await
}

/// Every saved version of a course, newest first.
pub async fn revisions(tenant: &Id, id: &Id) -> ApiResult<Vec<RevisionInfo>> {
    get_all(&format!("{}/{id}/revisions", courses(tenant))).await
}

/// The course as it was at `revision`.
pub async fn revision(tenant: &Id, id: &Id, revision: u64) -> ApiResult<Course> {
    get(&format!("{}/{id}/revisions/{revision}", courses(tenant))).await
}

pub async fn delete_course(tenant: &Id, id: &Id) -> ApiResult<()> {
    finish(req("DELETE", format!("{}/{id}", courses(tenant)))).await
}

/// Import a course file: a SCORM zip, or a SCORMCraft course. `language` is a
/// language tag the author chose; `None` keeps the file's own, falling back to
/// the studio's language when the file declares none.
pub async fn import_course(tenant: &Id, bytes: Vec<u8>, language: Option<&str>) -> ApiResult<ImportResponse> {
    let query = match language {
        Some(tag) => format!("language={tag}"),
        None => format!("default_language={}", crate::i18n::lang().tag()),
    };
    finish(req("POST", format!("{API_PREFIX}/tenants/{tenant}/import?{query}")).header("content-type", "application/octet-stream").body(bytes)).await
}

/// The course's last saved revision as an LMS package: its file name and
/// bytes. `format` is one of the export page's.
/// `language` makes a package of just that language of the course. A project
/// for another tool comes with a list of what it couldn't hold.
pub async fn export_course(tenant: &Id, id: &Id, format: &str, language: Option<&str>) -> ApiResult<(String, Vec<u8>, Vec<String>)> {
    let lang = language.map(|l| format!("&language={l}")).unwrap_or_default();
    let res = crate::http::send(req("GET", format!("{}/{id}/export?format={format}{lang}", courses(tenant)))).await.map_err(ApiError::network)?;
    if !(200..300).contains(&res.status) {
        return Err(failure(&res));
    }
    let name = res.header("content-disposition").and_then(attachment_name).unwrap_or_else(|| format!("course-{format}.zip"));
    let notes = res.header(scormcraft_api::EXPORT_NOTES_HEADER).and_then(|v| serde_json::from_str(v).ok()).unwrap_or_default();
    Ok((name, res.body, notes))
}

/// The `filename="..."` of a `Content-Disposition` header.
fn attachment_name(header: &str) -> Option<String> {
    let rest = header.split("filename=\"").nth(1)?;
    let name = rest.split('"').next()?;
    (!name.is_empty() && !name.contains(['/', '\\'])).then(|| name.to_owned())
}

/// The organisation's theme packs: its own and the ones built into SCORMCraft.
pub async fn list_theme_packs(tenant: &Id) -> ApiResult<Vec<ThemePackResponse>> {
    get_all(&format!("{API_PREFIX}/tenants/{tenant}/themes")).await
}

/// Delete a theme pack. A built-in one stays deleted for the organisation.
pub async fn delete_theme_pack(tenant: &Id, id: &str) -> ApiResult<()> {
    finish(req("DELETE", format!("{API_PREFIX}/tenants/{tenant}/themes/{id}"))).await
}

/// Import a `.scormcrafttheme` file.
pub async fn import_theme_pack(tenant: &Id, bytes: Vec<u8>) -> ApiResult<ThemePackResponse> {
    finish(req("POST", format!("{API_PREFIX}/tenants/{tenant}/themes")).header("content-type", "application/zip").body(bytes)).await
}

/// One of the organisation's files, by its path in a course or a stored
/// theme (`media/<file>`).
pub async fn media_bytes(tenant: &Id, path: &str) -> ApiResult<Vec<u8>> {
    let res = crate::http::send(req("GET", format!("{API_PREFIX}/tenants/{tenant}/{path}"))).await.map_err(ApiError::network)?;
    if (200..300).contains(&res.status) { Ok(res.body) } else { Err(failure(&res)) }
}

pub async fn list_assets(tenant: &Id) -> ApiResult<Vec<AssetInfo>> {
    get_all(&format!("{API_PREFIX}/tenants/{tenant}/assets")).await
}

/// Which courses use each asset; assets no course uses are left out.
pub async fn asset_usage(tenant: &Id) -> ApiResult<Vec<AssetUsage>> {
    get(&format!("{API_PREFIX}/tenants/{tenant}/assets/usage")).await
}

/// Delete an asset. Refused (`in_use`) while a course uses it.
pub async fn delete_asset(tenant: &Id, id: &Id) -> ApiResult<()> {
    finish(req("DELETE", format!("{API_PREFIX}/tenants/{tenant}/assets/{id}"))).await
}

pub async fn upload_asset(tenant: &Id, name: &str, mime: &str, bytes: Vec<u8>) -> ApiResult<AssetInfo> {
    let query: String = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_')).collect();
    finish(req("POST", format!("{API_PREFIX}/tenants/{tenant}/assets?name={query}")).header("content-type", mime).body(bytes)).await
}

pub async fn voices(tenant: &Id) -> ApiResult<VoicesResponse> {
    get(&format!("{API_PREFIX}/tenants/{tenant}/voiceover/voices")).await
}

/// Read `text` aloud with the server's speech engine, keeping the recording
/// as an asset.
pub async fn generate_voiceover(tenant: &Id, req: &GenerateVoiceoverRequest) -> ApiResult<VoiceoverResponse> {
    send_json("POST", format!("{API_PREFIX}/tenants/{tenant}/voiceover/generate"), req).await
}

pub async fn listen_info(tenant: &Id) -> ApiResult<ListenInfo> {
    get(&format!("{API_PREFIX}/tenants/{tenant}/voiceover/listen")).await
}

/// What is said in a part of a recording, spoken in `language`.
pub async fn listen(tenant: &Id, language: &str, last: bool, pcm: Vec<u8>) -> ApiResult<ListenResponse> {
    finish(req("POST", format!("{API_PREFIX}/tenants/{tenant}/voiceover/listen?language={language}&last={last}")).header("content-type", "application/octet-stream").body(pcm)).await
}

// Review, for members.

#[cfg_attr(any(feature = "desktop", feature = "try"), allow(dead_code))] // review links are for a server; the Mac app uses a review file
pub async fn review_links(tenant: &Id, course: &Id) -> ApiResult<Vec<ReviewLinkInfo>> {
    get_all(&format!("{}/{course}/review-links", courses(tenant))).await
}

/// Share the course with one reviewer; the server emails them if it can.
#[cfg_attr(any(feature = "desktop", feature = "try"), allow(dead_code))] // review links are for a server; the Mac app uses a review file
pub async fn create_review_link(tenant: &Id, course: &Id, req: &CreateReviewLinkRequest) -> ApiResult<ReviewLinkCreated> {
    send_json("POST", format!("{}/{course}/review-links", courses(tenant)), req).await
}

/// A new link for the same reviewer; the old one stops working.
#[cfg_attr(any(feature = "desktop", feature = "try"), allow(dead_code))] // review links are for a server; the Mac app uses a review file
pub async fn renew_review_link(tenant: &Id, course: &Id, link: &Id) -> ApiResult<ReviewLinkCreated> {
    send_json("POST", format!("{}/{course}/review-links/{link}/renew", courses(tenant)), &RenewReviewLinkRequest::default())
        .await
}

#[cfg_attr(any(feature = "desktop", feature = "try"), allow(dead_code))] // review links are for a server; the Mac app uses a review file
pub async fn revoke_review_link(tenant: &Id, course: &Id, link: &Id) -> ApiResult<()> {
    let url = format!("{}/{course}/review-links/{link}", courses(tenant));
    finish(req("DELETE", url)).await
}

/// Where the course is shared by link, if it is.
pub async fn publication(tenant: &Id, course: &Id) -> ApiResult<scormcraft_api::PublicationState> {
    get(&format!("{}/{course}/publication", courses(tenant))).await
}

/// Share one saved version by link, the newest unless one is named.
pub async fn publish(tenant: &Id, course: &Id, revision: Option<u64>) -> ApiResult<scormcraft_api::PublicationState> {
    send_json("PUT", format!("{}/{course}/publication", courses(tenant)), &scormcraft_api::PublishRequest { revision }).await
}

#[cfg_attr(any(feature = "desktop", feature = "try"), allow(dead_code))] // the page is on a server
pub async fn unpublish(tenant: &Id, course: &Id) -> ApiResult<()> {
    finish(req("DELETE", format!("{}/{course}/publication", courses(tenant)))).await
}

/// Start a live session of the shared course, or get the one that is on.
#[cfg_attr(any(feature = "desktop", feature = "try"), allow(dead_code))] // the session is on a server
pub async fn start_session(tenant: &Id, course: &Id) -> ApiResult<scormcraft_api::SessionInfo> {
    finish(req("POST", format!("{}/{course}/session", courses(tenant)))).await
}

pub async fn comments(tenant: &Id, course: &Id) -> ApiResult<Vec<CommentInfo>> {
    get_all(&format!("{}/{course}/comments", courses(tenant))).await
}

pub async fn add_comment(tenant: &Id, course: &Id, req: &NewCommentRequest) -> ApiResult<CommentInfo> {
    send_json("POST", format!("{}/{course}/comments", courses(tenant)), req).await
}

pub async fn set_resolved(tenant: &Id, course: &Id, comment: &Id, resolved: bool) -> ApiResult<CommentInfo> {
    let url = format!("{}/{course}/comments/{comment}/resolved", courses(tenant));
    send_json("PUT", url, &SetResolvedRequest { resolved }).await
}

pub async fn mark_comments_seen(tenant: &Id, course: &Id) -> ApiResult<()> {
    let url = format!("{}/{course}/comments/seen", courses(tenant));
    finish(req("POST", url)).await
}

/// Open and unseen comment counts, per course.
pub async fn comment_counts(tenant: &Id) -> ApiResult<Vec<CommentCountsInfo>> {
    get_all(&format!("{API_PREFIX}/tenants/{tenant}/comments")).await
}

pub async fn set_reaction(tenant: &Id, course: &Id, comment: &Id, reaction: Reaction, on: bool) -> ApiResult<Vec<ReactionInfo>> {
    let url = format!("{}/{course}/comments/{comment}/reactions", courses(tenant));
    send_json("PUT", url, &SetReactionRequest { reaction, on }).await
}

pub async fn set_review_reaction(token: &str, comment: &Id, reaction: Reaction, on: bool) -> ApiResult<Vec<ReactionInfo>> {
    send_json("PUT", format!("{}/comments/{comment}/reactions", review(token)), &SetReactionRequest { reaction, on }).await
}

/// Where each slide of the course stands in review.
pub async fn approvals(tenant: &Id, course: &Id) -> ApiResult<CourseApprovals> {
    get(&format!("{}/{course}/approvals", courses(tenant))).await
}

pub async fn set_approval(tenant: &Id, course: &Id, slide: &Id, status: ApprovalStatus, revision: u64) -> ApiResult<CourseApprovals> {
    send_json("PUT", format!("{}/{course}/slides/{slide}/approval", courses(tenant)), &SetApprovalRequest { status, revision }).await
}

/// Courses waiting on review, most urgent first.
pub async fn review_queue(tenant: &Id) -> ApiResult<Vec<ReviewQueueItem>> {
    get_all(&format!("{API_PREFIX}/tenants/{tenant}/review-queue")).await
}

/// The review report as a file: its name and bytes. `format` is `html` or `csv`.
pub async fn review_report(tenant: &Id, course: &Id, format: &str) -> ApiResult<(String, Vec<u8>)> {
    let res = crate::http::send(req("GET", format!("{}/{course}/review-report?format={format}", courses(tenant)))).await.map_err(ApiError::network)?;
    if !(200..300).contains(&res.status) {
        return Err(failure(&res));
    }
    let name = res.header("content-disposition").and_then(attachment_name).unwrap_or_else(|| format!("review-report.{format}"));
    Ok((name, res.body))
}

/// What changed between two saved versions of a course.
pub async fn compare_revisions(tenant: &Id, course: &Id, from: u64, to: u64) -> ApiResult<RevisionDiff> {
    get(&format!("{}/{course}/compare?from={from}&to={to}", courses(tenant))).await
}

// The organisation's people.

pub async fn members(tenant: &Id) -> ApiResult<MembersInfo> {
    get(&format!("{API_PREFIX}/tenants/{tenant}/members")).await
}

/// Invite someone, or change a member's role. An invitation comes back with
/// its link; a role change with nothing.
pub async fn add_member(tenant: &Id, req: &AddMemberRequest) -> ApiResult<Option<scormcraft_api::InvitationSent>> {
    send_json("POST", format!("{API_PREFIX}/tenants/{tenant}/members"), req).await
}

fn lti(tenant: &Id) -> String {
    format!("{API_PREFIX}/tenants/{tenant}/lti-platforms")
}

/// The LMSs connected to the organisation.
pub async fn lms_list(tenant: &Id) -> ApiResult<Vec<scormcraft_api::LtiPlatformInfo>> {
    get(&lti(tenant)).await
}

pub async fn add_lms(tenant: &Id, req: &scormcraft_api::LtiPlatformRequest) -> ApiResult<scormcraft_api::LtiPlatformInfo> {
    send_json("POST", lti(tenant), req).await
}

pub async fn save_lms(tenant: &Id, id: &Id, req: &scormcraft_api::LtiPlatformRequest) -> ApiResult<scormcraft_api::LtiPlatformInfo> {
    send_json("PUT", format!("{}/{id}", lti(tenant)), req).await
}

pub async fn remove_lms(tenant: &Id, id: &Id) -> ApiResult<()> {
    finish(req("DELETE", format!("{}/{id}", lti(tenant)))).await
}

/// The classes that have opened a course from an LMS.
pub async fn lms_classes(tenant: &Id, id: &Id) -> ApiResult<Vec<scormcraft_api::LtiClassInfo>> {
    get(&format!("{}/{id}/classes", lti(tenant))).await
}

/// Who is in a class, and how far they are.
pub async fn lms_class(tenant: &Id, id: &Id, class: &Id) -> ApiResult<scormcraft_api::LtiClassLearners> {
    get(&format!("{}/{id}/classes/{class}", lti(tenant))).await
}

/// Join the organisation an invitation's link is for, as the signed-in user.
pub async fn accept_invitation(token: &str) -> ApiResult<scormcraft_api::TenantInfo> {
    send_json("POST", format!("{API_PREFIX}/invitations/accept"), &scormcraft_api::AcceptInvitationRequest { token: token.to_owned() }).await
}

pub async fn remove_member(tenant: &Id, user: &Id) -> ApiResult<()> {
    let url = format!("{API_PREFIX}/tenants/{tenant}/members/{user}");
    finish(req("DELETE", url)).await
}

/// Turn a member's access off (`on` false) or back on.
pub async fn set_member_access(tenant: &Id, user: &Id, on: bool) -> ApiResult<()> {
    let url = format!("{API_PREFIX}/tenants/{tenant}/members/{user}/access");
    send_json("POST", url, &scormcraft_api::MemberAccessRequest { on }).await
}

pub async fn cancel_invitation(tenant: &Id, email: &str) -> ApiResult<()> {
    let url = format!("{API_PREFIX}/tenants/{tenant}/invitations/cancel");
    send_json("POST", url, &CancelInvitationRequest { email: email.to_owned() }).await
}

// Review, for a reviewer: the token is the credential.

fn review(token: &str) -> String {
    format!("{API_PREFIX}{REVIEW_PATH}{token}")
}

pub async fn review_session(token: &str) -> ApiResult<ReviewSession> {
    get(&review(token)).await
}

pub async fn my_comments(token: &str) -> ApiResult<Vec<CommentInfo>> {
    get_all(&format!("{}/comments", review(token))).await
}

pub async fn send_review_comment(token: &str, req: &NewCommentRequest) -> ApiResult<CommentInfo> {
    send_json("POST", format!("{}/comments", review(token)), req).await
}

/// Base URL for the shared course's `media/...` paths.
pub fn review_media_base(token: &str) -> String {
    review(token)
}

/// The reviewer's page for a link, on this server.
#[cfg_attr(any(feature = "desktop", feature = "try"), allow(dead_code))] // review links are for a server; the Mac app uses a review file
pub fn review_url(path: &str) -> String {
    #[cfg(feature = "desktop")]
    let origin = String::new();
    #[cfg(all(not(feature = "desktop"), target_arch = "wasm32"))]
    let origin = web_sys::window().and_then(|w| w.location().origin().ok()).unwrap_or_default();
    #[cfg(all(not(feature = "desktop"), not(target_arch = "wasm32")))]
    let origin = String::new();
    format!("{origin}{path}")
}

/// Base URL that course-relative media paths (`media/x.png`) resolve to.
pub fn media_base(tenant: &Id) -> String {
    // In /try the files are kept in the browser and served by its service
    // worker, which answers only under /try.
    #[cfg(feature = "try")]
    return format!("{}{API_PREFIX}/tenants/{tenant}", crate::try_mode::BASE);
    #[cfg(not(feature = "try"))]
    format!("{API_PREFIX}/tenants/{tenant}")
}

#[cfg(test)]
mod tests {
    use super::attachment_name;

    #[test]
    fn file_name_from_content_disposition() {
        assert_eq!(attachment_name("attachment; filename=\"Safety-101-scorm12.zip\"").as_deref(), Some("Safety-101-scorm12.zip"));
        assert_eq!(attachment_name("attachment"), None);
        assert_eq!(attachment_name("attachment; filename=\"\""), None);
        assert_eq!(attachment_name("attachment; filename=\"../x.zip\""), None);
    }
}
