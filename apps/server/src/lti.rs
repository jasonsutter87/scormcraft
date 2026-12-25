//! LTI 1.3: a course opened from an LMS, with the learner signed in by it.
//!
//! 1. The LMS sends the learner's browser to `/lti/{platform}/login`. We
//!    remember a one-time `state` and `nonce` and send it back to the LMS.
//! 2. The LMS signs the learner in and has the browser post its answer to
//!    `/lti/{platform}/launch`: a signed token, and our `state`.
//! 3. `scormcraft_lti` checks the token. The learner then gets a session, and
//!    the page courses shared by link are shown on (see `publish`).
//!
//! A teacher adding a link in the LMS is sent the same way, and gets a list of
//! courses instead. What they pick goes back to the LMS, signed.
//!
//! The `state` is also put in a cookie, so an answer counts only in the
//! browser that asked: otherwise someone could have another person take a
//! course under their name. A browser that keeps no cookies in another
//! site's frame is offered the course in a tab of its own, where the sign-in
//! starts again.
//!
//! An LMS's addresses are typed in by a member or come from the LMS, and the
//! server fetches some of them, so a fetch goes to public addresses only, over HTTPS, and follows
//! no redirects (see [`Public`]).

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::rejection::{FormRejection, QueryRejection};
use axum::extract::{Form, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, COOKIE, LOCATION, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Json;
use scormcraft_api::{LtiPlatformInfo, LtiPlatformRequest, LTI_COURSE_PATH, LTI_PATH, PLAY_PATH};
use scormcraft_auth::{new_session_token, token_hash, Permission};
use scormcraft_core::{now, Id};
use scormcraft_lti::{Expected, LaunchError, LaunchRole, Message, Pick, Picked};
use scormcraft_store::{LtiLogin, LtiPlatform, LtiServices, LtiSession, LtiStore, NewLtiPlatform, PublicationStore, StoreError, MAX_LTI_PLATFORMS};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

use crate::auth::Authed;
use crate::error::{ApiError, ApiPath as Path, ApiResult, JsonBody};
use crate::limit::ClientIp;
use crate::AppState;

/// Largest form an LMS may post: a launch, and a little around it.
pub const MAX_BODY: usize = scormcraft_lti::MAX_TOKEN + 16 * 1024;
/// How long a sign-in may take.
const LOGIN_MINUTES: i64 = 10;
/// How long a learner may keep a course open.
const SESSION_HOURS: i64 = 24;
/// Longest value an LMS may start a sign-in with.
const MAX_HINT: usize = 4096;
/// Most kept of how a sign-in was started, which anyone can do.
const MAX_LOGIN: usize = 6 * 1024;

// --- Registered LMSs ---------------------------------------------------

fn info(s: &AppState, p: LtiPlatform) -> LtiPlatformInfo {
    let at = |what: &str| format!("{}{LTI_PATH}{}/{what}", s.config.public_url, p.id);
    LtiPlatformInfo {
        tool_login_url: at("login"),
        tool_launch_url: at("launch"),
        tool_keys_url: at("keys"),
        ready: p.settings.ready(),
        id: p.id,
        created_at: p.created_at,
        settings: LtiPlatformRequest {
            name: p.settings.name,
            issuer: p.settings.issuer,
            client_id: p.settings.client_id,
            deployments: p.settings.deployments,
            login_url: p.settings.login_url,
            keys_url: p.settings.keys_url,
            token_url: p.settings.token_url,
            token_audience: p.settings.token_audience,
        },
    }
}

/// An LMS as typed in, tidied and checked. What the LMS gives out may be left
/// empty for now.
fn checked(req: LtiPlatformRequest, private: bool) -> ApiResult<NewLtiPlatform> {
    let text = |field: &str, v: String, max: usize| {
        let v = v.trim().to_owned();
        if v.chars().count() > max || v.chars().any(char::is_control) {
            return Err(ApiError::invalid(field, format!("must be up to {max} characters")));
        }
        Ok(v)
    };
    let address = |field: &str, v: String| {
        let v = text(field, v, 2000)?;
        if v.is_empty() {
            return Ok(v);
        }
        let uri = v.parse::<Uri>().ok().filter(|u| !v.contains('#') && u.authority().is_some_and(|a| !a.as_str().contains('@')));
        match uri.as_ref().and_then(Uri::scheme_str) {
            Some("https") => Ok(v),
            Some("http") if private => Ok(v),
            _ => Err(ApiError::invalid(field, "must be a full https:// address")),
        }
    };
    let mut deployments: Vec<String> = Vec::new();
    for d in req.deployments {
        let d = text("deployments", d, 255)?;
        if !d.is_empty() && !deployments.contains(&d) {
            deployments.push(d);
        }
    }
    if deployments.len() > 100 {
        return Err(ApiError::invalid("deployments", "must be up to 100 deployment IDs"));
    }
    let name = text("name", req.name, 100)?;
    if name.is_empty() {
        return Err(ApiError::invalid("name", "must not be empty"));
    }
    Ok(NewLtiPlatform {
        name,
        issuer: text("issuer", req.issuer, 255)?,
        client_id: text("clientId", req.client_id, 255)?,
        deployments,
        login_url: address("loginUrl", req.login_url)?,
        keys_url: address("keysUrl", req.keys_url)?,
        token_url: address("tokenUrl", req.token_url)?,
        token_audience: text("tokenAudience", req.token_audience, 2000)?,
    })
}

fn refused(e: StoreError) -> ApiError {
    match e {
        StoreError::AlreadyExists => ApiError::AlreadyExists("an LMS with this issuer and client ID is already connected"),
        StoreError::TooLarge { .. } => ApiError::invalid("name", format!("an organisation can connect up to {MAX_LTI_PLATFORMS} LMSs")),
        e => e.into(),
    }
}

pub async fn list(State(s): State<AppState>, authed: Authed, Path(tenant): Path<Id>) -> ApiResult<Json<Vec<LtiPlatformInfo>>> {
    authed.require(&s, &tenant, Permission::ManageMembers).await?;
    Ok(Json(s.db.lti_platforms(&tenant).await?.into_iter().map(|p| info(&s, p)).collect()))
}

pub async fn add(
    State(s): State<AppState>,
    authed: Authed,
    Path(tenant): Path<Id>,
    JsonBody(req): JsonBody<LtiPlatformRequest>,
) -> ApiResult<Response> {
    authed.require(&s, &tenant, Permission::ManageMembers).await?;
    let made = s.db.add_lti_platform(&tenant, checked(req, s.config.lti_private)?).await.map_err(refused)?;
    crate::created(crate::tenant_path(&tenant, &format!("lti-platforms/{}", made.id)), info(&s, made))
}

pub async fn update(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, platform)): Path<(Id, Id)>,
    JsonBody(req): JsonBody<LtiPlatformRequest>,
) -> ApiResult<Json<LtiPlatformInfo>> {
    authed.require(&s, &tenant, Permission::ManageMembers).await?;
    let changed = s.db.update_lti_platform(&tenant, &platform, checked(req, s.config.lti_private)?).await.map_err(refused)?;
    // What didn't reach the LMS may do so now.
    s.grades_due.notify_one();
    Ok(Json(info(&s, changed)))
}

