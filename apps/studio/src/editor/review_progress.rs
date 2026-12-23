//! The Review pane's Progress tab: where each slide stands (draft, in
//! review, approved, changes requested), a progress bar, and the review
//! report to download.
//!
//! A slide that was approved and then edited is shown back in review, with a
//! note, and doesn't count as approved.

use dioxus::prelude::*;
use scormcraft_api::{CourseApprovals, SlideApprovalInfo};
use scormcraft_core::access::Permission;
use scormcraft_core::review::ApprovalStatus;

use super::{Doc, SaveState};
use crate::api;
use crate::i18n::tr;
use crate::trf;
use crate::Session;

fn status_label(s: ApprovalStatus) -> &'static str {
    match s {
        ApprovalStatus::Draft => tr("Draft"),
        ApprovalStatus::InReview => tr("In review"),
        ApprovalStatus::Approved => tr("Approved"),
        ApprovalStatus::ChangesRequested => tr("Changes requested"),
    }
}

/// Whether the signed-in member may do what needs `p`.
fn allowed(p: Permission) -> bool {
    // The Mac app has one person, who can do everything.
    if crate::LOCAL {
        return true;
    }
    let session = use_context::<Session>();
    let tenant = session.tenant.read();
    tenant.as_ref().is_some_and(|t| t.role.allows(p))
}

/// Which statuses a member may set: asking for review is editing; approving
/// or asking for changes is reviewing.
fn may_set(status: ApprovalStatus, can_edit: bool, can_review: bool) -> bool {
    match status {
        ApprovalStatus::Draft | ApprovalStatus::InReview => can_edit,
        ApprovalStatus::Approved | ApprovalStatus::ChangesRequested => can_review,
    }
}

/// The share of slides approved, as a whole percent.
pub fn percent(approved: u64, total: u64) -> u64 {
    (approved * 100).checked_div(total).unwrap_or(0)
}

#[component]
pub fn ProgressBar(approved: u64, total: u64) -> Element {
    let pct = percent(approved, total);
    rsx! {
        div { class: "review-progress", role: "progressbar", "aria-valuemin": "0", "aria-valuemax": "{total}", "aria-valuenow": "{approved}",
            "aria-label": tr("Slides approved"),
            div { class: "review-progress-fill", style: "width:{pct}%;" }
        }
    }
}

