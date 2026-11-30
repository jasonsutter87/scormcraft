//! An organisation's people: list members and invitations, invite someone
//! (with an email holding the link to accept), change a role, remove a
//! member, turn a member's access off and on, and withdraw an invitation.
//! All need `ManageMembers`, and nobody may act on a role above their own.
//!
//! Nobody joins an organisation without opening their invitation's link,
//! signed in with the invited address: SCORMCraft doesn't verify addresses, so
//! signing up with one proves nothing, and the link (sent to it) does.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use scormcraft_api::{
    AcceptInvitationRequest, AddMemberRequest, CancelInvitationRequest, InvitationInfo, InvitationSent, MemberAccessRequest, MemberInfo, MembersInfo, TenantInfo,
};
use scormcraft_auth::{Permission, Role};
use scormcraft_core::Id;
use scormcraft_store::{StoreError, TenantStore, UserStore, INVITATION_DAYS};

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
            .map(|m| MemberInfo {
                user_id: m.user.id,
                name: m.user.name,
                email: m.user.email,
                role: m.role,
                since: m.since,
                suspended: m.suspended,
            })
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
) -> ApiResult<Response> {
    let my_role = authed.require(&s, &tenant, Permission::ManageMembers).await?;
    // Nobody can grant a role above their own.
    if req.role < my_role {
        return Err(ApiError::Forbidden("cannot grant a role higher than your own"));
    }
    // Someone already in has their role changed. Anyone else is invited, the
    // same way whether or not the address has an account, so the answer
    // doesn't tell who does. Only this tenant's own members and invitations
    // make it differ (`403` below).
    let member = match s.db.find_login(&req.email).await {
        Ok((u, _)) => s.db.member_role(&tenant, &u.id).await?.map(|r| (u, r)),
        Err(StoreError::NotFound) => None,
        Err(e) => return Err(e.into()),
    };
    let invited = s.db.invitation_role(&tenant, &req.email).await?;
    // Nor change the role of someone above them.
    if member.as_ref().map(|(_, r)| *r).or(invited).is_some_and(|r| r < my_role) {
        return Err(ApiError::Forbidden("cannot change the role of someone above you"));
    }
    // A seat more on the Solo plan is refused.
    let was = member.as_ref().map(|(_, r)| *r);
    if crate::billing::takes_seat(req.role) && !was.is_some_and(crate::billing::takes_seat) {
        crate::billing::check_seat(&s, &tenant).await?;
    }
    if let Some((u, _)) = member {
        s.db.add_member(&tenant, &u.id, req.role).await?;
        crate::billing::sync_seats(&s, &tenant).await;
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    if s.mailer.sends() {
        s.limits.mail(authed.user.id.as_str(), tenant.as_str(), &req.email)?;
    }
    let token = scormcraft_auth::new_session_token();
    s.db.invite(&tenant, &req.email, req.role, &scormcraft_auth::token_hash(&token)).await?;
    let link = format!("{}{}#{token}", s.config.public_url, scormcraft_api::INVITE_PATH);
    let org = s.db.get_tenant(&tenant).await?.name;
    let from = &authed.user.name;
    let role = role_name(req.role);
    s.mailer.send(Email {
        to: req.email.trim().to_owned(),
        subject: format!("{from} invited you to {org} on SCORMCraft"),
        text: format!(
            "Hi,\n\n{from} invited you to join {org} on SCORMCraft as {role}.\n\n\
             Open this link within {INVITATION_DAYS} days, signed in with this email address. If you have no \
             SCORMCraft account yet, you'll make one with this address first:\n{link}\n\n\
             The link is for you alone.\n"
        ),
    });
    Ok((StatusCode::CREATED, Json(InvitationSent { link, emailed: s.mailer.sends() })).into_response())
}

/// Take up an invitation: the signed-in user joins its organisation.
pub async fn accept_invitation(State(s): State<AppState>, authed: Authed, JsonBody(req): JsonBody<AcceptInvitationRequest>) -> ApiResult<Json<TenantInfo>> {
    let (tenant, role) = s.db.accept_invitation(&scormcraft_auth::token_hash(req.token.trim()), &authed.user.id).await?;
    crate::billing::sync_seats(&s, &tenant).await;
    let t = s.db.get_tenant(&tenant).await?;
    Ok(Json(TenantInfo { id: t.id, name: t.name, slug: t.slug, role, suspended: false }))
}

pub async fn remove(State(s): State<AppState>, authed: Authed, Path((tenant, user)): Path<(Id, Id)>) -> ApiResult<StatusCode> {
    let my_role = authed.require(&s, &tenant, Permission::ManageMembers).await?;
    let theirs = s.db.member_role(&tenant, &user).await?.ok_or(ApiError::NotFound)?;
    if theirs < my_role {
        return Err(ApiError::Forbidden("cannot remove someone above you"));
    }
    s.db.remove_member(&tenant, &user).await?;
    crate::billing::sync_seats(&s, &tenant).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Turn a member's access off or back on. Like removing someone, it needs
/// `ManageMembers` and a role no higher than theirs; nobody turns off their own.
pub async fn set_access(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, user)): Path<(Id, Id)>,
    JsonBody(req): JsonBody<MemberAccessRequest>,
) -> ApiResult<StatusCode> {
    let my_role = authed.require(&s, &tenant, Permission::ManageMembers).await?;
    let theirs = s.db.member_role(&tenant, &user).await?.ok_or(ApiError::NotFound)?;
    if theirs < my_role {
        return Err(ApiError::Forbidden("cannot change the access of someone above you"));
    }
    if user == authed.user.id {
        return Err(ApiError::Forbidden("cannot turn off your own access"));
    }
    if req.on && crate::billing::takes_seat(theirs) {
        crate::billing::check_seat(&s, &tenant).await?;
    }
    s.db.set_member_access(&tenant, &user, req.on).await?;
    crate::billing::sync_seats(&s, &tenant).await;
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
        Role::Author => "a contributor",
        Role::Reviewer => "a reviewer",
        Role::Viewer => "a viewer",
    }
}
