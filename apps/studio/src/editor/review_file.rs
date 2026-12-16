//! Review without accounts, in the Mac app: send a review copy of the course
//! as a zip or folder, and import the comments file a reviewer sends back.
//!
//! A reviewer can't reach the app's server (it has no network port), so the
//! round trip is two files: the review copy goes out (the course as a website
//! with a comment layer), and a small JSON file of comments comes back. The
//! comments land in the same Review pane as a link reviewer's would.

use dioxus::prelude::*;

use super::review::Review;
use super::Doc;
use crate::i18n::tr;
use crate::trf;
use crate::desktop::server;

/// Most of a file that is read at all: twice what a comments file may be.
const MAX_READ: u64 = 2 * 1024 * 1024;

#[component]
pub fn ReviewFilePane() -> Element {
    let doc = use_context::<Doc>();
    let review = use_context::<Review>();
    let mut busy = use_signal(|| false);
    let mut message = use_signal(|| None::<(bool, String)>);

    let share = move |as_folder: bool| {
        move |_| {
            if busy() {
                return;
            }
            busy.set(true);
            message.set(None);
            spawn(async move {
                message.set(Some(share_copy(doc, as_folder).await));
                busy.set(false);
            });
        }
    };
    let import = move |_| {
        if busy() {
            return;
        }
        busy.set(true);
        message.set(None);
        spawn(async move {
            let result = import_comments(doc).await;
            if matches!(result, Some((true, _))) {
                let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
                review.reload(tenant, course).await;
            }
            message.set(result);
            busy.set(false);
        });
    };

    rsx! {
        div { class: "review-share",
            h3 { class: "review-heading", {tr("Share for review")} }
            p { class: "studio-muted",
                {tr("Make a copy of this course for reviewers: save it as a zip or a folder and email it or put it on a drive. They open index.html in a browser, leave comments, and send you back a small comments file. No account, internet or link is needed.")}
            }
            div { class: "review-compose-row",
                button { r#type: "button", class: "studio-button", disabled: busy(), onclick: share(false), {tr("Share for review… (zip)")} }
                button { r#type: "button", class: "studio-button ghost", disabled: busy(), onclick: share(true), {tr("Save as folder…")} }
            }
            h3 { class: "review-heading", {tr("Import review comments")} }
            p { class: "studio-muted", {tr("Choose the comments file a reviewer sent back. Importing the same file again adds nothing.")} }
            button { r#type: "button", class: "studio-button", disabled: busy(), onclick: import, {tr("Import review comments…")} }
            if let Some((ok, text)) = message() {
                p { class: if ok { "review-result" } else { "studio-error" }, role: "status", "{text}" }
            }
        }
    }
}

async fn share_copy(doc: Doc, as_folder: bool) -> (bool, String) {
    if let Err(e) = super::backstage::save_first(doc, tr("the review copy")).await {
        return (false, e);
    }
    let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
    let copy = match server::review_copy(tenant, course).await {
        Ok(c) => c,
        Err(e) => return (false, trf!("Couldn't make the review copy: {error}", error = e)),
    };
    if as_folder {
        let Some(parent) = rfd::AsyncFileDialog::new().set_title(tr("Where should the review folder go?")).pick_folder().await else {
            return (false, tr("Not saved.").into());
        };
        return match server::write_folder(parent.path(), &copy.name, &copy.files) {
            Ok(dir) => (true, trf!("Saved the review folder {folder}. Send the whole folder (zipped) to your reviewers.", folder = dir.display())),
            Err(e) => (false, trf!("Couldn't save the folder: {error}", error = e)),
        };
    }
    let zip = match copy.zip() {
        Ok(z) => z,
        Err(e) => return (false, trf!("Couldn't make the zip: {error}", error = e)),
    };
    let name = format!("{}.zip", copy.name);
    if crate::page::save_file(&name, "application/zip", zip).await {
        (true, trf!("Saved {name}. Send it to your reviewers; they unzip it and open index.html.", name = name))
    } else {
        (false, tr("Not saved.").into())
    }
}

/// Ask for a comments file and import it. `None` when nothing was chosen.
async fn import_comments(doc: Doc) -> Option<(bool, String)> {
    let file = rfd::AsyncFileDialog::new().set_title(tr("Choose a review comments file")).add_filter(tr("Review comments (JSON)"), &["json"]).pick_file().await?;
    // A cap before reading: a huge file is refused without loading it.
    if std::fs::metadata(file.path()).is_ok_and(|m| m.len() > MAX_READ) {
        return Some((false, tr("That file is far too big to be a review comments file.").into()));
    }
    let bytes = file.read().await;
    let (tenant, course) = (doc.tenant.peek().clone(), doc.course.peek().id.clone());
    Some(match server::import_review(tenant, course, bytes).await {
        Ok(report) => (true, report.summary()),
        Err(e) => (false, e),
    })
}
