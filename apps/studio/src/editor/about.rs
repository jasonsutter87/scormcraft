//! Help > About SCORMCraft: the version, where to find the project, and a
//! thank-you list of everyone who has authored a commit. The list is read from
//! git history when the app is built (`build.rs`); only the sponsors are kept by
//! hand. It holds names and GitHub logins only, never an email address.

use dioxus::prelude::*;

use super::dialog::Dialog;
use super::ui::Ui;
use crate::i18n::tr;
use crate::trf;

mod baked {
    include!(concat!(env!("OUT_DIR"), "/contributors.rs"));
}

pub const WEBSITE: &str = "https://tryscormcraft.com";
pub const GITHUB: &str = "https://github.com/jasonsutter87/scormcraft";
pub const LICENSE: &str = "https://github.com/jasonsutter87/scormcraft/blob/main/LICENSE";
pub const WHATS_NEW: &str = "https://tryscormcraft.com/whats-new/";
pub const CONTRIBUTE: &str = "https://tryscormcraft.com/contribute/";

/// Who pays for the code signing that all our apps share (GitHub Sponsors).
/// SketchCraft, BridgeCraft and RenderCraft have the same list, so change all
/// four together. Those who chose to stay private are counted, and never named.
const SUPPORTERS: [&str; 5] = ["Alvaro Celis", "Clark Wray", "Endi Rabbit", "yangtzu520", "Evan Witek"];
const PRIVATE_SUPPORTERS: usize = 3;

/// One thank-you line: a name and, when known, a GitHub login to link to.
#[derive(Debug, Clone, PartialEq)]
pub struct Thanks {
    pub name: String,
    pub login: Option<String>,
}

/// The people baked in at build time, first contribution first.
pub fn contributors() -> Vec<Thanks> {
    baked::CONTRIBUTORS.iter().map(|&(name, login)| Thanks { name: name.to_string(), login: (!login.is_empty()).then(|| login.to_string()) }).collect()
}

/// The dialog, opened from the Help tab or the More menu.
#[component]
pub fn AboutDialog() -> Element {
    let mut ui = use_context::<Ui>();
    rsx! {
        Dialog { title: tr("About SCORMCraft"), on_close: move |_| ui.about_dialog.set(false),
            AboutContent { version: env!("CARGO_PKG_VERSION").to_string(), people: contributors() }
        }
    }
}

/// Everything inside the dialog.
#[component]
pub fn AboutContent(version: String, people: Vec<Thanks>) -> Element {
    rsx! {
        div { class: "about",
            span { class: "brand-mark about-mark", "aria-hidden": "true" }
            h2 { class: "about-name", "SCORMCraft" }
            p { class: "about-version", {trf!("Version {version}", version = version)} }
            p { class: "about-tagline", {tr("Leave Articulate. Keep every course.")} }
            p { class: "about-promise", {tr("Free and open source, forever. Your courses stay on your computer.")} }
            ul { class: "about-links",
                li { a { href: WEBSITE, target: "_blank", rel: "noopener noreferrer", {tr("Website")} } }
                li { a { href: GITHUB, target: "_blank", rel: "noopener noreferrer", "GitHub" } }
                li { a { href: LICENSE, target: "_blank", rel: "noopener noreferrer", {tr("MIT license")} } }
                li { a { href: WHATS_NEW, target: "_blank", rel: "noopener noreferrer", {tr("What's new")} } }
            }
            section { class: "about-thanks", "aria-labelledby": "about-thanks-h",
                h3 { id: "about-thanks-h", {tr("Thank you")} }
                if !people.is_empty() {
                    p { class: "about-join", {tr("To everyone who has written code for SCORMCraft:")} }
                    ul { class: "about-people",
                        for p in people.iter() {
                            li { key: "{p.name}",
                                if let Some(login) = &p.login {
                                    a { href: "https://github.com/{login}", target: "_blank", rel: "noopener noreferrer", "{p.name}" }
                                } else {
                                    "{p.name}"
                                }
                            }
                        }
                    }
                }
                p { class: "about-join", {tr("Want to be on this list?")} " "
                    a { href: CONTRIBUTE, target: "_blank", rel: "noopener noreferrer", {tr("See how to contribute")} }
                }
            }
            section { class: "about-thanks", "aria-labelledby": "about-supporters-h",
                h3 { id: "about-supporters-h", {tr("Supporters")} }
                p { class: "about-join", {tr("Sponsors whose gifts pay for code signing:")} }
                ul { class: "about-people",
                    for name in SUPPORTERS {
                        li { key: "{name}", "{name}" }
                    }
                    li { {trf!("Private sponsors: {n}", n = PRIVATE_SUPPORTERS)} }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(version: &str, people: Vec<Thanks>) -> String {
        let mut dom = VirtualDom::new_with_props(AboutContent, AboutContentProps { version: version.into(), people });
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    }

    #[test]
    fn shows_version_links_and_people() {
        let html = render("9.8.7", vec![Thanks { name: "Ada Lovelace".into(), login: Some("ada".into()) }, Thanks { name: "Grace H".into(), login: None }]);
        assert!(html.contains("Version 9.8.7"), "{html}");
        assert!(html.contains("Leave Articulate. Keep every course."), "{html}");
        assert!(html.contains("Free and open source, forever. Your courses stay on your computer."), "{html}");
        for url in [WEBSITE, GITHUB, LICENSE, WHATS_NEW, CONTRIBUTE] {
            assert!(html.contains(&format!("href=\"{url}\"")), "{url}");
        }
        assert!(html.contains("href=\"https://github.com/ada\"") && html.contains(">Ada Lovelace<"), "{html}");
        assert!(html.contains("Grace H") && !html.contains("github.com/Grace"), "{html}");
        assert!(html.contains("See how to contribute"), "{html}");
        for name in SUPPORTERS {
            assert!(html.contains(&format!(">{name}<")), "{name}: {html}");
        }
        assert!(html.contains("Private sponsors: 3"), "{html}");
    }

    #[test]
    fn an_empty_list_still_renders_and_has_no_email() {
        let html = render(env!("CARGO_PKG_VERSION"), vec![]);
        assert!(html.contains(env!("CARGO_PKG_VERSION")) && html.contains("Thank you") && !html.contains("written code"), "{html}");
        assert!(!html.contains('@'), "{html}");
    }

    #[test]
    fn the_baked_in_list_has_no_email() {
        for p in contributors() {
            assert!(!p.name.contains('@') && !p.login.unwrap_or_default().contains('@'));
        }
        assert!(!render("1.0.0", contributors()).contains('@'));
    }
}
