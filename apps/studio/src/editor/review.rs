//! Review, from the course team's side: share the course with outside
//! reviewers, and read, answer and resolve what they say.
//!
//! The Review pane has two tabs. Comments lists the threads, on this slide or
//! all of them; a thread's slide chip goes to the slide, and a reviewer's
//! pin shows on the canvas while the pane is open. Reviewers makes and
//! manages review links: each one is for one person, shows the course as
//! last saved, and is emailed to them when the server can send email.
//!
//! Comments are fetched when the editor opens and every
//! [`REFRESH_MS`] after, which is how new ones show up; the top bar's Review
//! button counts the ones not yet seen.

use dioxus::prelude::*;
use scormcraft_api::{CommentInfo, CreateReviewLinkRequest, NewCommentRequest, ReviewLinkCreated, ReviewLinkInfo};
use scormcraft_core::access::Permission;
use scormcraft_core::review::Reaction;
use scormcraft_core::Id;

use super::icons::Icon;
use super::ui::Ui;
use super::{Doc, SaveState};
use crate::api;
use crate::i18n::tr;
use crate::trf;
use crate::reactions::ReactionBar;
use crate::review::{slide_name, threads, when};
use crate::Session;

/// How often comments are fetched again, in ms.
const REFRESH_MS: u32 = 30_000;

#[derive(Clone, Copy)]
pub struct Review {
    pub comments: Signal<Vec<CommentInfo>>,
    pub links: Signal<Vec<ReviewLinkInfo>>,
    /// Comments by others since this member last opened the pane.
    pub unseen: Signal<u64>,
    /// The thread to show: picked from a pin on the canvas.
    pub focus: Signal<Option<Id>>,
}

impl Review {
    /// Unresolved threads.
    pub fn open(&self) -> usize {
        self.comments.read().iter().filter(|c| c.parent_id.is_none() && c.resolved_at.is_none()).count()
    }

    pub(super) async fn reload(mut self, tenant: Id, course: Id) {
        if let Ok(c) = api::comments(&tenant, &course).await {
            if *self.comments.peek() != c {
                self.comments.set(c);
            }
        }
        if let Ok(counts) = api::comment_counts(&tenant).await {
            let unseen = counts.iter().find(|c| c.course_id == course).map_or(0, |c| c.unseen);
            self.unseen.set(unseen);
        }
    }

    /// The member is looking: nothing is unseen any more.
    async fn seen(mut self, tenant: Id, course: Id) {
        if *self.unseen.peek() > 0 && api::mark_comments_seen(&tenant, &course).await.is_ok() {
            self.unseen.set(0);
        }
    }
}

/// Load the course's comments and keep them fresh.
pub fn use_review(doc: Doc, ui: Ui) -> Review {
    let review = use_context_provider(|| Review {
        comments: Signal::new(Vec::new()),
        links: Signal::new(Vec::new()),
        unseen: Signal::new(0),
        focus: Signal::new(None),
    });
    use_future(move || async move {
        loop {
            let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
            review.reload(tenant.clone(), course.clone()).await;
            if *ui.review_pane.peek() {
                review.seen(tenant, course).await;
            }
            scormcraft_platform::sleep(REFRESH_MS).await;
        }
    });
    review
}

/// Whether the signed-in member may share courses.
fn can_share() -> bool {
    // The Mac app (and /try) has one person, who can do everything.
    if crate::LOCAL {
        return true;
    }
    let session = use_context::<Session>();
    let tenant = session.tenant.read();
    tenant.as_ref().is_some_and(|t| t.role.allows(Permission::Publish))
}

