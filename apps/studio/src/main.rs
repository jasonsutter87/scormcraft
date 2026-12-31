//! SCORMCraft Studio: the course authoring app.
//!
//! In the browser it is served by `scormcraft-server` from the API's own origin
//! (`SCORMCRAFT_STUDIO_DIR`), or by `dx serve` with the API proxied. Built with
//! `--features desktop` it is the Mac app, with the server inside it (see
//! `desktop`). All course data lives on the server; nothing is kept in
//! browser storage.

mod account;
mod api;
mod assets;
mod contributors_parse;
mod copy_button;
mod auth;
#[cfg(feature = "desktop")]
mod desktop;
mod http;
pub mod i18n;
mod page;
mod editor;
mod import_review;
mod library;
mod reactions;
mod review;
mod review_queue;
mod skin;
mod team;
mod lms;
#[cfg(feature = "try")]
mod try_mode;
#[cfg(all(feature = "try", feature = "desktop"))]
compile_error!("`try` is the studio without a server and `desktop` has one inside it; build one or the other");

use dioxus::prelude::*;
use scormcraft_api::{Me, TenantInfo};

use crate::i18n::tr;

const STYLES: &str = include_str!("studio.css");

/// One person and no accounts: the desktop app, and the in-browser studio at
/// tryscormcraft.com/try. There is no sign-in, team or account page.
pub const LOCAL: bool = cfg!(any(feature = "desktop", feature = "try"));

/// The studio's pages. In a module of its own because Rust 1.100 reports
/// "unreachable call" inside the code Dioxus's `Routable` derive generates
/// (dioxus 0.7.10), and a lint can only be allowed for that code here.
mod routes {
    #![allow(unreachable_code)]
    use super::*;

    #[derive(Routable, Clone, PartialEq)]
    #[rustfmt::skip]
    pub enum Route {
        #[layout(Shell)]
            #[route("/")]
            Library {},
            #[route("/courses/:id")]
            Editor { id: String },
            #[route("/team")]
            Team {},
            #[route("/lms")]
            Lms {},
            #[route("/assets")]
            Assets {},
            #[route("/account")]
            Account {},
        #[end_layout]
        #[route("/login")]
        Login {},
        /// An invitation's link: the token follows a `#`, so no server sees it.
        #[route("/invite")]
        Invite {},
        /// A reviewer's page: no account, the token is the credential.
        #[route("/review/:token")]
        Review { token: String },
    }
}
pub use routes::Route;

/// Who is signed in and which organisation they are working in.
#[derive(Clone, Copy)]
pub struct Session {
    pub me: Signal<Option<Me>>,
    pub tenant: Signal<Option<TenantInfo>>,
}

impl Session {
    pub fn set(mut self, me: Me) {
        // Where to start: an organisation the person can use (not one whose
        // admin turned their access off), one they were invited into before
        // their own, since a contributor's work is in the team's, then by name.
        let first = me.tenants.iter().min_by_key(|t| (t.suspended, t.role == scormcraft_core::access::Role::Owner)).cloned();
        let keep = self.tenant.peek().as_ref().and_then(|t| me.tenants.iter().find(|x| x.id == t.id).cloned());
        self.tenant.set(keep.or(first));
        self.me.set(Some(me));
    }
}

/// The `#…` the page was opened with, read before the router rewrites the
/// address: an invitation's token travels there, out of the server's sight.
pub static OPENED_HASH: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn main() {
    #[cfg(feature = "desktop")]
    {
        // PODIUM_* settings from before the rename still count.
        scormcraft_core::compat::adopt_legacy_env();
        // `SCORMCraft mcp`: the server AI assistants (Claude Desktop, Claude
        // Code) start, on stdin and stdout, instead of a window. It reaches
        // this app's courses through the connection the app opens when the
        // author turns AI assistants on (`desktop::bridge`).
        if std::env::args().nth(1).as_deref() == Some("mcp") {
            let code = scormcraft_cli::mcp::run();
            std::process::exit(if code == std::process::ExitCode::SUCCESS { 0 } else { 1 });
        }
        desktop::launch(App);
    }
    #[cfg(not(feature = "desktop"))]
    {
        #[cfg(target_arch = "wasm32")]
        {
            let hash = web_sys::window().and_then(|w| w.location().hash().ok()).unwrap_or_default();
            let _ = OPENED_HASH.set(hash.trim_start_matches('#').to_owned());
            editor::interface::preload();
        }
        // In /try the studio's files are kept in the browser: the service
        // worker serves them, and what was kept is read before the studio starts.
        #[cfg(all(feature = "try", target_arch = "wasm32"))]
        {
            if let Some(w) = web_sys::window() {
                let _ = w.navigator().service_worker().register(&format!("{}/sw.js", try_mode::BASE));
            }
            wasm_bindgen_futures::spawn_local(async {
                try_mode::load().await;
                dioxus::launch(App);
            });
        }
        #[cfg(not(all(feature = "try", target_arch = "wasm32")))]
        dioxus::launch(App);
    }
}

