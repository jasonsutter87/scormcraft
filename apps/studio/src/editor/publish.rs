//! File > Export > Share by link: the course on a page of this server, for
//! anyone who has the address, and the code to show it in another site.
//! It shows one saved version until another is published.

use dioxus::prelude::*;
use scormcraft_api::{PublicationInfo, SessionInfo};

use super::Doc;
use crate::api;
use crate::copy_button::CopyButton;
use crate::i18n::tr;
use crate::trf;

/// The code that shows the course in another page.
fn embed_code(url: &str, title: &str) -> String {
    let title = title.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;");
    format!("<iframe src=\"{url}\" title=\"{title}\" width=\"960\" height=\"600\" style=\"border:0;max-width:100%\" allow=\"autoplay; fullscreen\" allowfullscreen></iframe>")
}

#[component]
pub fn PublishCard() -> Element {
    let doc = use_context::<Doc>();
    let mut published = use_signal(|| None::<Option<PublicationInfo>>);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let mut confirm = use_signal(|| false);
    use_future(move || async move {
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        match api::publication(&tenant, &course).await {
            Ok(p) => published.set(Some(p.publication)),
            Err(e) => error.set(Some(e.describe())),
        }
    });
    let publish = move |_| async move {
        if busy() {
            return;
        }
        busy.set(true);
        error.set(None);
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        let done = match super::backstage::save_first(doc, tr("the shared page")).await {
            Ok(()) => api::publish(&tenant, &course, None).await.map_err(|e| e.describe()),
            Err(e) => Err(e),
        };
        match done {
            Ok(p) => published.set(Some(p.publication)),
            Err(e) => error.set(Some(e)),
        }
        busy.set(false);
    };
    let stop = move |_| async move {
        if busy() {
            return;
        }
        busy.set(true);
        error.set(None);
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        match api::unpublish(&tenant, &course).await {
            Ok(()) => published.set(Some(None)),
            Err(e) => error.set(Some(e.describe())),
        }
        confirm.set(false);
        busy.set(false);
    };
    let title = {
        let c = doc.course.read();
        let l = c.metadata.language.as_str();
        c.metadata.title.resolve(l, l).unwrap_or_default().to_owned()
    };
    let behind = |p: &PublicationInfo| p.revision != (doc.revision)() || !matches!(*doc.save.read(), super::SaveState::Saved);

    rsx! {
        div { class: "backstage-card publish-card",
            h2 { {tr("Share by link")} }
            p { {tr("Put the course on a page of this server. Anyone with the link can take it, without an account, and you can show it inside another website. Nothing is tracked, and a learner who comes back starts again.")} }
            match published() {
                None => rsx! { if error().is_none() { p { class: "studio-muted", {tr("Loading…")} } } },
                Some(None) => rsx! {
                    button { r#type: "button", class: "studio-button", disabled: busy(), "aria-busy": busy(), onclick: publish,
                        if busy() { {tr("Preparing…")} } else { {tr("Create a link")} }
                    }
                },
                Some(Some(p)) => {
                    let url = api::review_url(&p.path);
                    let code = embed_code(&url, &title);
                    rsx! {
                        p { role: "status",
                            {trf!("Learners see version {revision}, published {when}.", revision = p.revision, when = p.published_at.format("%-d %b %Y, %H:%M UTC"))}
                            if behind(&p) { " " {tr("You have changed the course since.")} }
                        }
                        div { class: "studio-field",
                            span { {tr("Link")} }
                            div { class: "publish-copy",
                                input { r#type: "text", readonly: true, value: "{url}", "aria-label": tr("Link to the course") }
                                CopyButton { text: url.clone(), class: "studio-button small" }
                            }
                        }
                        div { class: "studio-field",
                            span { {tr("Embed code")} }
                            div { class: "publish-copy",
                                textarea { rows: "3", readonly: true, value: "{code}", "aria-label": tr("Code to show the course in another website") }
                                CopyButton { text: code.clone(), class: "studio-button small" }
                            }
                        }
                        if let Some(lms) = p.lms_url.clone() {
                            div { class: "studio-field",
                                span { {tr("Link for your LMS")} }
                                div { class: "publish-copy",
                                    input { r#type: "text", readonly: true, value: "{lms}", "aria-label": tr("Link for your LMS") }
                                    CopyButton { text: lms.clone(), class: "studio-button small" }
                                }
                                p { class: "backstage-note", {tr("Use this one for an external tool (LTI 1.3) in your LMS. It signs learners in and keeps their place.")} }
                            }
                        }
                        p { class: "backstage-note", {tr("YouTube and Vimeo videos may not play on the shared page. Videos you uploaded do.")} }
                        LiveSession { ondone: move |e| error.set(e) }
                        div { class: "publish-actions",
                            a { class: "studio-button ghost", href: "{p.path}", target: "_blank", rel: "noopener", {tr("Open the page")} }
                            if behind(&p) {
                                button { r#type: "button", class: "studio-button", disabled: busy(), "aria-busy": busy(), onclick: publish, {tr("Publish the latest version")} }
                            }
                            if confirm() {
                                button { r#type: "button", class: "studio-button danger", disabled: busy(), onclick: stop, {tr("Stop sharing: the link stops working for good")} }
                                button { r#type: "button", class: "studio-button ghost", onclick: move |_| confirm.set(false), {tr("Cancel")} }
                            } else {
                                button { r#type: "button", class: "studio-button ghost", onclick: move |_| confirm.set(true), {tr("Stop sharing…")} }
                            }
                        }
                    }
                }
            }
            if let Some(e) = error() {
                p { class: "backstage-result bad", role: "alert", "{e}" }
            }
        }
    }
}

/// Start a live session of the shared course, and where everyone goes.
#[component]
fn LiveSession(ondone: EventHandler<Option<String>>) -> Element {
    let doc = use_context::<Doc>();
    let mut on = use_signal(|| None::<SessionInfo>);
    let mut busy = use_signal(|| false);
    let start = move |_| async move {
        if busy() {
            return;
        }
        busy.set(true);
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        match api::start_session(&tenant, &course).await {
            Ok(s) => {
                on.set(Some(s));
                ondone.call(None);
            }
            Err(e) => ondone.call(Some(e.describe())),
        }
        busy.set(false);
    };
    rsx! {
        h3 { {tr("Live session")} }
        match on() {
            None => rsx! {
                p { class: "backstage-note", {tr("Take a class through the course. Learners join with a code, and their slides follow yours.")} }
                button { r#type: "button", class: "studio-button", disabled: busy(), "aria-busy": busy(), onclick: start, {tr("Start a live session")} }
            },
            Some(s) => {
                let link = api::review_url(&s.path);
                rsx! {
                    p { role: "status",
                        {trf!("Learners type this code at {address}:", address = api::review_url(scormcraft_api::JOIN_PATH))}
                        " "
                        strong { class: "publish-code", "{s.code}" }
                    }
                    div { class: "studio-field",
                        span { {tr("Or send them this link")} }
                        div { class: "publish-copy",
                            input { r#type: "text", readonly: true, value: "{link}", "aria-label": tr("Link to the live session") }
                            CopyButton { text: link.clone(), class: "studio-button small" }
                        }
                    }
                    a { class: "studio-button", href: "{s.trainer_path}", target: "_blank", rel: "noopener", {tr("Open your page and lead the session")} }
                    p { class: "backstage-note", {tr("Keep the address of your own page to yourself: whoever has it can lead the session. The session ends when you end it there, or half an hour after you leave.")} }
                }
            }
        }
    }
}
