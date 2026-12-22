//! The reactions under a comment, for the team's Review pane and the
//! reviewer's page alike. Each reaction is one of a fixed few; a person
//! gives or takes back their own with a click.

use dioxus::prelude::*;
use scormcraft_api::ReactionInfo;
use scormcraft_core::review::Reaction;

use crate::i18n::tr;
use crate::trf;

/// What a screen reader says for a reaction.
fn name(r: Reaction) -> String {
    match r {
        Reaction::ThumbsUp => tr("Thumbs up"),
        Reaction::ThumbsDown => tr("Thumbs down"),
        Reaction::Heart => tr("Heart"),
        Reaction::Celebrate => tr("Celebrate"),
        Reaction::Eyes => tr("Looking"),
        Reaction::Question => tr("Question"),
    }
    .to_owned()
}

/// What the buttons need to be told: what is there now, whether the person
/// may react at all, and what to do when they click (`true` to add).
#[component]
pub fn ReactionBar(reactions: Vec<ReactionInfo>, can_react: bool, on_toggle: EventHandler<(Reaction, bool)>) -> Element {
    let mut picking = use_signal(|| false);
    if reactions.is_empty() && !can_react {
        return rsx! {};
    }
    let given: Vec<Reaction> = reactions.iter().map(|r| r.reaction).collect();
    let spare: Vec<Reaction> = Reaction::ALL.into_iter().filter(|r| !given.contains(r)).collect();
    rsx! {
        div { class: "review-reactions", role: "group", "aria-label": tr("Reactions"),
            for r in reactions {
                button {
                    key: "{r.reaction.as_str()}",
                    r#type: "button",
                    class: if r.mine { "review-reaction mine" } else { "review-reaction" },
                    disabled: !can_react,
                    "aria-pressed": if r.mine { "true" } else { "false" },
                    "aria-label": trf!("{name}, {count}", name = name(r.reaction), count = r.count),
                    onclick: move |_| on_toggle.call((r.reaction, !r.mine)),
                    span { "aria-hidden": "true", "{r.reaction.symbol()}" }
                    span { class: "review-reaction-count", "{r.count}" }
                }
            }
            if can_react && !spare.is_empty() {
                button {
                    r#type: "button",
                    class: "review-reaction add",
                    "aria-expanded": if picking() { "true" } else { "false" },
                    title: tr("Add a reaction"),
                    "aria-label": tr("Add a reaction"),
                    onclick: move |_| picking.toggle(),
                    "+"
                }
                if picking() {
                    for r in spare {
                        button {
                            key: "{r.as_str()}",
                            r#type: "button",
                            class: "review-reaction",
                            "aria-label": name(r),
                            title: name(r),
                            onclick: move |_| {
                                picking.set(false);
                                on_toggle.call((r, true));
                            },
                            span { "aria-hidden": "true", "{r.symbol()}" }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_shows_counts_and_who_pressed() {
        let mut dom = VirtualDom::new_with_props(
            ReactionBar,
            ReactionBarProps {
                reactions: vec![ReactionInfo { reaction: Reaction::Heart, count: 3, mine: true }],
                can_react: true,
                on_toggle: EventHandler::new(|_| {}),
            },
        );
        dom.rebuild_in_place();
        let html = dioxus_ssr::render(&dom);
        assert!(html.contains("aria-pressed=\"true\"") && html.contains(">3<"), "{html}");
    }

    #[test]
    fn nobody_who_cannot_react_sees_an_empty_bar() {
        let mut dom = VirtualDom::new_with_props(
            ReactionBar,
            ReactionBarProps { reactions: vec![], can_react: false, on_toggle: EventHandler::new(|_| {}) },
        );
        dom.rebuild_in_place();
        assert!(!dioxus_ssr::render(&dom).contains("review-reactions"));
    }
}
