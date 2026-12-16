//! The Team page: who is in the organisation and what each may do, open
//! invitations, and a form to add someone. For people whose role manages
//! members; nobody can grant or change a role above their own. A member's
//! access can be turned off and back on without taking them out.

use dioxus::prelude::*;
use scormcraft_api::{AddMemberRequest, MembersInfo, Role};
use scormcraft_core::Id;

use crate::i18n::{mark, tr};
use crate::trf;
use crate::{api, Route, Session};

/// Every role, most to least, with what it allows. `Author` is called a
/// contributor; its stored name stays `author`.
const ROLES: [(Role, &str, &str); 5] = [
    (Role::Owner, mark("Owner"), mark("Everything, and can promote other owners")),
    (Role::Admin, mark("Admin"), mark("Everything, and manages the team")),
    (Role::Author, mark("Contributor"), mark("Makes, edits and publishes courses")),
    (Role::Reviewer, mark("Reviewer"), mark("Views courses and comments on them")),
    (Role::Viewer, mark("Viewer"), mark("Views courses")),
];

fn role_label(r: Role) -> &'static str {
    ROLES.iter().find(|x| x.0 == r).map_or("", |x| tr(x.1))
}

fn role_from(v: &str) -> Role {
    Role::parse(v).unwrap_or(Role::Viewer)
}