/// Disconnect an LMS. Its learners' places and scores here go with it.
pub async fn remove(State(s): State<AppState>, authed: Authed, Path((tenant, platform)): Path<(Id, Id)>) -> ApiResult<StatusCode> {
    authed.require(&s, &tenant, Permission::ManageMembers).await?;
    s.db.remove_lti_platform(&tenant, &platform).await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- Sign-in and launch --------------------------------------------------

/// Why a course didn't open, for the person looking at the page.
enum Refusal {
    /// No such LMS here, or a request it didn't make properly.
    Unknown,
    /// The sign-in was used, ran out, or was never ours.
    Expired,
    /// The browser kept no cookie: go on in a tab of its own, at this address.
    NewTab(String),
    /// The LMS signed the person in and then said no.
    LmsSaidNo,
    /// The LMS's keys can't be fetched.
    KeysUnreachable,
    Launch(LaunchError),
    /// The link in the LMS isn't to a course.
    NoCourse,
    NotPublished,
    Busy,
    /// The organisation has no room for more learners.
    Full,
    Broken(String),
}

impl From<StoreError> for Refusal {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::NotFound => Refusal::Unknown,
            StoreError::StorageFull { .. } => Refusal::Full,
            e => Refusal::Broken(e.to_string()),
        }
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        const AGAIN: &str = "Go back to your LMS and open the course again.";
        const SETUP: &str = "Ask whoever looks after your LMS to check how SCORMCraft is set up in it.";
        let (status, title, text) = match self {
            Refusal::NewTab(at) => {
                let link = format!("<p><a href=\"{}\" target=\"_blank\" rel=\"noopener\">Open the course in a new tab</a></p>", escape(&at));
                return page(StatusCode::OK, "Open the course in a new tab", "Your browser doesn’t let this course sign you in inside your LMS’s page.", &link);
            }
            Refusal::Unknown => (StatusCode::NOT_FOUND, "This LMS isn’t connected", SETUP.to_owned()),
            Refusal::Expired => (StatusCode::BAD_REQUEST, "This sign-in has run out", AGAIN.to_owned()),
            Refusal::LmsSaidNo => (StatusCode::FORBIDDEN, "Your LMS didn’t sign you in", AGAIN.to_owned()),
            Refusal::KeysUnreachable => (StatusCode::BAD_GATEWAY, "Your LMS can’t be checked", format!("SCORMCraft couldn’t fetch your LMS’s keys. {AGAIN} If that doesn’t help, {}", lower(SETUP))),
            Refusal::Launch(LaunchError::NotTeacher) => (StatusCode::FORBIDDEN, "Only a teacher can add a course", "Your LMS says you are a learner in this class.".to_owned()),
            Refusal::Launch(LaunchError::Time) => (StatusCode::FORBIDDEN, "This sign-in has run out", AGAIN.to_owned()),
            Refusal::Launch(e) => (StatusCode::FORBIDDEN, "The course couldn’t be opened", format!("SCORMCraft can’t accept what your LMS sent: {e}. {SETUP}")),
            Refusal::NoCourse => (StatusCode::NOT_FOUND, "This link doesn’t open a course", "Ask your teacher to check the link in your LMS.".to_owned()),
            Refusal::NotPublished => (StatusCode::NOT_FOUND, "This course isn’t published", "Ask your teacher to publish it in SCORMCraft, then open it again.".to_owned()),
            Refusal::Busy => (StatusCode::TOO_MANY_REQUESTS, "Too many people at once", "Wait a minute, then open the course again.".to_owned()),
            Refusal::Full => (StatusCode::INSUFFICIENT_STORAGE, "There is no room to keep your progress", "Ask your teacher to tell whoever looks after SCORMCraft that its storage is full.".to_owned()),
            Refusal::Broken(detail) => {
                tracing::error!(%detail, "an LTI launch failed");
                (StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong", AGAIN.to_owned())
            }
        };
        page(status, title, &text, "")
    }
}

