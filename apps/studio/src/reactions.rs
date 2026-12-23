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

    /// The bar, inside a runtime (an `EventHandler` needs one to be made).
    #[component]
    fn Bar(reactions: Vec<ReactionInfo>, can_react: bool) -> Element {
        rsx! { ReactionBar { reactions, can_react, on_toggle: |_| {} } }
    }

    fn render(reactions: Vec<ReactionInfo>, can_react: bool) -> String {
        let mut dom = VirtualDom::new_with_props(Bar, BarProps { reactions, can_react });
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    }

    #[test]
    fn a_bar_shows_counts_and_who_pressed() {
        let html = render(vec![ReactionInfo { reaction: Reaction::Heart, count: 3, mine: true }], true);
        assert!(html.contains("aria-pressed=\"true\"") && html.contains(">3<"), "{html}");
    }

    #[test]
    fn nobody_who_cannot_react_sees_an_empty_bar() {
        assert!(!render(vec![], false).contains("review-reactions"));
        // But what others gave is still shown, without anything to press.
        let html = render(vec![ReactionInfo { reaction: Reaction::Eyes, count: 1, mine: false }], false);
        assert!(html.contains("disabled") && !html.contains("Add a reaction"), "{html}");
    }
}