/// In the Mac app, the window's server files come from the server inside it.
#[component]
fn DesktopFiles() -> Element {
    #[cfg(feature = "desktop")]
    return rsx! { desktop::ServerFiles {} };
    #[cfg(not(feature = "desktop"))]
    return rsx! {};
}

/// The "update ready" notice, in the desktop app only.
#[component]
fn DesktopUpdates() -> Element {
    #[cfg(feature = "desktop")]
    return rsx! { desktop::updates::UpdateToast {} };
    #[cfg(not(feature = "desktop"))]
    rsx! {}
}

/// The AI assistants dialog (`desktop::assistants`), in the desktop app only.
#[component]
fn DesktopAssistants() -> Element {
    #[cfg(feature = "desktop")]
    return rsx! {
        document::Style { {desktop::assistants::STYLES} }
        desktop::assistants::AssistantsHost {}
    };
    #[cfg(not(feature = "desktop"))]
    rsx! {}
}

/// The button that downloads the voices, in the desktop app only.
#[component]
pub fn VoiceDownload(on_ready: EventHandler<()>) -> Element {
    #[cfg(feature = "desktop")]
    return rsx! { desktop::voices::VoiceDownload { on_ready } };
    #[cfg(not(feature = "desktop"))]
    {
        let _ = on_ready;
        rsx! {}
    }
}

/// The buttons that download what makes subtitles, in the desktop app only.
#[component]
pub fn ListenerDownload(on_ready: EventHandler<()>) -> Element {
    #[cfg(feature = "desktop")]
    return rsx! { desktop::listener::ListenerDownload { on_ready } };
    #[cfg(not(feature = "desktop"))]
    {
        let _ = on_ready;
        rsx! {}
    }
}

/// Its settings, in the desktop app only.
#[component]
pub fn ListenerSettings() -> Element {
    #[cfg(feature = "desktop")]
    return rsx! { desktop::listener::ListenerSettings {} };
    #[cfg(not(feature = "desktop"))]
    rsx! {}
}

/// The voices' settings, in the desktop app only.
#[component]
pub fn VoiceSettings() -> Element {
    #[cfg(feature = "desktop")]
    return rsx! { desktop::voices::VoiceSettings {} };
    #[cfg(not(feature = "desktop"))]
    rsx! {}
}

/// Open the AI assistants dialog (desktop only; elsewhere nothing).
pub fn open_assistants() {
    #[cfg(feature = "desktop")]
    desktop::assistants::open();
}

/// The Mac app's test bridge, in its main window only.
#[component]
fn DesktopDrive() -> Element {
    #[cfg(feature = "desktop")]
    return rsx! { desktop::Drive {} };
    #[cfg(not(feature = "desktop"))]
    return rsx! {};
}

/// How many times the studio has been started over.
fn reloads() -> u32 {
    #[cfg(not(target_arch = "wasm32"))]
    return *page::RELOADS.read();
    #[cfg(target_arch = "wasm32")]
    return 0;
}

