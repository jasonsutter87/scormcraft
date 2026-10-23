//! Podium Studio: the course authoring app.
//!
//! Served by `podium-server` from the API's own origin (`PODIUM_STUDIO_DIR`),
//! or by `dx serve` with the API proxied. All course data lives on the
//! server; nothing is kept in browser storage.

mod api;
mod auth;
mod editor;
mod library;

use dioxus::prelude::*;
use podium_api::{Me, TenantInfo};

const STYLES: &str = include_str!("studio.css");

#[derive(Routable, Clone, PartialEq)]
#[rustfmt::skip]
enum Route {
    #[layout(Shell)]
        #[route("/")]
        Library {},
        #[route("/courses/:id")]
        Editor { id: String },
    #[end_layout]
    #[route("/login")]
    Login {},
}

/// Who is signed in and which organisation they are working in.
#[derive(Clone, Copy)]
pub struct Session {
    pub me: Signal<Option<Me>>,
    pub tenant: Signal<Option<TenantInfo>>,
}

impl Session {
    pub fn set(mut self, me: Me) {
        let first = me.tenants.first().cloned();
        let keep = self.tenant.peek().as_ref().and_then(|t| me.tenants.iter().find(|x| x.id == t.id).cloned());
        self.tenant.set(keep.or(first));
        self.me.set(Some(me));
    }
}

fn main() {
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    use_context_provider(|| Session { me: Signal::new(None), tenant: Signal::new(None) });
    rsx! {
        // The player's styles first, so the studio's own page, colours and
        // light-only look win where both style the same thing.
        document::Style { {podium_player_ui::STYLES} }
        document::Style { {STYLES} }
        Router::<Route> {}
    }
}

#[component]
fn Login() -> Element {
    rsx! { auth::AuthPage {} }
}

#[component]
fn Library() -> Element {
    rsx! { library::LibraryPage {} }
}

#[component]
fn Editor(id: String) -> Element {
    match podium_core::Id::try_from(id) {
        Ok(id) => rsx! { editor::EditorPage { key: "{id}", course_id: id } },
        Err(_) => rsx! { div { class: "studio-empty", "That isn't a valid course link." } },
    }
}

/// Signed-in frame: loads the session, or sends the visitor to log in.
#[component]
fn Shell() -> Element {
    let session = use_context::<Session>();
    let nav = navigator();
    let loaded = use_resource(move || async move {
        if session.me.peek().is_some() {
            return Ok(());
        }
        match api::me().await {
            Ok(me) => {
                session.set(me);
                Ok(())
            }
            Err(e) if e.is_unauthorized() => {
                nav.replace(Route::Login {});
                Ok(())
            }
            Err(e) => Err(e.describe()),
        }
    });

    let me = session.me.read().clone();
    let tenant = session.tenant.read().clone();
    rsx! {
        match (&*loaded.read_unchecked(), me) {
            (Some(Err(e)), _) => rsx! { div { class: "studio-empty", role: "alert", "Couldn't reach the server: {e}" } },
            (_, Some(me)) => rsx! {
                div { class: "studio",
                    header { class: "studio-header",
                        Link { class: "studio-brand", to: Route::Library {}, "Podium Studio" }
                        if let Some(t) = &tenant {
                            span { class: "studio-tenant", "{t.name}" }
                        }
                        span { class: "studio-spacer" }
                        span { class: "studio-user", "{me.user.name}" }
                        button {
                            r#type: "button",
                            class: "studio-button ghost",
                            onclick: move |_| async move {
                                let _ = api::logout().await;
                                let mut s = session;
                                s.me.set(None);
                                s.tenant.set(None);
                                nav.replace(Route::Login {});
                            },
                            "Sign out"
                        }
                    }
                    Outlet::<Route> {}
                }
            },
            _ => rsx! { div { class: "studio-empty", "Loading…" } },
        }
    }
}
