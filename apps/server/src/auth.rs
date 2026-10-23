//! Sign-up, login and sessions, plus the extractors that authenticate a
//! request and authorise it against a tenant.

use axum::extract::{FromRequestParts, State};
use axum::http::header::{AUTHORIZATION, COOKIE, SET_COOKIE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use podium_api::{
    AddMemberRequest, LoginRequest, Me, SessionResponse, SignupRequest, TenantInfo, UserInfo, CSRF_HEADER,
    SESSION_COOKIE,
};
use podium_auth::{Permission, Role};
use podium_core::{now, Id};
use podium_store::{StoreError, User, UserStore};

use crate::error::{ApiError, ApiPath, ApiResult, JsonBody};
use crate::limit::ClientIp;
use crate::AppState;

/// An authenticated user.
pub struct Authed {
    pub user: User,
    token_hash: String,
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers.get(AUTHORIZATION)?.to_str().ok()?.strip_prefix("Bearer ")
}

fn cookie(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|kv| kv.trim().strip_prefix(SESSION_COOKIE)?.strip_prefix('='))
}

impl FromRequestParts<AppState> for Authed {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let (token, via_cookie) = match bearer(&parts.headers) {
            Some(t) => (t, false),
            None => (cookie(&parts.headers).ok_or(ApiError::Unauthorized)?, true),
        };
        let reads_only = matches!(parts.method, Method::GET | Method::HEAD);
        if via_cookie && !reads_only && !parts.headers.contains_key(CSRF_HEADER) {
            return Err(ApiError::CsrfRequired);
        }
        let token_hash = podium_auth::token_hash(token);
        match state.db.session_user(&token_hash).await {
            Ok(user) => Ok(Authed { user, token_hash }),
            Err(StoreError::NotFound) => Err(ApiError::Unauthorized),
            Err(e) => Err(e.into()),
        }
    }
}

impl Authed {
    /// The caller's role in `tenant`, failing unless it grants `p`.
    /// Non-members get `NotFound` so tenant ids can't be probed.
    pub async fn require(&self, state: &AppState, tenant: &Id, p: Permission) -> ApiResult<Role> {
        let role = state.db.member_role(tenant, &self.user.id).await?.ok_or(ApiError::NotFound)?;
        if role.allows(p) { Ok(role) } else { Err(ApiError::Forbidden("your role does not allow this")) }
    }
}

fn user_info(u: &User) -> UserInfo {
    UserInfo { id: u.id.clone(), email: u.email.clone(), name: u.name.clone() }
}

async fn me_for(state: &AppState, user: &User) -> ApiResult<Me> {
    let tenants = state
        .db
        .memberships(&user.id)
        .await?
        .into_iter()
        .map(|m| TenantInfo { id: m.tenant.id, name: m.tenant.name, slug: m.tenant.slug, role: m.role })
        .collect();
    Ok(Me { user: user_info(user), tenants })
}

/// The `Set-Cookie` value for the session cookie; `Max-Age=0` clears it.
fn session_cookie(state: &AppState, token: &str, max_age: i64) -> String {
    let secure = if state.config.secure_cookies { "; Secure" } else { "" };
    format!("{SESSION_COOKIE}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age}{secure}")
}

/// Start a session: return the token in the body and as an HttpOnly cookie.
async fn start_session(state: &AppState, user: &User, status: StatusCode) -> ApiResult<Response> {
    let token = podium_auth::new_session_token();
    let expires_at = now() + state.config.session_ttl;
    state.db.create_session(&user.id, &podium_auth::token_hash(&token), expires_at).await?;
    let cookie = session_cookie(state, &token, state.config.session_ttl.num_seconds());
    let body = SessionResponse { token, expires_at, me: me_for(state, user).await? };
    let mut res = (status, Json(body)).into_response();
    res.headers_mut().insert(SET_COOKIE, HeaderValue::from_str(&cookie).map_err(|e| ApiError::Internal(e.to_string()))?);
    Ok(res)
}

/// Lower-case, hyphenated slug from an organisation name.
fn slugify(name: &str) -> String {
    let mut s = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
    }
    let s = s.trim_end_matches('-');
    let s = if s.is_empty() { "org" } else { s };
    s.chars().take(48).collect::<String>().trim_end_matches('-').to_owned()
}

/// Rate-limit key for an email: normalised when it is one, so `Ada@X.com`
/// and `ada@x.com` share a bucket.
fn account_key(email: &str) -> String {
    podium_store::normalize_email(email).unwrap_or_else(|| email.trim().to_lowercase())
}

