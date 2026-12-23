//! A downloadable review report: where each slide stands, and every comment
//! thread with its replies and reactions. HTML for reading, CSV for a
//! spreadsheet.
//!
//! Comments are written by people outside the organisation, so they are
//! text and nothing else: the HTML escapes everything, carries a policy that
//! allows no script, and is sent as a download; the CSV neutralises cells a
//! spreadsheet would run as a formula.

use std::collections::HashMap;

use axum::extract::State;
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
use axum::http::HeaderValue;
use axum::response::{IntoResponse, Response};
use scormcraft_api::CourseApprovals;
use scormcraft_auth::Permission;
use scormcraft_core::review::ApprovalStatus;
use scormcraft_core::schema::Course;
use scormcraft_core::Id;
use scormcraft_store::{ApprovalStore, Author, Comment, CourseStore, ReactionTally, ReviewStore};
use serde::Deserialize;

use crate::auth::Authed;
use crate::error::{ApiError, ApiPath as Path, ApiQuery, ApiResult};
use crate::review::title;
use crate::workflow::view;
use crate::AppState;

#[derive(Deserialize)]
pub struct ReportQuery {
    format: Option<String>,
}

pub async fn report(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, course)): Path<(Id, Id)>,
    ApiQuery(q): ApiQuery<ReportQuery>,
) -> ApiResult<Response> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    s.limits.review_read.take(authed.user.id.as_str())?;
    let csv = match q.format.as_deref() {
        None | Some("html") => false,
        Some("csv") => true,
        Some(_) => return Err(ApiError::invalid("format", "must be html or csv")),
    };
    let doc = s.db.get_course(&tenant, &course).await?.course;
    let rows = s.db.slide_approvals(&tenant, &course).await?;
    let comments = s.db.comments(&tenant, &course).await?;
    let tallies = s.db.reactions(&tenant, &course, Author::Member(&authed.user)).await?;
    // Off the threads that answer requests: a long review is a lot of text.
    let (body, content_type, ext) = scormcraft_store::cpu(move || {
        let approvals = view(&doc, &rows);
        if csv {
            (to_csv(&doc, &approvals, &comments, &tallies), "text/csv; charset=utf-8", "csv")
        } else {
            (to_html(&doc, &approvals, &comments, &tallies), "text/html; charset=utf-8", "html")
        }
    })
    .await
    .map_err(|e| ApiError::Internal(e.to_string()))?;
    let mut res = body.into_response();
    let h = res.headers_mut();
    h.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    h.insert(CONTENT_DISPOSITION, HeaderValue::from_str(&format!("attachment; filename=\"review-report.{ext}\"")).expect("plain ascii"));
    h.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(res)
}

fn status_label(s: ApprovalStatus) -> &'static str {
    match s {
        ApprovalStatus::Draft => "Draft",
        ApprovalStatus::InReview => "In review",
        ApprovalStatus::Approved => "Approved",
        ApprovalStatus::ChangesRequested => "Changes requested",
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// The reactions of each comment.
type Tallies<'a> = HashMap<&'a Id, Vec<&'a ReactionTally>>;

fn by_comment(tallies: &[ReactionTally]) -> Tallies<'_> {
    let mut map = Tallies::new();
    for t in tallies {
        map.entry(&t.comment_id).or_default().push(t);
    }
    map
}

fn reactions_of(tallies: &Tallies, comment: &Id) -> String {
    tallies.get(comment).into_iter().flatten().map(|t| format!("{} {}", t.reaction.symbol(), t.count)).collect::<Vec<_>>().join("  ")
}

fn reactions_words(tallies: &Tallies, comment: &Id) -> String {
    tallies.get(comment).into_iter().flatten().map(|t| format!("{} x{}", t.reaction.as_str(), t.count)).collect::<Vec<_>>().join("; ")
}

fn when(c: &Comment) -> String {
    c.created_at.format("%Y-%m-%d %H:%M UTC").to_string()
}

/// Threads in the order they were started, each with its replies.
fn threads(comments: &[Comment]) -> Vec<(&Comment, Vec<&Comment>)> {
    let mut replies: HashMap<&Id, Vec<&Comment>> = HashMap::new();
    for c in comments {
        if let Some(parent) = &c.parent_id {
            replies.entry(parent).or_default().push(c);
        }
    }
    comments.iter().filter(|c| c.parent_id.is_none()).map(|t| (t, replies.remove(&t.id).unwrap_or_default())).collect()
}

fn slide_label(course: &Course, id: Option<&Id>) -> String {
    match id {
        None => "Whole course".into(),
        Some(id) => course.find_slide(id).map_or_else(|| "(slide since removed)".into(), |s| s.base.name.clone()),
    }
}

