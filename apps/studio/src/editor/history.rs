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
    let mut message = use_signal(|| None::<(bool, String)>);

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
        }
    }
}
