//! The page a review link opens: the course as it was shared, played in the
//! real player, with a drawer for the reviewer's comments. No account is
//! needed; the token in the address is the reviewer's credential.
//!
//! A comment is about the slide on screen, and can point at a spot on it.
//! Pointing is offered only while the slide keeps its designed shape: a
//! slide reflowed for a phone has no stable spot to point at. The reviewer
//! sees their own threads and the course team's replies to them.

use std::sync::Arc;

use dioxus::prelude::*;
use scormcraft_api::{CommentInfo, NewCommentRequest, ReviewSession};
use scormcraft_core::schema::{Course, NavigationMode};
use scormcraft_core::Id;

use crate::api;
use crate::reactions::ReactionBar;
use scormcraft_core::review::Reaction;
use crate::i18n::tr;
use crate::trf;

/// How often the drawer looks for replies, in ms.
const REFRESH_MS: u32 = 60_000;

/// Narrower than this, the drawer starts closed and opens as a sheet.
const NARROW: f64 = 760.0;

#[component]
pub fn ReviewPage(token: String) -> Element {
    let t = token.clone();
    let session = use_resource(move || {
        let t = t.clone();
        async move { api::review_session(&t).await }
    });
    match &*session.read_unchecked() {
        None => rsx! { div { class: "studio-empty", {tr("Opening the course…")} } },
        Some(Err(e)) if e.is_unauthorized() => rsx! {
            div { class: "studio-empty", role: "alert",
                {tr("This review link has expired or been withdrawn.\nAsk the person who sent it for a new one.")}
            }
        },
        Some(Err(e)) => rsx! { div { class: "studio-empty", role: "alert", {trf!("Couldn't open this review: {reason}", reason = e.describe())} } },
        Some(Ok(s)) => rsx! { Reviewing { token: token.clone(), session: Arc::new(s.clone()) } },
    }
}

/// The shared course, opened up for reviewing: any slide may be visited, in
/// any order, so a reviewer can reach the exam without passing it.
fn reviewable(course: &Course) -> Arc<Course> {
    let mut c = course.clone();
    c.navigation.mode = NavigationMode::Free;
    for scene in &mut c.scenes {
        scene.locked = false;
    }
    Arc::new(c)
}

fn window_width() -> f64 {
    crate::page::window_size().0
}

/// The slide on screen is laid out for a phone, so it has no fixed spots.
async fn reflowed() -> bool {
    crate::page::rect(".review-stage .scormcraft-viewport.reflow").await.is_some()
}

/// A spot picked on the slide: as fractions of the slide, and where to
/// draw the marker, in px from the stage area's corner.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pin {
    at: (f64, f64),
    drawn: (f64, f64),
}

/// A thread: its first comment and the replies to it, oldest first.
pub(crate) fn threads(comments: &[CommentInfo]) -> Vec<(CommentInfo, Vec<CommentInfo>)> {
    let mut out: Vec<(CommentInfo, Vec<CommentInfo>)> =
        comments.iter().filter(|c| c.parent_id.is_none()).map(|c| (c.clone(), Vec::new())).collect();
    for reply in comments.iter().filter(|c| c.parent_id.is_some()) {
        if let Some((_, replies)) = out.iter_mut().find(|(t, _)| Some(&t.id) == reply.parent_id.as_ref()) {
            replies.push(reply.clone());
        }
    }
    out
}

/// When something was written, as a reader would say it.
pub(crate) fn when(at: &scormcraft_core::Timestamp) -> String {
    let now = scormcraft_platform::epoch_ms() / 1000.0;
    let secs = (now - at.timestamp() as f64).max(0.0);
    match secs {
        s if s < 60.0 => tr("just now").into(),
        s if s < 3600.0 => trf!("{minutes} min ago", minutes = (s / 60.0) as u64),
        s if s < 86_400.0 => trf!("{hours} h ago", hours = (s / 3600.0) as u64),
        _ => at.format("%-d %b").to_string(),
    }
}