pub(crate) fn to_html(course: &Course, approvals: &CourseApprovals, comments: &[Comment], tallies: &[ReactionTally]) -> String {
    let tallies = &by_comment(tallies);
    let sum = &approvals.summary;
    let percent = (sum.approved * 100).checked_div(sum.total).unwrap_or(0);
    let mut h = String::new();
    h.push_str("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">");
    h.push_str("<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">");
    h.push_str(&format!("<title>Review report: {}</title>", escape(&title(course))));
    h.push_str(
        "<style>body{font:15px/1.5 system-ui,sans-serif;max-width:52rem;margin:2rem auto;padding:0 1rem;color:#1b1b1f}\
         table{border-collapse:collapse;width:100%}th,td{border-bottom:1px solid #ddd;padding:.4rem .5rem;text-align:left}\
         .bar{background:#e5e5ea;border-radius:4px;height:.8rem;overflow:hidden}.bar>div{background:#2e7d32;height:100%}\
         .thread{border:1px solid #ddd;border-radius:6px;padding:.6rem .8rem;margin:.8rem 0}.reply{margin:.5rem 0 0 1.2rem;padding-left:.6rem;border-left:3px solid #ddd}\
         .meta{color:#555;font-size:.85em}.body{white-space:pre-wrap}</style></head><body>",
    );
    h.push_str(&format!("<h1>Review report: {}</h1>", escape(&title(course))));
    h.push_str(&format!(
        "<p class=\"meta\">Made {}</p><h2>Progress</h2><p>{} of {} slides approved ({}%). In review: {}. Changes requested: {}. Draft: {}.</p>\
         <div class=\"bar\"><div style=\"width:{}%\"></div></div>",
        scormcraft_core::now().format("%Y-%m-%d %H:%M UTC"),
        sum.approved, sum.total, percent, sum.in_review, sum.changes_requested, sum.draft, percent
    ));
    h.push_str("<h2>Slides</h2><table><tr><th>Slide</th><th>Status</th><th>Set by</th></tr>");
    for sl in &approvals.slides {
        let note = if sl.reset_by_edit { " (edited since it was approved)" } else { "" };
        h.push_str(&format!(
            "<tr><td>{}</td><td>{}{}</td><td>{}</td></tr>",
            escape(&sl.name),
            status_label(sl.status),
            note,
            escape(sl.set_by.as_deref().unwrap_or(""))
        ));
    }
    h.push_str("</table><h2>Comments</h2>");
    let all = threads(comments);
    if all.is_empty() {
        h.push_str("<p>No comments.</p>");
    }
    for (t, replies) in all {
        let state = if t.resolved_at.is_some() { "resolved" } else { "open" };
        h.push_str(&format!(
            "<div class=\"thread\"><div class=\"meta\">{} &middot; {} &middot; {} &middot; {}</div><div class=\"body\">{}</div>",
            escape(&slide_label(course, t.slide_id.as_ref())),
            escape(&t.author_name),
            when(t),
            state,
            escape(&t.body)
        ));
        let r = reactions_of(tallies, &t.id);
        if !r.is_empty() {
            h.push_str(&format!("<div class=\"meta\">{}</div>", escape(&r)));
        }
        for reply in replies {
            h.push_str(&format!(
                "<div class=\"reply\"><div class=\"meta\">{} &middot; {}</div><div class=\"body\">{}</div>",
                escape(&reply.author_name),
                when(reply),
                escape(&reply.body)
            ));
            let r = reactions_of(tallies, &reply.id);
            if !r.is_empty() {
                h.push_str(&format!("<div class=\"meta\">{}</div>", escape(&r)));
            }
            h.push_str("</div>");
        }
        h.push_str("</div>");
    }
    h.push_str("</body></html>\n");
    h
}

/// A CSV cell. One that starts with `=`, `+`, `-`, `@`, a tab or a return
/// would be run as a formula by a spreadsheet, so it is given a leading `'`.
fn cell(text: &str) -> String {
    let text = text.replace('\r', " ");
    let text = if text.starts_with(['=', '+', '-', '@', '\t']) { format!("'{text}") } else { text };
    if text.contains([',', '"', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

pub(crate) fn to_csv(course: &Course, approvals: &CourseApprovals, comments: &[Comment], tallies: &[ReactionTally]) -> String {
    let tallies = &by_comment(tallies);
    let mut out = String::from("slide,slide_status,kind,author,from_reviewer,date,resolved,reactions,text\r\n");
    let row = |out: &mut String, cells: [&str; 9]| {
        out.push_str(&cells.iter().map(|c| cell(c)).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    };
    let mut seen_slides = std::collections::HashSet::new();
    let status_of = |id: Option<&Id>| {
        id.and_then(|id| approvals.slides.iter().find(|s| &s.slide_id == id)).map_or("", |s| status_label(s.status)).to_owned()
    };
    for (t, replies) in threads(comments) {
        if let Some(id) = &t.slide_id {
            seen_slides.insert(id.clone());
        }
        for (c, kind) in std::iter::once((t, "comment")).chain(replies.into_iter().map(|r| (r, "reply"))) {
            row(
                &mut out,
                [
                    &slide_label(course, t.slide_id.as_ref()),
                    &status_of(t.slide_id.as_ref()),
                    kind,
                    &c.author_name,
                    if c.link_id.is_some() { "yes" } else { "no" },
                    &when(c),
                    if t.resolved_at.is_some() { "yes" } else { "no" },
                    &reactions_words(tallies, &c.id),
                    &c.body,
                ],
            );
        }
    }
    // Slides nobody commented on still show where they stand.
    for sl in approvals.slides.iter().filter(|s| !seen_slides.contains(&s.slide_id)) {
        row(&mut out, [&sl.name, status_label(sl.status), "", "", "", "", "", "", ""]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_cannot_run_as_formulas_or_break_the_row() {
        assert_eq!(cell("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(cell("+1"), "'+1");
        assert_eq!(cell("a,b"), "\"a,b\"");
        assert_eq!(cell("two\nlines"), "\"two\nlines\"");
        assert_eq!(cell("plain"), "plain");
    }

    #[test]
    fn html_text_is_escaped() {
        assert_eq!(escape("<img src=x onerror=alert(1)> & \"q\""), "&lt;img src=x onerror=alert(1)&gt; &amp; &quot;q&quot;");
    }
}