fn lower(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

const PAGE_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors *";
const PAGE_CSS: &str = "body{font:18px/1.5 system-ui,sans-serif;margin:15vh auto;max-width:32em;padding:0 1em}h1{font-size:1.4em}\
    ul{margin:1em 0;padding:0;list-style:none}li{display:flex;gap:1em;align-items:center;justify-content:space-between;padding:.5em 0;border-bottom:1px solid #ccc}\
    li span{min-width:0;overflow-wrap:anywhere}button{font:inherit;padding:.25em 1em;cursor:pointer}";

/// A page with a message. `more` is HTML; the rest is text.
fn page(status: StatusCode, title: &str, text: &str, more: &str) -> Response {
    let (title, text) = (escape(title), escape(text));
    let body = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{title}</title>\
         <style>{PAGE_CSS}</style><body><h1>{title}</h1><p>{text}</p>{more}</body></html>"
    );
    (status, [(CONTENT_TYPE, "text/html; charset=utf-8"), (CONTENT_SECURITY_POLICY, PAGE_CSP), (CACHE_CONTROL, "no-store")], body).into_response()
}

fn go(status: StatusCode, to: &str, cookie: String) -> Result<Response, Refusal> {
    let value = |v: &str| HeaderValue::from_str(v).map_err(|e| Refusal::Broken(e.to_string()));
    Ok((status, [(LOCATION, value(to)?), (SET_COOKIE, value(&cookie)?), (CACHE_CONTROL, HeaderValue::from_static("no-store"))]).into_response())
}

/// How an LMS starts a sign-in.
#[derive(Debug, Deserialize, Serialize)]
pub struct LoginRequest {
    iss: String,
    login_hint: String,
    target_link_uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lti_message_hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    client_id: Option<String>,
}

