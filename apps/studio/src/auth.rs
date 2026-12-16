//! Sign in and sign up.

use dioxus::prelude::*;
use scormcraft_api::{LoginRequest, SignupRequest};

use crate::i18n::{mark, tr};
use crate::{api, Route, Session};

/// The words and password rules that differ between the two modes.
struct Mode {
    subtitle: &'static str,
    submit: &'static str,
    switch_to_other: &'static str,
    /// A new password needs `scormcraft_auth::MIN_PASSWORD_LEN` (10) characters;
    /// an existing one is sent as typed.
    password_min: &'static str,
    password_autocomplete: &'static str,
}

const SIGN_IN: Mode = Mode {
    subtitle: mark("Sign in to continue"),
    submit: mark("Sign in"),
    switch_to_other: mark("Create an account"),
    password_min: "1",
    password_autocomplete: "current-password",
};

const SIGN_UP: Mode = Mode {
    subtitle: mark("Create your organisation"),
    submit: mark("Create account"),
    switch_to_other: mark("I already have an account"),
    password_min: "10",
    password_autocomplete: "new-password",
};

/// Said on the sign-in form of a server that has closed sign-up.
const SIGNUP_CLOSED: &str = mark("Sign-up is closed on this server. To join, ask an owner of your organisation to invite you; their email has a link to open.");

/// Said under the sign-up form on an invitation's page, when the server has
/// closed sign-up: the invitation is what lets this address make an account.
const SIGNUP_BY_INVITATION: &str = mark("Sign-up is closed on this server, but the address your invitation was sent to may make an account here.");

/// Whether to offer "Create an account": the server takes sign-ups, or this
/// is an invitation's page.
fn offer_sign_up(server_open: bool, stay: bool) -> bool {
    server_open || stay
}

/// What the form says when signing in or up fails.
fn auth_error(e: &api::ApiError) -> String {
    if e.is_unauthorized() { tr("That email and password don't match.").into() } else { e.describe() }
}

/// Sign in or sign up. `stay` keeps the visitor on the page they are on
/// (an invitation's) instead of going to the courses.
#[component]
pub fn AuthPage(#[props(default)] stay: bool) -> Element {
    let session = use_context::<Session>();
    let nav = navigator();
    let mut signing_up = use_signal(|| false);
    let mut email = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut org = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    // Asked once; open until the server says otherwise.
    let server_open = use_resource(api::signup_open);
    let server_open = server_open.read().as_ref().copied().unwrap_or(true);
    let can_sign_up = offer_sign_up(server_open, stay);
    let mode = if signing_up() { &SIGN_UP } else { &SIGN_IN };

    let submit = move |e: FormEvent| async move {
        e.prevent_default();
        busy.set(true);
        error.set(None);
        let result = if signing_up() {
            api::signup(&SignupRequest { email: email(), password: password(), name: name(), organization: org() }).await
        } else {
            api::login(&LoginRequest { email: email(), password: password() }).await
        };
        busy.set(false);
        match result {
            Ok(s) => {
                session.set(s.me);
                if !stay {
                    nav.replace(Route::Library {});
                }
            }
            Err(e) => error.set(Some(auth_error(&e))),
        }
    };

    rsx! {
        main { class: "studio-auth",
            form { class: "studio-card", onsubmit: submit,
                h1 { {tr("SCORMCraft Studio")} }
                p { class: "studio-muted", {tr(mode.subtitle)} }
                if signing_up() {
                    label { {tr("Your name")} input { r#type: "text", required: true, autocomplete: "name", value: "{name}", oninput: move |e| name.set(e.value()) } }
                    label { {tr("Organisation")} input { r#type: "text", required: true, autocomplete: "organization", value: "{org}", oninput: move |e| org.set(e.value()) } }
                }
                label { {tr("Email")} input { r#type: "email", required: true, autocomplete: "email", value: "{email}", oninput: move |e| email.set(e.value()) } }
                label { {tr("Password")}
                    input {
                        r#type: "password",
                        required: true,
                        minlength: mode.password_min,
                        autocomplete: mode.password_autocomplete,
                        value: "{password}",
                        oninput: move |e| password.set(e.value()),
                    }
                }
                if let Some(e) = error() {
                    p { class: "studio-error", role: "alert", "{e}" }
                }
                if signing_up() && !server_open {
                    p { class: "studio-muted", role: "note", {tr(SIGNUP_BY_INVITATION)} }
                }
                button { r#type: "submit", class: "studio-button", disabled: busy(), {tr(mode.submit)} }
                if can_sign_up || signing_up() {
                    button {
                        r#type: "button",
                        class: "studio-button ghost",
                        onclick: move |_| {
                            signing_up.toggle();
                            error.set(None);
                        },
                        {tr(mode.switch_to_other)}
                    }
                } else {
                    p { class: "studio-muted", role: "note", {tr(SIGNUP_CLOSED)} }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::offer_sign_up;

    #[test]
    fn sign_up_is_offered_when_open_or_on_an_invitation_page() {
        assert!(offer_sign_up(true, false));
        assert!(!offer_sign_up(false, false), "a closed server hides it on the sign-in page");
        assert!(offer_sign_up(false, true), "an invited address may still make an account");
    }
}
