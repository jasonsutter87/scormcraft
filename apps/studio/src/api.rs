//! Typed client for Podium's HTTP API.
//!
//! The studio is served from the API's origin, so the HttpOnly session
//! cookie rides along automatically. Every request carries the CSRF header
//! the server requires on cookie-authenticated writes.

use gloo_net::http::{Request, RequestBuilder};
use podium_api::{
    AssetInfo, CourseResponse, CourseSummary, ErrorBody, ImportResponse, LoginRequest, Me, SessionResponse,
    SignupRequest, UpdateCourseRequest, CSRF_HEADER,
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
        ApiError { status: 0, body: ErrorBody { error: "network".into(), message: e.to_string(), issues: vec![], current_revision: None } }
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
    });
    Err(ApiError { status, body })
}

async fn get<T: DeserializeOwned>(path: &str) -> ApiResult<T> {
    finish(with_csrf(Request::get(path)).build().map_err(ApiError::network)?).await
}

async fn send_json<T: DeserializeOwned, B: serde::Serialize>(b: RequestBuilder, body: &B) -> ApiResult<T> {
    finish(with_csrf(b).json(body).map_err(ApiError::network)?).await
}

pub async fn me() -> ApiResult<Me> {
    get("/api/me").await
}

pub async fn signup(req: &SignupRequest) -> ApiResult<SessionResponse> {
    send_json(Request::post("/api/auth/signup"), req).await
}

pub async fn login(req: &LoginRequest) -> ApiResult<SessionResponse> {
    send_json(Request::post("/api/auth/login"), req).await
}

pub async fn logout() -> ApiResult<()> {
    finish(with_csrf(Request::post("/api/auth/logout")).build().map_err(ApiError::network)?).await
}

fn courses(tenant: &Id) -> String {
    format!("/api/tenants/{tenant}/courses")
}

pub async fn list_courses(tenant: &Id) -> ApiResult<Vec<CourseSummary>> {
    get(&courses(tenant)).await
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

pub async fn delete_course(tenant: &Id, id: &Id) -> ApiResult<()> {
    finish(with_csrf(Request::delete(&format!("{}/{id}", courses(tenant)))).build().map_err(ApiError::network)?).await
}

pub async fn import_lectern(tenant: &Id, json: String) -> ApiResult<ImportResponse> {
    let req = with_csrf(Request::post(&format!("/api/tenants/{tenant}/import/lectern")))
        .header("content-type", "application/json")
        .body(json)
        .map_err(ApiError::network)?;
    finish(req).await
}

pub async fn list_assets(tenant: &Id) -> ApiResult<Vec<AssetInfo>> {
    get(&format!("/api/tenants/{tenant}/assets")).await
}

pub async fn upload_asset(tenant: &Id, name: &str, mime: &str, bytes: Vec<u8>) -> ApiResult<AssetInfo> {
    let query: String = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_')).collect();
    let req = with_csrf(Request::post(&format!("/api/tenants/{tenant}/assets?name={query}")))
        .header("content-type", mime)
        .body(gloo_net::http::RequestBody::from(js_bytes(&bytes)))
        .map_err(ApiError::network)?;
    finish(req).await
}

fn js_bytes(bytes: &[u8]) -> web_sys::js_sys::Uint8Array {
    web_sys::js_sys::Uint8Array::from(bytes)
}

/// Base URL that course-relative media paths (`media/x.png`) resolve to.
pub fn media_base(tenant: &Id) -> String {
    format!("/api/tenants/{tenant}")
}
