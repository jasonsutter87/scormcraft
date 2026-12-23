//! File > History: every saved version of the course, newest first, and a
//! way back to any of them. Restoring is an ordinary edit (one undo puts the
//! course back as it was) and saves as a new version, so the history only
//! ever grows.

use dioxus::prelude::*;
use scormcraft_edit::Op;

use super::ui::Ui;
use super::Doc;
use crate::i18n::tr;
use crate::trf;
use crate::api;

/// When a version was saved, and by whom if they are still a member.
fn saved(r: &scormcraft_api::RevisionInfo) -> String {
    let when = r.saved_at.format("%-d %b %Y, %H:%M UTC");
    match &r.saved_by_name {
        Some(name) => format!("{when} · {name}"),
        None => when.to_string(),
    }
}

#[component]
pub fn HistoryPage() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
    let current = *doc.revision.read();
    // Reloaded after each save, so the newest version is listed.
    let list = use_resource(move || {
        let (tenant, course) = (tenant.clone(), course.clone());
        let _ = (doc.revision)();
        async move { api::revisions(&tenant, &course).await.map_err(|e| e.describe()) }
    });
    let mut confirm = use_signal(|| None::<u64>);
    // The version being compared with the current one.
    let mut comparing = use_signal(|| None::<u64>);
    let diff = use_resource(move || {
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        let (from, to) = (comparing(), *doc.revision.peek());
        async move {
            match from {
                None => None,
                Some(from) => Some(api::compare_revisions(&tenant, &course, from, to).await.map_err(|e| e.describe())),
            }
        }
    });
    let mut message = use_signal(|| None::<(bool, String)>);
    // Which version is shared by link, on a server that can.
    let hosted = !cfg!(any(feature = "desktop", feature = "try"));
    let mut shared = use_signal(|| None::<u64>);
    use_future(move || async move {
        if !hosted {
            return;
        }
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        if let Ok(p) = api::publication(&tenant, &course).await {
            shared.set(p.publication.map(|p| p.revision));
        }
    });
    let publish = move |revision: u64| async move {
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        message.set(Some(match api::publish(&tenant, &course, Some(revision)).await {
            Ok(p) => {
                shared.set(p.publication.map(|p| p.revision));
                (true, trf!("Version {revision} is on the shared page now.", revision = revision))
            }
            Err(e) => (false, e.describe()),
        }));
    };

    let restore = move |revision: u64| async move {
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        match api::revision(&tenant, &course, revision).await {
            Ok(old) => {
                let first = old.slides().next().map(|s| s.id().clone());
                doc.edit(Op::ReplaceCourse { course: Box::new(old) }, None);
                doc.seal();
                // The slide on screen may not exist in that version.
                if doc.current_slide().is_none() {
                    if let Some(first) = first {
                        let mut slide = doc.slide;
                        slide.set(first);
                    }
                }
                confirm.set(None);
                ui.backstage.set(false);
            }
            Err(e) => message.set(Some((false, trf!("Couldn't open version {revision}: {error}", revision = revision, error = e.describe())))),
        }
    };

    rsx! {
        h1 { {tr("History")} }
        div { class: "backstage-card",
            p { {tr("Every time the course is saved, SCORMCraft keeps that version. Restore one to go back to it: the course changes back in the editor, and one undo (⌘Z) returns to where you were.")} }
            if let Some((ok, m)) = message() {
                p { class: if ok { "studio-notice" } else { "studio-error" }, role: "status", "{m}" }
            }
            match &*list.read() {
                None => rsx! { p { class: "studio-muted", {tr("Loading…")} } },
                Some(Err(e)) => rsx! { p { class: "studio-error", "{e}" } },
                Some(Ok(revs)) => rsx! {
                    ol { class: "history-list", role: "list", "aria-label": tr("Saved versions, newest first"),
                        for r in revs.iter().cloned() {
                            li { key: "{r.revision}",
                                div { class: "history-what",
                                    strong { {trf!("Version {revision}", revision = r.revision)} }
                                    span { class: "studio-muted", "{saved(&r)}" }
                                }
                                if shared() == Some(r.revision) {
                                    span { class: "history-current", {tr("Shared by link")} }
                                } else if shared().is_some() {
                                    button {
                                        r#type: "button",
                                        class: "studio-button ghost small",
                                        "aria-label": trf!("Publish version {revision} at the course's link", revision = r.revision),
                                        onclick: move |_| publish(r.revision),
                                        {tr("Publish")}
                                    }
                                }
                                if r.revision != current {
                                    button {
                                        r#type: "button",
                                        class: "studio-button ghost small",
                                        "aria-label": trf!("Compare version {revision} with the current version", revision = r.revision),
                                        "aria-pressed": if comparing() == Some(r.revision) { "true" } else { "false" },
                                        onclick: move |_| comparing.set(if comparing() == Some(r.revision) { None } else { Some(r.revision) }),
                                        {tr("Compare")}
                                    }
                                }
                                if r.revision == current {
                                    span { class: "history-current", {tr("Current")} }
                                } else if confirm() == Some(r.revision) {
                                    button { r#type: "button", class: "studio-button small", onclick: move |_| restore(r.revision), {trf!("Restore version {revision}", revision = r.revision)} }
                                    button { r#type: "button", class: "studio-button ghost small", onclick: move |_| confirm.set(None), {tr("Cancel")} }
                                } else {
                                    button {
                                        r#type: "button",
                                        class: "studio-button ghost small",
                                        "aria-label": trf!("Restore version {revision}…", revision = r.revision),
                                        onclick: move |_| confirm.set(Some(r.revision)),
                                        {tr("Restore…")}
                                    }
                                }
                            }
                        }
                    }
                },
            }
            if comparing().is_some() {
                match &*diff.read_unchecked() {
                    Some(Some(Ok(d))) => rsx! { DiffView { diff: d.clone() } },
                    Some(Some(Err(e))) => rsx! { p { class: "studio-error", role: "alert", "{e}" } },
                    _ => rsx! { p { class: "studio-muted", {tr("Loading…")} } },
                }
            }
        }
    }
}

/// What changed between a saved version and the current saved version.
#[component]
fn DiffView(diff: scormcraft_api::RevisionDiff) -> Element {
    use scormcraft_api::SlideChangeKind::*;
    let none = diff.slides.is_empty() && diff.course_fields.is_empty();
    rsx! {
        div { class: "diff", role: "region", "aria-label": tr("Changes between versions"),
            h2 { {trf!("Version {from} compared with version {to}", from = diff.from, to = diff.to)} }
            p { class: "studio-muted", {tr("Only saved versions are compared; changes you haven't saved yet aren't included.")} }
            if none {
                p { {tr("Nothing changed.")} }
            }
            if !diff.course_fields.is_empty() {
                p { {trf!("Course settings changed: {fields}", fields = diff.course_fields.join(", "))} }
            }
            ul { class: "diff-list",
                for c in diff.slides.iter() {
                    li { key: "{c.slide_id}:{c.name}",
                        strong { "{c.name}" }
                        span { class: "studio-muted",
                            match c.change {
                                Added => tr("Added").to_owned(),
                                Removed => tr("Removed").to_owned(),
                                Moved => tr("Moved").to_owned(),
                                Changed => trf!("Changed: {fields}", fields = c.fields.join(", ")),
                            }
                        }
                    }
                }
            }
            if diff.unchanged > 0 {
                p { class: "studio-muted", {trf!("{count} slides unchanged", count = diff.unchanged)} }
            }
        }
    }
}
