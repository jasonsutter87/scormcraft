//! The Account page: the signed-in person's own name, email and password.
//! A new email or password needs the current password; a new password signs
//! out every other device.

use dioxus::prelude::*;
use scormcraft_api::{ChangePasswordRequest, UpdateAccountRequest};

use crate::i18n::tr;
use crate::{api, Route, Session};

/// What a failed change says, in the page's words.
fn explain(e: &api::ApiError) -> String {
    match e.body.issues.first().map(|i| (i.path.as_str(), i.message.as_str())) {
        Some(("/currentPassword", "is required")) => tr("Enter your current password to change your email.").into(),
        Some(("/currentPassword", _)) => tr("Your current password isn't right.").into(),
        Some(("/newPassword", _)) => tr("The new password must be 10 to 256 characters.").into(),
        Some(("/name", _)) => tr("Your name can't be empty.").into(),
        Some(("/email", _)) => tr("That isn't an email address.").into(),
        _ if e.status == 409 => tr("Another account already uses that email.").into(),
        _ => e.describe(),
    }
}

#[component]
pub fn AccountPage() -> Element {
    let session = use_context::<Session>();
    let nav = navigator();
    let Some(me) = session.me.read().clone() else { return rsx! {} };
    let saved_email = me.user.email.clone();

    let mut name = use_signal(|| me.user.name.clone());
    let mut email = use_signal(|| me.user.email.clone());
    let mut current = use_signal(String::new);
    let mut details = use_signal(|| None::<(bool, String)>);

    let mut old = use_signal(String::new);
    let mut new = use_signal(String::new);
    let mut again = use_signal(String::new);
    let mut password = use_signal(|| None::<(bool, String)>);

    let email_changed = email().trim().to_lowercase() != saved_email;

    let save_details = move |e: FormEvent| async move {
        e.prevent_default();
        let req = UpdateAccountRequest {
            name: Some(name().trim().to_owned()),
            email: Some(email().trim().to_owned()),
            current_password: Some(current()).filter(|p| !p.is_empty()),
        };
        match api::update_me(&req).await {
            Ok(me) => {
                name.set(me.user.name.clone());
                email.set(me.user.email.clone());
                current.set(String::new());
                session.set(me);
                details.set(Some((true, tr("Saved.").into())));
            }
            Err(e) => details.set(Some((false, explain(&e)))),
        }
    };

    let save_password = move |e: FormEvent| async move {
        e.prevent_default();
        if new() != again() {
            password.set(Some((false, tr("The new passwords don't match.").into())));
            return;
        }
        match api::change_password(&ChangePasswordRequest { current_password: old(), new_password: new() }).await {
            Ok(()) => {
                for mut s in [old, new, again] {
                    s.set(String::new());
                }
                password.set(Some((true, tr("Password changed. Any other devices signed in to this account are signed out.").into())));
            }
            Err(e) => password.set(Some((false, explain(&e)))),
        }
    };

    rsx! {
        main { class: "studio-library account",
            div { class: "studio-library-head",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| { nav.push(Route::Library {}); }, {tr("← Courses")} }
                h1 { {tr("Account")} }
            }

            h2 { class: "team-heading", {tr("Your details")} }
            form { class: "account-form", "aria-label": tr("Your details"), onsubmit: save_details,
                label { class: "studio-field",
                    span { {tr("Name")} }
                    input { r#type: "text", required: true, autocomplete: "name", value: "{name}", oninput: move |e| name.set(e.value()) }
                }
                label { class: "studio-field",
                    span { {tr("Email")} }
                    input { r#type: "email", required: true, autocomplete: "email", value: "{email}", oninput: move |e| email.set(e.value()) }
                }
                if email_changed {
                    label { class: "studio-field",
                        span { {tr("Current password")} }
                        input { r#type: "password", required: true, autocomplete: "current-password", value: "{current}", oninput: move |e| current.set(e.value()) }
                    }
                    p { class: "studio-muted account-note", {tr("You'll sign in with the new email from now on.")} }
                }
                div { button { r#type: "submit", class: "studio-button", {tr("Save details")} } }
                if let Some((ok, m)) = details() {
                    p { class: if ok { "studio-notice" } else { "studio-error" }, role: "status", "{m}" }
                }
            }

            h2 { class: "team-heading", {tr("Password")} }
            form { class: "account-form", "aria-label": tr("Change password"), onsubmit: save_password,
                // For password managers: whose password this is.
                input { r#type: "email", autocomplete: "username", value: "{saved_email}", readonly: true, hidden: true }
                label { class: "studio-field",
                    span { {tr("Current password")} }
                    input { r#type: "password", required: true, autocomplete: "current-password", value: "{old}", oninput: move |e| old.set(e.value()) }
                }
                label { class: "studio-field",
                    span { {tr("New password")} }
                    input { r#type: "password", required: true, minlength: 10, autocomplete: "new-password", value: "{new}", oninput: move |e| new.set(e.value()) }
                }
                label { class: "studio-field",
                    span { {tr("Confirm new password")} }
                    input { r#type: "password", required: true, minlength: 10, autocomplete: "new-password", value: "{again}", oninput: move |e| again.set(e.value()) }
                }
                p { class: "studio-muted account-note", {tr("At least 10 characters. Changing it signs out your other devices.")} }
                div { button { r#type: "submit", class: "studio-button", {tr("Change password")} } }
                if let Some((ok, m)) = password() {
                    p { class: if ok { "studio-notice" } else { "studio-error" }, role: "status", "{m}" }
                }
            }
        }
    }
}