impl LoginRequest {
    fn pairs(&self) -> Vec<(&'static str, &str)> {
        let mut out = vec![("iss", self.iss.as_str()), ("login_hint", &self.login_hint), ("target_link_uri", &self.target_link_uri)];
        out.extend(self.lti_message_hint.as_deref().map(|h| ("lti_message_hint", h)));
        out.extend(self.client_id.as_deref().map(|c| ("client_id", c)));
        out
    }
}

fn query(pairs: &[(&str, &str)]) -> String {
    form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs).finish()
}

/// The cookie that ties a sign-in to a browser. Each has its own name, as a
/// page in an LMS may open several courses at once.
fn cookie_name(state_hash: &str) -> String {
    format!("scormcraft_lti_{}", state_hash.get(..16).unwrap_or(state_hash))
}

fn cookie(s: &AppState, state_hash: &str, value: &str, seconds: i64) -> String {
    // In the LMS's frame this is another site's cookie, so it must say so,
    // and may have to be kept for that LMS alone (`Partitioned`).
    let site = if s.config.secure_cookies { "; SameSite=None; Secure; Partitioned" } else { "; SameSite=Lax" };
    format!("{}={value}; HttpOnly; Path={LTI_PATH}; Max-Age={seconds}{site}", cookie_name(state_hash))
}

fn has_cookie(headers: &HeaderMap, state_hash: &str, state: &str) -> bool {
    let name = cookie_name(state_hash);
    let all = headers.get_all(COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';'));
    all.filter_map(|kv| kv.trim().split_once('=')).any(|(k, v)| k == name && v == state)
}

pub async fn login(s: State<AppState>, ip: ClientIp, id: Path<Id>, req: Result<Query<LoginRequest>, QueryRejection>) -> Response {
    start(s, ip, id, req.ok().map(|Query(r)| r)).await.unwrap_or_else(Refusal::into_response)
}

pub async fn login_post(s: State<AppState>, ip: ClientIp, id: Path<Id>, req: Result<Form<LoginRequest>, FormRejection>) -> Response {
    start(s, ip, id, req.ok().map(|Form(r)| r)).await.unwrap_or_else(Refusal::into_response)
}

async fn start(State(s): State<AppState>, ClientIp(ip): ClientIp, Path(id): Path<Id>, req: Option<LoginRequest>) -> Result<Response, Refusal> {
    s.limits.lti_login.take(&ip).map_err(|_| Refusal::Busy)?;
    let req = req.filter(|r| r.pairs().iter().all(|(_, v)| v.len() <= MAX_HINT)).ok_or(Refusal::Unknown)?;
    let request = query(&req.pairs());
    if request.len() > MAX_LOGIN {
        return Err(Refusal::Unknown);
    }
    let lms = s.db.lti_platform(&id).await?.settings;
    if !lms.ready() || req.iss != lms.issuer || req.client_id.as_ref().is_some_and(|c| *c != lms.client_id) {
        return Err(Refusal::Unknown);
    }
    let (state, nonce) = (new_session_token(), new_session_token());
    let hash = token_hash(&state);
    let ends = now() + chrono::Duration::minutes(LOGIN_MINUTES);
    s.db.start_lti_login(&id, &hash, &LtiLogin { nonce: nonce.clone(), request }, ends).await?;
    let back = format!("{}{LTI_PATH}{id}/launch", s.config.public_url);
    let mut ask = vec![
        ("scope", "openid"),
        ("response_type", "id_token"),
        ("response_mode", "form_post"),
        ("prompt", "none"),
        ("client_id", &lms.client_id),
        ("redirect_uri", &back),
        ("login_hint", &req.login_hint),
        ("state", &state),
        ("nonce", &nonce),
    ];
    ask.extend(req.lti_message_hint.as_deref().map(|h| ("lti_message_hint", h)));
    let joint = if lms.login_url.contains('?') { '&' } else { '?' };
    go(StatusCode::FOUND, &format!("{}{joint}{}", lms.login_url, query(&ask)), cookie(&s, &hash, &state, LOGIN_MINUTES * 60))
}

/// What the LMS posts back: a launch, or why there isn't one.
#[derive(Deserialize)]
pub struct Answer {
    state: String,
    id_token: Option<String>,
}

pub async fn launch(s: State<AppState>, ip: ClientIp, id: Path<Id>, headers: HeaderMap, answer: Result<Form<Answer>, FormRejection>) -> Response {
    open(s, ip, id, headers, answer.ok().map(|Form(a)| a)).await.unwrap_or_else(Refusal::into_response)
}

