//! The library's review queue: the courses with slides waiting on a reviewer
//! or needing changes, or with comment threads still open, most urgent first.
//! Hidden when nothing is waiting.

use dioxus::prelude::*;
use scormcraft_api::ReviewQueueItem;
use scormcraft_core::Id;

use crate::api;
use crate::editor::{percent, ProgressBar};
use crate::i18n::tr;
use crate::trf;
use crate::Route;

#[component]
pub fn ReviewQueue(tenant: Id) -> Element {
    let queue = use_resource(move || {
        let tenant = tenant.clone();
        async move { api::review_queue(&tenant).await.unwrap_or_default() }
    });
    let items: Vec<ReviewQueueItem> = queue.read_unchecked().clone().unwrap_or_default();
    if items.is_empty() {
        return rsx! {};
    }
    rsx! {
        section { class: "review-queue", "aria-label": tr("Waiting on review"),
            h2 { {tr("Waiting on review")} }
            ul {
                for i in items {
                    li { key: "{i.course_id}",
                        Link { class: "review-queue-item", to: Route::Editor { id: i.course_id.to_string() },
                            strong { "{i.title}" }
                            ProgressBar { approved: i.summary.approved, total: i.summary.total }
                            span { class: "studio-muted",
                                {trf!("{percent}% approved · {changes} need changes · {waiting} in review · {open} open comments",
                                    percent = percent(i.summary.approved, i.summary.total),
                                    changes = i.summary.changes_requested,
                                    waiting = i.summary.in_review,
                                    open = i.open_threads)}
                            }
                        }
                    }
                }
            }
        }
    }
}
