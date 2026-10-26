//! An organisation's people: list members and invitations, add or invite
//! someone (with an email to tell them), change a role, remove a member and
//! withdraw an invitation. All need `ManageMembers`, and nobody may act on a
//! role above their own.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use podium_api::{AddMemberRequest, CancelInvitationRequest, InvitationInfo, MemberInfo, MembersInfo};
use podium_auth::{Permission, Role};
use podium_core::Id;
use podium_store::{StoreError, TenantStore, UserStore, INVITATION_DAYS};

use crate::auth::Authed;
use crate::error::{ApiError, ApiPath as Path, ApiResult, JsonBody};
use crate::mail::Email;
use crate::AppState;

pub async fn list(State(s): State<AppState>, authed: Authed, Path(tenant): Path<Id>) -> ApiResult<Json<MembersInfo>> {
    authed.require(&s, &tenant, Permission::ManageMembers).await?;
    let members = s.db.members(&tenant).await?;
    let invitations = s.db.invitations(&tenant).await?;
    Ok(Json(MembersInfo {
        members: members
            .into_iter()
            .map(|m| MemberInfo { user_id: m.user.id, name: m.user.name, email: m.user.email, role: m.role, since: m.since })
            .collect(),
        invitations: invitations
            .into_iter()
            .map(|i| InvitationInfo {
                expires_at: i.sent_at + chrono::Duration::days(INVITATION_DAYS),
                email: i.email,
                role: i.role,
                sent_at: i.sent_at,
            })
            .collect(),
    }))
}

pub async fn add(
    State(s): State<AppState>,
    authed: Authed,
    Path(tenant): Path<Id>,
    JsonBody(req): JsonBody<AddMemberRequest>,
) -> ApiResult<StatusCode> {
    let my_role = authed.require(&s, &tenant, Permission::ManageMembers).await?;
    // Nobody can grant a role above their own.
    if req.role < my_role {
        return Err(ApiError::Forbidden("cannot grant a role higher than your own"));
    }
    // The answer is the same whether or not the email has an account: an
    // unknown email is invited, and joins when it signs up. Only this
    // tenant's own members and invitations can make it differ (`403` below).
    let existing = match s.db.find_login(&req.email).await {
        Ok((u, _)) => Some(u),
        Err(StoreError::NotFound) => None,
        Err(e) => return Err(e.into()),
    };
    let current = match &existing {
        Some(u) => s.db.member_role(&tenant, &u.id).await?,
        None => s.db.invitation_role(&tenant, &req.email).await?,
    };
    // Nor change the role of someone above them.
    if current.is_some_and(|r| r < my_role) {
        return Err(ApiError::Forbidden("cannot change the role of someone above you"));
    }
    if current.is_none() && s.mailer.sends() {
        s.limits.mail(authed.user.id.as_str(), tenant.as_str(), &req.email)?;
    }
    match &existing {
        Some(u) => s.db.add_member(&tenant, &u.id, req.role).await?,
        None => s.db.invite(&tenant, &req.email, req.role).await?,
    }
    // Tell them, unless this only changed the role of someone already in.
    if current.is_none() {
        let org = s.db.get_tenant(&tenant).await?.name;
        let from = &authed.user.name;
        let role = role_name(req.role);
        let url = format!("{}/login", s.config.public_url);
        let (subject, text) = match &existing {
            Some(u) => (
                format!("{from} added you to {org} on Podium"),
                format!("Hi {name},\n\n{from} added you to {org} on Podium as {role}.\n\nSign in to see its courses:\n{url}\n", name = u.name),
            ),
            None => (
                format!("{from} invited you to {org} on Podium"),
                format!(
                    "Hi,\n\n{from} invited you to join {org} on Podium as {role}.\n\n\
                     Create your account with this email address within {INVITATION_DAYS} days, and you'll be in:\n{url}\n"
                ),
            ),
        };
        s.mailer.send(Email { to: req.email.trim().to_owned(), subject, text });
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove(State(s): State<AppState>, authed: Authed, Path((tenant, user)): Path<(Id, Id)>) -> ApiResult<StatusCode> {
    let my_role = authed.require(&s, &tenant, Permission::ManageMembers).await?;
    let theirs = s.db.member_role(&tenant, &user).await?.ok_or(ApiError::NotFound)?;
    if theirs < my_role {
        return Err(ApiError::Forbidden("cannot remove someone above you"));
    }
    s.db.remove_member(&tenant, &user).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn cancel_invitation(
    State(s): State<AppState>,
    authed: Authed,
    Path(tenant): Path<Id>,
    JsonBody(req): JsonBody<CancelInvitationRequest>,
) -> ApiResult<StatusCode> {
    let my_role = authed.require(&s, &tenant, Permission::ManageMembers).await?;
    let theirs = s.db.invitation_role(&tenant, &req.email).await?.ok_or(ApiError::NotFound)?;
    if theirs < my_role {
        return Err(ApiError::Forbidden("cannot withdraw an invitation above your role"));
    }
    s.db.cancel_invitation(&tenant, &req.email).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A role as an email says it.
fn role_name(r: Role) -> &'static str {
    match r {
        Role::Owner => "an owner",
        Role::Admin => "an admin",
        Role::Author => "an author",
        Role::Reviewer => "a reviewer",
        Role::Viewer => "a viewer",
    }
}