async fn open(State(s): State<AppState>, ClientIp(ip): ClientIp, Path(id): Path<Id>, headers: HeaderMap, answer: Option<Answer>) -> Result<Response, Refusal> {
    s.limits.lti_login.take(&ip).map_err(|_| Refusal::Busy)?;
    let answer = answer.ok_or(Refusal::Expired)?;
    let platform = s.db.lti_platform(&id).await?;
    let hash = token_hash(&answer.state);
    // Used up here, whatever comes of it.
    let login = match s.db.take_lti_login(&id, &hash).await {
        Ok(l) => l,
        Err(StoreError::NotFound) => return Err(Refusal::Expired),
        Err(e) => return Err(e.into()),
    };
    if !has_cookie(&headers, &hash, &answer.state) {
        return Err(Refusal::NewTab(format!("{}{LTI_PATH}{id}/login?{}", s.config.public_url, login.request)));
    }
    let token = answer.id_token.ok_or(Refusal::LmsSaidNo)?;
    let launch = match verified(&s, &platform.settings, &login.nonce, &token).await? {
        Message::Launch(l) => *l,
        Message::Pick(p) => return picker(&s, &platform, p, cookie(&s, &hash, "", 0)).await,
    };
    let course = course_of(&s.config.public_url, &launch.target).ok_or(Refusal::NoCourse)?;
    if s.db.publication(&platform.tenant_id, &course).await?.is_none() {
        return Err(Refusal::NotPublished);
    }
    let session = LtiSession {
        platform_id: id,
        tenant_id: platform.tenant_id,
        course_id: course,
        deployment: launch.deployment,
        resource_link: launch.resource_link,
        learner: launch.user,
        name: launch.name,
        instructor: launch.role == LaunchRole::Instructor,
        context: launch.context,
        context_title: launch.context_title,
    };
    s.db.open_lti_link(&session, &LtiServices { gradebook: launch.gradebook, class_list: launch.class_list }).await?;
    let token = new_session_token();
    s.db.create_lti_session(&token_hash(&token), &session, now() + chrono::Duration::hours(SESSION_HOURS)).await?;
    go(StatusCode::SEE_OTHER, &format!("{PLAY_PATH}{token}/"), cookie(&s, &hash, "", 0))
}

async fn verified(s: &AppState, lms: &NewLtiPlatform, nonce: &str, token: &str) -> Result<Message, Refusal> {
    let expected = Expected { issuer: &lms.issuer, client_id: &lms.client_id, deployments: &lms.deployments, nonce };
    let check = |keys: &Value| scormcraft_lti::verify(token, keys, &expected, now().timestamp());
    let fetch = |fresh| s.lms_keys.get(&lms.keys_url, s.config.lti_private, fresh);
    match check(&*fetch(false).await.ok_or(Refusal::KeysUnreachable)?) {
        // It may have changed its keys since we looked.
        Err(LaunchError::UnknownKey) => check(&*fetch(true).await.ok_or(Refusal::KeysUnreachable)?),
        done => done,
    }
    .map_err(Refusal::Launch)
}

/// Most courses a teacher is shown.
const MAX_PICKS: u32 = 500;