pub async fn signup(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    JsonBody(req): JsonBody<SignupRequest>,
) -> ApiResult<Response> {
    // Checked before the expensive hash; the store checks it again.
    let organization = req.organization.trim();
    if !(1..=podium_core::limits::MAX_NAME).contains(&organization.chars().count()) {
        return Err(ApiError::invalid(
            "organization",
            format!("must be 1..={} characters", podium_core::limits::MAX_NAME),
        ));
    }
    state.limits.signup_ip.take(&ip)?;
    state.limits.signup_email.take(&account_key(&req.email))?;
    let password = req.password.clone();
    let hash = state
        .limits
        .hash(move || podium_auth::hash_password(&password))
        .await?
        .map_err(|e| ApiError::invalid("password", e.to_string()))?;
    // One transaction: user, tenant and membership exist together or not
    // at all.
    let base = slugify(organization);
    let slugs: Vec<String> = std::iter::once(base.clone())
        .chain((0..4).map(|_| format!("{base}-{}", &Id::new().as_str()[..6])))
        .collect();
    let (user, _) = match state.db.create_account(&req.email, &req.name, &hash, organization, &slugs).await {
        // Accepted residual risk (MBK-004): sign-up has to say the email is
        // taken. The per-address and per-email limits above cap how fast
        // anyone can probe with it.
        Err(StoreError::AlreadyExists) => return Err(ApiError::AlreadyExists("that email is already registered")),
        other => other?,
    };
    start_session(&state, &user, StatusCode::CREATED).await
}

/// Each attempt counts against the caller's address; failures also count
/// against the account, so guessing one password from many addresses is
/// throttled too.
pub async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    JsonBody(req): JsonBody<LoginRequest>,
) -> ApiResult<Response> {
    state.limits.login_ip.take(&ip)?;
    let account = account_key(&req.email);
    state.limits.login_account.take(&account)?;
    let found = match state.db.find_login(&req.email).await {
        Ok(f) => Some(f),
        Err(StoreError::NotFound) => None,
        Err(e) => return Err(e.into()),
    };
    let phc = found.as_ref().map(|(_, h)| h.clone());
    let password = req.password;
    // The dummy hash is computed on first use, so that happens on the
    // bounded pool too.
    let ok = state
        .limits
        .hash(move || {
            let phc = phc.as_deref().unwrap_or_else(|| podium_auth::dummy_hash());
            podium_auth::verify_password(&password, phc)
        })
        .await?;
    match found {
        Some((user, _)) if ok => {
            state.limits.login_account.give_back(&account);
            start_session(&state, &user, StatusCode::OK).await
        }
        _ => Err(ApiError::InvalidCredentials),
    }
}

pub async fn logout(State(state): State<AppState>, authed: Authed) -> ApiResult<Response> {
    state.db.delete_session(&authed.token_hash).await?;
    let clear = session_cookie(&state, "", 0);
    let mut res = StatusCode::NO_CONTENT.into_response();
    res.headers_mut().insert(SET_COOKIE, HeaderValue::from_str(&clear).expect("ASCII cookie"));
    Ok(res)
}

pub async fn me(State(state): State<AppState>, authed: Authed) -> ApiResult<Json<Me>> {
    Ok(Json(me_for(&state, &authed.user).await?))
}

pub async fn add_member(
    State(state): State<AppState>,
    authed: Authed,
    ApiPath(tenant): ApiPath<Id>,
    JsonBody(req): JsonBody<AddMemberRequest>,
) -> ApiResult<StatusCode> {
    let my_role = authed.require(&state, &tenant, Permission::ManageMembers).await?;
    // Nobody can grant a role above their own.
    if req.role < my_role {
        return Err(ApiError::Forbidden("cannot grant a role higher than your own"));
    }
    // The answer is the same whether or not the email has an account: an
    // unknown email is invited, and joins when it signs up. Only this
    // tenant's own members and invitations can make it differ (`403` below).
    let existing = match state.db.find_login(&req.email).await {
        Ok((u, _)) => Some(u),
        Err(StoreError::NotFound) => None,
        Err(e) => return Err(e.into()),
    };
    let current = match &existing {
        Some(u) => state.db.member_role(&tenant, &u.id).await?,
        None => state.db.invitation_role(&tenant, &req.email).await?,
    };
    // Nor change the role of someone above them.
    if current.is_some_and(|r| r < my_role) {
        return Err(ApiError::Forbidden("cannot change the role of someone above you"));
    }
    match existing {
        Some(u) => state.db.add_member(&tenant, &u.id, req.role).await?,
        None => state.db.invite(&tenant, &req.email, req.role).await?,
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::slugify;

    #[test]
    fn slugs() {
        assert_eq!(slugify("Acme Training, Inc."), "acme-training-inc");
        assert_eq!(slugify("  ¡¡ "), "org");
        assert_eq!(slugify("Ünïcode Org"), "n-code-org");
    }
}
