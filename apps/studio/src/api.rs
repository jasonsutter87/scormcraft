//! Typed client for Podium's HTTP API.
//!
//! The studio is served from the API's origin, so the HttpOnly session
//! cookie rides along automatically. Every request carries the CSRF header
//! the server requires on cookie-authenticated writes.

use gloo_net::http::{Request, RequestBuilder};
use podium_api::{
    AddMemberRequest, AssetInfo, AssetUsage, RevisionInfo, CancelInvitationRequest, CommentCountsInfo, MembersInfo, CommentInfo, CourseResponse, CourseSummary, CreateReviewLinkRequest, ErrorBody,
    GenerateVoiceoverRequest, ImportResponse, LoginRequest, Me, NewCommentRequest, Page, RenewReviewLinkRequest, ReviewLinkCreated,
    ReviewLinkInfo, ReviewSession, SessionResponse, SetResolvedRequest, SignupRequest, ThemePackResponse, UpdateCourseRequest,
    VoiceoverResponse, VoicesResponse, API_PREFIX, CSRF_HEADER, MAX_PAGE_SIZE, REVIEW_PATH,
};
use podium_core::schema::Course;
use podium_core::Id;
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
            s.push_str(&format!("\n…and {} more", self.body.issues.len() - 5));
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

fn with_csrf(b: RequestBuilder) -> RequestBuilder {
    b.header(CSRF_HEADER, "1")
}

async fn finish<T: DeserializeOwned>(req: Request) -> ApiResult<T> {
    let res = req.send().await.map_err(ApiError::network)?;
    let status = res.status();
    if (200..300).contains(&status) {
        if status == 204 {
            return serde_json::from_str("null").map_err(ApiError::network);
        }
        return res.json::<T>().await.map_err(ApiError::network);
    }
    let body = res.json::<ErrorBody>().await.unwrap_or_else(|_| ErrorBody {
        error: "http".into(),
        message: format!("HTTP {status}"),
        issues: vec![],
        current_revision: None,
        notes: vec![],
    });
    Err(ApiError { status, body })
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
    finish(with_csrf(Request::get(path)).build().map_err(ApiError::network)?).await
}

async fn send_json<T: DeserializeOwned, B: serde::Serialize>(b: RequestBuilder, body: &B) -> ApiResult<T> {
    finish(with_csrf(b).json(body).map_err(ApiError::network)?).await
}

pub async fn me() -> ApiResult<Me> {
    get("/api/v1/me").await
}

pub async fn signup(req: &SignupRequest) -> ApiResult<SessionResponse> {
    send_json(Request::post("/api/v1/auth/signup"), req).await
}

pub async fn login(req: &LoginRequest) -> ApiResult<SessionResponse> {
    send_json(Request::post("/api/v1/auth/login"), req).await
}

pub async fn logout() -> ApiResult<()> {
    finish(with_csrf(Request::post("/api/v1/auth/logout")).build().map_err(ApiError::network)?).await
}

fn courses(tenant: &Id) -> String {
    format!("{API_PREFIX}/tenants/{tenant}/courses")
}

pub async fn list_courses(tenant: &Id) -> ApiResult<Vec<CourseSummary>> {
    get_all(&courses(tenant)).await
}

pub async fn create_course(tenant: &Id, course: &Course) -> ApiResult<CourseResponse> {
    send_json(Request::post(&courses(tenant)), course).await
}

pub async fn get_course(tenant: &Id, id: &Id) -> ApiResult<CourseResponse> {
    get(&format!("{}/{id}", courses(tenant))).await
}

pub async fn save_course(tenant: &Id, id: &Id, revision: u64, course: &Course) -> ApiResult<CourseResponse> {
    let body = UpdateCourseRequest { revision, course: course.clone() };
    send_json(Request::put(&format!("{}/{id}", courses(tenant))), &body).await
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
    finish(with_csrf(Request::delete(&format!("{}/{id}", courses(tenant)))).build().map_err(ApiError::network)?).await
}