#[component]
fn App() -> Element {
    use_context_provider(|| Session { me: Signal::new(None), tenant: Signal::new(None) });
    rsx! {
        // The player's styles first, so the studio's own page, colours and
        // light-only look win where both style the same thing.
        document::Style { {scormcraft_player_ui::STYLES} }
        document::Style { {STYLES} }
        SkinStyle {}
        skin::dialog::AppearanceHost {}
        if cfg!(feature = "desktop") {
            DesktopFiles {}
            DesktopDrive {}
            DesktopUpdates {}
            DesktopAssistants {}
        }
        // In the Mac app a reload starts the studio over (see `page::reload`).
        for n in [reloads()] {
            div { key: "{n}", style: "display:contents;",
                Router::<Route> {}
            }
        }
    }
}

/// The skin in use, after the stylesheet so its colours win, and the saved
/// choice read in as the studio starts.
#[component]
fn SkinStyle() -> Element {
    use_hook(|| {
        scormcraft_platform::spawn(async { skin::store::load().await });
        scormcraft_platform::spawn(async { i18n::load().await });
        scormcraft_platform::spawn(async { editor::interface::load().await });
    });
    let css = skin::store::SKINS.read().active.css();
    // A plain element, not `document::Style`: that one can't change its text.
    rsx! { style { id: "skin", "{css}" } }
}

#[component]
fn Login() -> Element {
    if LOCAL {
        return rsx! { ToLibrary {} };
    }
    rsx! { auth::AuthPage {} }
}

#[component]
fn Invite() -> Element {
    if LOCAL {
        return rsx! { ToLibrary {} };
    }
    rsx! { team::InvitePage {} }
}

#[component]
fn Review(token: String) -> Element {
    rsx! { review::ReviewPage { token } }
}

/// The Mac app (and /try) has one person and no accounts, so the pages about accounts
/// (sign in, invitations, team, account) lead back to the courses.
#[component]
fn ToLibrary() -> Element {
    let nav = navigator();
    use_effect(move || {
        nav.replace(Route::Library {});
    });
    rsx! {}
}

#[component]
fn Library() -> Element {
    // Keyed by organisation, so switching organisations starts it afresh.
    let tenant = use_context::<Session>().tenant.read().as_ref().map(|t| t.id.to_string()).unwrap_or_default();
    rsx! { library::LibraryPage { key: "{tenant}" } }
}

#[component]
fn Team() -> Element {
    if LOCAL {
        return rsx! { ToLibrary {} };
    }
    rsx! { team::TeamPage {} }
}

#[component]
fn Lms() -> Element {
    if LOCAL {
        return rsx! { ToLibrary {} };
    }
    let tenant = use_context::<Session>().tenant.read().as_ref().map(|t| t.id.to_string()).unwrap_or_default();
    rsx! { lms::LmsPage { key: "{tenant}" } }
}

#[component]
fn Assets() -> Element {
    rsx! { assets::AssetsPage {} }
}

#[component]
fn Account() -> Element {
    if LOCAL {
        return rsx! { ToLibrary {} };
    }
    rsx! { account::AccountPage {} }
}

#[component]
fn Editor(id: String) -> Element {
    match scormcraft_core::Id::try_from(id) {
        Ok(id) => rsx! { editor::EditorPage { key: "{id}", course_id: id } },
        Err(_) => rsx! { div { class: "studio-empty", {tr("That isn't a valid course link.")} } },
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
            // The Mac app (and /try) signs its one local profile in itself; there is no
            // sign-in page to send anyone to.
            Err(e) if e.is_unauthorized() && LOCAL => Err(e.describe()),
            Err(e) if e.is_unauthorized() => {
                nav.replace(Route::Login {});
                Ok(())
            }
            Err(e) => Err(e.describe()),
        }
    });

    let me = session.me.read().clone();
    let tenant = session.tenant.read().clone();
    // The editor has its own top bar.
    let in_editor = matches!(use_route::<Route>(), Route::Editor { .. });
    rsx! {
        match (&*loaded.read_unchecked(), me) {
            (Some(Err(e)), _) => rsx! { div { class: "studio-empty", role: "alert", {trf!("Couldn't reach the server: {reason}", reason = e)} } },
            (_, Some(_)) => rsx! {
                div { class: "studio",
                    if !in_editor {
                        header { class: "studio-header",
                            Link { class: "topbar-brand", to: Route::Library {},
                                span { class: "brand-mark", "aria-hidden": "true" }
                                span { "SCORMCraft" }
                            }
                            if !LOCAL {
                                if let Some(t) = &tenant {
                                    span { class: "studio-tenant", "{t.name}" }
                                }
                            }
                            span { class: "studio-spacer" }
                            HeaderActions {}
                        }
                    }
                    Outlet::<Route> {}
                }
            },
            _ => rsx! { div { class: "studio-empty", {tr("Loading…")} } },
        }
    }
}