/// The published courses, each with a button that takes it to the LMS. The
/// answers are signed here and now, so the page needs no script, and nothing
/// has to be remembered until one is chosen.
async fn picker(s: &AppState, lms: &LtiPlatform, pick: Pick, cookie: String) -> Result<Response, Refusal> {
    let back: Option<Uri> = pick.return_url.parse().ok();
    let private = s.config.lti_private;
    if !back.is_some_and(|u| u.authority().is_some() && (u.scheme_str() == Some("https") || (private && u.scheme_str() == Some("http")))) {
        return Err(Refusal::Launch(LaunchError::Malformed));
    }
    let courses = s.db.published_courses(&lms.tenant_id, MAX_PICKS).await?;
    let key = s.signing_key(&lms.id).await.map_err(|e| Refusal::Broken(format!("{e:?}")))?;
    let (issuer, client_id, public_url) = (lms.settings.issuer.clone(), lms.settings.client_id.clone(), s.config.public_url.clone());
    let none = courses.is_empty();
    let write = move || {
        let form = |course: Option<Picked>, button: &str| {
            let answer = pick.answer(&key, &issuer, &client_id, course, &new_session_token(), now().timestamp())?;
            let to = escape(&pick.return_url);
            Ok::<_, scormcraft_lti::KeyError>(format!("<form method=\"post\" action=\"{to}\"><input type=\"hidden\" name=\"JWT\" value=\"{answer}\">{button}</form>"))
        };
        let mut list = String::new();
        for c in &courses {
            let (id, title) = (&c.course_id, escape(&c.title));
            let button = format!("<button aria-labelledby=\"add-{id} name-{id}\" id=\"add-{id}\">Add</button>");
            let url = format!("{public_url}{LTI_COURSE_PATH}{id}");
            let picked = Picked { title: &c.title, url: &url, scored: c.scored != Some(false) };
            list += &format!("<li><span id=\"name-{id}\">{title}</span>{}</li>", form(Some(picked), &button)?);
        }
        Ok::<_, scormcraft_lti::KeyError>(format!("<ul>{list}</ul>{}", form(None, "<button>Cancel</button>")?))
    };
    let more = tokio::task::spawn_blocking(write).await.map_err(|e| Refusal::Broken(e.to_string()))?.map_err(|e| Refusal::Broken(e.to_string()))?;
    let text = if none { "No course is published yet. Publish one in SCORMCraft under File › Export, then come back." } else { "Only published courses are listed." };
    let mut res = page(StatusCode::OK, "Add a course", text, &more);
    // The LMS may send the choice on to another of its addresses.
    let to = if private { "https: http:" } else { "https:" };
    let csp = PAGE_CSP.replace("form-action 'none'", &format!("form-action {to}"));
    let value = |v: &str| HeaderValue::from_str(v).map_err(|e| Refusal::Broken(e.to_string()));
    res.headers_mut().insert(CONTENT_SECURITY_POLICY, value(&csp)?);
    res.headers_mut().insert(SET_COOKIE, value(&cookie)?);
    Ok(res)
}

/// The course a link in an LMS is to, if it is one of this server's.
fn course_of(public_url: &str, target: &str) -> Option<Id> {
    let path = target.strip_prefix(public_url)?.strip_prefix(LTI_COURSE_PATH)?;
    Id::try_from(path.split(['?', '#']).next()?.trim_end_matches('/').to_owned()).ok()
}

/// The public half of the key this server signs with for one LMS (see
/// `lti_services`).
pub async fn keys(State(s): State<AppState>, ClientIp(ip): ClientIp, Path(id): Path<Id>) -> ApiResult<Json<Value>> {
    s.limits.lti_login.take(&ip)?;
    Ok(Json(serde_json::json!({ "keys": [s.signing_key(&id).await?.public_jwk()] })))
}

/// A link meant for an LMS, opened without one.
pub async fn course() -> Response {
    page(StatusCode::OK, "Open this course from your LMS", "This address is for a link in an LMS, which signs you in and keeps your progress.", "")
}

// --- The LMS's keys -------------------------------------------------------

/// How long keys are used before they are fetched again.
const KEYS_FRESH: Duration = Duration::from_secs(60 * 60);
/// The least time between two fetches of the same keys, whoever asks.
const KEYS_REST: Duration = Duration::from_secs(20);
/// The longest any request to an LMS may take, and the most keys may bring.
const KEYS_WAIT: Duration = Duration::from_secs(8);
const MAX_KEYS_BYTES: u64 = 256 * 1024;
/// Addresses remembered.
const MAX_REMEMBERED: usize = 500;

#[derive(Default)]
struct Fetched {
    tried: Option<Instant>,
    /// When they were fetched, and the keys.
    keys: Option<(Instant, Arc<Value>)>,
}

/// The public keys of LMSs, by address. Each address is fetched by one caller
/// at a time, and the others wait for its answer.
#[derive(Default)]
pub struct Keys(std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<Fetched>>>>);

impl Keys {
    /// The keys at `url`; with `fresh`, not from memory unless they were
    /// fetched a moment ago. `None` when they can't be had.
    async fn get(&self, url: &str, private: bool, fresh: bool) -> Option<Arc<Value>> {
        let slot = {
            let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if all.len() >= MAX_REMEMBERED && !all.contains_key(url) {
                all.retain(|_, f| Arc::strong_count(f) > 1);
            }
            all.entry(url.to_owned()).or_default().clone()
        };
        let mut f = slot.lock().await;
        let known = f.keys.as_ref().filter(|(at, _)| at.elapsed() < KEYS_FRESH).map(|(_, k)| k.clone());
        if (!fresh && known.is_some()) || f.tried.is_some_and(|t| t.elapsed() < KEYS_REST) {
            return known;
        }
        f.tried = Some(Instant::now());
        let at = url.to_owned();
        match tokio::task::spawn_blocking(move || fetch(&at, private)).await {
            Ok(Ok(keys)) => {
                let keys = Arc::new(keys);
                f.keys = Some((Instant::now(), keys.clone()));
                Some(keys)
            }
            Ok(Err(e)) => {
                tracing::warn!(%url, "an LMS's keys couldn't be fetched: {e}");
                known
            }
            Err(_) => known,
        }
    }
}