#[component]
pub fn ProgressTab() -> Element {
    let doc = use_context::<Doc>();
    let can_edit = allowed(Permission::EditCourses);
    let can_review = allowed(Permission::Comment);
    let mut approvals = use_resource(move || {
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        // Saving can undo an approval, so look again after each save.
        let _ = (doc.revision)();
        async move { api::approvals(&tenant, &course).await.map_err(|e| e.describe()) }
    });
    let mut message = use_signal(|| None::<(bool, String)>);

    let download = move |format: &'static str| async move {
        let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
        let mime = if format == "csv" { "text/csv" } else { "text/html" };
        match api::review_report(&tenant, &course, format).await {
            Ok((name, bytes)) => {
                if crate::page::save_file(&name, mime, bytes).await {
                    message.set(Some((true, trf!("Saved {name}.", name = name))));
                } else {
                    message.set(Some((false, tr("Not saved.").into())));
                }
            }
            Err(e) => message.set(Some((false, e.describe()))),
        }
    };

    rsx! {
        match &*approvals.read_unchecked() {
            None => rsx! { p { class: "review-empty studio-muted", {tr("Loading…")} } },
            Some(Err(e)) => rsx! { p { class: "studio-error", role: "alert", "{e}" } },
            Some(Ok(CourseApprovals { slides, summary })) => rsx! {
                div { class: "review-summary",
                    ProgressBar { approved: summary.approved, total: summary.total }
                    p { class: "review-progress-text",
                        {trf!("{approved} of {total} slides approved", approved = summary.approved, total = summary.total)}
                    }
                    p { class: "studio-muted review-progress-detail",
                        {trf!("In review {in_review} · Changes requested {changes} · Draft {draft}", in_review = summary.in_review, changes = summary.changes_requested, draft = summary.draft)}
                    }
                }
                ul { class: "review-slides",
                    for s in slides.iter().cloned() {
                        SlideRow { key: "{s.slide_id}", slide: s, can_edit, can_review, on_changed: move |_| approvals.restart(), on_error: move |e: String| message.set(Some((false, e))) }
                    }
                }
                div { class: "review-reports",
                    button { r#type: "button", class: "studio-button ghost small", onclick: move |_| download("html"), {tr("Download report (HTML)")} }
                    button { r#type: "button", class: "studio-button ghost small", onclick: move |_| download("csv"), {tr("Download report (CSV)")} }
                }
                if let Some((ok, m)) = message() {
                    p { class: if ok { "studio-notice" } else { "studio-error" }, role: "status", "{m}" }
                }
            },
        }
    }
}

#[component]
fn SlideRow(slide: SlideApprovalInfo, can_edit: bool, can_review: bool, on_changed: EventHandler<()>, on_error: EventHandler<String>) -> Element {
    let mut doc = use_context::<Doc>();
    let id = slide.slide_id.clone();
    let go = slide.slide_id.clone();
    let name = if slide.name.trim().is_empty() { tr("Untitled slide").to_owned() } else { slide.name.clone() };
    // Counts the changes that failed: the list is drawn anew after each, back
    // on the status the slide still has.
    let mut refused = use_signal(|| 0u32);
    let change = move |e: FormEvent| {
        let id = id.clone();
        async move {
            let Some(status) = ApprovalStatus::parse(&e.value()) else { return };
            let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
            // The status is given to the saved slide: with an edit still to be
            // saved, that would be the slide as it was before it.
            if matches!(*doc.save.peek(), SaveState::Unsaved | SaveState::Blocked | SaveState::Failed(_)) {
                doc.save_now().await;
            }
            let revision = *doc.revision.peek();
            let done = if matches!(*doc.save.peek(), SaveState::Saved) {
                api::set_approval(&tenant, &course, &id, status, revision).await.map_err(|e| e.describe())
            } else {
                Err(tr("The status wasn't changed, because the course isn't saved yet. Save it, then try again.").to_owned())
            };
            match done {
                Ok(_) => on_changed.call(()),
                Err(e) => {
                    refused += 1;
                    on_error.call(e);
                }
            }
        }
    };
    rsx! {
        li { class: "review-slide",
            div { class: "review-slide-name",
                button { r#type: "button", class: "review-link-button", title: tr("Go to the slide"), onclick: move |_| doc.slide.set(go.clone()), "{name}" }
                if slide.reset_by_edit {
                    span { class: "studio-muted", {tr("Edited since it was approved")} }
                }
            }
            for n in [refused()] {
                select {
                    key: "{n}",
                    class: "review-status {slide.status.as_str()}",
                    "aria-label": trf!("Status of {name}", name = name),
                    disabled: !can_edit && !can_review,
                    onchange: change.clone(),
                    for st in ApprovalStatus::ALL {
                        option {
                            key: "{st.as_str()}",
                            value: st.as_str(),
                            selected: slide.status == st,
                            disabled: !may_set(st, can_edit, can_review) && slide.status != st,
                            {status_label(st)}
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
    fn the_progress_bar_counts_approved_slides() {
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(1, 3), 33);
        assert_eq!(percent(3, 3), 100);
        let mut dom = VirtualDom::new_with_props(ProgressBar, ProgressBarProps { approved: 1, total: 4 });
        dom.rebuild_in_place();
        let html = dioxus_ssr::render(&dom);
        assert!(html.contains("aria-valuenow=\"1\"") && html.contains("aria-valuemax=\"4\"") && html.contains("width:25%"), "{html}");
    }

    #[test]
    fn reviewing_and_editing_are_separate_rights() {
        use ApprovalStatus::*;
        assert!(may_set(InReview, true, false) && !may_set(Approved, true, false));
        assert!(may_set(Approved, false, true) && may_set(ChangesRequested, false, true) && !may_set(InReview, false, true));
        assert!(!may_set(Draft, false, false));
    }
}