pub(crate) fn slide_name(course: &Course, slide: Option<&Id>) -> Option<String> {
    slide.and_then(|id| course.find_slide(id)).map(|s| s.base.name.clone())
}

#[component]
fn Reviewing(token: String, session: Arc<ReviewSession>) -> Element {
    let course = use_hook(|| reviewable(&session.course));
    let showing = use_signal(|| None::<Id>);
    let mut open = use_signal(|| window_width() >= NARROW);
    let mut mine = use_signal(Vec::<CommentInfo>::new);
    // Picking is the crosshair; `pin` is the spot picked.
    let mut picking = use_signal(|| false);
    let mut pin = use_signal(|| None::<Pin>);

    let tk = token.clone();
    use_future(move || {
        let tk = tk.clone();
        async move {
            loop {
                if let Ok(c) = api::my_comments(&tk).await {
                    mine.set(c);
                }
                scormcraft_platform::sleep(REFRESH_MS).await;
            }
        }
    });

    // A new slide drops a pin placed on the last one.
    use_effect(move || {
        showing.read();
        pin.set(None);
        picking.set(false);
    });

    let title = session.course.metadata.title.resolve(session.course.metadata.language.as_str(), "en").unwrap_or(tr("Untitled")).to_owned();
    let count = mine.read().iter().filter(|c| c.parent_id.is_none()).count();
    let base = api::review_media_base(&token);

    rsx! {
        div { class: "review",
            onkeydown: move |e| if e.key() == Key::Escape && picking() { picking.set(false) },
            header { class: "review-bar",
                span { class: "brand-mark", "aria-hidden": "true" }
                div { class: "review-title",
                    strong { "{title}" }
                    span { class: "studio-muted", {trf!("Shared by {name} · {organization}", name = session.shared_by, organization = session.organization)} }
                }
                span { class: "studio-spacer" }
                span { class: "review-who studio-muted", {trf!("Reviewing as {name}", name = session.reviewer_name)} }
                button {
                    r#type: "button",
                    class: if open() { "studio-button" } else { "studio-button ghost" },
                    "aria-expanded": if open() { "true" } else { "false" },
                    "aria-controls": "review-drawer",
                    onclick: move |_| open.toggle(),
                    {tr("Comments")}
                    if count > 0 { span { class: "review-count", "{count}" } }
                }
            }
            div { class: "review-body",
                div { class: "review-stage",
                    scormcraft_player_ui::Player { course: course.clone(), base, start_at: None, showing: Some(showing) }
                    if picking() {
                        div {
                            class: "review-pick",
                            role: "button",
                            "aria-label": tr("Click the spot on the slide you mean"),
                            onclick: move |e: MouseEvent| async move {
                                let p = e.client_coordinates();
                                let stage = crate::page::rect(".review-stage .scormcraft-stage").await;
                                let page = crate::page::rect(".review-stage").await;
                                let (Some(stage), Some(page)) = (stage, page) else { return };
                                let fx = (p.x - stage.left) / stage.width;
                                let fy = (p.y - stage.top) / stage.height;
                                if !(0.0..=1.0).contains(&fx) || !(0.0..=1.0).contains(&fy) {
                                    return;
                                }
                                pin.set(Some(Pin { at: (fx, fy), drawn: (p.x - page.left, p.y - page.top) }));
                                picking.set(false);
                                open.set(true);
                            },
                            div { class: "review-pick-hint", {tr("Click the spot you mean · Esc to cancel")} }
                        }
                    }
                    if let Some(Pin { drawn: (x, y), .. }) = pin() {
                        div { class: "review-pin", style: "left:{x}px;top:{y}px;", "aria-hidden": "true" }
                    }
                }
                if open() {
                    aside { id: "review-drawer", class: "review-drawer", "aria-label": tr("Comments"),
                        div { class: "review-drawer-head",
                            strong { {tr("Comments")} }
                            button { r#type: "button", class: "tool", "aria-label": tr("Close comments"), onclick: move |_| open.set(false), "✕" }
                        }
                        Composer { token: token.clone(), course: session.course.clone(), showing, picking, pin, mine, shared_by: session.shared_by.clone() }
                        ThreadList { token: token.clone(), course: session.course.clone(), mine }
                    }
                }
            }
        }
    }
}

#[component]
fn Composer(
    token: String,
    course: Course,
    showing: Signal<Option<Id>>,
    picking: Signal<bool>,
    pin: Signal<Option<Pin>>,
    mine: Signal<Vec<CommentInfo>>,
    shared_by: String,
) -> Element {
    let mut draft = use_signal(String::new);
    let mut sending = use_signal(|| false);
    let mut status = use_signal(|| None::<Result<(), String>>);
    let slide = showing();
    let on = slide_name(&course, slide.as_ref());
    // Read again whenever the slide changes.
    let flat = use_resource(move || async move {
        let _ = showing();
        reflowed().await
    });
    let can_point = slide.is_some() && !flat().unwrap_or(false);
    let empty = draft.read().trim().is_empty();

    let send = move |e: FormEvent| {
        e.prevent_default();
        let token = token.clone();
        async move {
            let body = draft.peek().trim().to_owned();
            if body.is_empty() || *sending.peek() {
                return;
            }
            let at = (*pin.peek()).map(|p| p.at);
            let req = NewCommentRequest {
                body,
                slide_id: showing.peek().clone(),
                x: at.map(|(x, _)| x),
                y: at.map(|(_, y)| y),
                parent_id: None,
            };
            sending.set(true);
            match api::send_review_comment(&token, &req).await {
                Ok(c) => {
                    mine.write().push(c);
                    draft.set(String::new());
                    pin.set(None);
                    status.set(Some(Ok(())));
                }
                Err(e) => status.set(Some(Err(e.describe()))),
            }
            sending.set(false);
        }
    };

    rsx! {
        form { class: "review-compose", onsubmit: send,
            label { class: "review-on", r#for: "review-text",
                match &on {
                    Some(name) => rsx! { {tr("On the slide ")} strong { "“{name}”" } },
                    None => rsx! { {tr("About the course")} },
                }
            }
            textarea {
                id: "review-text",
                rows: "4",
                placeholder: tr("What should change? Typos, unclear wording, anything that doesn't work…"),
                value: "{draft}",
                oninput: move |e| {
                    draft.set(e.value());
                    status.set(None);
                },
                onkeydown: move |e: KeyboardEvent| e.stop_propagation(),
            }
            div { class: "review-compose-row",
                if pin().is_some() {
                    button { r#type: "button", class: "studio-button ghost small", onclick: move |_| pin.set(None), {tr("📍 Pinned · remove")} }
                } else if can_point {
                    button { r#type: "button", class: "studio-button ghost small", onclick: move |_| { let mut p = picking; p.set(true) },
                        {tr("📍 Point at the slide")}
                    }
                }
                span { class: "studio-spacer" }
                button { r#type: "submit", class: "studio-button small", disabled: empty || sending(),
                    if sending() { {tr("Sending…")} } else { {tr("Send")} }
                }
            }
            match status() {
                Some(Ok(())) => rsx! { p { class: "review-sent", role: "status", {trf!("Sent. {name} and the course team can see it.", name = shared_by)} } },
                Some(Err(e)) => rsx! { p { class: "studio-error", role: "alert", "{e}" } },
                None => rsx! {},
            }
        }
    }
}

#[component]
fn ThreadList(token: String, course: Course, mine: Signal<Vec<CommentInfo>>) -> Element {
    let mut all = threads(&mine.read());
    all.reverse();
    if all.is_empty() {
        return rsx! { p { class: "review-empty studio-muted", {tr("Your comments will appear here, with the course team's replies.")} } };
    }
    rsx! {
        ul { class: "review-threads",
            for (first, replies) in all {
                ReviewerThread { key: "{first.id}", token: token.clone(), course: course.clone(), first, replies, mine }
            }
        }
    }
}

/// Give or take back a reaction on one comment, then show what the server now says.
fn react(token: &str, mut mine: Signal<Vec<CommentInfo>>, comment: Id, reaction: Reaction, on: bool) {
    let token = token.to_owned();
    spawn(async move {
        if let Ok(list) = api::set_review_reaction(&token, &comment, reaction, on).await {
            if let Some(c) = mine.write().iter_mut().find(|c| c.id == comment) {
                c.reactions = list;
            }
        }
    });
}

#[component]
fn ReviewerThread(token: String, course: Course, first: CommentInfo, replies: Vec<CommentInfo>, mine: Signal<Vec<CommentInfo>>) -> Element {
    let mut replying = use_signal(|| false);
    let mut draft = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let on = slide_name(&course, first.slide_id.as_ref());
    let thread = first.id.clone();
    let reaction_token = token.clone();
    let send = move |e: FormEvent| {
        e.prevent_default();
        let (token, thread) = (token.clone(), thread.clone());
        async move {
            let body = draft.peek().trim().to_owned();
            if body.is_empty() {
                return;
            }
            let req = NewCommentRequest { body, parent_id: Some(thread), ..Default::default() };
            match api::send_review_comment(&token, &req).await {
                Ok(c) => {
                    mine.write().push(c);
                    draft.set(String::new());
                    replying.set(false);
                }
                Err(e) => error.set(Some(e.describe())),
            }
        }
    };
    rsx! {
        li { class: if first.resolved_at.is_some() { "review-thread resolved" } else { "review-thread" },
            div { class: "review-thread-meta",
                if let Some(name) = &on { span { class: "review-chip", "{name}" } }
                if first.x.is_some() { span { title: tr("Points at a spot on the slide"), "📍" } }
                if first.resolved_at.is_some() { span { class: "review-chip done", {tr("Resolved")} } }
                span { class: "studio-spacer" }
                span { class: "studio-muted", "{when(&first.created_at)}" }
            }
            p { class: "review-text", "{first.body}" }
            {
                let (id, token) = (first.id.clone(), reaction_token.clone());
                rsx! { ReactionBar { reactions: first.reactions.clone(), can_react: true, on_toggle: move |(r, on)| react(&token, mine, id.clone(), r, on) } }
            }
            for r in replies {
                div { key: "{r.id}", class: if r.from_reviewer { "review-reply" } else { "review-reply team" },
                    div { class: "review-thread-meta",
                        strong { "{r.author_name}" }
                        span { class: "studio-spacer" }
                        span { class: "studio-muted", "{when(&r.created_at)}" }
                    }
                    p { class: "review-text", "{r.body}" }
                    {
                        let (id, token) = (r.id.clone(), reaction_token.clone());
                        rsx! { ReactionBar { reactions: r.reactions.clone(), can_react: true, on_toggle: move |(rx, on)| react(&token, mine, id.clone(), rx, on) } }
                    }
                }
            }
            if replying() {
                form { class: "review-compose", onsubmit: send,
                    textarea {
                        rows: "2",
                        "aria-label": tr("Your reply"),
                        value: "{draft}",
                        oninput: move |e| draft.set(e.value()),
                        onkeydown: move |e: KeyboardEvent| e.stop_propagation(),
                    }
                    div { class: "review-compose-row",
                        span { class: "studio-spacer" }
                        button { r#type: "button", class: "studio-button ghost small", onclick: move |_| replying.set(false), {tr("Cancel")} }
                        button { r#type: "submit", class: "studio-button small", disabled: draft.read().trim().is_empty(), {tr("Reply")} }
                    }
                    if let Some(e) = error() { p { class: "studio-error", role: "alert", "{e}" } }
                }
            } else {
                button { r#type: "button", class: "review-link-button", onclick: move |_| replying.set(true), {tr("Reply")} }
            }
        }
    }
}