#[component]
pub fn TeamPage() -> Element {
    let session = use_context::<Session>();
    let nav = navigator();
    let tenant = session.tenant.read().clone();
    let tid = tenant.as_ref().map(|t| t.id.clone());
    let mut list = use_resource(move || {
        let tid = tid.clone();
        async move {
            match tid {
                Some(t) => api::members(&t).await.map_err(|e| e.describe()),
                None => Err(tr("You aren't a member of any organisation yet.").to_owned()),
            }
        }
    });
    let mut email = use_signal(String::new);
    let mut role = use_signal(|| Role::Author);
    let mut message = use_signal(|| None::<(bool, String)>);
    // The link of the invitation just sent, to pass on by hand.
    let mut link = use_signal(|| None::<String>);
    // One row at a time asks to confirm a removal.
    let mut confirm = use_signal(|| None::<Id>);

    let Some(tenant) = tenant else {
        return rsx! { div { class: "studio-empty", {tr("You aren't a member of any organisation yet.")} } };
    };
    let mine = tenant.role;
    let me = session.me.read().as_ref().map(|m| m.user.id.clone());
    // The roles this person may give: their own and below.
    let grantable: Vec<_> = ROLES.iter().filter(|r| r.0 >= mine).collect();

    let tid = tenant.id.clone();
    let invite = move |e: FormEvent| {
        let tid = tid.clone();
        async move {
            e.prevent_default();
            let address = email().trim().to_owned();
            if address.is_empty() {
                return;
            }
            match api::add_member(&tid, &AddMemberRequest { email: address.clone(), role: role() }).await {
                Ok(sent) => {
                    message.set(Some((true, match &sent {
                        Some(s) if s.emailed => trf!("Invited. We've emailed {address} a link to join.", address = address),
                        Some(_) => trf!("Invited. Email isn't set up here, so send {address} the link below.", address = address),
                        None => trf!("Done. {address}'s role is changed.", address = address),
                    })));
                    link.set(sent.map(|s| s.link));
                    email.set(String::new());
                    list.restart();
                }
                Err(e) => message.set(Some((false, e.describe()))),
            }
        }
    };

    rsx! {
        main { class: "studio-library team",
            div { class: "studio-library-head",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| { nav.push(Route::Library {}); }, {tr("← Courses")} }
                h1 { {tr("Team")} }
            }
            p { class: "studio-muted", {trf!("Everyone in {name}, and what they can do.", name = tenant.name)} }

            form { class: "team-invite", onsubmit: invite,
                label { class: "studio-field",
                    span { {tr("Email")} }
                    input { r#type: "email", required: true, placeholder: tr("name@example.com"), value: "{email}", oninput: move |e| email.set(e.value()) }
                }
                label { class: "studio-field",
                    span { {tr("Role")} }
                    select { onchange: move |e: FormEvent| role.set(role_from(&e.value())),
                        for (r, name, what) in grantable.iter().copied() {
                            option { key: "{r.as_str()}", value: r.as_str(), selected: role() == *r, {trf!("{role}: {what}", role = tr(name), what = tr(what))} }
                        }
                    }
                }
                button { r#type: "submit", class: "studio-button", {tr("Add to team")} }
            }
            p { class: "studio-muted team-note", {tr("Everyone you add gets a link to join, by email. They open it signed in with that address (making an account first if they need one), within 30 days.")} }
            if let Some((ok, m)) = message() {
                p { class: if ok { "studio-notice" } else { "studio-error" }, role: "status", "{m}" }
            }
            if let Some(l) = link() {
                label { class: "studio-field team-link",
                    span { {tr("Invitation link")} }
                    input { r#type: "text", readonly: true, value: "{l}" }
                }
            }

            match &*list.read() {
                None => rsx! { p { class: "studio-muted", {tr("Loading…")} } },
                Some(Err(e)) => rsx! { p { class: "studio-error", "{e}" } },
                Some(Ok(MembersInfo { members, invitations })) => rsx! {
                    h2 { class: "team-heading", {tr("Members")} }
                    p { class: "studio-muted team-note",
                        {
                            let off = members.iter().filter(|m| m.suspended).count();
                            let on = members.len() - off;
                            match (on, off) {
                                (1, 0) => tr("1 person has access.").to_owned(),
                                (_, 0) => trf!("{on} people have access.", on = on),
                                (1, _) => trf!("1 person has access; {off} turned off.", off = off),
                                _ => trf!("{on} people have access; {off} turned off.", on = on, off = off),
                            }
                        }
                    }
                    ul { class: "studio-course-list team-list", "aria-label": tr("Members"),
                        for m in members.clone() {
                            li { key: "{m.user_id}",
                                div { class: "studio-course",
                                    strong { if me.as_ref() == Some(&m.user_id) { {trf!("{name} (you)", name = m.name)} } else { "{m.name}" } }
                                    span { class: "studio-muted", "{m.email}" }
                                }
                                if m.suspended {
                                    span { class: "team-off", {tr("Access off")} }
                                }
                                if m.role >= mine && me.as_ref() != Some(&m.user_id) {
                                    select {
                                        "aria-label": trf!("Role for {name}", name = m.name),
                                        onchange: {
                                            let (tid, email) = (tenant.id.clone(), m.email.clone());
                                            move |e: FormEvent| {
                                                let (tid, email) = (tid.clone(), email.clone());
                                                async move {
                                                    let req = AddMemberRequest { email, role: role_from(&e.value()) };
                                                    match api::add_member(&tid, &req).await {
                                                        Ok(_) => message.set(None),
                                                        Err(e) => message.set(Some((false, e.describe()))),
                                                    }
                                                    list.restart();
                                                }
                                            }
                                        },
                                        for (r, name, _) in grantable.iter().copied() {
                                            option { key: "{r.as_str()}", value: r.as_str(), selected: m.role == *r, {tr(name)} }
                                        }
                                    }
                                    button {
                                        r#type: "button",
                                        class: "studio-button ghost small",
                                        "aria-label": if m.suspended { trf!("Turn on access for {name}", name = m.name) } else { trf!("Turn off access for {name}", name = m.name) },
                                        onclick: {
                                            let (tid, user, on) = (tenant.id.clone(), m.user_id.clone(), m.suspended);
                                            move |_| {
                                                let (tid, user) = (tid.clone(), user.clone());
                                                async move {
                                                    match api::set_member_access(&tid, &user, on).await {
                                                        Ok(()) => message.set(None),
                                                        Err(e) => message.set(Some((false, e.describe()))),
                                                    }
                                                    list.restart();
                                                }
                                            }
                                        },
                                        if m.suspended { {tr("Turn on access")} } else { {tr("Turn off access")} }
                                    }
                                    if confirm() == Some(m.user_id.clone()) {
                                        button {
                                            r#type: "button",
                                            class: "studio-button danger small",
                                            onclick: {
                                                let (tid, user) = (tenant.id.clone(), m.user_id.clone());
                                                move |_| {
                                                    let (tid, user) = (tid.clone(), user.clone());
                                                    async move {
                                                        if let Err(e) = api::remove_member(&tid, &user).await {
                                                            message.set(Some((false, e.describe())));
                                                        }
                                                        confirm.set(None);
                                                        list.restart();
                                                    }
                                                }
                                            },
                                            {trf!("Remove {name}", name = m.name)}
                                        }
                                        button { r#type: "button", class: "studio-button ghost small", onclick: move |_| confirm.set(None), {tr("Keep")} }
                                    } else {
                                        button {
                                            r#type: "button",
                                            class: "studio-button ghost small",
                                            "aria-label": trf!("Remove {name}", name = m.name),
                                            onclick: {
                                                let user = m.user_id.clone();
                                                move |_| confirm.set(Some(user.clone()))
                                            },
                                            {tr("Remove")}
                                        }
                                    }
                                } else {
                                    span { class: "team-role", "{role_label(m.role)}" }
                                }
                            }
                        }
                    }
                    if !invitations.is_empty() {
                        h2 { class: "team-heading", {tr("Invited")} }
                        ul { class: "studio-course-list team-list", "aria-label": tr("Invitations"),
                            for i in invitations.clone() {
                                li { key: "{i.email}",
                                    div { class: "studio-course",
                                        strong { "{i.email}" }
                                        span { class: "studio-muted", {trf!("{role} · invited {sent}, until {until}", role = role_label(i.role), sent = i.sent_at.format("%-d %B"), until = i.expires_at.format("%-d %B"))} }
                                    }
                                    if i.role >= mine {
                                        button {
                                            r#type: "button",
                                            class: "studio-button ghost small",
                                            "aria-label": trf!("Withdraw the invitation to {email}", email = i.email),
                                            onclick: {
                                                let (tid, email) = (tenant.id.clone(), i.email.clone());
                                                move |_| {
                                                    let (tid, email) = (tid.clone(), email.clone());
                                                    async move {
                                                        if let Err(e) = api::cancel_invitation(&tid, &email).await {
                                                            message.set(Some((false, e.describe())));
                                                        }
                                                        list.restart();
                                                    }
                                                }
                                            },
                                            {tr("Withdraw")}
                                        }
                                    }
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}

/// An invitation's link (`/invite#<token>`): sign in or sign up with the
/// invited address, then join.
#[component]
pub fn InvitePage() -> Element {
    let mut session = use_context::<Session>();
    let nav = navigator();
    let token = use_hook(|| crate::OPENED_HASH.get().cloned().unwrap_or_default());
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    // Whoever is signed in already, if anyone.
    let loaded = use_resource(move || async move {
        if session.me.peek().is_none() {
            if let Ok(me) = api::me().await {
                session.set(me);
            }
        }
    });
    let me = session.me.read().clone();
    if token.is_empty() {
        return rsx! { div { class: "studio-empty", role: "alert", {tr("This invitation link is incomplete. Ask for it to be sent again.")} } };
    }
    if loaded.read().is_none() {
        return rsx! { div { class: "studio-empty", {tr("Loading…")} } };
    }
    let Some(me) = me else {
        return rsx! {
            div { class: "invite-intro",
                p { class: "studio-notice", role: "status", {tr("You've been invited to an organisation on SCORMCraft. Sign in, or create an account, with the email address the invitation was sent to.")} }
            }
            crate::auth::AuthPage { stay: true }
        };
    };
    let me_email = move || session.me.read().as_ref().map(|m| m.user.email.clone()).unwrap_or_default();
    let join = move |_| {
        let token = token.clone();
        async move {
            busy.set(true);
            error.set(None);
            match api::accept_invitation(&token).await {
                Ok(t) => {
                    if let Ok(me) = api::me().await {
                        session.set(me);
                    }
                    session.tenant.set(Some(t));
                    nav.replace(Route::Library {});
                }
                Err(e) if e.status == 404 => error.set(Some(tr("This invitation has been used, withdrawn or has expired. Ask for a new one.").into())),
                Err(e) if e.status == 422 => error.set(Some(trf!("This invitation is for another email address. You're signed in as {email}.", email = me_email()))),
                Err(e) => error.set(Some(e.describe())),
            }
            busy.set(false);
        }
    };
    rsx! {
        main { class: "studio-auth",
            div { class: "studio-card",
                h1 { {tr("Join an organisation")} }
                p { {trf!("You're signed in as {email}. Join the organisation that invited you?", email = me.user.email)} }
                if let Some(e) = error() {
                    p { class: "studio-error", role: "alert", "{e}" }
                }
                button { r#type: "button", class: "studio-button", disabled: busy(), onclick: join, {tr("Join")} }
            }
        }
    }
}

