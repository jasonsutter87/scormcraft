//! Updates in the desktop app: the background updater (see `scormcraft-updater`),
//! the "ready, restart to update" notice and the header's updates menu.

use std::sync::{Arc, OnceLock};

use dioxus::prelude::*;
use scormcraft_updater::runtime::{State, Updater};

use crate::i18n::tr;
use crate::trf;

static UPDATER: OnceLock<Arc<Updater>> = OnceLock::new();

/// Start checking: on launch after a short wait, then daily (if the setting is on).
pub fn start() {
    let u = Updater::new(super::server::data_dir(), env!("CARGO_PKG_VERSION"));
    u.start();
    let _ = UPDATER.set(u);
}

fn updater() -> Option<&'static Arc<Updater>> {
    UPDATER.get()
}

/// Follows the updater's state for the interface (a check runs on its own thread).
fn use_update_state() -> Signal<State> {
    let mut state = use_signal(|| updater().map(|u| u.state()).unwrap_or(State::Idle));
    use_future(move || async move {
        loop {
            scormcraft_platform::sleep(1000).await;
            if let Some(u) = updater() {
                let now = u.state();
                if *state.peek() != now {
                    state.set(now);
                }
            }
        }
    });
    state
}

const STYLES: &str = "
.upd-toast { position: fixed; right: 16px; bottom: 16px; z-index: 50; max-width: 380px; padding: 12px 14px; border-radius: var(--r-lg); background: var(--surface); color: var(--ink); box-shadow: var(--shadow-lg), inset 0 0 0 1px var(--line); display: flex; flex-direction: column; gap: 10px; }
.upd-toast p { margin: 0; font-weight: 600; }
.upd-actions { display: flex; gap: 8px; flex-wrap: wrap; }
.upd-notes { margin: 0; max-height: 200px; overflow: auto; white-space: pre-wrap; font: inherit; font-size: 12.5px; color: var(--muted); }
.upd-status { margin: 0; padding: 6px 10px; font-size: 12px; color: var(--muted); max-width: 280px; white-space: normal; }
";

/// "SCORMCraft X.Y.Z is ready — Restart to update", with What's new and Later.
#[component]
pub fn UpdateToast() -> Element {
    let state = use_update_state();
    let mut dismissed = use_signal(String::new);
    let mut show_notes = use_signal(|| false);
    let mut error = use_signal(String::new);
    let (version, notes, link) = match state() {
        State::Ready { version, notes } => (version, notes, None),
        State::Available { version, notes, url } => (version, notes, Some(url)),
        _ => return rsx! {},
    };
    if dismissed() == version {
        return rsx! {};
    }
    rsx! {
        document::Style { {STYLES} }
        div { class: "upd-toast", role: "status",
            if link.is_some() {
                p { {trf!("SCORMCraft {version} is available", version = version)} }
            } else {
                p { {trf!("SCORMCraft {version} is ready \u{2014} Restart to update", version = version)} }
            }
            if show_notes() {
                pre { class: "upd-notes", if notes.trim().is_empty() { {tr("No release notes.")} } else { "{notes}" } }
            }
            if !error().is_empty() {
                p { class: "studio-error", role: "alert", "{error}" }
            }
            div { class: "upd-actions",
                if link.is_some() {
                    button { r#type: "button", class: "studio-button", onclick: move |_| if let Some(u) = updater() { u.open_download_page() }, {tr("Download")} }
                } else {
                    button {
                        r#type: "button",
                        class: "studio-button",
                        onclick: move |_| match updater().map(|u| u.restart_to_update()) {
                            Some(Ok(())) => std::process::exit(0),
                            Some(Err(e)) => error.set(trf!("Couldn't update: {reason}", reason = e)),
                            None => {}
                        },
                        {tr("Restart to update")}
                    }
                }
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| show_notes.toggle(), if show_notes() { {tr("Hide what's new")} } else { {tr("What's new")} } }
                button { r#type: "button", class: "studio-button ghost", onclick: { let v = version.clone(); move |_| dismissed.set(v.clone()) }, {tr("Later")} }
            }
        }
    }
}

/// The header's menu: check now, and whether to check by itself.
#[component]
pub fn UpdatesMenu() -> Element {
    let state = use_update_state();
    let mut open = use_signal(|| false);
    let mut auto = use_signal(|| updater().is_none_or(|u| u.auto_update()));
    let disabled = matches!(state(), State::Disabled(_));
    let busy = matches!(state(), State::Checking | State::Downloading { .. });
    let status = match state() {
        State::Idle => String::new(),
        State::Checking => tr("Checking for updates\u{2026}").into(),
        State::UpToDate => trf!("SCORMCraft {version} is up to date.", version = env!("CARGO_PKG_VERSION")),
        State::Downloading { version } => trf!("Downloading SCORMCraft {version}\u{2026}", version = version),
        State::Ready { version, .. } => trf!("SCORMCraft {version} is ready to install.", version = version),
        State::Available { version, .. } => trf!("SCORMCraft {version} is available.", version = version),
        State::Failed(_) => tr("Couldn't check for updates. Try again later.").into(),
        State::Disabled(why) => why,
    };
    rsx! {
        document::Style { {STYLES} }
        div { class: "tool-pop",
            button {
                r#type: "button",
                class: "studio-button ghost small",
                "aria-haspopup": "menu",
                "aria-expanded": if open() { "true" } else { "false" },
                onclick: move |_| open.toggle(),
                {tr("Updates")}
            }
            if open() {
                crate::editor::PopoverMenu { class: "popover right", label: tr("Updates"), open,
                    button {
                        r#type: "button",
                        role: "menuitem",
                        class: "popover-item",
                        disabled: disabled || busy,
                        onclick: move |_| {
                            if let Some(u) = updater() {
                                u.check_in_background();
                            }
                        },
                        span { {tr("Check for updates\u{2026}")} }
                    }
                    button {
                        r#type: "button",
                        role: "menuitemcheckbox",
                        class: "popover-item",
                        "aria-checked": if auto() { "true" } else { "false" },
                        onclick: move |_| {
                            let on = !auto();
                            auto.set(on);
                            if let Some(u) = updater() {
                                u.set_auto_update(on);
                            }
                        },
                        span { {tr("Check for updates automatically")} }
                        span { class: "popover-hint", if auto() { {tr("On")} } else { {tr("Off")} } }
                    }
                    if !status.is_empty() {
                        p { class: "upd-status", role: "status", "{status}" }
                    }
                }
            }
        }
    }
}