/// Import a course file: a SCORM zip, a Podium course or a Lectern course.
pub async fn import_course(tenant: &Id, bytes: Vec<u8>) -> ApiResult<ImportResponse> {
    let req = with_csrf(Request::post(&format!("{API_PREFIX}/tenants/{tenant}/import")))
        .header("content-type", "application/octet-stream")
        .body(js_bytes(&bytes))
        .map_err(ApiError::network)?;
    finish(req).await
}

/// The course's last saved revision as an LMS package: its file name and
/// bytes. `format` is `scorm12` or `scorm2004`.
pub async fn export_course(tenant: &Id, id: &Id, format: &str) -> ApiResult<(String, Vec<u8>)> {
    let res = with_csrf(Request::get(&format!("{}/{id}/export?format={format}", courses(tenant))))
        .send()
        .await
        .map_err(ApiError::network)?;
    let status = res.status();
    if !(200..300).contains(&status) {
        let body = res.json::<ErrorBody>().await.unwrap_or_else(|_| ErrorBody {
            error: "http".into(),
            message: format!("HTTP {status}"),
            issues: vec![],
            current_revision: None,
            notes: vec![],
        });
        return Err(ApiError { status, body });
    }
    let name = res.headers().get("content-disposition").and_then(|d| attachment_name(&d)).unwrap_or_else(|| format!("course-{format}.zip"));
    Ok((name, res.binary().await.map_err(ApiError::network)?))
}

/// The `filename="..."` of a `Content-Disposition` header.
fn attachment_name(header: &str) -> Option<String> {
    let rest = header.split("filename=\"").nth(1)?;
    let name = rest.split('"').next()?;
    (!name.is_empty() && !name.contains(['/', '\\'])).then(|| name.to_owned())
}

/// The organisation's theme packs: its own and the ones built into Podium.
pub async fn list_theme_packs(tenant: &Id) -> ApiResult<Vec<ThemePackResponse>> {
    get_all(&format!("{API_PREFIX}/tenants/{tenant}/themes")).await
}

/// Delete a theme pack. A built-in one stays deleted for the organisation.
pub async fn delete_theme_pack(tenant: &Id, id: &str) -> ApiResult<()> {
    finish(with_csrf(Request::delete(&format!("{API_PREFIX}/tenants/{tenant}/themes/{id}"))).build().map_err(ApiError::network)?).await
}

/// Import a `.podiumtheme` file.
pub async fn import_theme_pack(tenant: &Id, bytes: Vec<u8>) -> ApiResult<ThemePackResponse> {
    let req = with_csrf(Request::post(&format!("{API_PREFIX}/tenants/{tenant}/themes")))
        .header("content-type", "application/zip")
        .body(js_bytes(&bytes))
        .map_err(ApiError::network)?;
    finish(req).await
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
    finish(with_csrf(Request::delete(&format!("{API_PREFIX}/tenants/{tenant}/assets/{id}"))).build().map_err(ApiError::network)?).await
}

pub async fn upload_asset(tenant: &Id, name: &str, mime: &str, bytes: Vec<u8>) -> ApiResult<AssetInfo> {
    let query: String = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_')).collect();
    let req = with_csrf(Request::post(&format!("{API_PREFIX}/tenants/{tenant}/assets?name={query}")))
        .header("content-type", mime)
        .body(js_bytes(&bytes))
        .map_err(ApiError::network)?;
    finish(req).await
}

pub async fn voices(tenant: &Id) -> ApiResult<VoicesResponse> {
    get(&format!("{API_PREFIX}/tenants/{tenant}/voiceover/voices")).await
}

/// Read `text` aloud with the server's speech engine, keeping the recording
/// as an asset.
pub async fn generate_voiceover(tenant: &Id, req: &GenerateVoiceoverRequest) -> ApiResult<VoiceoverResponse> {
    send_json(Request::post(&format!("{API_PREFIX}/tenants/{tenant}/voiceover/generate")), req).await
}

// Review, for members.

pub async fn review_links(tenant: &Id, course: &Id) -> ApiResult<Vec<ReviewLinkInfo>> {
    get_all(&format!("{}/{course}/review-links", courses(tenant))).await
}

/// Share the course with one reviewer; the server emails them if it can.
pub async fn create_review_link(tenant: &Id, course: &Id, req: &CreateReviewLinkRequest) -> ApiResult<ReviewLinkCreated> {
    send_json(Request::post(&format!("{}/{course}/review-links", courses(tenant))), req).await
}

