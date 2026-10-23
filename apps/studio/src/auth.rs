//! Sign in and sign up.

use dioxus::prelude::*;
use podium_api::{LoginRequest, SignupRequest};

use crate::{api, Route, Session};

#[component]
pub fn AuthPage() -> Element {
    let session = use_context::<Session>();
    let nav = navigator();
    let mut signing_up = use_signal(|| false);
    let mut email = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut org = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);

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
                nav.replace(Route::Library {});
            }
            Err(e) if e.is_unauthorized() => error.set(Some("That email and password don't match.".into())),
            Err(e) => error.set(Some(e.describe())),
        }
    };

    rsx! {
        main { class: "studio-auth",
            form { class: "studio-card", onsubmit: submit,
                h1 { "Podium Studio" }
                p { class: "studio-muted", if signing_up() { "Create your organisation" } else { "Sign in to continue" } }
                if signing_up() {
                    label { "Your name" input { r#type: "text", required: true, autocomplete: "name", value: "{name}", oninput: move |e| name.set(e.value()) } }
                    label { "Organisation" input { r#type: "text", required: true, autocomplete: "organization", value: "{org}", oninput: move |e| org.set(e.value()) } }
                }
                label { "Email" input { r#type: "email", required: true, autocomplete: "email", value: "{email}", oninput: move |e| email.set(e.value()) } }
                label { "Password"
                    input {
                        r#type: "password",
                        required: true,
                        minlength: if signing_up() { "10" } else { "1" },
                        autocomplete: if signing_up() { "new-password" } else { "current-password" },
                        value: "{password}",
                        oninput: move |e| password.set(e.value()),
                    }
                }
                if let Some(e) = error() {
                    p { class: "studio-error", role: "alert", "{e}" }
                }
                button { r#type: "submit", class: "studio-button", disabled: busy(),
                    if signing_up() { "Create account" } else { "Sign in" }
                }
                button {
                    r#type: "button",
                    class: "studio-button ghost",
                    onclick: move |_| {
                        signing_up.toggle();
                        error.set(None);
                    },
                    if signing_up() { "I already have an account" } else { "Create an account" }
                }
            }
        }
    }
}