/// What every request to an LMS is made with.
pub(crate) fn agent(private: bool) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .https_only(!private)
        // Either would take the request somewhere that wasn't checked.
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(KEYS_WAIT))
        .user_agent("SCORMCraft")
        .build();
    ureq::Agent::with_parts(config, DefaultConnector::default(), Public { any: private, inner: DefaultResolver::default() })
}

fn fetch(url: &str, private: bool) -> Result<Value, String> {
    let agent = agent(private);
    let mut res = agent.get(url).call().map_err(|e| e.to_string())?;
    if res.status() != 200 {
        return Err(format!("it answered {}", res.status()));
    }
    let text = res.body_mut().with_config().limit(MAX_KEYS_BYTES).read_to_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// Finds a host's addresses and keeps the public ones, so that a registered
/// address can't reach the server's own network. It works on what the
/// connection is then made to, so a name that changes its answer gains
/// nothing.
#[derive(Debug)]
struct Public {
    any: bool,
    inner: DefaultResolver,
}

impl Resolver for Public {
    fn resolve(&self, uri: &Uri, config: &ureq::config::Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.inner.resolve(uri, config, timeout)?;
        let mut kept = self.empty();
        for a in found.iter().filter(|a| self.any || is_public(a.ip())) {
            kept.push(*a);
        }
        if kept.is_empty() { Err(ureq::Error::HostNotFound) } else { Ok(kept) }
    }
}

/// Whether an address is on the open internet.
fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_documentation()
                || a == 0
                || a >= 224
                || (a == 100 && (64..128).contains(&b))
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (b == 18 || b == 19)))
        }
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_public(v4.into()),
            None => {
                let s = v6.segments();
                // Only 2000::/3 is given out, and parts of it hold an IPv4
                // address or are for documentation.
                (s[0] & 0xe000) == 0x2000 && s[0] != 0x2002 && !(s[0] == 0x2001 && (s[1] < 0x0200 || s[1] == 0x0db8))
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_on_the_open_internet_are_public() {
        for yes in ["8.8.8.8", "172.32.0.1", "100.128.0.1", "2606:4700::1111", "::ffff:8.8.8.8"] {
            assert!(is_public(yes.parse().unwrap()), "{yes}");
        }
        for no in [
            "127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "192.0.0.1", "198.18.0.1", "224.0.0.1",
            "255.255.255.255", "::1", "::", "fe80::1", "fd00::1", "::ffff:127.0.0.1", "64:ff9b::7f00:1", "2002:7f00:1::", "2001::1", "2001:db8::1", "ff02::1",
        ] {
            assert!(!is_public(no.parse().unwrap()), "{no}");
        }
    }

    #[test]
    fn a_registered_address_cannot_reach_the_servers_own_network() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        for host in ["127.0.0.1", "localhost", "[::ffff:127.0.0.1]", "2130706433"] {
            assert!(fetch(&format!("https://{host}:{port}/keys"), false).is_err(), "{host}");
        }
        assert!(listener.accept().is_err(), "nothing connected");
        assert!(fetch("http://example.com/keys", false).is_err(), "not without HTTPS");
    }

    #[test]
    fn a_link_opens_only_this_servers_courses() {
        let id = "00000001-0000-4000-8000-000000000000";
        let of = |t: &str| course_of("https://sc.example", t).map(|i| i.to_string());
        for yes in [format!("https://sc.example/lti/course/{id}"), format!("https://sc.example/lti/course/{id}/?x=1")] {
            assert_eq!(of(&yes).as_deref(), Some(id));
        }
        for no in [format!("https://sc.example.evil/lti/course/{id}"), format!("https://other.example/lti/course/{id}"), "https://sc.example/lti/course/x".into(), "https://sc.example/".into()] {
            assert_eq!(of(&no), None, "{no}");
        }
    }
}