/// The top bar's Review button, with the unseen count.
#[component]
pub fn ReviewButton() -> Element {
    let ui = use_context::<Ui>();
    let review = use_context::<Review>();
    let unseen = (review.unseen)();
    let open = review.open();
    let active = (ui.review_pane)();
    let title = match (unseen, open) {
        (0, 0) => tr("Share for review, and see comments").to_owned(),
        (0, n) => if n == 1 { tr("1 open comment thread").to_owned() } else { trf!("{count} open comment threads", count = n) },
        (n, _) => if n == 1 { tr("1 new comment").to_owned() } else { trf!("{count} new comments", count = n) },
    };
    rsx! {
        button {
            r#type: "button",
            class: if active { "studio-button ghost review-button active" } else { "studio-button ghost review-button" },
            title: "{title}",
            "aria-pressed": if active { "true" } else { "false" },
            onclick: move |_| ui.toggle(super::dock::PanelId::Review),
            Icon { name: "comment" }
            span { {tr("Review")} }
            if unseen > 0 {
                span { class: "review-badge new", "aria-label": trf!("{count} new", count = unseen), "{unseen}" }
            } else if open > 0 {
                span { class: "review-badge", "aria-label": trf!("{count} open", count = open), "{open}" }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Comments,
    Progress,
    Reviewers,
}

#[component]
pub fn ReviewPane() -> Element {
    let doc = use_context::<Doc>();
    let review = use_context::<Review>();
    let mut tab = use_signal(|| Tab::Comments);
    let share = can_share();

    // Opening the pane marks what's there as seen.
    use_effect(move || {
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        spawn(review.seen(tenant, course));
    });
    // A pin picked on the canvas shows its thread here.
    use_effect(move || {
        if review.focus.read().is_some() {
            tab.set(Tab::Comments);
        }
    });

    let open = review.open();
    let link_count = review.links.read().iter().filter(|l| l.live).count();
    rsx! {
        aside { class: "studio-inspector review-pane", "aria-label": tr("Review"),
            super::dock::PaneTitle { panel: super::dock::PanelId::Review }
            div { class: "review-tabs", role: "tablist",
                button { r#type: "button", role: "tab", "aria-selected": if tab() == Tab::Comments { "true" } else { "false" },
                    onclick: move |_| tab.set(Tab::Comments),
                    {tr("Comments")}
                    if open > 0 { span { class: "review-badge", "{open}" } }
                }
                button { r#type: "button", role: "tab", "aria-selected": if tab() == Tab::Progress { "true" } else { "false" },
                    onclick: move |_| tab.set(Tab::Progress),
                    {tr("Progress")}
                }
                button { r#type: "button", role: "tab", "aria-selected": if tab() == Tab::Reviewers { "true" } else { "false" },
                    onclick: move |_| tab.set(Tab::Reviewers),
                    if cfg!(feature = "desktop") { {tr("Review file")} } else { {tr("Reviewers")} }
                    if link_count > 0 { span { class: "review-badge", "{link_count}" } }
                }
            }
            match tab() {
                Tab::Comments => rsx! { Comments {} },
                Tab::Progress => rsx! { super::review_progress::ProgressTab {} },
                Tab::Reviewers => rsx! { ReviewersTab { share } },
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Comments
// ---------------------------------------------------------------------------

#[component]
fn Comments() -> Element {
    let doc = use_context::<Doc>();
    let review = use_context::<Review>();
    let mut only_slide = use_signal(|| false);
    let mut show_resolved = use_signal(|| false);
    let slide = doc.slide.read().clone();
    let course = doc.course.read().clone();
    let all = threads(&review.comments.read());
    let resolved = all.iter().filter(|(t, _)| t.resolved_at.is_some()).count();
    let mut shown: Vec<_> = all
        .into_iter()
        .filter(|(t, _)| !only_slide() || t.slide_id.as_ref() == Some(&slide))
        .filter(|(t, _)| show_resolved() || t.resolved_at.is_none())
        .collect();
    shown.reverse();

    rsx! {
        div { class: "review-filters",
            label { class: "review-check",
                input { r#type: "checkbox", checked: only_slide(), onchange: move |e| only_slide.set(e.checked()) }
                {tr("This slide only")}
            }
            if resolved > 0 {
                label { class: "review-check",
                    input { r#type: "checkbox", checked: show_resolved(), onchange: move |e| show_resolved.set(e.checked()) }
                    {trf!("Resolved ({count})", count = resolved)}
                }
            }
        }
        NoteComposer {}
        if shown.is_empty() {
            p { class: "review-empty studio-muted",
                if review.comments.read().is_empty() {
                    if cfg!(feature = "desktop") {
                        {tr("No comments yet. Share a review copy from the Review file tab, and import the comments file a reviewer sends back.")}
                    } else {
                        {tr("No comments yet. Share the course from the Reviewers tab, and what reviewers say shows up here.")}
                    }
                } else {
                    {tr("Nothing open here.")}
                }
            }
        }
        ul { class: "review-threads",
            for (first, replies) in shown {
                Thread { key: "{first.id}", on: slide_name(&course, first.slide_id.as_ref()), gone: first.slide_id.as_ref().is_some_and(|s| course.find_slide(s).is_none()), first, replies }
            }
        }
    }
}

/// A note from a member for the rest of the team, on the slide being edited.
#[component]
fn NoteComposer() -> Element {
    let doc = use_context::<Doc>();
    let mut review = use_context::<Review>();
    let mut draft = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let session = use_context::<Session>();
    let allowed = session.tenant.read().as_ref().is_some_and(|t| t.role.allows(Permission::Comment));
    if !allowed {
        return rsx! {};
    }
    let submit = move |e: FormEvent| async move {
        e.prevent_default();
        let body = draft.peek().trim().to_owned();
        if body.is_empty() {
            return;
        }
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        let req = NewCommentRequest { body, slide_id: Some(doc.slide.peek().clone()), ..Default::default() };
        match api::add_comment(&tenant, &course, &req).await {
            Ok(c) => {
                review.comments.write().push(c);
                draft.set(String::new());
                error.set(None);
            }
            Err(e) => error.set(Some(e.describe())),
        }
    };
    rsx! {
        form { class: "review-compose", onsubmit: submit,
            textarea {
                rows: "2",
                "aria-label": tr("Note on this slide"),
                placeholder: tr("Note on this slide, for the team…"),
                value: "{draft}",
                oninput: move |e| draft.set(e.value()),
                onkeydown: move |e: KeyboardEvent| e.stop_propagation(),
            }
            if !draft.read().trim().is_empty() {
                div { class: "review-compose-row",
                    span { class: "studio-spacer" }
                    button { r#type: "submit", class: "studio-button small", {tr("Add note")} }
                }
            }
            if let Some(e) = error() { p { class: "studio-error", role: "alert", "{e}" } }
        }
    }
}

/// The second tab: review links on a server, or the review file in the Mac app.
#[component]
fn ReviewersTab(share: bool) -> Element {
    #[cfg(feature = "desktop")]
    {
        let _ = share;
        rsx! { super::review_file::ReviewFilePane {} }
    }
    #[cfg(feature = "try")]
    {
        let _ = share;
        rsx! { p { class: "review-empty studio-muted", {tr("Sharing a course for review needs the SCORMCraft app. Download it from tryscormcraft.com to send a review copy.")} } }
    }
    #[cfg(not(any(feature = "desktop", feature = "try")))]
    if share {
        rsx! { Reviewers {} }
    } else {
        rsx! { p { class: "review-empty studio-muted", {tr("Your role can't share courses for review. Ask an author or admin.")} } }
    }
}

/// A comment's words, as text. Comments come from outside (a reviewer's
/// link or a review file), so they are never read as markup.
#[component]
fn CommentText(body: String) -> Element {
    rsx! { p { class: "review-text", "{body}" } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comment_text_is_escaped() {
        let mut dom = VirtualDom::new_with_props(CommentText, CommentTextProps { body: "<img src=x onerror=alert(1)><script>x()</script>".into() });
        dom.rebuild_in_place();
        let html = dioxus_ssr::render(&dom);
        assert!(!html.contains("<img") && !html.contains("<script"), "{html}");
        // The angle brackets are entities, so the text can never become a tag.
        assert!(html.contains("&#60;img src=x onerror=alert(1)&#62;"), "{html}");
    }
}

/// Give or take back a reaction on one comment, then show what the server now says.
fn react(doc: Doc, mut review: Review, comment: Id, reaction: Reaction, on: bool) {
    spawn(async move {
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        if let Ok(list) = api::set_reaction(&tenant, &course, &comment, reaction, on).await {
            if let Some(c) = review.comments.write().iter_mut().find(|c| c.id == comment) {
                c.reactions = list;
            }
        }
    });
}

#[component]
fn Thread(first: CommentInfo, replies: Vec<CommentInfo>, on: Option<String>, gone: bool) -> Element {
    let mut doc = use_context::<Doc>();
    let mut review = use_context::<Review>();
    let mut replying = use_signal(|| false);
    let mut draft = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let session = use_context::<Session>();
    let can_comment = session.tenant.read().as_ref().is_some_and(|t| t.role.allows(Permission::Comment));
    let focused = review.focus.read().as_ref() == Some(&first.id);
    let resolved = first.resolved_at.is_some();
    let revision = *doc.revision.read();
    let thread = first.id.clone();
    let reaction_thread = first.id.clone();
    let slide = first.slide_id.clone();

    let reply = {
        let thread = thread.clone();
        move |e: FormEvent| {
            e.prevent_default();
            let thread = thread.clone();
            async move {
                let body = draft.peek().trim().to_owned();
                if body.is_empty() {
                    return;
                }
                let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
                let req = NewCommentRequest { body, parent_id: Some(thread), ..Default::default() };
                match api::add_comment(&tenant, &course, &req).await {
                    Ok(c) => {
                        review.comments.write().push(c);
                        draft.set(String::new());
                        replying.set(false);
                    }
                    Err(e) => error.set(Some(e.describe())),
                }
            }
        }
    };
    let toggle = move |_| {
        let thread = thread.clone();
        async move {
            let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
            match api::set_resolved(&tenant, &course, &thread, !resolved).await {
                Ok(updated) => {
                    if let Some(c) = review.comments.write().iter_mut().find(|c| c.id == updated.id) {
                        *c = updated;
                    }
                }
                Err(e) => error.set(Some(e.describe())),
            }
        }
    };

    let class = match (resolved, focused) {
        (true, _) => "review-thread resolved",
        (false, true) => "review-thread focused",
        _ => "review-thread",
    };
    rsx! {
        li { class,
            onmounted: move |e| {
                if focused {
                    drop(e.data().scroll_to(ScrollBehavior::Smooth));
                }
            },
            div { class: "review-thread-meta",
                strong { "{first.author_name}" }
                if first.from_reviewer { span { class: "review-chip reviewer", {tr("Reviewer")} } }
                span { class: "studio-spacer" }
                span { class: "studio-muted", "{when(&first.created_at)}" }
            }
            div { class: "review-thread-meta",
                match (&on, &slide) {
                    (Some(name), Some(id)) if !gone => {
                        let id = id.clone();
                        rsx! {
                            button { r#type: "button", class: "review-chip link", title: tr("Go to the slide"),
                                onclick: move |_| { doc.slide.set(id.clone()); review.focus.set(Some(first.id.clone())); },
                                "{name}"
                            }
                        }
                    }
                    (_, Some(_)) => rsx! { span { class: "review-chip", {tr("A slide since removed")} } },
                    _ => rsx! { span { class: "review-chip", {tr("Whole course")} } },
                }
                if first.x.is_some() { span { title: tr("Points at a spot on the slide"), "📍" } }
                if first.revision != revision { span { class: "studio-muted", {trf!("on version {revision}", revision = first.revision)} } }
            }
            CommentText { body: first.body.clone() }
            {
                let id = reaction_thread.clone();
                rsx! { ReactionBar { reactions: first.reactions.clone(), can_react: can_comment, on_toggle: move |(r, on)| react(doc, review, id.clone(), r, on) } }
            }
            for r in replies {
                div { key: "{r.id}", class: if r.from_reviewer { "review-reply" } else { "review-reply team" },
                    div { class: "review-thread-meta",
                        strong { "{r.author_name}" }
                        if r.from_reviewer { span { class: "review-chip reviewer", {tr("Reviewer")} } }
                        span { class: "studio-spacer" }
                        span { class: "studio-muted", "{when(&r.created_at)}" }
                    }
                    CommentText { body: r.body.clone() }
                    {
                        let id = r.id.clone();
                        rsx! { ReactionBar { reactions: r.reactions.clone(), can_react: can_comment, on_toggle: move |(rx, on)| react(doc, review, id.clone(), rx, on) } }
                    }
                }
            }
            if replying() {
                form { class: "review-compose", onsubmit: reply,
                    textarea {
                        rows: "2",
                        "aria-label": tr("Your reply"),
                        placeholder: if first.from_reviewer && !cfg!(feature = "desktop") { trf!("Reply; {name} is emailed it", name = first.author_name) } else { tr("Reply").to_string() },
                        value: "{draft}",
                        oninput: move |e| draft.set(e.value()),
                        onkeydown: move |e: KeyboardEvent| e.stop_propagation(),
                    }
                    div { class: "review-compose-row",
                        span { class: "studio-spacer" }
                        button { r#type: "button", class: "studio-button ghost small", onclick: move |_| replying.set(false), {tr("Cancel")} }
                        button { r#type: "submit", class: "studio-button small", disabled: draft.read().trim().is_empty(), {tr("Reply")} }
                    }
                }
            } else if can_comment {
                div { class: "review-actions",
                    button { r#type: "button", class: "review-link-button", onclick: move |_| replying.set(true), {tr("Reply")} }
                    button { r#type: "button", class: "review-link-button", onclick: toggle, if resolved { {tr("Reopen")} } else { {tr("Resolve")} } }
                }
            }
            if let Some(e) = error() { p { class: "studio-error", role: "alert", "{e}" } }
        }
    }
}

/// Pins of open threads on the slide being edited, drawn over the canvas
/// in stage pixels while the Review pane is open.
#[component]
pub fn CanvasPins(scale: f64) -> Element {
    let doc = use_context::<Doc>();
    let ui = use_context::<Ui>();
    let mut review = use_context::<Review>();
    if !(ui.review_pane)() {
        return rsx! {};
    }
    let slide = doc.slide.read().clone();
    let stage = doc.course.read().stage_size;
    let focus = review.focus.read().clone();
    let pins: Vec<(Id, String, f64, f64)> = review
        .comments
        .read()
        .iter()
        .filter(|c| c.parent_id.is_none() && c.resolved_at.is_none() && c.slide_id.as_ref() == Some(&slide))
        .filter_map(|c| Some((c.id.clone(), c.author_name.clone(), c.x? * stage.width as f64, c.y? * stage.height as f64)))
        .collect();
    rsx! {
        for (n, (id, author, x, y)) in pins.into_iter().enumerate() {
            button {
                key: "{id}",
                r#type: "button",
                class: if focus.as_ref() == Some(&id) { "canvas-pin focused" } else { "canvas-pin" },
                style: "left:{x}px;top:{y}px;transform:scale({1.0 / scale}) translate(0,-100%);",
                title: trf!("{author}'s comment", author = author),
                "aria-label": trf!("{author}'s comment", author = author),
                onclick: move |e| {
                    e.stop_propagation();
                    review.focus.set(Some(id.clone()));
                },
                onpointerdown: move |e| e.stop_propagation(),
                "{n + 1}"
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Reviewers
// ---------------------------------------------------------------------------

#[component]
fn Reviewers() -> Element {
    let doc = use_context::<Doc>();
    let mut review = use_context::<Review>();
    let mut name = use_signal(String::new);
    let mut email = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let mut made = use_signal(|| None::<ReviewLinkCreated>);

    use_future(move || async move {
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        match api::review_links(&tenant, &course).await {
            Ok(l) => review.links.set(l),
            Err(e) => error.set(Some(e.describe())),
        }
    });

    let share = move |e: FormEvent| async move {
        e.prevent_default();
        if *busy.peek() {
            return;
        }
        busy.set(true);
        error.set(None);
        // The link shows the last saved version, so save first.
        if doc.dirty() {
            doc.save_now().await;
        }
        if *doc.save.peek() != SaveState::Saved {
            error.set(Some(tr("Save the course first: the link shows the last saved version.").into()));
            busy.set(false);
            return;
        }
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        let req = CreateReviewLinkRequest { name: name.peek().trim().to_owned(), email: email.peek().trim().to_owned(), expires_in_days: None };
        match api::create_review_link(&tenant, &course, &req).await {
            Ok(created) => {
                review.links.write().insert(0, created.link.clone());
                made.set(Some(created));
                name.set(String::new());
                email.set(String::new());
            }
            Err(e) => error.set(Some(e.describe())),
        }
        busy.set(false);
    };

    let links = review.links.read().clone();
    rsx! {
        form { class: "review-share", onsubmit: share,
            p { class: "studio-muted", {tr("Each reviewer gets their own link. They don't need an account, and see the course as it is saved now.")} }
            label { class: "studio-field", {tr("Name")}
                input { r#type: "text", required: true, autocomplete: "off", value: "{name}", oninput: move |e| name.set(e.value()), onkeydown: move |e: KeyboardEvent| e.stop_propagation() }
            }
            label { class: "studio-field", {tr("Email")}
                input { r#type: "email", required: true, autocomplete: "off", value: "{email}", oninput: move |e| email.set(e.value()), onkeydown: move |e: KeyboardEvent| e.stop_propagation() }
            }
            button { r#type: "submit", class: "studio-button", disabled: busy(), if busy() { {tr("Sharing…")} } else { {tr("Share for review")} } }
            if let Some(e) = error() { p { class: "studio-error", role: "alert", "{e}" } }
        }
        if let Some(created) = made() {
            NewLink { created, on_close: move |_| made.set(None) }
        }
        if !links.is_empty() {
            h3 { class: "review-heading", {tr("Shared with")} }
            ul { class: "review-links",
                for link in links {
                    LinkRow { key: "{link.id}", link, made }
                }
            }
        }
    }
}

/// A link just made: shown once, to copy.
#[component]
fn NewLink(created: ReviewLinkCreated, on_close: EventHandler<()>) -> Element {
    let url = api::review_url(&created.path);
    let mut copied = use_signal(|| false);
    let who = created.link.reviewer_name.clone();
    let copy = {
        let url = url.clone();
        move |_| {
            crate::page::copy_text(&url);
            copied.set(true);
        }
    };
    rsx! {
        div { class: "review-made", role: "status",
            if created.emailed {
                p { {tr("Emailed to")} " " strong { "{created.link.reviewer_email}" } {tr(". You can also send it yourself:")} }
            } else {
                p { {tr("This server can't send email yet, so send")} " " strong { "{who}" } " " {tr("this link yourself:")} }
            }
            div { class: "review-url",
                input { r#type: "text", readonly: true, value: "{url}", "aria-label": tr("Review link"), onfocus: move |_| select_review_url() }
                button { r#type: "button", class: "studio-button small", onclick: copy, if copied() { {tr("Copied")} } else { {tr("Copy")} } }
            }
            p { class: "studio-muted", {tr("It's shown only now. If it's lost, make a new one below.")} }
            button { r#type: "button", class: "review-link-button", onclick: move |_| on_close.call(()), {tr("Done")} }
        }
    }
}

#[cfg_attr(any(feature = "desktop", feature = "try"), allow(dead_code))] // review links are for a server; the Mac app uses a review file
fn select_review_url() {
    crate::page::select_text(".review-url input");
}

#[component]
fn LinkRow(link: ReviewLinkInfo, made: Signal<Option<ReviewLinkCreated>>) -> Element {
    let doc = use_context::<Doc>();
    let mut review = use_context::<Review>();
    let mut error = use_signal(|| None::<String>);
    let mut confirm = use_signal(|| false);
    let id = link.id.clone();
    let status = if link.revoked_at.is_some() {
        tr("Withdrawn").to_owned()
    } else if !link.live {
        tr("Expired").to_owned()
    } else {
        trf!("Until {date}", date = link.expires_at.format("%-d %b"))
    };

    let mut replace = move |updated: ReviewLinkInfo| {
        if let Some(l) = review.links.write().iter_mut().find(|l| l.id == updated.id) {
            *l = updated;
        }
    };
    let renew = {
        let id = id.clone();
        move |_| {
            let id = id.clone();
            async move {
                let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
                match api::renew_review_link(&tenant, &course, &id).await {
                    Ok(created) => {
                        replace(created.link.clone());
                        made.set(Some(created));
                    }
                    Err(e) => error.set(Some(e.describe())),
                }
            }
        }
    };
    let withdraw = move |_| {
        let id = id.clone();
        async move {
            let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
            match api::revoke_review_link(&tenant, &course, &id).await {
                Ok(()) => {
                    if let Ok(l) = api::review_links(&tenant, &course).await {
                        review.links.set(l);
                    }
                }
                Err(e) => error.set(Some(e.describe())),
            }
            confirm.set(false);
        }
    };
    let comments = if link.comments == 1 { tr("1 comment").to_owned() } else { trf!("{count} comments", count = link.comments) };
    rsx! {
        li { class: if link.live { "review-link" } else { "review-link gone" },
            div { class: "review-thread-meta",
                strong { "{link.reviewer_name}" }
                span { class: "studio-spacer" }
                span { class: "studio-muted", "{status}" }
            }
            div { class: "studio-muted review-link-email", "{link.reviewer_email}" }
            div { class: "review-thread-meta studio-muted",
                span { {trf!("Version {revision}", revision = link.revision)} }
                span { "·" }
                span { "{comments}" }
            }
            div { class: "review-actions",
                button { r#type: "button", class: "review-link-button", title: tr("A new link for them; the old one stops working"), onclick: renew,
                    if link.live { {tr("New link")} } else { {tr("Share again")} }
                }
                if link.live {
                    if confirm() {
                        button { r#type: "button", class: "review-link-button danger", onclick: withdraw, {tr("Yes, withdraw")} }
                        button { r#type: "button", class: "review-link-button", onclick: move |_| confirm.set(false), {tr("Keep")} }
                    } else {
                        button { r#type: "button", class: "review-link-button", onclick: move |_| confirm.set(true), {tr("Withdraw")} }
                    }
                }
            }
            if let Some(e) = error() { p { class: "studio-error", role: "alert", "{e}" } }
        }
    }
}
