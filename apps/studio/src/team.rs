//! The Team page: who is in the organisation and what each may do, open
//! invitations, and a form to add someone. For people whose role manages
//! members; nobody can grant or change a role above their own.

use dioxus::prelude::*;
use podium_api::{AddMemberRequest, MembersInfo, Role};
use podium_core::Id;

use crate::{api, Route, Session};

/// Every role, most to least, with what it allows.
const ROLES: [(Role, &str, &str); 5] = [
    (Role::Owner, "Owner", "Everything, billing too"),
    (Role::Admin, "Admin", "Everything but billing, and manages the team"),
    (Role::Author, "Author", "Makes, edits and publishes courses"),
    (Role::Reviewer, "Reviewer", "Views courses and comments on them"),
    (Role::Viewer, "Viewer", "Views courses"),
];

fn role_label(r: Role) -> &'static str {
    ROLES.iter().find(|x| x.0 == r).map_or("", |x| x.1)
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
                None => Err("You aren't a member of any organisation yet.".to_owned()),
            }
        }
    });
    let mut email = use_signal(String::new);
    let mut role = use_signal(|| Role::Author);
    let mut message = use_signal(|| None::<(bool, String)>);
    // One row at a time asks to confirm a removal.
    let mut confirm = use_signal(|| None::<Id>);

    let Some(tenant) = tenant else {
        return rsx! { div { class: "studio-empty", "You aren't a member of any organisation yet." } };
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
                Ok(()) => {
                    message.set(Some((true, format!("Done. We've emailed {address} to let them know."))));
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
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| { nav.push(Route::Library {}); }, "← Courses" }
                h1 { "Team" }
            }
            p { class: "studio-muted", "Everyone in {tenant.name}, and what they can do." }

            form { class: "team-invite", onsubmit: invite,
                label { class: "studio-field",
                    span { "Email" }
                    input { r#type: "email", required: true, placeholder: "name@example.com", value: "{email}", oninput: move |e| email.set(e.value()) }
                }
                label { class: "studio-field",
                    span { "Role" }
                    select { onchange: move |e: FormEvent| role.set(role_from(&e.value())),
                        for (r, name, what) in grantable.iter().copied() {
                            option { key: "{r.as_str()}", value: r.as_str(), selected: role() == *r, "{name}: {what}" }
                        }
                    }
                }
                button { r#type: "submit", class: "studio-button", "Add to team" }
            }
            p { class: "studio-muted team-note", "Someone without an account gets an email inviting them to sign up; they join when they do, within 30 days." }
            if let Some((ok, m)) = message() {
                p { class: if ok { "studio-notice" } else { "studio-error" }, role: "status", "{m}" }
            }

            match &*list.read() {
                None => rsx! { p { class: "studio-muted", "Loading…" } },
                Some(Err(e)) => rsx! { p { class: "studio-error", "{e}" } },
                Some(Ok(MembersInfo { members, invitations })) => rsx! {
                    h2 { class: "team-heading", "Members" }
                    ul { class: "studio-course-list team-list", "aria-label": "Members",
                        for m in members.clone() {
                            li { key: "{m.user_id}",
                                div { class: "studio-course",
                                    strong { "{m.name}" if me.as_ref() == Some(&m.user_id) { " (you)" } }
                                    span { class: "studio-muted", "{m.email}" }
                                }
                                if m.role >= mine && me.as_ref() != Some(&m.user_id) {
                                    select {
                                        "aria-label": "Role for {m.name}",
                                        onchange: {
                                            let (tid, email) = (tenant.id.clone(), m.email.clone());
                                            move |e: FormEvent| {
                                                let (tid, email) = (tid.clone(), email.clone());
                                                async move {
                                                    let req = AddMemberRequest { email, role: role_from(&e.value()) };
                                                    match api::add_member(&tid, &req).await {
                                                        Ok(()) => message.set(None),
                                                        Err(e) => message.set(Some((false, e.describe()))),
                                                    }
                                                    list.restart();
                                                }
                                            }
                                        },
                                        for (r, name, _) in grantable.iter().copied() {
                                            option { key: "{r.as_str()}", value: r.as_str(), selected: m.role == *r, "{name}" }
                                        }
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
                                            "Remove {m.name}"
                                        }
                                        button { r#type: "button", class: "studio-button ghost small", onclick: move |_| confirm.set(None), "Keep" }
                                    } else {
                                        button {
                                            r#type: "button",
                                            class: "studio-button ghost small",
                                            "aria-label": "Remove {m.name}",
                                            onclick: {
                                                let user = m.user_id.clone();
                                                move |_| confirm.set(Some(user.clone()))
                                            },
                                            "Remove"
                                        }
                                    }
                                } else {
                                    span { class: "team-role", "{role_label(m.role)}" }
                                }
                            }
                        }
                    }
                    if !invitations.is_empty() {
                        h2 { class: "team-heading", "Invited" }
                        ul { class: "studio-course-list team-list", "aria-label": "Invitations",
                            for i in invitations.clone() {
                                li { key: "{i.email}",
                                    div { class: "studio-course",
                                        strong { "{i.email}" }
                                        span { class: "studio-muted", "{role_label(i.role)} · invited {i.sent_at.format(\"%-d %B\")}, until {i.expires_at.format(\"%-d %B\")}" }
                                    }
                                    if i.role >= mine {
                                        button {
                                            r#type: "button",
                                            class: "studio-button ghost small",
                                            "aria-label": "Withdraw the invitation to {i.email}",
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
                                            "Withdraw"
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
