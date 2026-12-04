//! The AI assistants dialog: turn the connection on or off (see
//! [`super::bridge`]) and how to add SCORMCraft to Claude Desktop or Claude
//! Code.

use dioxus::prelude::*;

use crate::editor::Dialog;
use crate::i18n::tr;
use crate::trf;

pub static OPEN: GlobalSignal<bool> = Signal::global(|| false);

pub fn open() {
    *OPEN.write() = true;
}

/// This program, as an assistant's config starts it. An AppImage runs from a
/// temporary mount that changes every launch, so it is the .AppImage file
/// itself (`APPIMAGE`, set by the AppImage runtime) that has to be named.
fn program() -> String {
    if let Some(image) = std::env::var_os("APPIMAGE").filter(|p| !p.is_empty()) {
        return std::path::PathBuf::from(image).display().to_string();
    }
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "SCORMCraft".into())
}

#[component]
pub fn AssistantsHost() -> Element {
    if !*OPEN.read() {
        return rsx! {};
    }
    rsx! { AssistantsDialog { on_close: move |_| *OPEN.write() = false } }
}

#[component]
fn AssistantsDialog(on_close: EventHandler<()>) -> Element {
    let mut on = use_signal(super::bridge::enabled);
    let mut error = use_signal(|| None::<String>);
    let mut copied = use_signal(|| None::<&'static str>);
    let exe = program();
    let desktop_config = format!(
        "\"scormcraft\": {{\n  \"command\": {},\n  \"args\": [\"mcp\"]\n}}",
        serde_json::to_string(&exe).unwrap_or_default()
    );
    let code_command = format!("claude mcp add scormcraft -- {} mcp", shell_quote(&exe));
    let (cfg_copy, cmd_copy) = (desktop_config.clone(), code_command.clone());
    rsx! {
        Dialog { title: tr("AI assistants"), on_close: move |_| on_close.call(()),
            div { class: "assist",
                p { {tr("Let an AI assistant such as Claude build and change the courses in this app: write slides and quizzes, add voiceover, apply a theme, check accessibility and export for your LMS. Changes appear here as they are made, and each one is saved in the course's history.")} }
                button {
                    r#type: "button",
                    role: "switch",
                    class: "assist-switch",
                    "aria-checked": if on() { "true" } else { "false" },
                    onclick: move |_| {
                        let next = !on();
                        match super::bridge::set_enabled(next) {
                            Ok(()) => {
                                on.set(next);
                                error.set(None);
                            }
                            Err(e) => error.set(Some(e)),
                        }
                    },
                    span { class: "assist-knob", "aria-hidden": "true" }
                    span { {tr("Let AI assistants edit my courses")} }
                }
                if let Some(e) = error() {
                    p { class: "studio-error", role: "alert", {trf!("Couldn't change it: {reason}", reason = e)} }
                }
                p { class: "studio-muted",
                    if on() {
                        {tr("On. Only programs on this computer, started by you, can connect, and only with the key the app keeps in its own folder. They can change courses, add files to them and export them, but not delete courses or reach your account. An assistant acts on what it reads, so give it files you trust; every change is in the course's history.")}
                    } else {
                        {tr("Off. Nothing can connect.")}
                    }
                }
                h3 { "Claude Desktop" }
                p { class: "studio-muted", {tr("Settings > Developer > Edit Config, and add this inside \"mcpServers\". Then restart Claude Desktop.")} }
                pre { class: "assist-code", "{desktop_config}" }
                button { r#type: "button", class: "studio-button ghost small", onclick: move |_| { crate::page::copy_text(&cfg_copy); copied.set(Some("desktop")); },
                    if copied() == Some("desktop") { {tr("Copied")} } else { {tr("Copy")} }
                }
                h3 { "Claude Code" }
                pre { class: "assist-code", "{code_command}" }
                button { r#type: "button", class: "studio-button ghost small", onclick: move |_| { crate::page::copy_text(&cmd_copy); copied.set(Some("code")); },
                    if copied() == Some("code") { {tr("Copied")} } else { {tr("Copy")} }
                }
                p { class: "studio-muted", {tr("Then ask, for example: \"Make a five-minute fire safety course in SCORMCraft with a short quiz, and export it for SCORM 2004.\" Keep this app open while the assistant works.")} }
            }
        }
    }
}

/// `s` as one word for this system's shell (cmd/PowerShell on Windows, a
/// POSIX shell elsewhere).
fn shell_quote(s: &str) -> String {
    if s.chars().all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c)) {
        s.to_owned()
    } else if cfg!(windows) {
        format!("\"{s}\"")
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

pub const STYLES: &str = r#"
.assist { display: grid; gap: 10px; max-width: 560px; }
.assist p { margin: 0; }
.assist h3 { margin: 10px 0 0; font-size: 14px; }
.assist-switch { display: inline-flex; align-items: center; gap: 10px; justify-self: start; padding: 6px 0; border: 0; background: none; color: inherit; font: inherit; font-weight: 600; cursor: pointer; }
.assist-knob { width: 36px; height: 20px; border-radius: 10px; background: var(--line); position: relative; flex: none; transition: background .15s; }
.assist-knob::after { content: ""; position: absolute; top: 2px; left: 2px; width: 16px; height: 16px; border-radius: 50%; background: var(--surface); transition: transform .15s; }
.assist-switch[aria-checked="true"] .assist-knob { background: var(--accent); }
.assist-switch[aria-checked="true"] .assist-knob::after { transform: translateX(16px); }
.assist-switch:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.assist-code { margin: 0; padding: 10px 12px; border: 1px solid var(--line); border-radius: 6px; background: var(--bg); font: 12px/1.5 ui-monospace, Menlo, monospace; white-space: pre-wrap; word-break: break-all; user-select: text; }
@media (prefers-reduced-motion: reduce) { .assist-knob, .assist-knob::after { transition: none; } }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_appimage_is_named_by_its_file_not_its_mount() {
        // SAFETY: only this test reads APPIMAGE.
        unsafe { std::env::set_var("APPIMAGE", "/home/me/Apps/SCORMCraft-linux-x86_64.AppImage") };
        assert_eq!(program(), "/home/me/Apps/SCORMCraft-linux-x86_64.AppImage");
        unsafe { std::env::remove_var("APPIMAGE") };
        assert!(!program().is_empty());
    }

    #[test]
    fn paths_with_spaces_are_quoted_for_the_shell() {
        assert_eq!(shell_quote("/usr/bin/scormcraft"), "/usr/bin/scormcraft");
        let q = shell_quote("/Applications/My Apps/SCORMCraft.app/Contents/MacOS/SCORMCraft");
        assert!(q.starts_with('\'') || q.starts_with('"'), "{q}");
    }
}