#[component]
fn DesktopUpdatesMenu() -> Element {
    #[cfg(feature = "desktop")]
    return rsx! { desktop::updates::UpdatesMenu {} };
    #[cfg(not(feature = "desktop"))]
    rsx! {}
}

/// The right of the studio's header: the desktop app (one person, no
/// account) has a plain Assets link; the web studio has the account menu.
#[component]
fn HeaderActions() -> Element {
    if LOCAL {
        return rsx! {
            Link { class: "studio-button ghost small", to: Route::Assets {}, {tr("Assets")} }
            DesktopUpdatesMenu {}
        };
    }
    rsx! { UserMenu {} }
}

/// The first letters of a name's first two words.
pub(crate) fn initials(name: &str) -> String {
    name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase()
}

/// The signed-in person as a round badge of initials, with a menu to their
/// account, assets and team, and to sign out.
#[component]
pub(crate) fn UserMenu() -> Element {
    let session = use_context::<Session>();
    let nav = navigator();
    let mut open = use_signal(|| false);
    let Some(me) = session.me.read().clone() else { return rsx! {} };
    let initials = initials(&me.user.name);
    rsx! {
        div { class: "tool-pop",
            button {
                r#type: "button",
                class: "avatar",
                title: "{me.user.name}",
                "aria-label": tr("Account"),
                "aria-haspopup": "menu",
                "aria-expanded": if open() { "true" } else { "false" },
                onclick: move |_| open.toggle(),
                "{initials}"
            }
            if open() {
                editor::PopoverMenu { class: "popover right", label: tr("Account"), open,
                    div { class: "popover-title", "{me.user.name}" }
                    if me.tenants.len() > 1 {
                        div { class: "popover-title", {tr("Organisations")} }
                        for t in me.tenants.clone() {
                            button {
                                key: "{t.id}",
                                r#type: "button",
                                role: "menuitemradio",
                                class: "popover-item",
                                "aria-checked": if session.tenant.read().as_ref().is_some_and(|c| c.id == t.id) { "true" } else { "false" },
                                onclick: {
                                    let t = t.clone();
                                    move |_| {
                                        let mut s = session;
                                        s.tenant.set(Some(t.clone()));
                                        open.set(false);
                                        nav.push(Route::Library {});
                                    }
                                },
                                span { "{t.name}" }
                                if t.suspended {
                                    span { class: "popover-hint", {tr("access off")} }
                                }
                            }
                        }
                    }
                    button {
                        r#type: "button",
                        role: "menuitem",
                        class: "popover-item",
                        onclick: move |_| { nav.push(Route::Account {}); },
                        span { {tr("Account")} }
                    }
                    button {
                        r#type: "button",
                        role: "menuitem",
                        class: "popover-item",
                        onclick: move |_| { nav.push(Route::Assets {}); },
                        span { {tr("Assets")} }
                    }
                    if session.tenant.read().as_ref().is_some_and(|t| t.role.allows(scormcraft_core::access::Permission::ManageMembers)) {
                        button {
                            r#type: "button",
                            role: "menuitem",
                            class: "popover-item",
                            onclick: move |_| { nav.push(Route::Team {}); },
                            span { {tr("Team")} }
                        }
                        button {
                            r#type: "button",
                            role: "menuitem",
                            class: "popover-item",
                            onclick: move |_| { nav.push(Route::Lms {}); },
                            span { {tr("LMS connections")} }
                        }
                    }
                    button {
                        r#type: "button",
                        role: "menuitem",
                        class: "popover-item",
                        onclick: move |_| async move {
                            let _ = api::logout().await;
                            let mut s = session;
                            s.me.set(None);
                            s.tenant.set(None);
                            nav.replace(Route::Login {});
                        },
                        span { {tr("Sign out")} }
                    }
                }
            }
        }
    }
}