/// A new link for the same reviewer; the old one stops working.
pub async fn renew_review_link(tenant: &Id, course: &Id, link: &Id) -> ApiResult<ReviewLinkCreated> {
    send_json(Request::post(&format!("{}/{course}/review-links/{link}/renew", courses(tenant))), &RenewReviewLinkRequest::default())
        .await
}

pub async fn revoke_review_link(tenant: &Id, course: &Id, link: &Id) -> ApiResult<()> {
    let url = format!("{}/{course}/review-links/{link}", courses(tenant));
    finish(with_csrf(Request::delete(&url)).build().map_err(ApiError::network)?).await
}

pub async fn comments(tenant: &Id, course: &Id) -> ApiResult<Vec<CommentInfo>> {
    get_all(&format!("{}/{course}/comments", courses(tenant))).await
}

pub async fn add_comment(tenant: &Id, course: &Id, req: &NewCommentRequest) -> ApiResult<CommentInfo> {
    send_json(Request::post(&format!("{}/{course}/comments", courses(tenant))), req).await
}

pub async fn set_resolved(tenant: &Id, course: &Id, comment: &Id, resolved: bool) -> ApiResult<CommentInfo> {
    let url = format!("{}/{course}/comments/{comment}/resolved", courses(tenant));
    send_json(Request::put(&url), &SetResolvedRequest { resolved }).await
}

pub async fn mark_comments_seen(tenant: &Id, course: &Id) -> ApiResult<()> {
    let url = format!("{}/{course}/comments/seen", courses(tenant));
    finish(with_csrf(Request::post(&url)).build().map_err(ApiError::network)?).await
}

/// Open and unseen comment counts, per course.
pub async fn comment_counts(tenant: &Id) -> ApiResult<Vec<CommentCountsInfo>> {
    get_all(&format!("{API_PREFIX}/tenants/{tenant}/comments")).await
}

// The organisation's people.

pub async fn members(tenant: &Id) -> ApiResult<MembersInfo> {
    get(&format!("{API_PREFIX}/tenants/{tenant}/members")).await
}

/// Invite someone, or change a member's role. An invitation comes back with
/// its link; a role change with nothing.
pub async fn add_member(tenant: &Id, req: &AddMemberRequest) -> ApiResult<Option<podium_api::InvitationSent>> {
    send_json(Request::post(&format!("{API_PREFIX}/tenants/{tenant}/members")), req).await
}

/// Join the organisation an invitation's link is for, as the signed-in user.
pub async fn accept_invitation(token: &str) -> ApiResult<podium_api::TenantInfo> {
    send_json(Request::post(&format!("{API_PREFIX}/invitations/accept")), &podium_api::AcceptInvitationRequest { token: token.to_owned() }).await
}

pub async fn remove_member(tenant: &Id, user: &Id) -> ApiResult<()> {
    let url = format!("{API_PREFIX}/tenants/{tenant}/members/{user}");
    finish(with_csrf(Request::delete(&url)).build().map_err(ApiError::network)?).await
}

pub async fn cancel_invitation(tenant: &Id, email: &str) -> ApiResult<()> {
    let url = format!("{API_PREFIX}/tenants/{tenant}/invitations/cancel");
    send_json(Request::post(&url), &CancelInvitationRequest { email: email.to_owned() }).await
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
    send_json(Request::post(&format!("{}/comments", review(token))), req).await
}

/// Base URL for the shared course's `media/...` paths.
pub fn review_media_base(token: &str) -> String {
    review(token)
}

/// The reviewer's page for a link, on this server.
pub fn review_url(path: &str) -> String {
    let origin = web_sys::window().and_then(|w| w.location().origin().ok()).unwrap_or_default();
    format!("{origin}{path}")
}

fn js_bytes(bytes: &[u8]) -> web_sys::js_sys::Uint8Array {
    web_sys::js_sys::Uint8Array::from(bytes)
}

/// Base URL that course-relative media paths (`media/x.png`) resolve to.
pub fn media_base(tenant: &Id) -> String {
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
